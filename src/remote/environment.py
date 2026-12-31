"""通过 SSH 标准输入运行。只读采样不执行配置文件，进程的原始值不离开服务器。"""
import hashlib
import json
import os
import re
import shlex
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

KEY = re.compile(r"[A-Za-z_][A-Za-z0-9_]{0,254}")
PRIVATE = re.compile(r"pass|secret|token|key|auth|cookie|credential|session|jwt|signing|proxy|dsn|connection_string|url|uri|cert|private|access", re.I)
FILES = ("~/.profile", "~/.bashrc", "~/.bash_profile", "/etc/environment", "/etc/profile")
LIMIT = 512 * 1024
SYSTEM = Path("/etc/systemd/system")
VENDOR = Path("/usr/lib/systemd/system")
UNIT = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,175}\.service")
MANAGED = "90-qingye-environment.conf"
HEADER = "# Managed by Qingye Board\n[Service]\n"


def boot_fingerprint():
    try:
        boot = Path("/proc/sys/kernel/random/boot_id").read_text(encoding="ascii").strip()
    except (OSError, UnicodeError):
        return ""
    return hashlib.sha256(boot.encode()).hexdigest() if boot else ""


def host_identity():
    # 同名目标可能已重装、切换用户或进入其他容器，旧预览必须失效。
    boot = boot_fingerprint()
    if not boot:
        raise ValueError("无法确认主机身份")
    parts = (boot, os.uname().nodename, os.geteuid(), str(Path.home()),
             os.stat("/proc/self/ns/pid").st_ino, os.stat("/proc/self/ns/mnt").st_ino)
    return hashlib.sha256(repr(parts).encode()).hexdigest()


def trusted_directory(path):
    if not path.is_absolute():
        return False
    for part in (path, *path.parents):
        info = part.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid not in (0, os.geteuid()) or info.st_mode & 0o022:
            return False
    return True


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


def literal_file(text, pam=False):
    # 不尝试推断 Shell 嵌套范围。整份文件必须只有空行、注释和独立的单行常量赋值。
    if any(c in text for c in "\0\r\v\f\x85\u2028\u2029") or "\\\n" in text or "<<" in text:
        return False
    for line in text.split("\n"):
        if not line.strip(" \t") or line.lstrip(" \t").startswith("#"):
            continue
        if pam:
            if re.match(r"export[ \t]+", line):
                return False
            item = parse(line, True)
        else:
            # 普通赋值可以保留，但只能编辑明确 export 的变量。
            item = parse(line) or parse("export " + line)
        if not item or item[1] is None:
            return False
    return True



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
    revision = (info.st_dev, info.st_ino, info.st_uid, info.st_gid, info.st_mode,
                info.st_mtime_ns, info.st_ctime_ns)
    rev = hashlib.sha256(repr(revision).encode() + raw).hexdigest()
    safe = (info.st_uid == os.geteuid() and info.st_nlink == 1 and not info.st_mode & 0o7022
            and os.access(path, os.W_OK) and os.access(path.parent, os.W_OK)
            and not os.listxattr(path) and trusted_directory(path.parent))
    text = raw.decode("utf-8")
    # 不在 here-document、续行或含非标准分隔符的脚本里尝试局部改写。
    if "<<" in text or "\\\n" in text or any(c in text for c in "\0\r\v\f\x85\u2028\u2029"):
        safe = False
    return text, rev, safe


def replace_file(path, text, revision):
    # 首次创建只允许受管文件。使用不覆盖的链接提交，拒绝并发出现的同名文件。
    new = revision is None
    if new and (path.name != MANAGED or not trusted_directory(path.parent)):
        raise ValueError("目录不可写")
    info = None if new else path.lstat()
    if len(text.encode()) > LIMIT:
        raise ValueError("修改后配置过大")
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as temp:
        name = temp.name
        try:
            temp.write(text.encode())
            temp.flush()
            if info:
                os.fchown(temp.fileno(), info.st_uid, info.st_gid)
                os.fchmod(temp.fileno(), stat.S_IMODE(info.st_mode))
            if os.listxattr(name):
                raise ValueError("无法保留安全属性")
            os.fsync(temp.fileno())
            if new:
                os.link(name, path, follow_symlinks=False)
                return
            _, current, safe = load(path)
            if not safe or revision != current or not os.path.samestat(info, path.lstat()):
                raise ValueError("配置已变化，请刷新后重试")
            os.replace(name, path)
        finally:
            if os.path.exists(name):
                os.unlink(name)


def rewrite(text, source, req):
    key, value = req["key"], req["value"]
    if not KEY.fullmatch(key) or PRIVATE.search(key):
        raise ValueError("当前来源或变量名不可编辑")
    pam = source == "/etc/environment"
    lines = [line + "\n" for line in text.split("\n")[:-1]] + [text.split("\n")[-1]]
    if lines[-1] == "":
        lines.pop()
    found = [(i, p[1]) for i, line in enumerate(lines)
             for p in [parse(line.rstrip("\r\n"), pam)] if p and p[0] == key]
    assignments = [line for line in lines if not line.lstrip().startswith("#")
                   and re.search(r"\b" + re.escape(key) + r"\s*(?:\+?=)", line)]
    if len(assignments) != len(found) or len(found) > 1 or (found and (found[0][1] is None or not visible(key, found[0][1]))):
        raise ValueError("动态、重复或受保护的定义仅可查看")
    if bool(found) != req["existing"]:
        raise ValueError("定义存在冲突，请刷新")
    if value is not None:
        if not visible(key, value) or "'" in value or (pam and not re.fullmatch(r"[\w./:@%+=,-]*", value, re.ASCII)):
            raise ValueError("仅支持安全单行字面量；系统配置不支持空格或特殊字符")
        line = key + "=" + value if pam else "export " + key + "=" + shlex.quote(value)
        if found:
            i = found[0][0]
            lines[i] = line + lines[i][len(lines[i].rstrip("\r\n")):]
        else:
            if lines and (not lines[-1].endswith("\n") or "".join(lines).rstrip("\n").endswith("\\")):
                raise ValueError("文件末尾存在未完成的行，无法追加")
            lines.append(line + "\n")
    elif found:
        del lines[found[0][0]]
    else:
        raise ValueError("未找到定义")
    return "".join(lines)


def change(req):
    source = req["source"]
    if source not in FILES[:4]:
        raise ValueError("当前来源不可编辑")
    path = Path(source).expanduser()
    text, rev, safe = load(path)
    pam = source == "/etc/environment"
    if rev != req["revision"] or not safe or not literal_file(text, pam):
        raise ValueError("配置已变化或只读，请刷新")
    for item in req.get("changes", [req]):
        text = rewrite(text, source, item)
    if not literal_file(text, pam):
        raise ValueError("更改后的内容不在单行常量范围内")
    replace_file(path, text, rev)


def identity(path):
    # comm 可以包含空格和右括号，从最后一个右括号之后读取第 22 个字段。
    data = (path / "stat").read_bytes()
    return data.rsplit(b")", 1)[1].split()[19].decode("ascii")


def cgroup_labels(raw):
    services, containers = set(), set()
    runtimes = {"docker": "Docker", "cri-containerd": "containerd",
                "crio": "CRI-O", "libpod": "Podman"}
    for line in raw.splitlines():
        columns = line.split(":", 2)
        if len(columns) != 3:
            continue
        parts = columns[2].split("/")
        for part in reversed(parts):
            if re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_@.-]{0,175}\.service", part):
                services.add(part)
                break
        for n, part in enumerate(parts):
            match = re.fullmatch(r"(docker|cri-containerd|crio|libpod)-([a-f0-9]{64})\.scope", part)
            if match:
                containers.add((runtimes[match[1]], match[2]))
            elif n and re.fullmatch(r"[a-f0-9]{64}", part):
                if parts[n - 1] == "docker":
                    containers.add(("Docker", part))
                elif "kubepods" in parts[:n]:
                    containers.add(("Kubernetes", part))
    result = {}
    if len(services) == 1:
        result["service"] = services.pop()
    # 同一 PID 可能跨多个 cgroup v1 层级，冲突时不挑选其中一个作为归属。
    if len(containers) == 1:
        kind, identifier = containers.pop()
        result["container"] = kind + " " + identifier[:12]
    return result


def process_context(path):
    result = {}
    try:
        with (path / "cgroup").open("rb") as f:
            raw = f.read(65537)
        if len(raw) <= 65536:
            result.update(cgroup_labels(raw.decode("utf-8", "replace")))
    except OSError:
        pass
    try:
        result["namespace"] = (path / "ns" / "pid").stat().st_ino
    except OSError:
        pass
    try:
        with (path / "status").open("rb") as f:
            for line in f:
                if line.startswith(b"NSpid:"):
                    parts = line.split()[1:]
                    if 1 <= len(parts) <= 32 and all(p.isdigit() and 0 < int(p) <= 2**31-1 for p in parts):
                        result["pids"] = list(map(int, parts))
                    break
    except (OSError, ValueError):
        pass
    return result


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
    context = process_context(path)
    if identity(path) != start:
        raise FileNotFoundError()
    return dict(pid=int(path.name), name=name, user=user, start=start, links=links, context=context)


def service_definitions(directory):
    # 只列直接声明，不跟随 EnvironmentFile，也不推断最终合并结果。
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


def unit_for(path):
    unit = path.parent.name[:-2]
    if not UNIT.fullmatch(unit) or path != SYSTEM / (unit + ".d") / MANAGED:
        raise ValueError("仅可操作指定服务的受管覆盖文件")
    return unit


def managed_values(text):
    if not text.startswith(HEADER) or not text.endswith("\n"):
        raise ValueError("同名文件并非受管配置")
    values = {}
    for line in text[len(HEADER):].splitlines():
        m = re.fullmatch(r'Environment="([A-Za-z_]\w*)=([^"\\%]*)"', line, re.ASCII)
        if not m or not KEY.fullmatch(m[1]) or m[1] in values or not visible(m[1], m[2]):
            raise ValueError("覆盖文件存在非受管内容")
        values[m[1]] = m[2]
    return values


def managed_target(path):
    unit = unit_for(path)
    if os.geteuid() != 0 or not trusted_directory(SYSTEM) or not os.access(SYSTEM, os.W_OK):
        raise PermissionError()
    fragment = SYSTEM / unit
    if not os.path.lexists(fragment):
        fragment = VENDOR / unit
    if not trusted_directory(fragment.parent):
        raise PermissionError()
    info = fragment.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
        raise PermissionError()
    base = (str(fragment), info.st_dev, info.st_ino, info.st_ctime_ns)
    values, revision = {}, None
    if os.path.lexists(path.parent):
        if not trusted_directory(path.parent) or not os.access(path.parent, os.W_OK):
            raise PermissionError()
        folder = path.parent.lstat()
        base += (folder.st_dev, folder.st_ino, folder.st_ctime_ns)
        if os.path.lexists(path):
            text, revision, safe = load(path)
            if not safe:
                raise PermissionError()
            values = managed_values(text)
    stamp = hashlib.sha256(repr((base, revision)).encode()).hexdigest()
    return unit, fragment, stamp, revision, values


def managed_files():
    if os.geteuid() != 0 or not SYSTEM.is_dir() or not Path("/run/systemd/system").is_dir():
        return
    names = {p.name for base in (SYSTEM, VENDOR) for p in base.glob("*.service")
             if UNIT.fullmatch(p.name)}
    for name in sorted(names)[:512]:
        path = SYSTEM / (name + ".d") / MANAGED
        try:
            _, _, stamp, _, values = managed_target(path)
            yield str(path), stamp, values
        except (ValueError, OSError):
            continue


def change_service(group):
    path = Path(group["source"])
    _, _, stamp, revision, values = managed_target(path)
    if stamp != group["revision"]:
        raise ValueError("服务配置已变化")
    for item in group["changes"]:
        key, value = item["key"], item["value"]
        if (key in values) != item["existing"] or not KEY.fullmatch(key) or PRIVATE.search(key):
            raise ValueError("变量名或原定义不符")
        if value is None:
            if key not in values:
                raise ValueError("不存在此定义")
            del values[key]
        else:
            if not visible(key, value) or re.search(r'["\\%]', value):
                raise ValueError("不支持 systemd 特殊字符")
            values[key] = value
    text = HEADER + "".join('Environment="{}={}"\n'.format(k, v) for k, v in values.items())
    if managed_values(text) != values or managed_target(path)[2] != stamp:
        raise ValueError("服务配置已变化")
    if not os.path.lexists(path.parent):
        path.parent.mkdir(mode=0o755)
    replace_file(path, text, revision)


def apply_files(groups):
    # 同一文件的所有操作先在内存校验，任一失败都不会写入该文件。
    if not groups or len({g["source"] for g in groups}) != len(groups) or sum(
            len(g["changes"]) for g in groups) > 32:
        raise ValueError("请选择 1 至 32 项修改，并按文件分组")
    result = []
    for group in groups:
        source = group["source"]
        items = group["changes"]
        if not items or len({i["key"] for i in items}) != len(items):
            raise ValueError("同一文件的每个变量只能修改一次")
        if source not in FILES[:4]:
            unit_for(Path(source))
    for group in groups:
        source = group["source"]
        report = dict(source=source)
        try:
            if source in FILES[:4]:
                change(group)
            else:
                change_service(group)
            report["status"] = "saved"
        except PermissionError:
            report["status"] = "denied"
        except (ValueError, FileNotFoundError, FileExistsError):
            report["status"] = "conflict"
        except OSError:
            report["status"] = "unknown"
        result.append(report)
    return result


def systemctl(*args):
    # 不继承 SSH 环境，不启用交互授权，不向日志或响应转发工具输出。
    cmd = ["/usr/bin/systemctl", "--system", "--no-ask-password", "--no-pager", *args]
    try:
        out = subprocess.run(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, timeout=12, check=True,
                             env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"})
        return out.stdout.decode("utf-8")
    except (OSError, UnicodeError, subprocess.SubprocessError):
        raise ValueError("无法确认服务操作结果，请先重新读取服务状态") from None


def service_pid(unit, fragment, dropin=None):
    raw = systemctl("show", "--property=Id,LoadState,ActiveState,MainPID,FragmentPath,DropInPaths,NeedDaemonReload",
                    "--", unit)
    props = dict(line.split("=", 1) for line in raw.splitlines() if "=" in line)
    if (props.get("Id") != unit or props.get("LoadState") != "loaded"
            or props.get("ActiveState") != "active" or not props.get("MainPID", "").isdecimal()
            or int(props["MainPID"]) <= 1 or props.get("FragmentPath") != str(fragment)):
        raise ValueError("服务不是可核对的运行中单元")
    if dropin and (str(dropin) not in props.get("DropInPaths", "").split()
                   or props.get("NeedDaemonReload") != "no"):
        raise ValueError("服务未加载受管配置，停止操作")
    return int(props["MainPID"])


def check_process(pid, start, expected):
    path = Path("/proc") / str(pid)
    with (path / "environ").open("rb") as f:
        block = f.read(LIMIT + 1)
    if len(block) > LIMIT or identity(path) != start:
        raise ValueError("进程已变化或环境过大")
    fields = block.split(b"\0")
    checks = {}
    for key, value in expected.items():
        prefix = key.encode() + b"="
        matches = [f[len(prefix):] for f in fields if f.startswith(prefix)]
        checks[key] = matches == ([] if value is None else [value.encode()])
    return checks


def service_action(req):
    path = Path(req["source"])
    unit, fragment, stamp, revision, values = managed_target(path)
    keys = req["keys"]
    if (stamp != req["revision"] or revision is None or not 1 <= len(keys) <= 32
            or any(not KEY.fullmatch(k) or PRIVATE.search(k) for k in keys)):
        raise ValueError("服务配置与预览不一致，请重新采集")
    pid = service_pid(unit, fragment)
    start = identity(Path("/proc") / str(pid))
    report = dict(old_pid=pid, old_start=start)
    if req["action"] == "inspect":
        return report
    if req["action"] != "restart" or req["old_pid"] != pid or req["old_start"] != start:
        raise ValueError("服务进程已变化，请重新核对")
    systemctl("daemon-reload")
    if (managed_target(path)[2] != stamp or service_pid(unit, fragment, path) != pid
            or identity(Path("/proc") / str(pid)) != start):
        raise ValueError("服务配置或进程已变化，未提交重启")
    systemctl("try-restart", "--", unit)
    try:
        new = service_pid(unit, fragment, path)
        report["new_pid"] = new
        tick = identity(Path("/proc") / str(new))
        if (new, tick) == (pid, start) or managed_target(path)[2] != stamp:
            return report
        checks = check_process(new, tick, {k: values.get(k) for k in keys})
        if service_pid(unit, fragment, path) == new and identity(Path("/proc") / str(new)) == tick:
            report["checks"] = checks
    except (OSError, IndexError, ValueError):
        pass
    return report


def snapshot(scan):
    result = dict(entries=[], files={}, processes=[], skipped=0, scanned=scan, warnings=[],
                  host=os.uname().nodename, user=os.geteuid(), boot_id=boot_fingerprint())
    try:
        result["identity"] = host_identity()
    except (OSError, ValueError):
        result["identity"] = ""
        result["warnings"].append("无法核对主机身份，仅可查看")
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
        literal = literal_file(text, source == "/etc/environment")
        if result["identity"] and safe and literal and source in FILES[:4]:
            result["files"][source] = rev
        elif not literal and source in FILES[:4]:
            result["warnings"].append(source + " 包含脚本或复杂语法，仅可查看")
        for n, line in enumerate(text.split("\n"), 1):
            item = parse(line, source == "/etc/environment")
            if item:
                key, val = item
                show = literal and val is not None and visible(key, val)
                result["entries"].append(dict(key=key, source=source, value=val if show else None, line=n))
    if result["identity"]:
        for path, stamp, values in managed_files():
            result["files"][path] = stamp
            for n, (key, value) in enumerate(values.items(), 3):
                result["entries"].append(dict(key=key, source=path, value=value, line=n))
    result["entries"].extend(row for row in service_definitions(SYSTEM) if row["source"] not in result["files"])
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
        action = req.get("action", "read")
        extra = {}
        if action != "read":
            if req.get("identity") != host_identity():
                raise ValueError("主机或账户身份已变化，请重新采集")
            if action == "apply":
                extra["reports"] = apply_files(req["groups"])
            elif action in ("inspect", "restart"):
                extra["service"] = service_action(req)
            else:
                raise ValueError("不支持的操作")
        data = snapshot(bool(req.get("scan")) and action == "read")
        data.update(extra)
        print(json.dumps(data, ensure_ascii=True))
    except (OSError, UnicodeError):
        print(json.dumps({"error": "文件不可访问或编码不支持，请刷新核对"}))
    except (KeyError, IndexError, TypeError, OverflowError):
        print(json.dumps({"error": "请求或进程信息不完整，请重新采集"}))
    except ValueError as exc:
        print(json.dumps({"error": str(exc)}))
