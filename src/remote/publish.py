"""Static Astro publication over an existing SSH session. Uses only Python's standard library."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile


class PublishError(Exception):
    pass


LIMIT = 3 * 1024 * 1024


def below(root, name):
    parts = name.split("/")
    if any(p in ("", ".", "..") or "\\" in p or "\0" in p for p in parts):
        raise PublishError("目录或文章路径无效")
    path = root
    for part in parts:
        path = path / part
        if path.is_symlink():
            raise PublishError("不允许通过符号链接访问文章")
    return path


def read_post(path):
    if not path.is_file() or path.stat().st_size > LIMIT:
        raise PublishError("文章不存在或超过 3 MiB")
    return path.read_bytes()


def revision(data):
    return hashlib.sha256(data).hexdigest() if data is not None else ""


def article(root, path, full=False):
    raw = read_post(path)
    text = raw.decode("utf-8-sig")
    header = re.match(r"\A---[ \t]*\r?\n(.*?)^---[ \t]*(?:\r?\n|\Z)", text, re.S | re.M)
    result = dict(path=path.relative_to(root).as_posix(), version=revision(raw),
                  header=header[1] if header else "")
    if full:
        result["body"] = text[header.end():] if header else text
    return result


def atomic_write(path, data, mode):
    if data is None:
        path.unlink()
        return
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as tmp:
        name = Path(tmp.name)
        try:
            tmp.write(data)
            tmp.flush()
            os.fsync(tmp.fileno())
            os.chmod(name, mode)
        except BaseException:
            tmp.close()
            name.unlink()
            raise
    try:
        os.replace(name, path)
    finally:
        name.unlink(missing_ok=True)


def compose(project, site, args, timeout):
    command = ["docker", "compose"]
    if (project / ".env.docker").is_file():
        command += ["--env-file", ".env.docker"]
    config = next((p for p in ("compose.yaml", "compose.yml", "docker-compose.yml",
                                "docker-compose.yaml") if (project / p).is_file()), None)
    if not config:
        raise PublishError("项目目录中没有找到 Compose 配置")
    command += ["-f", config, *args, site["service"]]
    try:
        result = subprocess.run(command, cwd=project, env=dict(os.environ, SITE_URL=site["url"]),
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE if args[0] == "ps"
                                else subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        raise PublishError("Docker Compose 不可用或执行超时，请检查权限和服务状态")
    if result.returncode:
        raise PublishError({"ps": "无法读取 Compose 服务，请检查目录、权限和服务名",
                            "build": "构建失败，请检查文章格式及服务器构建日志",
                            "up": "服务未通过启动检查"}[args[0]])
    if args[0] == "ps" and not result.stdout.strip():
        raise PublishError("未找到运行中的目标服务，请检查项目目录和服务名")


def change(project, root, path, site, request):
    # 所有发布端共用项目目录锁，锁随 SSH 进程结束自动释放。
    import fcntl
    lock = os.open(project, os.O_RDONLY)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return update_locked(project, root, path, site, request)
    finally:
        os.close(lock)


def update_locked(project, root, path, site, request):
    old = read_post(path) if path.exists() else None
    if revision(old) != request["version"] or (old is None and request["op"] == "delete"):
        raise PublishError("文章已变更、已删除或文件名已被占用，请刷新后重新拉取")
    new = None if request["op"] == "delete" else request["text"].encode("utf-8")
    if new is not None and len(new) > LIMIT:
        raise PublishError("文章超过 3 MiB，请压缩图片或使用在线图片")
    mode = stat.S_IMODE(path.stat().st_mode) & 0o777 if old is not None else 0o644
    start = ["up", "-d", "--no-deps", "--no-build", "--wait", "--wait-timeout", "100"]
    switching = False
    atomic_write(path, new, mode)
    try:
        compose(project, site, ["build"], 540)
        if (read_post(path) if path.exists() else None) != new:
            raise PublishError("构建期间文章被外部修改")
        switching = True
        compose(project, site, start, 130)
    except Exception as error:
        if (read_post(path) if path.exists() else None) != new:
            raise PublishError("构建期间文章被外部修改，未覆盖后续修改，请检查服务器")
        atomic_write(path, old, mode)
        if switching:
            try:
                compose(project, site, ["build"], 540)
                compose(project, site, start, 130)
            except PublishError:
                raise PublishError("已恢复文章文件，但服务恢复失败，请检查部署状态")
        raise PublishError(f"{error}，已恢复原文件")
    if (read_post(path) if path.exists() else None) != new:
        raise PublishError("服务已启动，但源文件又有变动，请刷新网站文章并核对部署状态")
    return {"post": article(root, path)} if new is not None else {}


def handle(request):
    site = request["site"]
    project = Path(site["project"])
    if not project.is_absolute() or not project.is_dir() or project.resolve() == Path("/"):
        raise PublishError("请填写服务器上的项目绝对路径")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", site["service"]):
        raise PublishError("服务名无效")
    root = below(project.resolve(), site["posts"])
    if not root.is_dir():
        raise PublishError("未找到文章目录，请检查服务器路径")
    op = request["op"]
    if op in ("check", "put", "delete"):
        compose(project, site, ["ps", "-q"], 25)
    if op == "check":
        if not os.access(root, os.W_OK):
            raise PublishError("文章目录没有写入权限")
        return {}
    if op == "list":
        posts = []
        for directory, _, names in os.walk(root):
            for name in names:
                path = Path(directory) / name
                if not path.is_symlink() and path.suffix in (".md", ".mdx"):
                    try:
                        posts.append(article(root, path))
                    except (OSError, UnicodeError, PublishError):
                        posts.append(dict(path=path.relative_to(root).as_posix(), header="", version=""))
        return {"posts": posts}
    path = below(root, request["path"])
    if path.suffix not in (".md", ".mdx"):
        raise PublishError("只支持 Markdown 或 MDX 文件")
    if op == "read":
        return {"post": article(root, path, True)}
    if op not in ("put", "delete"):
        raise PublishError("操作无效")
    return change(project, root, path, site, request)


def main(request):
    try:
        response = handle(request)
    except PublishError as error:
        response = {"error": str(error)}
    except BlockingIOError:
        response = {"error": "其他发布正在进行，请稍后刷新"}
    except (OSError, ValueError, KeyError):
        response = {"error": "无法处理文章，请检查文件权限、编码及部署状态"}
    sys.stdout.reconfigure(encoding="utf-8")
    print(json.dumps(response, ensure_ascii=False))
