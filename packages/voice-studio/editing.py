"""音色剪辑始终以完整录音的采样点为坐标，只替换 clip.json。"""
import asyncio
import struct
import tempfile
import wave
from pathlib import Path

from aiohttp import web

from catalog import read_json, reference_options, scan_voices, transcript_text, write_json
from media import MAX_SECONDS, RATE, SYNTH_REFERENCE_SECONDS, span_blocks
from tracks import write_track


def revision(folder):
    parts = []
    for name in ("voice.wav", "clip.json"):
        stat = (folder / name).stat()
        parts.extend((stat.st_mtime_ns, stat.st_size, stat.st_ino))
    return "-".join(map(str, parts))


def waveform(path, frames):
    import numpy as np
    width = max(24, (frames + 65535) // 65536)
    peaks = []
    with wave.open(str(path), "rb") as wav:
        remaining = frames
        while remaining:
            size = min(remaining, max(1, RATE * 10 // width) * width)
            pcm = np.frombuffer(wav.readframes(size), dtype="<i2")
            if pcm.size != size:
                raise ValueError("录音文件不完整，请重新导入。")
            values = np.abs(pcm.astype(np.int32))
            peaks.extend(np.maximum.reduceat(values, np.arange(0, size, width)).tolist())
            remaining -= size
    return {"peaks": peaks, "width": width}


def selection(data, frames):
    first, end = data.get("first"), data.get("end")
    if type(first) is not int or type(end) is not int or not 0 <= first < end <= frames:
        raise ValueError("入点和出点应在录音内，出点必须晚于入点。")
    speaker = data.get("speaker")
    if speaker is None:
        return [[first, end]]
    if (not isinstance(speaker, dict) or type(speaker.get("number")) is not int
            or speaker["number"] < 1 or not isinstance(speaker.get("spans"), list)):
        raise ValueError("请选择有效的说话人。")
    last, spans = 0, []
    for pair in speaker["spans"]:
        if (not isinstance(pair, list) or len(pair) != 2 or any(type(n) is not int for n in pair)
                or not last <= pair[0] < pair[1] <= frames):
            raise ValueError("发言时段超出范围或重叠，请重新识别。")
        start, last = pair
        if start < end and last > first:
            spans.append([max(first, start), min(end, last)])
    if not spans:
        raise ValueError("选区内没有这位说话人的发言，请调整范围。")
    return spans


def speaker_sample(spans, sample, text):
    # 长音轨自动选样的时间相对于拼接结果，可能横跨多个原始发言。
    if sample:
        offset = round(sample["start"] * RATE)
        count = round(sample["duration"] * RATE)
        mapped = []
        for first, end in spans:
            size = end - first
            if offset < size:
                take = min(size - offset, count)
                mapped.append([first + offset, first + offset + take])
                count -= take
                if not count:
                    break
            offset = max(0, offset - size)
        if count or not mapped:
            raise ValueError("合成样本超出选区，请重新转写。")
        spans, text = mapped, sample["text"]
    return dict(start=spans[0][0] / RATE, duration=sum(b - a for a, b in spans) / RATE,
                spans=spans, text=text)


async def preview_audio(path, spans):
    size = 2 * sum(end - first for first, end in spans)
    with wave.open(str(path), "rb") as wav:
        yield struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + size, b"WAVE", b"fmt ", 16,
                          1, 1, RATE, RATE * 2, 2, 16, b"data", size)
        for block in span_blocks(wav, spans):
            yield block
            await asyncio.sleep(0)


class VoiceEditor:
    def __init__(self, catalog, tracks, reader, synth):
        self.catalog = catalog
        self.tracks = tracks
        self.reader = reader
        self.synth = synth

    def routes(self):
        base = "/v1/voices/{vid}"
        return [web.get(base + "/edit", self.open),
                web.post(base + "/speakers", self.identify),
                web.post(base + "/preview", self.preview),
                web.post(base + "/transcribe", self.transcribe),
                web.put(base, self.save)]

    def source(self, request, data=None):
        folder = self.catalog.local_folder(request.match_info["vid"])
        if data is not None and data.get("revision") != revision(folder):
            raise ValueError("录音或样例已更改，请重新打开编辑器。")
        path = folder / "voice.wav"
        with wave.open(str(path), "rb") as wav:
            frames = wav.getnframes()
            if ((wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (RATE, 1, 2)
                    or not 0 < frames <= MAX_SECONDS * RATE):
                raise ValueError("录音格式或时长无效，请重新导入。")
        return path, frames

    async def open(self, request):
        path, frames = self.source(request)
        version = revision(path.parent)
        clip = read_json(path.with_name("clip.json"))
        if not clip.get("text"):
            raise ValueError("未找到原样例，请重新载入音色。")
        start, duration = reference_options(clip.get("start", 0), clip.get("duration", SYNTH_REFERENCE_SECONDS))
        first = round(start * RATE)
        end = min(frames, first + round(duration * RATE))
        details = dict(revision=version, frames=frames, first=first, end=end,
                       speaker=clip.get("speaker"), text=clip["text"])
        sample = clip.get("sample")
        if sample and clip.get("retained", duration) > SYNTH_REFERENCE_SECONDS:
            if sample.get("spans"):
                lo, hi = sample["spans"][0][0], sample["spans"][-1][1]
            else:
                lo = round(sample["start"] * RATE)
                hi = lo + round(sample["duration"] * RATE)
            details["sample"] = dict(first=lo, end=hi, text=sample["text"])
        async with self.tracks.conversions:
            details.update(await asyncio.to_thread(waveform, path, frames))
        return web.json_response(details)

    async def identify(self, request):
        data = await self.tracks.read_body(request)
        path, frames = self.source(request, data)
        groups = await self.tracks.identify(path, frames, data)
        return web.json_response({"speakers": [dict(number=i, spans=spans)
                                               for i, spans in enumerate(groups, 1)]})

    async def selected(self, request):
        data = await self.tracks.read_body(request, limit=2 * 1024 ** 2)
        path, frames = self.source(request, data)
        return path, data, selection(data, frames)

    async def preview(self, request):
        path, _, spans = await self.selected(request)
        return web.Response(body=preview_audio(path, spans), content_type="audio/wav")

    async def prepare(self, path, data, spans, preview):
        start = data["first"] / RATE
        duration = sum(b - a for a, b in spans) / RATE
        text = data.get("text", "")
        if not isinstance(text, str):
            raise ValueError("片段原文应为文字。")
        async with self.tracks.conversions:
            with tempfile.TemporaryDirectory(prefix="sample-", ignore_cleanup_errors=True) as tmp:
                if data.get("speaker"):
                    joined = Path(tmp) / "speaker.wav"
                    await write_track(path, joined, spans)
                    path, start = joined, 0
                if preview:
                    result = await self.reader.recognize(path, start, duration)
                    return result["text"], None
                return await self.reader.prepare(path, start, duration, text.strip())

    async def transcribe(self, request):
        path, data, spans = await self.selected(request)
        text, _ = await self.prepare(path, data, spans, True)
        return web.json_response({"text": text})

    async def save(self, request):
        path, data, spans = await self.selected(request)
        text, sample = await self.prepare(path, data, spans, False)
        if self.synth.pending:
            raise ValueError("请先停止朗读，再保存样例。")
        self.source(request, data)
        meta = path.with_name("clip.json")
        clip = read_json(meta)
        if not clip.get("text"):
            raise ValueError("无法读取原样例，未保存修改。")
        clip.update(start=data["first"] / RATE, duration=(data["end"] - data["first"]) / RATE,
                    text=transcript_text(text))
        for key in ("speaker", "retained", "sample"):
            clip.pop(key, None)
        if data.get("speaker"):
            speaker = data["speaker"]
            clip["speaker"] = dict(number=speaker["number"], spans=speaker["spans"])
            clip["retained"] = sum(b - a for a, b in spans) / RATE
            sample = speaker_sample(spans, sample, clip["text"])
        if sample:
            clip["sample"] = sample
        write_json(meta, clip)
        self.catalog.voices = scan_voices()
        vid = request.match_info["vid"]
        return web.json_response({"id": vid, "voice": self.catalog.public_voice(vid)})
