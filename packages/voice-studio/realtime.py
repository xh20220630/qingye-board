import asyncio
import json
import re
from contextlib import aclosing, suppress

from aiohttp import web, WSMsgType

from media import RATE
from speech import MAX_CHARS, MAX_TURNS, plan


def split_pending(text, flush=False):
    pieces = []
    while text:
        boundary = re.search(r"[。！？!?；;\n]+|[.](?=\s)|(?<=.{24})[，,]", text)
        if boundary and boundary.end() <= 120:
            end = boundary.end()
        elif len(text) >= 120:
            end = max(text.rfind(" ", 60, 120), text.rfind("，", 60, 120))
            if end < 0:
                end = 120
        elif flush:
            end = len(text)
        else:
            break
        part, text = text[:end].strip(), text[end:].lstrip()
        if any(c.isalnum() for c in part):
            pieces.append(part)
    return pieces, text


class Session:
    def __init__(self, socket, catalog, synth):
        self.socket = socket
        self.catalog = catalog
        self.synth = synth
        self.task = None
        self.config = {}
        self.current = ""
        self.queue = None
        self.ending = False
        self.total = 0
        self.count = 0

    async def stop(self):
        if self.task:
            self.task.cancel()
            with suppress(asyncio.CancelledError, ConnectionError):
                await self.task
            self.task = None
        self.current = ""
        self.ending = False

    async def speak(self):
        while True:
            job = await self.queue.get()
            if job is None:
                await self.socket.send_json({"type": "done"})
                return
            try:
                async with aclosing(self.synth.chunks(job)) as audio:
                    async for block in audio:
                        await self.socket.send_bytes(block)
                await self.socket.send_json({"type": "segment_end"})
            except (ValueError, RuntimeError, OSError) as e:
                if not self.socket.closed:
                    await self.socket.send_json({"type": "error", "message": str(e)})
                return

    async def handle(self, msg):
        if not isinstance(msg, dict):
            raise ValueError("需要 JSON 对象。")
        kind = msg.get("type")
        if kind == "cancel":
            await self.stop()
            await self.socket.send_json({"type": "cancelled"})
            return
        if kind == "start":
            if self.task and not self.task.done():
                raise ValueError("请先结束或打断上一轮朗读。")
            model, voice = self.catalog.resolve(msg.get("model"), msg.get("voice"))
            self.config = dict(model=model["id"], voice=voice["id"])
            self.queue = asyncio.Queue()
            self.current = ""
            self.ending = False
            self.total = self.count = 0
            self.task = asyncio.create_task(self.speak())
            await self.socket.send_json(dict(type="ready", sample_rate=RATE, channels=1, format="pcm_s16le"))
            return
        if not self.task or self.task.done() or self.ending:
            raise ValueError("请先发送 start 开始新一轮。")
        if kind not in ("text", "flush", "end"):
            raise ValueError("支持 start、text、flush、end 和 cancel。")
        piece = msg.get("text", "")
        if not isinstance(piece, str) or self.total + len(piece) > MAX_CHARS or "\x00" in piece:
            raise ValueError(f"每轮最多 {MAX_CHARS} 字。")
        self.total += len(piece)
        parts, self.current = split_pending(self.current + piece, kind != "text")
        if self.count + len(parts) > MAX_TURNS:
            raise ValueError("每轮最多 80 个语音片段。")
        self.count += len(parts)
        for part in parts:
            self.queue.put_nowait(plan(self.catalog, dict(**self.config, input=part)))
        if kind == "end":
            self.ending = True
            self.queue.put_nowait(None)


async def websocket(request, catalog, synth):
    socket = web.WebSocketResponse(heartbeat=25, max_msg_size=32768, compress=False, protocols=("sj-v1",))
    await socket.prepare(request)
    session = Session(socket, catalog, synth)
    try:
        async for message in socket:
            if message.type != WSMsgType.TEXT:
                break
            try:
                await session.handle(json.loads(message.data))
            except (ValueError, TypeError, RecursionError) as e:
                await session.stop()
                await socket.send_json(dict(type="error", message=str(e)))
    finally:
        await session.stop()
    return socket
