"""通过 SSH 标准输入运行。只读采样不执行配置文件，进程的原始值不离开服务器。"""
import hashlib
import json
import os
import re
import shlex
import stat
import sys
import tempfile
from pathlib import Path

KEY = re.compile(r"[A-Za-z_][A-Za-z0-9_]{0,254}")
PRIVATE = re.compile(r"pass|secret|token|key|auth|cookie|credential|session|jwt|signing|proxy|dsn|connection_string|url|uri|cert|private|access", re.I)
FILES = ("~/.profile", "~/.bashrc", "~/.bash_profile", "/etc/environment", "/etc/profile")
LIMIT = 512 * 1024


def visible(key, value):
    # 值中的凭据、控制符和超长内容不得进入本地表格或日志。
    return (not PRIVATE.search(key) and len(value) <= 4096 and value.isprintable()
            and not re.search(r"://[^/]*@|PRIVATE KEY|(?i:bearer )", value))


def parse(line, pam=False):
    # 只认可完整的字面量；条件、替换、续行和内联注释一律不做求值。
    m = re.fullmatch(r"(export[ \t]+)?([A-Za-z_]\w*)=(.*)", line, re.ASCII)
    if not m or (not pam and not m[1]):
        return None
    key, raw = m[2], m[3]
    if re.fullmatch(r"[\w./:@%+=,-]*", raw, re.ASCII):
        return key, raw
    if not pam and re.fullmatch(r"'[^']*'", raw):
        return key, raw[1:-1]
    if not pam and re.fullmatch(r'"[^"$\x60\\!]*"', raw):
        return key, raw[1:-1]
    return key, None


def load(path):
    # 符号链接、设备、硬链接和含扩展属性的文件避免在原子替换时改变语义。
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_size > LIMIT:
        raise ValueError("文件类型或大小不支持")
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as f:
        raw = f.read(LIMIT + 1)
        if len(raw) > LIMIT or not os.path.samestat(info, os.fstat(f.fileno())):
            raise ValueError("文件已变化")
    # 文件版本绑定元数据，防止快照与提交之间目标被其他用户替换。
    revision = (info.st_dev, info.st_ino, info.st_uid, info.st_gid, info.st_mode, info.st_mtime_ns)
    rev = hashlib.sha256(repr(revision).encode() + raw).hexdigest()
    safe = (info.st_uid == os.geteuid() and info.st_nlink == 1 and not info.st_mode & 0o7022
            and os.access(path, os.W_OK) and os.access(path.parent, os.W_OK)
            and not os.listxattr(path))
    text = raw.decode("utf-8")
    # 不在 here-document、续行或含非标准分隔符的脚本里尝试局部改写。
    if "<<" in text or "\\\n" in text or any(c in text for c in "\0\r\v\f\x85\u2028\u2029"):
        safe = False
    return text, rev, safe


def replace_file(path, text, revision):
    # 同目录临时文件，复核版本后替换。任一前置检查失败都不改原件。
    info = path.lstat()
    if len(text.encode()) > LIMIT:
        raise ValueError("修改后配置过大")
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as temp:
        name = temp.name
        try:
            temp.write(text.encode())
            temp.flush()
            os.fchown(temp.fileno(), info.st_uid, info.st_gid)
            os.fchmod(temp.fileno(), stat.S_IMODE(info.st_mode))
            os.fsync(temp.fileno())
            _, current, safe = load(path)
            if not safe or revision != current or not os.path.samestat(info, path.lstat()):
                raise ValueError("配置已变化，请刷新后重试")
            os.replace(name, path)
        finally:
            if os.path.exists(name):
                os.unlink(name)


def change(req):
    source, key, value = req["source"], req["key"], req["value"]
    if source not in FILES[:4] or not KEY.fullmatch(key) or PRIVATE.search(key):
        raise ValueError("当前来源或变量名不可编辑")
    path = Path(source).expanduser()
    text, rev, safe = load(path)
    if rev != req["revision"] or not safe:
        raise ValueError("配置已变化或只读，请刷新")
    pam = source == "/etc/environment"
    lines = [line + "\n" for line in text.split("\n")[:-1]] + [text.split("\n")[-1]]
    if lines[-1] == "":
        lines.pop()
    found = [(i, p[1]) for i, line in enumerate(lines)
             for p in [parse(line.rstrip("\r\n"), pam)] if p and p[0] == key]
    if len(found) > 1 or (found and (found[0][1] is None or not visible(key, found[0][1]))):
        raise ValueError("动态、重复或受保护的定义仅可查看")
    if bool(found) != req["existing"]:
        raise ValueError("定义存在冲突，请刷新")
    if value is not None:
        if not visible(key, value) or "'" in value or (pam and not re.fullmatch(r"[\w./:@%+=,-]+", value, re.ASCII)):
            raise ValueError("仅支持安全单行字面量；系统配置不支持空格或特殊字符")
        line = key + "=" + value if pam else "export " + key + "=" + shlex.quote(value)
        if found:
            i = found[0][0]
            lines[i] = line + lines[i][len(lines[i].rstrip("\r\n")):]
        else:
            if text and (not text.endswith("\n") or text.rstrip("\n").endswith("\\")):
                raise ValueError("文件末尾存在未完成的行，无法追加")
            lines.append(line + "\n")
    elif found:
        del lines[found[0][0]]
    else:
        raise ValueError("未找到定义")
    replace_file(path, "".join(lines), rev)


def identity(path):
    # comm 可以包含空格和右括号，从最后一个右括号之后读取第 22 个字段。
    data = (path / "stat").read_bytes()
    return data.rsplit(b")", 1)[1].split()[19].decode("ascii")


def process(path, baseline):
    import pwd
    start = identity(path)
    uid = path.stat().st_uid
    try:
        user = pwd.getpwuid(uid).pw_name
    except KeyError:
        user = str(uid)
    name = (path / "comm").read_bytes().decode("utf8", "replace").strip()
    links = {}
    try:
        with (path / "environ").open("rb") as f:
            block = f.read(LIMIT + 1)
        if len(block) > LIMIT:
            raise OverflowError()
        for field in block.split(b"\0"):
            key, sep, raw = field.partition(b"=")
            key = key.decode("utf8", "replace")
            if not sep or not KEY.fullmatch(key):
                continue
            # 只比较同名的非敏感基准，不输出其他进程值或可用于反查的值摘要。
            verdict = "未比较"
            if key in baseline:
                verdict = "同值" if baseline[key].encode() == raw else "异值"
            links[key] = verdict if key not in links else "多项"
    except PermissionError:
        links = None
    if identity(path) != start:
        raise FileNotFoundError()
    return dict(pid=int(path.name), name=name, user=user, start=start, links=links)


def service_definitions(directory):
    # 仅列举本机管理员配置的直接声明。绝不跟随 EnvironmentFile 路径，也不将
    # 片段顺序推断为 systemd 的最终合并结果；服务配置始终只读。
    paths = list(directory.glob("*.service")) + list(directory.glob("*.service.d/*.conf"))
    for path in sorted(paths)[:512]:
        if path.parent.is_symlink():
            continue
        try:
            text, _, _ = load(path)
        except (OSError, ValueError):
            continue
        section = ""
        for n, line in enumerate(text.splitlines(), 1):
            line = line.strip()
            if line.startswith("["):
                section = line
            if section != "[Service]" or not line.startswith("Environment="):
                continue
            # 复杂转义、说明符与多行定义不在静态解析范围。
            raw = line[len("Environment="):].strip()
            if "\\" in raw or "%" in raw:
                continue
            try:
                pairs = shlex.split(raw)
            except ValueError:
                continue
            for pair in pairs:
                key, sep, val = pair.partition("=")
                if sep and KEY.fullmatch(key):
                    yield dict(key=key, source=str(path), value=val if visible(key, val) else None, line=n)


def snapshot(scan):
    result = dict(entries=[], files={}, processes=[], skipped=0, scanned=scan, warnings=[],
                  host=os.uname().nodename, user=os.geteuid())
    baseline = {}
    for key, val in sorted(os.environ.items()):
        if KEY.fullmatch(key):
            show = visible(key, val)
            if show:
                baseline[key] = val
            result["entries"].append(dict(key=key, source="SSH 会话", value=val if show else None, line=0))
    for source in FILES:
        try:
            text, rev, safe = load(Path(source).expanduser())
        except FileNotFoundError:
            continue
        except (OSError, ValueError):
            result["warnings"].append(source + " 不可读")
            continue
        if safe and source in FILES[:4]:
            result["files"][source] = rev
        for n, line in enumerate(text.split("\n"), 1):
            item = parse(line, source == "/etc/environment")
            if item:
                key, val = item
                show = val is not None and visible(key, val)
                result["entries"].append(dict(key=key, source=source, value=val if show else None, line=n))
    result["entries"].extend(service_definitions(Path("/etc/systemd/system")))
    if scan:
        if not Path("/proc/self/stat").exists():
            raise ValueError("当前主机不支持 Linux procfs")
        size = 0
        for path in sorted(Path("/proc").glob("[0-9]*"), key=lambda p: int(p.name)):
            if int(path.name) == os.getpid():
                continue
            try:
                row = process(path, baseline)
                size += len(json.dumps(row))
                if size > 6000000:
                    result["warnings"].append("结果达到上限，仅显示部分进程")
                    break
                result["processes"].append(row)
            except (OSError, ValueError, IndexError, OverflowError):
                result["skipped"] += 1
    return result


def main(req):
    # 统一返回结构化错误，不将异常中的原始变量值、路径或调用栈回传给界面。
    try:
        if sys.platform != "linux":
            raise ValueError("环境管理需要 Linux 主机")
        if "key" in req:
            change(req)
        print(json.dumps(snapshot(req["scan"]), ensure_ascii=True))
    except (OSError, UnicodeError):
        print(json.dumps({"error": "文件不可访问或编码不支持，请刷新核对"}))
    except ValueError as exc:
        print(json.dumps({"error": str(exc)}))
