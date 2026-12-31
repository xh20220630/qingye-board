"""Linux 应用自报示例。将此模块放入应用，只替换希望记录的读取操作。

    from environment_usage import Reads

    reads = Reads()
    java_home = reads.getenv("JAVA_HOME")
    reads.export("usage.json")

在进程仍运行时采集工作台的进程快照，将 JSON 复制到本机后导入对应进程。
每个进程单独创建 Reads，导出时使用新的文件名。报告不含变量值。
只记录实际取得的变量，包括空字符串。名称使用常规 Shell 标识符，最多 255 字符、128 项。
"""

import hashlib
import json
import os
import re
from pathlib import Path
from threading import Lock


_NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]{0,254}")
_MAX_NAMES = 128


def _identity():
    boot = Path("/proc/sys/kernel/random/boot_id").read_text(encoding="ascii").strip()
    if not boot:
        raise ValueError("无法核对主机启动标识")
    # comm 可能包含右括号。以最后的右括号定位 /proc/self/stat 中的第 22 列。
    stat = Path("/proc/self/stat").read_bytes()
    ticks = int(stat.rsplit(b")", 1)[1].split()[19])
    return {
        "boot_id": hashlib.sha256(boot.encode("ascii")).hexdigest(),
        "pid_namespace": os.stat("/proc/self/ns/pid").st_ino,
        "pid": os.getpid(),
        "start_ticks": ticks,
    }


class Reads:
    def __init__(self):
        self._owner = os.getpid()
        self._names = set()
        self._overflow = False
        self._lock = Lock()

    def getenv(self, name, default=None):
        value = os.getenv(name)
        if value is None:
            return default
        # fork 后子进程不继承父进程的读取证据，也不获取继承的锁。
        if os.getpid() == self._owner and _NAME.fullmatch(name):
            with self._lock:
                if len(self._names) < _MAX_NAMES:
                    self._names.add(name)
                elif name not in self._names:
                    self._overflow = True
        return value

    def export(self, path):
        if self._owner != os.getpid():
            raise RuntimeError("请为当前进程单独创建 Reads")
        if Path(path).suffix.lower() != ".json":
            raise ValueError("请使用新的 .json 文件名")
        with self._lock:
            if self._overflow:
                raise ValueError("读取名称超过 128 项，请缩小记录范围")
            names = sorted(self._names)
        report = dict(version=1, names=names, **_identity())
        with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600),
                       "w", encoding="utf-8") as output:
            json.dump(report, output, separators=(",", ":"))
