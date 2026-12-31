"""在当前 SSH 账户的网络命名空间查看 TCP 监听。只有明确的变更请求会执行命令。"""
import ipaddress
import json
import os
import re
import signal
import stat
import struct
import subprocess
import sys
import time
from pathlib import Path

PROC = Path("/proc")


def sockets():
    rows = []
    for filename in ("tcp", "tcp6"):
        try:
            table = (PROC / "net" / filename).open("rt", encoding="ascii")
        except FileNotFoundError:
            if filename == "tcp6":
                continue
            raise
        with table:
            next(table)
            for line in table:
                fields = line.split()
                if fields[3] != "0A":
                    continue
                address, port = fields[1].split(":")
                # procfs 按本机字节序输出每个 32 位地址段。
                packed = b"".join(struct.pack("=I", int(address[i:i + 8], 16))
                                  for i in range(0, len(address), 8))
                rows.append((str(ipaddress.ip_address(packed)), int(port, 16), fields[9]))
    return rows


def birth(path):
    return int((path / "stat").read_bytes().rsplit(b")", 1)[1].split()[19])


def process_hint(path, name, rules):
    if not rules:
        return "None"
    try:
        exe = os.readlink(path / "exe").lower()
    except OSError:
        exe = ""
    if "/target/debug/" in exe or "/target/release/" in exe:
        return "Rust"
    runtime = os.path.basename(exe) or name.lower()
    node = runtime in ("node", "nodejs", "bun", "deno")
    if not node and not runtime.startswith("python") and runtime not in ("java", "dotnet"):
        return "None"
    try:
        # 只返回固定分类。命令行可能有私密参数，不能发回客户端。
        with (path / "cmdline").open("rb") as f:
            command = f.read(65536).decode("utf-8", "replace").replace("\0", " ").lower()
    except OSError:
        command = ""
    if any(marker in exe or marker in command for marker in rules["background"]):
        return "Background"
    if node:
        words = set(re.split(r"""[/\s()'"]+""", command))
        for tool, hint in rules["web"]:
            if tool in words:
                return hint
        if words.intersection(rules["api"]) or any(
                word.split(".")[0] in ("server", "api", "backend") for word in words):
            return "Api"
        if any(tool in command for tool in rules["dev"]):
            return "Web"
    return "None"


def arguments(path):
    with (path / "cmdline").open("rb") as f:
        raw = f.read(65537)
    if not raw or len(raw) > 65536:
        return []
    return raw.rstrip(b"\0").decode("utf-8").split("\0")


def manifest(directory):
    filename = directory / "package.json"
    try:
        if not stat.S_ISREG(filename.lstat().st_mode):
            return {}
        fd = os.open(filename, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
        with os.fdopen(fd, "rb") as f:
            text = f.read(1024 * 1024 + 1)
        if len(text) <= 1024 * 1024:
            package = json.loads(text.decode("utf-8-sig"))
            if isinstance(package, dict):
                return package
    except (OSError, ValueError, RecursionError):
        pass
    return {}


def safe_options(args):
    # 不能将带密钥等任意参数带回客户端。
    i = 0
    while i < len(args):
        flag = args[i]
        i += 1
        if flag in ("--reload", "--strictPort"):
            continue
        if "=" in flag:
            option, value = flag.split("=", 1)
            if option not in ("--host", "--port", "--mode") or not value or "=" in value or not safe_options([option, value]):
                return False
            continue
        if flag == "--host" and (i == len(args) or args[i].startswith("--")):
            continue
        if i == len(args):
            return False
        value = args[i]
        i += 1
        if flag in ("--port", "-p"):
            if not re.fullmatch(r"[0-9]{1,5}", value) or not 0 < int(value) <= 65535:
                return False
        elif flag not in ("--host", "--mode") or not re.fullmatch(r"[a-zA-Z0-9_.:][a-zA-Z0-9_.:-]{0,127}", value):
            return False
    return True


def package_command(args, scripts):
    if not args:
        return None
    # npm 可能把进程标题改为一整个 "npm run dev"。
    if len(args) == 1:
        args = args[0].split()
    for i, arg in enumerate(args[:2]):
        tool = {"npm": "npm", "npm-cli.js": "npm", "yarn": "yarn", "yarn.js": "yarn",
                "pnpm": "pnpm", "pnpm.cjs": "pnpm"}.get(os.path.basename(arg))
        if not tool:
            continue
        rest = args[i + 1:]
        if rest[:1] in (["run"], ["run-script"]):
            rest = rest[1:]
        elif not rest or rest[0] not in ("start", "dev", "serve", "preview"):
            return ""
        if not rest or not re.fullmatch(r"[a-zA-Z0-9_.:][a-zA-Z0-9_.:-]{0,127}", rest[0]):
            return ""
        script = rest[0]
        if not isinstance(scripts.get(script), str) or not scripts[script].strip():
            return ""
        extra = rest[2:] if rest[1:2] == ["--"] else rest[1:]
        if not safe_options(extra):
            return ""
        return f"{tool} run {script}" + (" -- " + " ".join(extra) if extra else "")
    return None


def manager_command(path, scripts):
    for _ in range(6):
        cmd = package_command(arguments(path), scripts)
        if cmd is not None:
            return cmd
        fields = (path / "stat").read_bytes().rsplit(b")", 1)[1].split()
        parent = PROC / str(int(fields[1]))
        if int(parent.name) <= 1 or parent.stat().st_uid != os.geteuid() or birth(parent) > int(fields[19]):
            break
        if (parent / "comm").read_text(errors="replace").strip().split(" ")[0] not in (
                "node", "nodejs", "npm", "pnpm", "yarn", "sh", "bash", "dash", "bun"):
            break
        path = parent
    return None


def direct_command(directory, args, rust):
    if not args:
        return ""
    program = os.path.basename(args[0])
    if rust and len(args) == 1 and (directory / "Cargo.toml").is_file():
        binary = os.path.relpath(directory / args[0], directory)
        if re.fullmatch(r"target/(debug|release)/[a-zA-Z0-9_.-]+", binary) and (directory / binary).is_file():
            return "./" + binary
    if program in ("python", "python3") and args[1:3] == ["-m", "uvicorn"] and len(args) >= 4:
        if re.fullmatch(r"[a-zA-Z0-9_.:]+", args[3]) and safe_options(args[4:]):
            return " ".join([program] + args[1:])
    if program == "uvicorn" and len(args) >= 2:
        if re.fullmatch(r"[a-zA-Z0-9_.:]+", args[1]) and safe_options(args[2:]):
            return " ".join([program] + args[1:])
    if program == "java" and args[1:2] == ["-jar"] and len(args) == 3:
        prefix, file, extra = ["java", "-jar"], args[2], []
    elif program in ("node", "python", "python3") and len(args) >= 2:
        prefix, file, extra = [program], args[1], args[2:]
    else:
        return ""
    filename = os.path.relpath(directory / file, directory)
    suffixes = {"node": (".js", ".mjs", ".cjs"), "java": (".jar",)}.get(program, (".py",))
    if (filename.startswith(("-", "." + os.sep, ".." + os.sep)) or "node_modules" in filename
            or not re.fullmatch(r"[a-zA-Z0-9_./-]+", filename) or not filename.endswith(suffixes)
            or not (directory / filename).is_file() or not safe_options(extra)):
        return ""
    return " ".join(prefix + [filename] + extra)


def identify(path, name, cwd, hint):
    if not cwd or hint == "Background" or path.stat().st_uid != os.geteuid():
        return "", ""
    if hint == "None" and not (name.startswith(("python", "next-server"))
                                or name in ("node", "nodejs", "java", "uvicorn", "bun", "deno")):
        return "", ""
    directory = Path(cwd)
    package = manifest(directory) if (name in ("node", "nodejs", "bun") or name.startswith("next-server")
                                      or hint not in ("None", "Rust")) else {}
    title = package.get("name")
    if not isinstance(title, str) or not title.strip() or not title.isprintable() or len(title) > 180:
        title = directory.name
    scripts = package.get("scripts")
    try:
        if isinstance(scripts, dict):
            command = manager_command(path, scripts)
            if command is not None:
                return title, command
        return title, direct_command(directory, arguments(path), hint == "Rust")
    except (OSError, ValueError, IndexError):
        return title, ""


def owner(path, inodes, rules=None):
    start = birth(path)
    hits = set()
    for fd in (path / "fd").iterdir():
        try:
            link = os.readlink(fd)
        except OSError:
            continue
        if link.startswith("socket:[") and link[8:-1] in inodes:
            hits.add(link[8:-1])
    if not hits:
        return None
    pid = int(path.name)
    name = (path / "comm").read_text(errors="replace").rstrip("\n")
    try:
        cwd = os.readlink(path / "cwd")
        if not cwd.isprintable() or not cwd.startswith("/") or cwd.endswith(" (deleted)"):
            cwd = ""
    except OSError:
        cwd = ""
    can_stop = (pid > 1 and pid not in (os.getpid(), os.getppid())
                and path.stat().st_uid == os.geteuid()
                and name not in ("sshd", "sshd-session", "systemd", "init")
                and hasattr(os, "pidfd_open") and hasattr(signal, "pidfd_send_signal"))
    hint = process_hint(path, name, rules)
    title, restart = identify(path, name, cwd, hint) if rules else ("", "")
    if birth(path) != start:
        return None
    return hits, dict(pid=pid, birth=start, name=name, cwd=cwd, can_stop=can_stop, hint=hint,
                      project_name=title, restart=restart)


def snapshot(rules=None):
    table = sockets()
    owners = {inode: [] for _, _, inode in table}
    if owners:
        for path in PROC.iterdir():
            if not path.name.isdigit():
                continue
            try:
                match = owner(path, owners, rules)
            except (OSError, ValueError, IndexError):
                continue
            if match:
                hits, info = match
                for inode in hits:
                    owners[inode].append(info)
    rows = []
    unknown = dict(pid=0, birth=0, name="进程不可读", can_stop=False)
    for ip, port, inode in table:
        for data in owners[inode] or [unknown]:
            rows.append(dict(ip=ip, port=port, **data))
    boot = (PROC / "sys/kernel/random/boot_id").read_text().strip()
    return dict(identity=f"{boot}/{os.geteuid()}/{os.readlink(PROC / 'self/ns/net')}",
                listeners=rows)


def verify(action, data):
    ports = action["ports"]
    relevant = [row for row in data["listeners"] if row["port"] in ports]
    owners = sorted({(row["port"], row["pid"], row["birth"]) for row in relevant})
    if data["identity"] != action["identity"] or [list(o) for o in owners] != action["expected"]:
        raise ValueError("主机、端口占用或进程身份已变化，操作已取消，请刷新")
    pid = action["pid"]
    if pid is not None:
        affected = {row["port"] for row in data["listeners"] if row["pid"] == pid}
        if (not relevant or affected != set(ports)
                or not all(row["pid"] == pid and row["can_stop"] for row in relevant)):
            raise ValueError("监听进程或关联端口已变化，操作已取消")


def change(action):
    pid = action["pid"]
    child = None
    if pid is not None:
        # 用 pidfd 固定进程实例；旧系统可配置项目自己的停止命令。
        handle = os.pidfd_open(pid)
        try:
            verify(action, snapshot())
            signal.pidfd_send_signal(handle, signal.SIGTERM)
        finally:
            os.close(handle)
    else:
        verify(action, snapshot())
        child = subprocess.Popen(
            ["/bin/sh", "-c", action["command"]], cwd=action["directory"] or None,
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    starting = not action["expected"]
    for _ in range(25):
        time.sleep(0.2)
        if child and child.poll() not in (None, 0):
            return f"命令退出异常 · 退出码 {child.returncode}"
        active = {port for _, port, _ in sockets()}
        if all((port in active) == starting for port in action["ports"]):
            break
    return ""


def main(request):
    try:
        if not sys.platform.startswith("linux") or sys.version_info < (3, 8):
            raise ValueError("远程 TCP 项目需要 Linux 和 Python 3.8+")
        message = change(request["change"]) if request.get("change") else ""
        result = snapshot(request.get("rules"))
        result["message"] = message
    except ValueError as exc:
        result = dict(error=str(exc))
    except PermissionError:
        result = dict(error="SSH 账户无权读取监听信息或执行此操作")
    except ProcessLookupError:
        result = dict(error="进程已退出，请刷新")
    except FileNotFoundError:
        result = dict(error="找不到源码目录、/bin/sh 或 Linux procfs")
    except (OSError, AttributeError, IndexError, StopIteration):
        result = dict(error="无法读取 Linux 监听表或操作进程，请检查权限和系统支持")
    print(json.dumps(result))
