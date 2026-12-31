"""青野语音输入。连续对话只复用模型，音频与识别流逐句释放。"""

import ctypes as ct
import json
import math
import os
import re
import sys
import threading
import time
from collections import deque
from pathlib import Path

# Windows 下 NumPy 初始化可能等待正在读取 stdin 的线程，必须先加载再监听宿主管道。
try:
    import numpy as np
except ImportError:
    np = None


RATE = 16000
BLOCK = RATE // 10
PAUSE = int(RATE * 1.2)
IDLE = RATE * 12
LIMIT = RATE * 60
NO_SPEECH = "没有听清，请靠近麦克风再说一次。"
TOO_LONG = "本次语音超过 60 秒，未发送。请分成几句话再说。"
MODEL_ERROR = "本机语音识别模型加载失败，请检查语音环境和模型文件。"
MIC_ERROR = "无法使用麦克风，请检查默认录音设备和 Windows 麦克风权限。"


class VoiceError(Exception):
    pass


def emit(kind, **fields):
    print(json.dumps({"type": kind, **fields}, ensure_ascii=False), flush=True)


class Control:
    def __init__(self, session=False):
        self.session = session
        self.command = None
        self.paused = False
        self.changed = threading.Condition()
        self.stop = threading.Event()

    def monitor(self):
        # 直接读管道，自动断句退出时不会有后台线程持有 Python 缓冲流的锁。
        try:
            fd = sys.stdin.fileno()
            line = bytearray()
            while len(line) < 16:
                byte = os.read(fd, 1)
                if not byte:
                    break
                if byte == b"\n":
                    if not self.receive(line.rstrip(b"\r")):
                        return
                    line.clear()
                else:
                    line.extend(byte)
        except (AttributeError, OSError, ValueError):
            pass
        self.receive(b"cancel")

    def receive(self, command):
        with self.changed:
            if command == b"finish":
                if not self.paused:
                    self.command = "finish"
                    self.stop.set()
                return self.session
            if command == b"resume":
                if self.paused:
                    self.paused = False
                    self.command = None
                    self.stop.clear()
                    self.changed.notify()
                return True
            self.command = "cancel"
            self.stop.set()
            self.changed.notify()
            return False

    def complete(self, text):
        with self.changed:
            if self.command == "cancel":
                return False
            # 先切换到等待状态，再通知宿主，避免丢掉紧接着 final 到达的 resume。
            self.paused = self.session
            emit("final", text=text)
            if not self.session:
                return False
            self.changed.wait_for(lambda: not self.paused or self.command == "cancel")
            return self.command != "cancel"


class WaveFormat(ct.Structure):
    _pack_ = 1
    _fields_ = [
        ("format", ct.c_uint16), ("channels", ct.c_uint16),
        ("rate", ct.c_uint32), ("bytes_per_second", ct.c_uint32),
        ("alignment", ct.c_uint16), ("bits", ct.c_uint16), ("extra", ct.c_uint16),
    ]


class WaveHeader(ct.Structure):
    _fields_ = [
        ("data", ct.c_void_p), ("length", ct.c_uint32), ("recorded", ct.c_uint32),
        ("user", ct.c_size_t), ("flags", ct.c_uint32), ("loops", ct.c_uint32),
        ("next", ct.c_void_p), ("reserved", ct.c_size_t),
    ]


def check(status):
    if status:
        raise VoiceError(MIC_ERROR)


class Microphone:
    DONE = 1

    def __init__(self):
        self.handle = ct.c_void_p()
        self.queue = deque()
        self.driver = ct.WinDLL("winmm.dll")
        self.driver.waveInOpen.argtypes = [
            ct.POINTER(ct.c_void_p), ct.c_uint, ct.POINTER(WaveFormat),
            ct.c_size_t, ct.c_size_t, ct.c_uint,
        ]
        for name in ("waveInPrepareHeader", "waveInAddBuffer", "waveInUnprepareHeader"):
            getattr(self.driver, name).argtypes = [ct.c_void_p, ct.POINTER(WaveHeader), ct.c_uint]
        for name in ("waveInStart", "waveInStop", "waveInReset", "waveInClose"):
            getattr(self.driver, name).argtypes = [ct.c_void_p]

    def __enter__(self):
        fmt = WaveFormat(1, 1, RATE, RATE * 2, 2, 16, 0)
        check(self.driver.waveInOpen(ct.byref(self.handle), 0xffffffff, ct.byref(fmt), 0, 0, 0))
        try:
            # WinMM 在归还缓冲前仍持有原指针，队列必须同时保留头和内存。
            for _ in range(16):
                data = ct.create_string_buffer(BLOCK * 2)
                header = WaveHeader(ct.addressof(data), len(data))
                check(self.driver.waveInPrepareHeader(self.handle, ct.byref(header), ct.sizeof(header)))
                self.queue.append((header, data))
                check(self.driver.waveInAddBuffer(self.handle, ct.byref(header), ct.sizeof(header)))
            check(self.driver.waveInStart(self.handle))
            return self
        except BaseException:
            self.close()
            raise

    def close(self):
        self.driver.waveInReset(self.handle)
        for header, _ in self.queue:
            self.driver.waveInUnprepareHeader(self.handle, ct.byref(header), ct.sizeof(header))
        self.driver.waveInClose(self.handle)

    def __exit__(self, *args):
        self.close()

    def read(self):
        header, data = self.queue[0]
        if not header.flags & self.DONE:
            return None
        if self.queue[-1][0].flags & self.DONE:
            raise VoiceError("录音中断，未发送。请关闭占用资源的程序后重试。")
        chunk = data.raw[:header.recorded]
        header.recorded = 0
        check(self.driver.waveInAddBuffer(self.handle, ct.byref(header), ct.sizeof(header)))
        self.queue.rotate(-1)
        return chunk

    def finish(self):
        # 手动结束时还要取出正在填充的最后一小段，否则可能漏掉最后一个字。
        check(self.driver.waveInStop(self.handle))
        check(self.driver.waveInReset(self.handle))
        return b"".join(data.raw[:header.recorded] for header, data in self.queue)


def load_model(directory):
    try:
        import sherpa_onnx
        root = Path(directory)
        files = {
            "tokens": root / "tokens.txt",
            "encoder": root / "encoder.int8.onnx",
            "decoder": root / "decoder.onnx",
            "joiner": root / "joiner.int8.onnx",
        }
        if np is None or not all(path.is_file() and path.stat().st_size for path in files.values()):
            raise VoiceError(MODEL_ERROR)
        return sherpa_onnx.OnlineRecognizer.from_transducer(
            **{name: str(path) for name, path in files.items()},
            sample_rate=RATE, num_threads=2, model_type="zipformer2",
            enable_endpoint_detection=True, rule1_min_trailing_silence=65,
            rule2_min_trailing_silence=1.0, rule3_min_utterance_length=65,
        )
    except Exception as exc:
        raise VoiceError(MODEL_ERROR) from exc


def decode(recognizer, stream):
    while recognizer.is_ready(stream):
        recognizer.decode_stream(stream)
    text = recognizer.get_result(stream).strip()
    return re.sub(r"(?<=[，。！？；：、]) +(?=[\u3400-\u9fff])", "", text)


def listen(recognizer, control, source=None):
    if control.command == "cancel":
        return None
    if control.command == "finish":
        raise VoiceError(NO_SPEECH)
    stream = recognizer.create_stream()
    count = quiet = 0
    peak = 0.0
    with (source or Microphone)() as mic:
        emit("ready")
        started = last_data = time.monotonic()
        while True:
            if control.command == "cancel":
                return None
            now = time.monotonic()
            if now - started >= 60:
                raise VoiceError(TOO_LONG)
            if now - last_data > 3:
                raise VoiceError(MIC_ERROR)
            manual = control.command == "finish"
            chunk = mic.finish() if manual else mic.read()
            if not chunk:
                if manual:
                    break
                control.stop.wait(0.01)
                continue
            last_data = now
            samples = np.frombuffer(chunk, dtype="<i2").astype(np.float32) / 32768.0
            count += len(samples)
            if count >= LIMIT:
                raise VoiceError(TOO_LONG)
            stream.accept_waveform(RATE, samples)
            text = decode(recognizer, stream)
            if manual:
                break
            rms = float(np.sqrt(np.mean(samples * samples)))
            level = max(0.0, min(1.0, (20 * math.log10(max(rms, 1e-6)) + 60) / 48))
            emit("partial", text=text, level=round(level, 3))
            # 安静环境按原始音频断句，避免等待模型的下一次分块推理。背景嘈杂时由模型判断。
            peak = max(peak * 0.96, rms)
            quiet = quiet + len(samples) if rms < max(0.001, min(0.005, peak * 0.05)) else 0
            if text and (quiet >= PAUSE or recognizer.is_endpoint(stream)):
                break
            if not text and count >= IDLE:
                raise VoiceError(NO_SPEECH)

    # 录音设备已释放。补齐尾部上下文，让流式编码器输出尚未成块的字。
    stream.accept_waveform(RATE, np.zeros(RATE, dtype=np.float32))
    stream.input_finished()
    text = decode(recognizer, stream)
    if not any(char.isalnum() for char in text):
        raise VoiceError(NO_SPEECH)
    return text


def run(directory, control):
    try:
        recognizer = load_model(directory)
        while control.command != "cancel":
            text = listen(recognizer, control)
            if not text or not control.complete(text):
                return
    except BrokenPipeError:
        return
    except Exception as exc:
        if control.command != "cancel":
            message = str(exc) if isinstance(exc, VoiceError) else "本机语音识别中断，请重试。"
            emit("error", text=message)


if __name__ == "__main__":
    if len(sys.argv) == 2 or len(sys.argv) == 3 and sys.argv[2] == "--session":
        control = Control(session=len(sys.argv) == 3)
        threading.Thread(target=control.monitor, daemon=True).start()
        run(sys.argv[1], control)
    else:
        emit("error", text=MODEL_ERROR)
