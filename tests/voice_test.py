import asyncio
import io
import importlib.util
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import unittest
import wave
from contextlib import asynccontextmanager
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

try:
    from aiohttp import ClientSession, FormData, WSMsgType, web
    from aiohttp.test_utils import TestServer
except ImportError:
    raise unittest.SkipTest("请在 tools/install-voice.ps1 创建的语音环境中运行")

if any(importlib.util.find_spec(dep) is None for dep in ("imageio_ffmpeg", "numpy")):
    raise unittest.SkipTest("需要语音工作室的 FFmpeg 与 NumPy 依赖")

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packages/voice-studio"))

import catalog
import media
import platform_media
import reply_voice
import server
import sources
import speech
import tracks
from realtime import split_pending

SAMPLE = os.getenv("QINGYE_FOUR_SPEAKERS")
ENGINES = os.getenv("QINGYE_TEST_TTS")


def duration(data):
    with wave.open(io.BytesIO(data), "rb") as wav:
        return wav.getnframes() / wav.getframerate()


def recording(seconds):
    with wave.open(str(media.ASSETS / "lin.wav"), "rb") as wav:
        chunk = wav.readframes(wav.getnframes())
    size = round(seconds * media.RATE) * 2
    return media.wav_bytes((chunk * (size // len(chunk) + 1))[:size])


def form(field, data, **fields):
    body = FormData()
    for name, value in fields.items():
        body.add_field(name, str(value))
    body.add_field(field, io.BytesIO(data), filename="测试素材.mp4")
    return body


def mock_website(route):
    @asynccontextmanager
    async def get(url, *, headers, allow_redirects):
        assert not allow_redirects
        status, data, response_headers = route(url, headers)
        if isinstance(data, dict):
            data = json.dumps(data).encode()
        elif isinstance(data, str):
            data = data.encode()

        async def chunks(size):
            for i in range(0, len(data), size):
                yield data[i:i+size]

        yield SimpleNamespace(url=url, status=status, headers=response_headers, charset="utf-8",
                              content_type=response_headers.get("Content-Type", "application/octet-stream"),
                              content_length=len(data), content=SimpleNamespace(iter_chunked=chunks))

    return patch.object(ClientSession, "get", side_effect=get)


class UnitTests(unittest.TestCase):
    def test_platform_share_urls(self):
        parse = platform_media.identify
        link = r"https\://www\.douyin.com/jingxuan/search/关键词?aid=abc&modal_id=7676409416777796898&type=general"
        target = parse(sources.web_url(platform_media.share_url(link + "\xa0")))
        self.assertEqual(target, platform_media.Video("抖音", "7676409416777796898"))
        self.assertEqual(parse(sources.web_url("https://www.douyin.com/video/" + target.key)), target)
        self.assertEqual(platform_media.share_url("1.23 复制打开抖音 https://v.douyin.com/AbcD/ 更多内容"),
                         "https://v.douyin.com/AbcD/")
        self.assertEqual(parse(sources.web_url("https://m.bilibili.com/video/av123?p=2")),
                         platform_media.Video("B 站", "av123", 2))
        self.assertIsNone(parse(sources.web_url("https://www.bilibili.com.invalid/video/BV1cX1CzdEvz/")))
        with self.assertRaisesRegex(ValueError, "点开"):
            parse(sources.web_url("https://www.douyin.com/jingxuan/search/test"))
        with self.assertRaisesRegex(ValueError, "分 P"):
            parse(sources.web_url("https://www.bilibili.com/video/BV1cX1CzdEvz/?p=0"))

    def test_reject_partial_and_protected_playback(self):
        for data in ({"is_preview": 1}, {"is_drm": True}, {"durl": [{"url": "a"}, {"url": "b"}]}):
            with self.assertRaises(ValueError):
                platform_media.bili_streams(data)
        with self.assertRaisesRegex(ValueError, "部分音频"):
            sources.check_response(SimpleNamespace(status=206, headers={"Content-Range": "bytes 0-23/50"}))
        for status in (412, 444, 502):
            with self.assertRaisesRegex(ValueError, str(status)):
                sources.check_response(SimpleNamespace(status=status))

    def test_embedded_server_gets_its_own_loopback_port(self):
        with socket.socket() as first, socket.socket() as embedded, socket.socket() as standalone:
            preferred = server.bind_local(first, 0, False)
            first.listen()
            port = server.bind_local(embedded, preferred, True)
            self.assertNotEqual(port, preferred)
            self.assertEqual(embedded.getsockname(), ("127.0.0.1", port))
            with self.assertRaises(OSError):
                server.bind_local(standalone, preferred, False)

    def test_html_resolves_sources_without_running_page_scripts(self):
        html = """<base href="/assets/"><video title="一" src="clip.mp4?x=1&amp;y=2">
          <source src="clip.mp4?x=1&amp;y=2"><source src="//cdn.example.org/2.webm">
          <source src="blob:abc"></video><audio><source src="audio.mp3"></audio>
          <script>document.write('<video src="fake.mp4">')</script>
          <video data-src="../third.mp4"></video>"""
        result = sources.discover(html, "https://example.org/news/post")
        self.assertEqual([row["url"] for row in result], [
            "https://example.org/assets/clip.mp4?x=1&y=2", "https://cdn.example.org/2.webm",
            "https://example.org/third.mp4"])
        with self.assertRaisesRegex(ValueError, "video"):
            sources.discover('<video src="blob:video"></video>', "https://example.org/")

    def test_reject_private_and_non_web_inputs(self):
        for url in ("http://127.0.0.1", "http://[::1]/", "http://[::ffff:127.0.0.1]/",
                    "http://10.1.1.1", "http://169.254.169.254/", "file:///x", "ftp://example.org",
                    "https://test:password@example.org", "http://localhost/"):
            with self.subTest(url=url), self.assertRaises(ValueError):
                sources.web_url(url)
        with self.assertRaises(ValueError):
            sources.public_socket((socket.AF_INET, socket.SOCK_STREAM, 6, "", ("192.168.0.8", 443)),
                                  sources.web_url("https://example.org/"))

    def test_proxy_dns_and_signed_query(self):
        url = "https://cdn.example.org/file.mp4?sig=a%2Fb%3Ac%2Bz"
        self.assertEqual(str(sources.web_url(url)), url)
        info = (socket.AF_INET, socket.SOCK_STREAM, 6, "", ("198.18.0.18", 443))
        with sources.public_socket(info, sources.web_url(url)):
            pass
        with self.assertRaises(ValueError):
            sources.web_url("https://198.18.0.18")
        with self.assertRaises(ValueError):
            sources.public_socket(info, sources.web_url("http://example.org"))

    def test_overlap_and_rejoining_are_sample_accurate(self):
        r = media.RATE
        spans = [(7, -1, 3), (7, 2, 4), (2, 3, 6), (7, 7, 12)]
        self.assertEqual(tracks.groups(spans, 9*r, True), [[[0, 3*r], [7*r, 9*r]], [[4*r, 6*r]]])
        self.assertEqual(tracks.groups(spans, 9*r, False), [[[0, 4*r], [7*r, 9*r]], [[3*r, 6*r]]])
        self.assertEqual(split_pending("第一句。第二句"), (["第一句。"], "第二句"))


class DesktopTests(unittest.IsolatedAsyncioTestCase):
    async def test_shutdown_pipe_waits_for_desktop_without_changing_mode(self):
        reader, writer = os.pipe()
        with os.fdopen(reader, "rb") as source, os.fdopen(writer, "wb") as desktop:
            with patch.object(sys, "stdin", source):
                wait = asyncio.create_task(server.wait_for_desktop())
                await asyncio.sleep(0)
                self.assertFalse(wait.done())
                self.assertTrue(os.get_blocking(reader))
                desktop.close()
                await asyncio.wait_for(wait, 2)

    async def test_worker_start_timeout_is_reported_and_retryable(self):
        synth = speech.Synth()
        self.addCleanup(synth.release)
        job = dict(model={"model": "test", "engine": "kokoro"}, device="cpu")
        with patch.object(speech, "START_TIMEOUT", 0):
            with self.assertRaisesRegex(RuntimeError, "引擎启动超时"):
                await anext(synth.chunks(job))
        self.assertIsNone(synth.process)
        self.assertIsNone(synth.inflight)
        self.assertIsNone(synth.status()["phase"])
        self.assertFalse(synth.status()["busy"])
        self.assertEqual(synth.pending, 0)

    @unittest.skipUnless(ENGINES, "需要本机 Breeze 权重和运行库")
    async def test_desktop_synthesizes_while_shutdown_pipe_is_open(self):
        # 直接构造 aiohttp 应用不会启动 --stdio 监听，无法覆盖桌面进程卡住的问题。
        with tempfile.TemporaryDirectory() as directory:
            env = dict(os.environ, QINGYE_VOICE_HOME=directory, SHENGJIAN_HOME="",
                       QINGYE_VOICE_SESSION="desktop-test-session")
            child = await asyncio.create_subprocess_exec(
                sys.executable, "-B", "-s", "-E", "-X", "utf8", "server.py", "--port", "0", "--stdio",
                cwd=media.BASE, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            try:
                ready = await asyncio.wait_for(child.stdout.readline(), 15)
                self.assertRegex(ready, rb"^READY http://127\.0\.0\.1:\d+\s*$")
                address = ready.decode().split()[1]
                async with ClientSession(address, headers={"Authorization": "Bearer desktop-test-session"}) as client:
                    job = dict(model="breeze", voice="lin", input="你好，能听清我的声音吗？", stream=True)
                    async with asyncio.timeout(100):
                        async with client.post("/v1/audio/speech", json=job) as reply:
                            self.assertEqual(reply.status, 200)
                            pcm = await reply.read()
                            self.assertGreater(len(pcm), media.RATE)
                            self.assertTrue(any(pcm))
                        async with client.post("/ui/export/wav", data=pcm) as reply:
                            self.assertAlmostEqual(duration(await reply.read()), len(pcm) / (2 * media.RATE))
                    self.assertIsNone(child.returncode)
            finally:
                child.stdin.close()
                try:
                    await asyncio.wait_for(child.wait(), 8)
                except TimeoutError:
                    child.kill()
                    await child.wait()
                    self.fail("工作室关闭后语音服务未退出")
            self.assertEqual(child.returncode, 0)


class ServiceTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        overrides = dict(DATA=root, RECORDS=root / "voices", KEY_FILE=root / "api.key",
                         SETTINGS=root / "settings.json", LEGACY=None)
        if not ENGINES:
            overrides.update(SHARED=root / "no-models")
        patches = [patch.multiple(catalog, **overrides), patch.object(server, "DATA", root),
                   patch.object(tracks, "DATA", root)]
        for change in patches:
            change.start()
            self.addCleanup(change.stop)
        key = catalog.init_data()
        sock = socket.socket()
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        runner = web.AppRunner(server.make_app(port, key, "test-session"), handler_cancellation=True)
        await runner.setup()
        self.addAsyncCleanup(runner.cleanup)
        await web.SockSite(runner, sock).start()
        self.client = ClientSession(base_url=f"http://127.0.0.1:{port}",
                                    headers={"Authorization": "Bearer " + key})
        self.addAsyncCleanup(self.client.close)

    async def request(self, method, url, expected=200, **kwargs):
        async with self.client.request(method, url, **kwargs) as response:
            data = await response.read()
            self.assertEqual(response.status, expected, data[:500])
            if response.content_type == "application/json":
                return await response.json()
            return data

    async def test_studio_page_assets_and_controls(self):
        html = (await self.request("GET", "/")).decode()
        controls = re.findall(r'\bid="([^"]+)"', html)
        self.assertEqual(len(controls), len(set(controls)))
        scripts = []
        for path in re.findall(r'(?:src|href)="(/[^"]+)"', html):
            asset = await self.request("GET", path)
            if path.endswith(".png"):
                self.assertTrue(asset.startswith(b"\x89PNG\r\n\x1a\n"))
                self.assertEqual(asset[25], 6, "插画应保留 RGBA 透明通道")
            if path.endswith(".js"):
                scripts.append(asset.decode())
        references = set(re.findall(r"\$\('([\w-]+)'\)", "\n".join(scripts)))
        self.assertFalse(references.difference(controls))
        self.assertTrue({"voiceQuery", "waveTip", "dropArea", "trackSeek", "speechError",
                         "dismissSpeechError"}.issubset(references))

    async def test_auth_and_invalid_input(self):
        await self.request("GET", "/v1/models", headers={"Authorization": "Bearer test-session"})
        await self.request("GET", "/v1/models", 403, headers={"Origin": "http://127.0.0.1:1"})
        await self.request("GET", "/v1/models", 401, headers={"Authorization": "Bearer invalid"})
        await self.request("GET", "/v1/models", 403, headers={"Origin": "https://example.org"})
        await self.request("POST", "/v1/media", 400, json={"url": "http://127.0.0.1/"})
        await self.request("POST", "/v1/voices", 400,
                           data=form("audio", recording(2), start="nan", name="音色", text="原文"))
        await self.request("POST", "/v1/voices", 400,
                           data=form("audio", media.wav_bytes(bytes(48000)), name="音色", text="原文"))
        await self.request("DELETE", "/v1/voices/lin", 400)

    async def test_long_and_short_references_preserve_complete_take(self):
        for seconds, start, length in ((1.5, 0, 15), (68, 5, 40), (44, 36, 15)):
            result = await self.request("POST", "/v1/voices", 201, data=form(
                "audio", recording(seconds), name="测试", text="清晨", start=start, duration=length))
            url = "/v1/voices/" + result["id"]
            self.assertAlmostEqual(duration(await self.request("GET", url + "/sample")), seconds, places=2)
            self.assertAlmostEqual(duration(await self.request("GET", url + "/sample?reference=1")),
                                   min(length, seconds - start), places=2)
            await self.request("DELETE", url)
            await self.request("GET", url + "/sample", 404)

    async def test_edit_speaker_preserves_original_id_and_matches_preview_after_reopen(self):
        values = [1200, 2800, -1600, 2400, -3200, 4800]
        pcm = b"".join(n.to_bytes(2, "little", signed=True) * media.RATE for n in values)
        saved = await self.request("POST", "/v1/voices", 201, data=form(
            "audio", media.wav_bytes(pcm), name="访谈", text="初始原文", start=1, duration=4))
        vid = saved["id"]
        url = "/v1/voices/" + vid
        original = await self.request("GET", url + "/sample")
        edit = await self.request("GET", url + "/edit")
        self.assertEqual((edit["first"], edit["end"], edit["frames"]), (24000, 120000, 144000))
        self.assertEqual(max(edit["peaks"]), 4800)
        models = Path(self.tmp.name) / "models"
        for name in ("segmentation.onnx", "embedding.onnx"):
            (models / name).touch()
        with patch.object(tracks, "process", side_effect=[b"", b"[[5,0,2],[6,1.5,3],[5,3,6]]"]):
            result = await self.request("POST", url + "/speakers", json={"revision": edit["revision"]})
        speaker = result["speakers"][0]
        self.assertEqual(speaker, {"number": 1, "spans": [[0, 36000], [72000, 144000]]})
        chosen = dict(revision=edit["revision"], speaker=speaker, first=24000, end=120000)
        expected = pcm[48000:72000] + pcm[144000:240000]
        preview = await self.request("POST", url + "/preview", json=chosen)
        self.assertEqual(preview, media.wav_bytes(expected))

        def recognize(path, start, length, cancelled):
            self.assertEqual((start, length), (0, 2.5))
            self.assertEqual(path.read_bytes(), preview)
            return {"text": "说话人的原文"}

        with patch("reference_asr.transcribe", side_effect=recognize):
            text = await self.request("POST", url + "/transcribe", json=chosen)
        self.assertEqual(text["text"], "说话人的原文")
        catalog.write_json(Path(self.tmp.name) / "assistant-voice.json", dict(voice=vid, name="访谈"))
        await self.request("PUT", url, json=dict(**chosen, text="校对后"))
        after = catalog.Catalog()
        self.assertEqual(after.assistant_voice(), vid)
        voice = after.voices[vid]
        self.assertEqual((voice["name"], voice["text"], voice["retained"]), ("访谈", "校对后", 2.5))
        self.assertEqual(await self.request("GET", url + "/sample?reference=1"), preview)
        self.assertEqual(await self.request("GET", url + "/sample"), original)
        reopened = await self.request("GET", url + "/edit")
        self.assertEqual(reopened["speaker"], speaker)
        await self.request("PUT", url, 400, json=dict(**chosen, text="旧窗口"))
        await self.request("PUT", url, json=dict(revision=reopened["revision"], first=0, end=48000, text="原声"))
        self.assertEqual(await self.request("GET", url + "/sample?reference=1"), media.wav_bytes(pcm[:96000]))
        self.assertNotIn("sample", catalog.Catalog().voices[vid])
        self.assertIsNone((await self.request("GET", url + "/edit"))["speaker"])
        await self.request("DELETE", url)

    async def test_long_speaker_sample_across_an_excluded_turn(self):
        saved = await self.request("POST", "/v1/voices", 201, data=form(
            "audio", recording(120), name="访谈", text="原始", duration=5))
        url = "/v1/voices/" + saved["id"]
        edit = await self.request("GET", url + "/edit")
        speaker = dict(number=2, spans=[[0, 40 * media.RATE], [50 * media.RATE, 120 * media.RATE]])
        chosen = dict(revision=edit["revision"], speaker=speaker, first=5 * media.RATE, end=110 * media.RATE)
        sample = dict(start=32, duration=9, text="短样本")
        with patch("reference_asr.transcribe", return_value=dict(text="全文", sample=sample)) as recognize:
            await self.request("POST", url + "/transcribe", json=chosen)
            await self.request("PUT", url, json=chosen)
            self.assertEqual(recognize.call_count, 1)
            self.assertEqual(recognize.call_args.args[1:3], (0, 95))
        voice = catalog.Catalog().voices[saved["id"]]
        self.assertEqual(voice["sample"]["text"], "短样本")
        self.assertEqual(voice["text"], "全文")
        self.assertEqual(voice["sample"]["spans"], [[37 * media.RATE, 40 * media.RATE],
                                                    [50 * media.RATE, 56 * media.RATE]])
        reopened = await self.request("GET", url + "/edit")
        self.assertEqual(reopened["sample"], {"first": 37 * media.RATE, "end": 56 * media.RATE, "text": "短样本"})
        preview = await self.request("POST", url + "/preview", json=dict(
            chosen, **reopened["sample"], revision=reopened["revision"]))
        self.assertEqual(await self.request("GET", url + "/sample?reference=1"), preview)

    @unittest.skipUnless(all((tracks.MODELS / name).is_file() for name in ("segmentation.onnx", "embedding.onnx")),
                         "需要本机离线分人模型")
    async def test_identify_alternating_preset_voices_in_existing_recording(self):
        turns = []
        for name in ("lin.wav", "yuan.wav"):
            with wave.open(str(media.ASSETS / name), "rb") as wav:
                turns.append(wav.readframes(wav.getnframes()) + bytes(media.RATE))
        saved = await self.request("POST", "/v1/voices", 201, data=form(
            "audio", media.wav_bytes(b"".join(turns * 2)), name="访谈", text=catalog.PRESET_TEXT * 4))
        url = "/v1/voices/" + saved["id"]
        edit = await self.request("GET", url + "/edit")
        result = await self.request("POST", url + "/speakers", json={"revision": edit["revision"]})
        self.assertEqual(len(result["speakers"]), 2)
        for speaker, expected in zip(result["speakers"], ((0, 2), (1, 3))):
            spans = speaker["spans"]
            for index in range(4):
                middle = len(b"".join((turns * 2)[:index])) // 2 + len(turns[index % 2]) // 4
                self.assertEqual(any(lo <= middle < hi for lo, hi in spans), index in expected)

    async def test_invalid_edits_and_failed_transcription_leave_reference_unchanged(self):
        await self.request("GET", "/v1/voices/lin/edit", 400)
        await self.request("PUT", "/v1/voices/lin", 400, json={})
        saved = await self.request("POST", "/v1/voices", 201, data=form(
            "audio", media.wav_bytes(b"\x10\x20" * media.RATE + bytes(48000)), name="测试", text="原文"))
        url = "/v1/voices/" + saved["id"]
        edit = await self.request("GET", url + "/edit")
        data = dict(revision=edit["revision"], first=0, end=24000, text="新原文")
        for change in [dict(first=-1), dict(end=48001), dict(first=24000), dict(first=True),
                       dict(first=24000, end=48000), dict(text="……"), dict(revision="旧版本")]:
            await self.request("PUT", url, 400, json=dict(data, **change))
        for spans in [[], [[24000, 48000]], [[0, 4], [3, 6]], [[0, 48001]], [[0, "2"]], [[1]]]:
            await self.request("PUT", url, 400, json=dict(data, speaker=dict(number=1, spans=spans)))
        with patch("reference_asr.transcribe", side_effect=RuntimeError("缺少转写模型")):
            await self.request("PUT", url, 503, json=dict(data, text=""))
        self.assertEqual(await self.request("GET", url + "/edit"), edit)

    async def test_long_voice_auto_transcribes_and_stores_the_selected_interval(self):
        audio = recording(480)
        text = "片段原文根据录音自动识别。" * 200
        sample = {"start": 23.5, "duration": 12.5, "text": "片段原文根据录音自动识别。"}
        with patch("reference_asr.transcribe", return_value={"text": text, "sample": sample}) as recognize:
            preview = await self.request("POST", "/v1/voices/transcribe", data=form(
                "audio", audio, start=10, duration=300))
            self.assertEqual(preview["text"], text)
            self.assertEqual(preview["seconds"], 480)
            self.assertEqual(preview["duration"], 300)
            result = await self.request("POST", "/v1/voices", 201, data=form(
                "audio", audio, name="长音频", start=10, duration=300, text=text + "校对"))
            self.assertEqual(recognize.call_count, 1)
            await self.request("POST", "/v1/voices/transcribe", data=form(
                "audio", audio, start=100, duration=7200))
            self.assertEqual(recognize.call_count, 2)
            self.assertEqual(recognize.call_args.args[2], 380)
        saved = catalog.Catalog().voices[result["id"]]
        self.assertEqual(saved["text"], text + "校对")
        self.assertEqual((saved["start"], saved["duration"], saved["seconds"]), (10, 300, 480))
        self.assertEqual(saved["sample"], sample)
        ref = await self.request("GET", "/v1/voices/" + result["id"] + "/sample?reference=1")
        self.assertAlmostEqual(duration(ref), 12.5)

    async def test_automatic_transcript_and_assistant_selection_are_independent_of_studio_default(self):
        with patch("reference_asr.transcribe", return_value={"text": "这是识别结果。"}):
            result = await self.request("POST", "/v1/voices", 201, data=form(
                "audio", recording(3), name="测试音色"))
        self.assertEqual(catalog.Catalog().voices[result["id"]]["text"], "这是识别结果。")
        url = "/v1/assistant/voice"
        await self.request("POST", url, 400, json={"voice": "invalid"})
        models = {key: dict(id=key, engine=key) for key in ("breeze", "kokoro")}
        with patch("catalog.scan_models", return_value=models):
            before = await self.request("GET", "/v1/models?refresh=1")
            for voice in ("af_heart", "lin", result["id"]):
                await self.request("POST", url, json={"voice": voice})
                after = await self.request("GET", "/v1/models")
                self.assertEqual(after["assistant_voice"], voice)
                self.assertEqual(after["voice"], before["voice"])
                model, selected = catalog.Catalog().assistant_selection()
                self.assertEqual(selected["id"], voice)
                self.assertEqual(model["engine"], selected["engine"])
            await self.request("DELETE", "/v1/voices/" + result["id"])
            self.assertIsNone(catalog.Catalog().assistant_selection())
            await self.request("POST", url, json={"voice": "lin"})
            await self.request("POST", url, json={"voice": None})
            self.assertIsNone(catalog.Catalog().assistant_selection())

    async def test_reply_uses_saved_recording_then_switches_voices_between_turns(self):
        saved = await self.request("POST", "/v1/voices", 201, data=form(
            "audio", recording(3), name="小林 · 温和女声", text="清晨"))
        models = {key: dict(id=key, engine=key, model=key) for key in ("breeze", "kokoro")}
        events, audio = [], []

        def load(model, device):
            engine = model["engine"]
            events.append(("open", engine))

            def generate(text, voice, emit):
                self.assertEqual(voice["engine"], engine)
                events.append((text, voice["id"]))
                emit(b"\x01\x00" * media.RATE)

            return SimpleNamespace(generate=generate, close=lambda: events.append(("close", engine))), device

        with patch("catalog.scan_models", return_value=models), patch.object(reply_voice, "load_model", load):
            await self.request("GET", "/v1/models?refresh=1")
            reader = reply_voice.Reader()
            try:
                for i, vid in enumerate((saved["id"], "lin", "zf_xiaoxiao")):
                    await self.request("POST", "/v1/assistant/voice", json={"voice": vid})
                    reader.speak(f"第{i}轮", audio.append)
                await self.request("POST", "/v1/assistant/voice", json={"voice": None})
                with self.assertRaises(ValueError):
                    reader.speak("停止使用工作室音色", audio.append)
            finally:
                reader.close()
        self.assertEqual(events, [
            ("open", "breeze"), ("第0轮", saved["id"]), ("第1轮", "lin"), ("close", "breeze"),
            ("open", "kokoro"), ("第2轮", "zf_xiaoxiao"), ("close", "kokoro")])
        self.assertEqual([duration(wav) for wav in audio], [1, 1, 1])

    async def test_webm_recording_and_exports(self):
        webm = await media.process([
            media.ffmpeg_path(), "-nostdin", "-loglevel", "error", "-stream_loop", "-1",
            "-i", str(media.ASSETS / "lin.wav"), "-t", "65", "-c:a", "libopus", "-f", "webm", "pipe:1",
        ], 60, "生成录音测试素材失败")
        result = await self.request("POST", "/v1/voices", 201, data=form(
            "audio", webm, name="长录音", text="清晨", start=45, duration=10))
        sample = "/v1/voices/" + result["id"] + "/sample"
        self.assertAlmostEqual(duration(await self.request("GET", sample)), 65, delta=0.1)
        ref = await self.request("GET", sample + "?reference=1")
        with wave.open(io.BytesIO(ref)) as audio:
            pcm = audio.readframes(audio.getnframes())
        wav = await self.request("POST", "/ui/export/wav", data=pcm)
        self.assertEqual(duration(wav), 10)
        mp4 = await self.request("POST", "/ui/export/mp4", data=pcm)
        self.assertEqual(mp4[4:8], b"ftyp")
        await self.request("POST", "/ui/export/wav", 400, data=pcm[:-1])

    @unittest.skipUnless(os.getenv("QINGYE_TEST_LONG"), "需要临时目录可用空间 700 MiB")
    async def test_two_hour_import_boundary(self):
        for seconds in (7200, 7201):
            padded = await media.process([
                media.ffmpeg_path(), "-nostdin", "-loglevel", "error", "-i", str(media.ASSETS / "lin.wav"),
                "-af", "apad", "-t", str(seconds), "-compression_level", "0", "-f", "flac", "pipe:1",
            ], 120, "生成长音频测试素材失败")
            result = await self.request("POST", "/v1/voices", 201 if seconds == 7200 else 400,
                                        data=form("audio", padded, name="边界检查", text="清晨", duration=5))
            if seconds == 7200:
                file = Path(self.tmp.name) / "voices" / result["id"] / "voice.wav"
                self.assertEqual(catalog.wav_seconds(file), seconds)
            else:
                self.assertIn("2 小时", result["error"])

    async def test_failed_analysis_retains_tracks(self):
        await self.request("POST", "/v1/media", 400, data=form("file", b"invalid media"))
        result = await self.request("POST", "/v1/media", 201, data=form("file", recording(5)))
        endpoint = "/v1/media/" + result["id"]
        with patch.object(tracks, "MODELS", Path(self.tmp.name) / "missing"):
            error = await self.request("POST", endpoint + "/speakers", 400, json={})
            self.assertIn("模型", error["error"])
        self.assertEqual(duration(await self.request("GET", endpoint + "/original")), 5)
        models = Path(self.tmp.name) / "models"
        for name in ("segmentation.onnx", "embedding.onnx"):
            (models / name).touch()
        with patch.object(tracks, "process", return_value=b"[[0,0,1],[1,1,3],[0,3,4]]"):
            result = await self.request("POST", endpoint + "/speakers", json={})
        first = endpoint + "/" + result["speakers"][0]["track"]
        with patch.object(tracks, "process", return_value=b"[]"):
            await self.request("POST", endpoint + "/speakers", 400, json={})
        self.assertEqual(duration(await self.request("GET", first)), 2)
        with patch.object(tracks, "process", return_value=b"[[0,0,5]]"):
            await self.request("POST", endpoint + "/speakers", json={"count": 1})
        await self.request("GET", first, 400)

    async def test_douyin_share_redirect_uses_video_audio_only(self):
        key = "7676409416777796898"
        item = dict(aweme_id=key, desc="解说", music={"play_url": {"url_list": ["https://invalid.invalid/music"]}},
                    video={"play_addr": {"url_list": ["https://cdn.example.org/play?sig=a%2Fb%3D"]}})
        data = {"loaderData": {"video": {"videoInfoRes": {"item_list": [dict(item, aweme_id="1"), item]}}}}

        def website(url, headers):
            if url.host == "v.douyin.com":
                return 302, "", {"Location": "https://www.iesdouyin.com/share/video/" + key + "/?share=1"}
            if url.host == "www.iesdouyin.com":
                self.assertEqual(url.path, "/share/video/" + key + "/")
                self.assertNotIn("share=", str(url))
                return 200, "<script>window._ROUTER_DATA = " + json.dumps(data) + ";</script>", {}
            self.assertEqual(str(url), "https://cdn.example.org/play?sig=a%2Fb%3D")
            self.assertIn("iesdouyin.com", headers["Referer"])
            return 200, recording(2), {}

        with mock_website(website):
            result = await self.request("POST", "/v1/media", 201, json={"url": "分享 https://v.douyin.com/t/ "})
        self.assertEqual((result["platform"], result["name"]), ("抖音", "解说"))
        self.assertEqual(duration(await self.request("GET", "/v1/media/" + result["id"] + "/original")), 2)

    async def test_bilibili_parts_and_audio_backup(self):
        video = "https://www.bilibili.com/video/BV1cX1CzdEvz/"
        pages = [dict(page=1, cid=99, part="上集"), dict(page=2, cid=123, part="下集")]
        content = recording(3)

        def website(url, headers):
            if url.host == "b23.tv":
                return 302, "", {"Location": video + "?spm_id_from=tracking"}
            self.assertEqual(headers["Referer"], video)
            if url.path == "/x/web-interface/view":
                self.assertEqual(url.query_string, "bvid=BV1cX1CzdEvz")
                return 200, dict(code=0, data=dict(title="教程", pages=pages)), {}
            if url.path == "/x/player/playurl":
                self.assertEqual(url.query["cid"], "123")
                dash = dict(video=[{"baseUrl": "https://cdn.example.org/picture"}],
                            audio=[dict(bandwidth=96000, base_url="https://cdn.example.org/primary",
                                        backup_url=["https://cdn.example.org/backup"])])
                return 200, dict(code=0, data=dict(dash=dash)), {}
            if url.path == "/primary":
                return 502, "", {}
            self.assertEqual(url.path, "/backup")
            return 206, content, {"Content-Range": f"bytes 0-{len(content)-1}/{len(content)}"}

        with mock_website(website):
            page = await self.request("POST", "/v1/media", json={"url": "https://b23.tv/abc12"})
            self.assertEqual([c["url"] for c in page["choices"]], [video+"?p=1", video+"?p=2"])
            result = await self.request("POST", "/v1/media", 201, json={"url": page["choices"][1]["url"]})
        self.assertEqual((result["name"], result["seconds"]), ("P2 · 下集", 3))

    async def test_platform_redirect_cannot_read_local_network(self):
        def redirect(url, headers):
            return 302, "", {"Location": "https://127.0.0.1/private"}
        with mock_website(redirect) as remote:
            error = await self.request("POST", "/v1/media", 400, json={"url": "https://b23.tv/abc12"})
        self.assertIn("公网", error["error"])
        self.assertEqual(remote.call_count, 1)

    async def test_progress_is_limited_to_the_active_transfer(self):
        started, finish = asyncio.Event(), asyncio.Event()
        token = "a" * 32

        async def transfer(url, target, progress):
            progress.update(stage="download", received=8, total=20)
            started.set()
            await finish.wait()
            target.write_bytes(recording(1))
            return {}

        with patch.object(tracks, "download", transfer):
            data = {"url": "https://example.org/video", "progress_id": token}
            pending = asyncio.create_task(self.request("POST", "/v1/media", 201, json=data))
            try:
                await asyncio.wait_for(started.wait(), 3)
                await self.request("POST", "/v1/media", 400, json=data)
                self.assertEqual(await self.request("GET", "/ui/media-progress/" + token),
                                 {"stage": "download", "received": 8, "total": 20})
                self.assertEqual(await self.request("GET", "/ui/media-progress/other"), {})
            finally:
                finish.set()
                await pending
            self.assertEqual(await self.request("GET", "/ui/media-progress/" + token), {})

    async def test_webpage_and_direct_video(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.mp4"
            await media.process([media.ffmpeg_path(), "-nostdin", "-loglevel", "error",
                                 "-f", "lavfi", "-i", "color=gray:size=64x64:rate=5",
                                 "-i", str(media.ASSETS / "lin.wav"), "-shortest", "-c:v", "mpeg4",
                                 "-c:a", "aac", str(path)], 60, "生成测试视频失败")
            async def fixture(request):
                if request.path == "/watch":
                    return web.Response(text='<video><source src="test.mp4"></video>', content_type="text/html")
                return web.FileResponse(path)
            app = web.Application()
            app.router.add_get("/{file}", fixture)
            async with TestServer(app) as fake:
                with patch.object(sources, "public_address", return_value=True):
                    choices = await self.request("POST", "/v1/media", json={"url": str(fake.make_url("/watch"))})
                    url = choices["choices"][0]["url"]
                    self.assertEqual(url, str(fake.make_url("/test.mp4")))
                    result = await self.request("POST", "/v1/media", 201, json={"url": url})
            endpoint = "/v1/media/" + result["id"]
            self.assertGreater(duration(await self.request("GET", endpoint + "/original")), 5)
            await self.request("POST", endpoint + "/speakers", 400, json={"count": -1})
            await self.request("DELETE", endpoint)
            await self.request("GET", endpoint + "/original", 400)

    @unittest.skipUnless(SAMPLE, "需要官方四人中文样本")
    async def test_real_speakers(self):
        data = Path(SAMPLE).read_bytes()
        result = await self.request("POST", "/v1/media", 201, data=form("file", data))
        endpoint = "/v1/media/" + result["id"]
        for count in (0, 4):
            result = await self.request("POST", endpoint + "/speakers", json={"count": count})
            self.assertEqual(len(result["speakers"]), 4)
            for item in result["speakers"]:
                wav = await self.request("GET", endpoint + "/" + item["track"])
                self.assertAlmostEqual(duration(wav), item["seconds"], places=3)
                self.assertTrue(item["segments"])
        await self.request("DELETE", endpoint)

    @unittest.skipUnless(ENGINES, "需要本机 Breeze 和 Kokoro 权重")
    async def test_real_pcm_and_websocket(self):
        await self.request("POST", "/ui/settings", json=dict(model="breeze", voice="lin", device="cpu"))
        for model, voice in (("kokoro", "zf_xiaoxiao"), ("breeze", "lin")):
            async with self.client.post("/v1/audio/speech", json=dict(
                    model=model, voice=voice, input="你好，欢迎来到青野语音工作室。今天是个好天气。", stream=True)) as reply:
                if reply.status != 200:
                    self.fail(await reply.text())
                blocks = [block async for block, end in reply.content.iter_chunks() if block and end]
                self.assertGreater(sum(map(len, blocks)), 24000)
                self.assertGreater(len(blocks), 1)
            if model == "breeze":
                length = duration((media.ASSETS / "lin.wav").read_bytes())
                saved = await self.request("POST", "/v1/voices", 201, data=form(
                    "audio", recording(6 * length), name="参考片段", text=catalog.PRESET_TEXT * 5,
                    start=length, duration=5 * length))
                voice = saved["id"]
                sample = await self.request("GET", f"/v1/voices/{voice}/sample?reference=1")
                self.assertGreater(duration(sample), 30)
                wav = await self.request("POST", "/v1/audio/speech", json=dict(
                    model=model, voice=voice, input="你好。", response_format="wav"))
                self.assertGreater(duration(wav), 0.1)
            await self.request("POST", "/v1/release", json={})
        async with self.client.ws_connect("/v1/audio/stream", protocols=["sj-v1"]) as ws:
            await ws.send_json(dict(type="start", model="kokoro", voice="zf_xiaoxiao"))
            self.assertEqual((await ws.receive_json())["type"], "ready")
            await ws.send_json(dict(type="text", text="语音测试。"))
            audio = 0
            segment = False
            while True:
                msg = await ws.receive(timeout=90)
                if msg.type == WSMsgType.BINARY:
                    audio += len(msg.data)
                    continue
                event = msg.json()
                self.assertNotEqual(event["type"], "error", event)
                if event["type"] == "segment_end":
                    self.assertGreater(audio, 0)
                    segment = True
                    await ws.send_json(dict(type="end"))
                if event["type"] == "done":
                    break
            self.assertTrue(segment)
        mixed = await self.request("POST", "/v1/audio/speech", json=dict(
            model="kokoro", voice="zf_xiaoxiao", voice_b="zm_yunxi", mix=0.4,
            input="双声朗读测试。", response_format="wav"))
        self.assertGreater(duration(mixed), 0.5)


if __name__ == "__main__":
    unittest.main(verbosity=2)
