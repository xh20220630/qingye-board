import asyncio
import contextlib
import multiprocessing as mp
import os
import re
import subprocess
import time
from pathlib import Path

from media import MAX_OUTPUT_BYTES, RATE, overlay

MAX_CHARS = 3000
MAX_TURNS = 80
IDLE = 180
START_TIMEOUT = 20


def valid_text(value):
    if not isinstance(value, str) or not value.strip() or "\x00" in value:
        raise ValueError("请输入要朗读的文字。")
    try:
        value.encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError("请移除不完整的 Unicode 字符。") from None
    if not any(c.isalnum() for c in value) or len(value) > MAX_CHARS:
        raise ValueError(f"需包含可朗读的文字，每次最多 {MAX_CHARS} 字。")
    return value.strip()


def plan(catalog, data):
    turns = data.get("messages")
    if turns is None:
        turns = data.get("input", data.get("text"))
        if isinstance(turns, str):
            turns = [{"text": turns}]
    if not isinstance(turns, list) or not 1 <= len(turns) <= MAX_TURNS:
        raise ValueError("请提供 input 字符串或 1 到 80 条 messages。")
    model, default = catalog.resolve(data.get("model"), data.get("voice"))
    second = None
    mix = data.get("mix", 0.35)
    if data.get("voice_b") is not None:
        _, second = catalog.resolve(model["id"], data["voice_b"])
        if isinstance(mix, bool) or not isinstance(mix, (int, float)) or not 0 < mix < 1:
            raise ValueError("mix 表示第二个声音的音量占比，须大于 0 且小于 1。")
    pause = data.get("pause_ms", 180)
    if type(pause) is not int or not 0 <= pause <= 3000:
        raise ValueError("pause_ms 应为 0 到 3000 的整数。")
    lines = []
    total = 0
    for turn in turns:
        if isinstance(turn, str):
            turn = {"text": turn}
        if not isinstance(turn, dict):
            raise ValueError("对话中每条消息需包含 text 或 content。")
        text = valid_text(turn.get("text", turn.get("content")))
        total += len(text)
        if total > MAX_CHARS:
            raise ValueError(f"每次合计最多 {MAX_CHARS} 字。")
        _, voice = catalog.resolve(model["id"], turn.get("voice", default["id"]))
        if second and voice["id"] == second["id"]:
            raise ValueError("请选择两个不同的音色。")
        lines.append((text, voice))
    return dict(model=model, lines=lines, second=second, mix=mix, pause=pause, device=catalog.device)


def gpu_memory():
    tool = Path(os.environ["SystemRoot"]) / "System32/nvidia-smi.exe"
    if not tool.is_file():
        return None
    try:
        output = subprocess.check_output([str(tool), "--query-gpu=memory.free", "--format=csv,noheader,nounits"],
                                         timeout=3, creationflags=subprocess.CREATE_NO_WINDOW)
        return int(output.splitlines()[0])
    except (OSError, ValueError, subprocess.SubprocessError, IndexError):
        return None


def load_model(config, device):
    if config["engine"] == "kokoro":
        from kokoro import Kokoro
        return Kokoro(config["model"], config["tokenizer"]), "CPU"
    from breeze import Breeze
    free = gpu_memory()
    gpu = device != "cpu"
    if device == "auto" and free is not None and free < 2450:
        gpu = False
    low = free is None or free < 4100
    os.environ["BREEZE_TE_CPU"] = "1" if low else "0"
    try:
        engine = Breeze(config["library"], config["model"], gpu)
    except RuntimeError:
        if not gpu or device != "auto":
            raise
        gpu = False
        engine = Breeze(config["library"], config["model"], False)
    return engine, ("GPU + CPU" if low else "GPU") if gpu else "CPU"


def render(engine, job, emit, cancelled):
    for i, (text, voice) in enumerate(job["lines"]):
        if cancelled.is_set():
            return
        if i and job["pause"] and not emit(bytes(round(RATE * job["pause"] / 1000) * 2)):
            return
        if not job["second"]:
            engine.generate(text, voice, emit)
            continue
        for part in re.findall(r"[^。！？!?\n]+[。！？!?]*", text):
            if not any(c.isalnum() for c in part):
                continue
            takes = []
            for speaker in (voice, job["second"]):
                recording = bytearray()

                def collect(block):
                    recording.extend(block)
                    if len(recording) > MAX_OUTPUT_BYTES:
                        raise ValueError("单段音频过长，请缩短文字。")
                    return not cancelled.is_set()

                engine.generate(part, speaker, collect)
                if cancelled.is_set():
                    return
                takes.append(recording)
            if not emit(overlay(*takes, job["mix"])):
                return


def worker(connection, cancelled, config, device):
    engine = None
    try:
        connection.send(("started", None))
        engine, used = load_model(config, device)
        connection.send(("ready", used))
        while True:
            job = connection.recv()
            if job is None:
                break
            size = 0

            def emit(chunk):
                nonlocal size
                size += len(chunk)
                if size > MAX_OUTPUT_BYTES:
                    raise ValueError("音频超过 15 分钟，请分批提交。")
                if cancelled.is_set():
                    return False
                if chunk:
                    connection.send(("pcm", chunk))
                return True

            try:
                render(engine, job, emit, cancelled)
                if not size and not cancelled.is_set():
                    raise ValueError("没有合成出声音，请调整文字或参考录音。")
                connection.send(("done", None))
            except (ValueError, RuntimeError, OSError) as e:
                connection.send(("error", str(e)))
    except (EOFError, BrokenPipeError):
        pass
    except Exception as e:
        with contextlib.suppress(OSError):
            connection.send(("failure", str(e)))
    finally:
        if engine:
            engine.close()
        connection.close()


class Synth:
    def __init__(self):
        self.lock = asyncio.Lock()
        self.process = self.conn = self.cancelled = None
        self.inflight = None
        self.identity = None
        self.loaded = self.device = None
        self.phase = None
        self.pending = 0
        self.last = 0

    def status(self):
        return dict(loaded=self.loaded, device=self.device, busy=self.lock.locked(), phase=self.phase,
                    waiting=max(0, self.pending - 1), idle_seconds=IDLE)

    def release(self):
        if self.process:
            if self.process.is_alive():
                self.process.terminate()
            self.process.join(timeout=1)
            self.process.close()
            self.conn.close()
        self.process = self.conn = self.cancelled = self.identity = None
        self.inflight = None
        self.loaded = self.device = None

    async def expire(self):
        while True:
            await asyncio.sleep(10)
            if self.process and not self.lock.locked() and time.monotonic() - self.last > IDLE:
                self.release()

    async def receive(self, timeout=180):
        try:
            if self.inflight is None:
                self.inflight = asyncio.create_task(asyncio.to_thread(self.conn.recv))
            message = await asyncio.wait_for(asyncio.shield(self.inflight), timeout)
            self.inflight = None
            return message
        except TimeoutError:
            # shield 允许取消朗读时继续排空管道。超时则不会复用子进程，须同时取消挂起的读取。
            self.inflight.cancel()
            self.release()
            if self.phase == "starting":
                raise RuntimeError("语音引擎启动超时，请重新朗读。若仍失败，请重开语音工作室。") from None
            if self.phase == "loading":
                raise RuntimeError("加载模型超时，请检查模型文件或在本机设置中切换到 CPU。") from None
            raise RuntimeError("长时间未收到新音频，请缩短文稿或切换到 CPU 后重试。") from None
        except (EOFError, OSError):
            self.release()
            raise RuntimeError("语音引擎意外退出，请检查可用内存或在本机设置中切换到 CPU。") from None

    async def interrupt(self):
        # Drain through the worker's acknowledgement before reusing the model.
        self.cancelled.set()
        if self.loaded:
            try:
                async with asyncio.timeout(0.8):
                    while True:
                        kind, _ = await self.receive()
                        if kind in ("done", "error"):
                            return
                        if kind != "pcm":
                            break
            except (TimeoutError, RuntimeError):
                pass
        pending = self.inflight
        self.release()
        if pending:
            with contextlib.suppress(OSError, EOFError):
                await pending

    async def prepare(self, job):
        model = job["model"]
        identity = (model["model"], job["device"])
        if self.identity == identity and self.process and self.process.is_alive():
            return
        self.release()
        self.phase = "starting"
        ctx = mp.get_context("spawn")
        self.conn, child = ctx.Pipe()
        self.cancelled = ctx.Event()
        process = ctx.Process(target=worker, args=(child, self.cancelled, model, job["device"]), daemon=True)
        try:
            process.start()
        except (OSError, RuntimeError) as exc:
            self.conn.close()
            self.conn = self.cancelled = None
            raise RuntimeError("无法启动语音引擎，请检查本机语音环境后重试。") from exc
        finally:
            child.close()
        self.process = process
        kind, _ = await self.receive(START_TIMEOUT)
        if kind != "started":
            self.release()
            raise RuntimeError("语音引擎未能启动，请重新打开工作室。")
        self.phase = "loading"
        kind, detail = await self.receive()
        if kind != "ready":
            self.release()
            raise RuntimeError(detail)
        self.identity = identity
        self.loaded, self.device = model["id"], detail

    async def chunks(self, job):
        if self.pending >= 8:
            raise RuntimeError("朗读队列已满，请稍后重试。")
        self.pending += 1
        try:
            async with self.lock:
                complete = False
                try:
                    await self.prepare(job)
                    self.phase = "generating"
                    self.cancelled.clear()
                    self.conn.send(job)
                    while True:
                        kind, detail = await self.receive()
                        if kind == "pcm":
                            yield detail
                        elif kind == "done":
                            complete = True
                            break
                        else:
                            complete = kind == "error"
                            raise RuntimeError(detail)
                finally:
                    self.phase = None
                    self.last = time.monotonic()
                    if not complete and self.process:
                        await self.interrupt()
        finally:
            self.pending -= 1

