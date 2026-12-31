import argparse
import asyncio
import errno
import hashlib
import hmac
import logging
import multiprocessing
import os
import socket
import sys
import tempfile
import threading
import wave
from contextlib import aclosing
from pathlib import Path

from aiohttp import web

from catalog import Catalog, DATA, init_data, reference_options
from editing import VoiceEditor
from media import (BASE, MAX_INPUT_BYTES, MAX_OUTPUT_BYTES, MAX_REFERENCE, RATE, SYNTH_REFERENCE_SECONDS,
                   encode, normalize, read_reference, reference_pcm, reference_range, wav_bytes)
from realtime import websocket
from speech import Synth, plan
from sources import receive_file
from tracks import Tracks

FORMATS = {"wav": "audio/wav", "mp4": "audio/mp4", "pcm": "application/octet-stream"}
STATIC = {"/": "index.html", "/ui.css": "ui.css", "/app.js": "app.js",
          "/editing.js": "editing.js", "/editing.css": "editing.css",
          "/workbench.js": "workbench.js", "/extract.js": "extract.js", "/mark.svg": "mark.svg",
          "/recording.png": "recording.png", "/film.png": "film.png"}
SECURITY = {
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "no-referrer",
    "X-Frame-Options": "DENY",
    "Cross-Origin-Resource-Policy": "same-origin",
    "Content-Security-Policy": "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; "
                               "img-src 'self' blob:; media-src 'self' blob:; connect-src 'self'; "
                               "frame-ancestors 'none'; object-src 'none'; base-uri 'none'",
}
AUDIO = {"X-Sample-Rate": str(RATE), "X-Channels": "1", "X-Sample-Format": "s16le"}


def error(message, status=400):
    return web.json_response({"error": message}, status=status)


async def read_body(request, limit=100_000):
    if request.content_type != "application/json":
        raise ValueError("请使用 application/json。")
    if (request.content_length or 0) > limit:
        raise ValueError("JSON 请求过长。")
    body = await request.clone(client_max_size=limit).json()
    if not isinstance(body, dict):
        raise ValueError("请提交 JSON 对象。")
    return body


def reference_key(path, start, duration):
    digest = hashlib.sha256()
    with wave.open(str(path), "rb") as wav:
        first, count = reference_range(wav, start, duration)
        wav.setpos(first)
        remaining = count
        while remaining:
            chunk = wav.readframes(min(remaining, RATE * 10))
            if not chunk:
                raise ValueError("参考录音读取不完整，请重新导入。")
            digest.update(chunk)
            remaining -= len(chunk) // 2
    return first, count, digest.digest()


class ReferenceReader:
    def __init__(self):
        self.lock = asyncio.Lock()
        self.last = None

    async def recognize(self, wav, start, duration):
        from reference_asr import transcribe
        async with self.lock:
            # 保存时再次核对实际音频及区间，不能把前一个文件的字幕套到新录音。
            key = await asyncio.to_thread(reference_key, wav, start, duration)
            if self.last and self.last[0] == key:
                return self.last[1]
            cancelled = threading.Event()
            worker = asyncio.create_task(asyncio.to_thread(transcribe, wav, start, duration, cancelled))
            try:
                result = await asyncio.shield(worker)
            except asyncio.CancelledError:
                cancelled.set()
                await asyncio.gather(worker, return_exceptions=True)
                raise
            self.last = key, result
            return result

    async def prepare(self, wav, start, duration, text):
        sample = None
        if not text or duration > SYNTH_REFERENCE_SECONDS:
            result = await self.recognize(wav, start, duration)
            text = text or result["text"]
            if duration > SYNTH_REFERENCE_SECONDS:
                sample = result["sample"]
                if (not 0 < sample["duration"] <= SYNTH_REFERENCE_SECONDS
                        or sample["start"] < start - 1 / RATE
                        or sample["start"] + sample["duration"] > start + duration + 1 / RATE):
                    raise ValueError("未找到合适的语音样本，请重新选择片段。")
        ref = sample or {"start": start, "duration": duration}
        await asyncio.to_thread(read_reference, wav, ref["start"], ref["duration"])
        return text, sample


def make_app(port, key, session=None):
    host = f"127.0.0.1:{port}"
    catalog, synth = Catalog(), Synth()
    conversions = asyncio.Semaphore(2)
    tracks = Tracks(conversions, read_body)
    reader = ReferenceReader()

    @web.middleware
    async def protect(request, handler):
        if request.host != host or request.headers.get("Origin", f"http://{host}") != f"http://{host}":
            return error("只允许本机应用访问。", 403)
        if request.path not in STATIC and request.path != "/health":
            token = request.headers.get("Authorization", "")
            if request.path == "/v1/audio/stream" and not token:
                protocols = request.headers.get("Sec-WebSocket-Protocol", "").split(",")
                for item in protocols:
                    if item.strip().startswith("bearer."):
                        token = "Bearer " + item.strip()[7:]
            if not any(hmac.compare_digest(token.encode(), ("Bearer " + value).encode())
                       for value in (key, session) if value):
                return error("本机密钥不匹配。", 401)
        try:
            return await handler(request)
        except (ValueError, RecursionError, UnicodeError) as e:
            return error(str(e) or "参数有误。")
        except RuntimeError as e:
            return error(str(e), 503)
        except web.HTTPRequestEntityTooLarge:
            return error("文件过大，请选择较小的音频。", 413)
        except (ConnectionError, asyncio.CancelledError):
            raise
        except OSError:
            return error("无法读写本机文件，请检查存储位置和剩余空间。", 500)
        except web.HTTPException:
            raise
        except Exception:
            logging.exception("Request failed")
            return error("处理失败，请检查语音引擎并重试。", 500)

    async def headers(request, response):
        response.headers.update(SECURITY)

    async def static(request):
        return web.FileResponse(BASE / "web" / STATIC[request.path])

    async def health(request):
        return web.json_response({"service": "qingye-voice", "version": "1.0"})

    async def status(request):
        return web.json_response(synth.status())

    async def info(request):
        if request.query.get("refresh") == "1":
            catalog.refresh()
        return web.json_response({**catalog.public(), "status": synth.status()})

    async def voices(request):
        return web.json_response(dict(voices=catalog.public()["voices"], default=catalog.voice))

    async def select(request):
        data = await read_body(request)
        catalog.select(data.get("model"), data.get("voice"), data.get("device", catalog.device))
        return web.json_response({"ok": True})

    async def assistant_voice(request):
        data = await read_body(request)
        if "voice" not in data:
            raise ValueError("请选择一个回复音色。")
        catalog.select_assistant(data["voice"])
        return web.json_response({"voice": catalog.assistant_voice()})

    async def upload(request):
        preview = request.path == "/v1/voices/transcribe"
        async with conversions:
            with tempfile.TemporaryDirectory(prefix="voice-", dir=DATA) as tmp:
                original, wav = Path(tmp) / "source", Path(tmp) / "voice.wav"
                fields = await receive_file(request, original, "audio", ("name", "text", "start", "duration"))
                start, duration = reference_options(fields.get("start", 0), fields.get("duration", MAX_REFERENCE))
                seconds = await normalize(original, wav)
                duration = min(duration, seconds - start)
                if round(duration * RATE) <= 0:
                    raise ValueError("参考起点需要在录音结束前。")
                if preview:
                    result = await reader.recognize(wav, start, duration)
                    return web.json_response(dict(text=result["text"], seconds=seconds,
                                                  start=start, duration=duration))
                text, sample = await reader.prepare(wav, start, duration, fields.get("text", "").strip())
                vid = catalog.store(fields.get("name", "我的录音"), text, wav, start, duration, sample)
        return web.json_response({"id": vid}, status=201)

    async def sample(request):
        voice = catalog.voices.get(request.match_info["vid"])
        if not voice or voice["engine"] != "breeze":
            return error("该音色没有参考录音。", 404)
        if request.query.get("reference") == "1":
            ref = voice.get("sample") or voice
            pcm = reference_pcm(voice["path"], ref["start"], min(ref["duration"], SYNTH_REFERENCE_SECONDS),
                                ref.get("spans"))
            return web.Response(body=wav_bytes(pcm), content_type="audio/wav")
        return web.FileResponse(voice["path"], headers={"Content-Type": "audio/wav"})

    async def remove(request):
        if synth.pending:
            return error("请先停止朗读，再删除音色。", 409)
        catalog.remove(request.match_info["vid"])
        return web.json_response({"ok": True})

    async def transcode(pcm, fmt):
        async with conversions:
            result = await asyncio.to_thread(encode, pcm, fmt)
        return web.Response(body=result, content_type=FORMATS[fmt],
                            headers={"Content-Disposition": f'attachment; filename="speech.{fmt}"'})

    async def speech(request):
        body = await read_body(request)
        stream = body.get("stream", False)
        fmt = body.get("response_format", body.get("format", "pcm" if stream else "mp4"))
        if not isinstance(stream, bool) or not isinstance(fmt, str) or fmt not in FORMATS:
            raise ValueError("stream 需为布尔值，response_format 可选 mp4、wav 或 pcm。")
        if stream and fmt != "pcm":
            raise ValueError("流式输出请使用 pcm，完整文件请关闭 stream。")
        job = plan(catalog, body)
        async with aclosing(synth.chunks(job)) as audio:
            if fmt == "pcm":
                # Delay the HTTP 200 until the engine has returned its first audio.
                first = await anext(audio)
                response = web.StreamResponse(headers={**AUDIO, "Content-Type": FORMATS[fmt]})
                response.enable_chunked_encoding()
                await response.prepare(request)
                try:
                    await response.write(first)
                    async for block in audio:
                        await response.write(block)
                    await response.write_eof()
                except (RuntimeError, ValueError, OSError):
                    if request.transport:
                        request.transport.abort()
                return response
            pcm = bytearray()
            async for block in audio:
                pcm.extend(block)
        return await transcode(pcm, fmt)

    async def export(request):
        fmt = request.match_info["fmt"]
        if fmt not in ("mp4", "wav"):
            raise ValueError("请选择 MP4 或 WAV。")
        pcm = await request.clone(client_max_size=MAX_OUTPUT_BYTES + 1).read()
        if not pcm or len(pcm) % 2:
            raise ValueError("PCM 音频数据不完整。")
        return await transcode(pcm, fmt)

    async def preheat(request):
        body = await read_body(request)
        job = plan(catalog, {"model": body.get("model"), "voice": body.get("voice"), "input": "你好。"})
        async with aclosing(synth.chunks(job)) as audio:
            async for _ in audio:
                pass
        return web.json_response(synth.status())

    async def release(request):
        if synth.pending:
            return error("正在朗读，请稍后释放模型。", 409)
        synth.release()
        return web.json_response(synth.status())

    async def ws(request):
        return await websocket(request, catalog, synth)

    async def get_key(request):
        return web.json_response({"key": key})

    async def expire_media():
        while True:
            await asyncio.sleep(60)
            tracks.clean()

    async def lifecycle(app):
        timer = asyncio.create_task(synth.expire())
        cleanup = asyncio.create_task(expire_media())
        yield
        timer.cancel()
        cleanup.cancel()
        await asyncio.gather(timer, cleanup, return_exceptions=True)
        synth.release()
        tracks.clean(exiting=True)

    app = web.Application(client_max_size=MAX_INPUT_BYTES + 2 * 1024 ** 2, middlewares=[protect])
    app.cleanup_ctx.append(lifecycle)
    app.on_response_prepare.append(headers)
    app.add_routes(tracks.routes())
    app.add_routes(VoiceEditor(catalog, tracks, reader, synth).routes())
    app.add_routes([*(web.get(path, static) for path in STATIC), web.get("/health", health),
                    web.get("/v1/status", status), web.get("/v1/models", info), web.get("/v1/voices", voices),
                    web.post("/v1/assistant/voice", assistant_voice),
                    web.post("/v1/voices/transcribe", upload),
                    web.post("/v1/voices", upload), web.get("/v1/voices/{vid}/sample", sample),
                    web.delete("/v1/voices/{vid}", remove), web.post("/v1/audio/speech", speech),
                    web.get("/v1/audio/stream", ws), web.post("/v1/warmup", preheat),
                    web.post("/v1/release", release), web.post("/ui/settings", select),
                    web.post("/ui/export/{fmt}", export), web.get("/ui/key", get_key)])
    return app


def bind_local(sock, port, embedded):
    if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
    try:
        sock.bind(("127.0.0.1", port))
    except OSError as error:
        # Windows 独占端口也可能返回 WSAEACCES。独立 API 服务始终遵守指定端口。
        if not embedded or (error.errno != errno.EADDRINUSE and getattr(error, "winerror", None) != 10013):
            raise
        sock.bind(("127.0.0.1", 0))
    return sock.getsockname()[1]


async def wait_for_desktop():
    if os.name != "nt":
        await asyncio.to_thread(sys.stdin.buffer.read, 1)
        return

    import msvcrt
    from _winapi import PeekNamedPipe

    # Windows 挂起的标准输入读取会阻塞推理子进程初始化。Rust 传入的是只读管道，
    # 不能修改阻塞模式。只查询可读字节，桌面窗口关闭时写端断开。
    handle = msvcrt.get_osfhandle(sys.stdin.fileno())
    while True:
        try:
            if PeekNamedPipe(handle)[0]:
                return
        except BrokenPipeError:
            return
        await asyncio.sleep(0.25)


async def serve(args):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        port = bind_local(sock, args.port, args.stdio)
        app = make_app(port, init_data(), os.environ.pop("QINGYE_VOICE_SESSION", None))
        runner = web.AppRunner(app, access_log=None, handler_cancellation=True, shutdown_timeout=1)
        await runner.setup()
        try:
            await web.SockSite(runner, sock).start()
            print(f"READY http://127.0.0.1:{port}", flush=True)
            if args.stdio:
                await wait_for_desktop()
            else:
                await asyncio.Event().wait()
        finally:
            await runner.cleanup()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=17864)
    parser.add_argument("--stdio", action="store_true")
    args = parser.parse_args()
    temporary = DATA / "temp"
    temporary.mkdir(parents=True, exist_ok=True)
    tempfile.tempdir = str(temporary)
    os.environ.update(TEMP=str(temporary), TMP=str(temporary))
    logging.basicConfig(filename=str(DATA / "service.log"), encoding="utf8", level=logging.ERROR)
    try:
        asyncio.run(serve(args))
    except KeyboardInterrupt:
        pass
    except Exception as e:
        print(f"ERROR {e}", file=sys.stderr, flush=True)
        sys.exit(1)


if __name__ == "__main__":
    multiprocessing.freeze_support()
    main()
