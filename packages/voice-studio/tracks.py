import asyncio
import json
import re
import secrets
import sys
import tempfile
import time
import wave
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

from aiohttp import web

from catalog import DATA, MODELS
from media import BASE, RATE, ffmpeg_path, normalize, process, span_blocks
from sources import download, receive_file


def groups(segments, frames, skip_overlap):
    events = []
    for speaker, start, end in segments:
        lo = max(0, round(start * RATE))
        hi = min(frames, round(end * RATE))
        if hi > lo:
            events.extend([(lo, speaker, 1), (hi, speaker, -1)])
    # 同人的重叠片段只写一次。按首次发声顺序编号，不依赖模型内部的聚类编号。
    active, spans = Counter(), {}
    last = 0
    for position, speaker, delta in sorted(events):
        if position > last and (not skip_overlap or len(active) == 1):
            for person in active:
                track = spans.setdefault(person, [])
                if track and track[-1][1] == last:
                    track[-1][1] = position
                else:
                    track.append([last, position])
        active[speaker] += delta
        if not active[speaker]:
            del active[speaker]
        last = position
    return list(spans.values())


async def write_track(source, target, spans):
    with wave.open(str(source), "rb") as original, wave.open(str(target), "wb") as output:
        output.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        for data in span_blocks(original, spans):
            output.writeframesraw(data)
            await asyncio.sleep(0)


@dataclass
class Clip:
    directory: tempfile.TemporaryDirectory
    seconds: float
    files: dict = field(default_factory=dict)
    used: float = field(default_factory=time.monotonic)
    busy: bool = False

    @property
    def original(self):
        return Path(self.directory.name) / "original.wav"


class Tracks:
    def __init__(self, conversions, read_body):
        self.clips = {}
        self.transfers = {}
        self.conversions = conversions
        self.read_body = read_body
        self.analysis = asyncio.Lock()

    def routes(self):
        return [web.post("/v1/media", self.extract),
                web.get("/ui/media-progress/{token}", self.progress),
                web.post("/v1/media/{id}/speakers", self.separate),
                web.get("/v1/media/{id}/{track}", self.audio),
                web.delete("/v1/media/{id}", self.remove)]

    async def progress(self, request):
        return web.json_response(self.transfers.get(request.match_info["token"], {}))

    def find(self, request):
        clip = self.clips.get(request.match_info["id"])
        if not clip:
            raise ValueError("这次提取的临时文件已清理，请重新提取。")
        clip.used = time.monotonic()
        return clip

    def clean(self, exiting=False):
        for key, clip in list(self.clips.items()):
            if exiting or (not clip.busy and time.monotonic() - clip.used > 3600):
                self.clips.pop(key).directory.cleanup()

    async def extract(self, request):
        async with self.conversions:
            self.clean()
            if len(self.clips) >= 4:
                raise ValueError("临时素材已满，请先清除不再使用的提取结果。")
            directory = tempfile.TemporaryDirectory(prefix="audio-", ignore_cleanup_errors=True)
            key = secrets.token_hex(16)
            token = None
            try:
                root = Path(directory.name)
                source = root / "source"
                details = {}
                if request.content_type == "application/json":
                    body = await self.read_body(request)
                    progress = {"stage": "resolve"}
                    if "progress_id" in body:
                        ident = body["progress_id"]
                        if not isinstance(ident, str) or not re.fullmatch("[0-9a-f]{32}", ident) or ident in self.transfers:
                            raise ValueError("进度标识无效或已被使用，请重试。")
                        token = ident
                        self.transfers[token] = progress
                    details = await download(body.get("url"), source, progress)
                    if "choices" in details:
                        return web.json_response(details)
                    progress["stage"] = "convert"
                else:
                    await receive_file(request, source, "file")
                seconds = await normalize(source, root / "original.wav", root / "analysis.wav")
                source.unlink()
                self.clips[key] = Clip(directory, seconds)
                return web.json_response(dict(id=key, seconds=seconds, **details), status=201)
            finally:
                if token:
                    self.transfers.pop(token, None)
                if key not in self.clips:
                    directory.cleanup()

    async def identify(self, source, frames, data, analysis=None):
        count, skip = data.get("count", 0), data.get("skip_overlap", True)
        if type(count) is not int or not 0 <= count <= 20 or not isinstance(skip, bool):
            raise ValueError("说话人数应为 0（自动）至 20，跳过重叠应为布尔值。")
        if self.analysis.locked():
            raise ValueError("已有分人任务在运行，请稍后重试。")
        if frames < RATE:
            raise ValueError("音频太短，无法识别发言人。仍可导出完整音轨。")
        models = next((root for root in (DATA / "models", MODELS)
                       if all((root / name).is_file() for name in ("segmentation.onnx", "embedding.onnx"))), None)
        if models is None:
            raise ValueError("未找到离线分人模型，请运行 tools/install-voice.ps1。仍可试听并导出完整音轨。")
        async with self.analysis:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
                if analysis is None:
                    analysis = Path(tmp) / "analysis.wav"
                    await process([ffmpeg_path(), "-v", "error", "-nostdin", "-f", "wav", "-i", str(source),
                                   "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(analysis)],
                                  600, "无法读取录音，请检查录音文件和磁盘空间。")
                result = await process([
                    sys.executable, "-B", "-E", "-s", "-X", "utf8", str(BASE / "speakers.py"),
                    str(analysis), str(models), str(count),
                ], 7200, "本机分人失败，请检查模型、可用内存或调低指定人数。完整音轨仍可使用。")
            tracks = groups(json.loads(result), frames, skip)
            if not tracks:
                raise ValueError("没有识别到符合条件的发言。请检查人声或关闭跳过重叠后重试。")
            return tracks

    async def separate(self, request):
        data = await self.read_body(request)
        clip = self.find(request)
        if clip.busy:
            raise ValueError("这份素材正在分人，请稍后重试。")
        clip.busy = True
        try:
            tracks = await self.identify(clip.original, round(clip.seconds * RATE), data,
                                         clip.original.with_name("analysis.wav"))
            return web.json_response({"speakers": await self.render_tracks(clip, tracks)})
        finally:
            clip.busy = False
            clip.used = time.monotonic()

    async def render_tracks(self, clip, tracks):
        with tempfile.TemporaryDirectory(dir=clip.directory.name, ignore_cleanup_errors=True) as tmp:
            files, results = {}, []
            for i, spans in enumerate(tracks, 1):
                key = secrets.token_hex(8)
                file = Path(tmp) / (key + ".wav")
                await write_track(clip.original, file, spans)
                files[key] = file
                results.append(dict(track=key, number=i, seconds=sum(b - a for a, b in spans) / RATE,
                                    segments=[[round(a / RATE, 3), round(b / RATE, 3)] for a, b in spans]))
            # 重新分析成功后再替换旧结果，取消时保留上一次分轨。
            new_files = {key: f.replace(clip.original.parent / f.name) for key, f in files.items()}
            previous, clip.files = clip.files, new_files
            for f in previous.values():
                f.unlink(missing_ok=True)
            return results

    async def audio(self, request):
        clip = self.find(request)
        track = request.match_info["track"]
        path = clip.original if track == "original" else clip.files.get(track)
        if not path:
            raise ValueError("音轨已更新，请重新选择。")
        return web.FileResponse(path, headers={"Content-Type": "audio/wav"})

    async def remove(self, request):
        clip = self.find(request)
        if clip.busy:
            raise ValueError("请先取消分人任务。")
        self.clips.pop(request.match_info["id"]).directory.cleanup()
        return web.json_response({"ok": True})
