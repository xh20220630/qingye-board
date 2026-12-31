"""本机录音转写和音色参考片段选择。时间始终按原始 WAV 的采样点计算。"""

import math
import os
import re
import wave
from collections import deque
from dataclasses import dataclass
from pathlib import Path

import numpy as np

import assistant_asr
from media import MAX_SECONDS, RATE, reference_range


FRAME = RATE // 50
PAD = 10
PAUSE = 30
MAX_FRAMES = 20 * RATE // FRAME
QUIET = 0.001
MODEL_FILES = ("encoder.int8.onnx", "decoder.onnx", "joiner.int8.onnx", "tokens.txt")


def _model_dir():
    local = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData/Local")
    runtime = Path(os.environ.get("QINGYE_VOICE_RUNTIME") or local / "GXboard/voice-runtime")
    preferred = os.environ.get("QINGYE_ASR_MODEL_DIR")
    folders = [Path(preferred)] if preferred else []
    folders.extend([runtime / "models/assistant-asr", local / "Programs/Apellea/Hearing"])
    for folder in folders:
        try:
            if all((folder / name).is_file() and (folder / name).stat().st_size for name in MODEL_FILES):
                return folder
        except OSError:
            continue
    raise RuntimeError(
        "未找到 X-ASR 模型。请将 QINGYE_ASR_MODEL_DIR 指向包含 "
        "encoder.int8.onnx、decoder.onnx、joiner.int8.onnx 和 tokens.txt 的目录。"
    )


def _check(cancelled):
    if cancelled.is_set():
        raise RuntimeError("已取消语音识别。")


def _frames(wav, first, count, cancelled):
    wav.setpos(first)
    while count:
        _check(cancelled)
        size = min(count, RATE)
        raw = wav.readframes(size)
        if len(raw) != size * 2:
            raise ValueError("录音不完整，请重新导入。")
        samples = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0
        padded = np.pad(samples, (0, -size % FRAME)) if size % FRAME else samples
        levels = np.sqrt(np.mean(padded.reshape(-1, FRAME) ** 2, axis=1))
        for i, level in enumerate(levels):
            start = i * FRAME
            yield first + start, samples[start:start + FRAME], float(level)
        first += size
        count -= size


def _phrases(wav, first, count, cancelled):
    before = deque(maxlen=PAD)
    frames = []
    quiet = 0
    clean_start = True
    for frame in _frames(wav, first, count, cancelled):
        silent = frame[2] < QUIET
        if not frames:
            if silent:
                before.append(frame)
                continue
            frames = list(before)
            before.clear()
        frames.append(frame)
        quiet = quiet + 1 if silent else 0
        if quiet >= PAUSE:
            if len(frames) > quiet:
                yield frames[:len(frames) - quiet + PAD], clean_start, True
            before.extend(frames[-PAD:])
            frames = []
            clean_start = True
            quiet = 0
        elif len(frames) >= MAX_FRAMES:
            # 连续说话没有明显停顿时，在后半段找约 100 ms 的低音量区，切口两边均保留。
            energy = np.array([f[2] for f in frames])
            smooth = np.convolve(energy, np.ones(5) / 5, mode="same")
            low = 12 * RATE // FRAME
            split = low + int(np.argmin(smooth[low:-PAD]))
            yield frames[:split], clean_start, False
            frames = frames[split:]
            clean_start = False
            quiet = min(quiet, len(frames))
    if frames and len(frames) > quiet:
        yield frames[:len(frames) - max(0, quiet - PAD)], clean_start, True


@dataclass
class Phrase:
    first: int
    end: int
    text: str
    quality: float
    clean_start: bool
    clean_end: bool


def _sentences(phrase, result, levels, loud):
    marks = list(re.finditer(r"[。！？.!?]", phrase.text))
    times = [t for token, t in zip(result.tokens, result.timestamps)
             if token.strip() in ("。", "！", "？", ".", "!", "?")]
    if len(marks) != len(times):
        return [phrase]
    pieces = []
    offset, first, clean = 0, phrase.first, phrase.clean_start
    for mark, time in zip(marks, times):
        if not phrase.text[mark.end():].strip():
            break
        # X-ASR 的标点时间晚于发声结束，在相邻的一个解码分块内找低音量切口。
        low = max(0, round((time - 0.72) * RATE / FRAME))
        high = min(len(levels), round((time - 0.2) * RATE / FRAME))
        if low >= high:
            continue
        cut = low + int(np.argmin(levels[low:high]))
        end = phrase.first + (cut + 1) * FRAME
        if levels[cut] > max(QUIET, loud * 0.16) or end <= first or end >= phrase.end:
            continue
        text = phrase.text[offset:mark.end()].strip()
        pieces.append(Phrase(first, end, text, phrase.quality, clean, True))
        offset, first, clean = mark.end(), end, True
    pieces.append(Phrase(first, phrase.end, phrase.text[offset:].strip(), phrase.quality,
                         clean, phrase.clean_end))
    return pieces


def _recognize(model, frames, clean_start, clean_end, cancelled):
    pcm = np.concatenate([f[1] for f in frames])
    stream = model.create_stream()
    # Sherpa 在每个流内连续重采样 24 → 16 kHz，避免分块插值带来的边界失真。
    for offset in range(0, len(pcm), RATE // 2):
        _check(cancelled)
        stream.accept_waveform(RATE, pcm[offset:offset + RATE // 2])
        while model.is_ready(stream):
            model.decode_stream(stream)
    stream.accept_waveform(RATE, np.zeros(RATE, dtype=np.float32))
    stream.input_finished()
    text = assistant_asr.decode(model, stream)
    chars = sum(c.isalnum() for c in text)
    if not chars:
        return []
    result = model.get_result_all(stream)
    probs = result.ys_probs
    confidence = math.exp(min(0.0, sum(probs) / len(probs))) if probs else 0.5
    levels = np.array([f[2] for f in frames])
    loud = float(np.percentile(levels, 90))
    voiced = float(np.mean(levels > max(QUIET, loud * 0.08)))
    clipping = min(1.0, float(np.mean(np.abs(pcm) >= 0.995)) * 100)
    density = min(1.0, chars * RATE / (2 * len(pcm)))
    quality = (confidence + voiced + min(1.0, loud / 0.035) + density) / 4 - clipping
    first = frames[0][0]
    phrase = Phrase(first, first + len(pcm), text, quality, clean_start, clean_end)
    if clean_start and clean_end:
        return [phrase]
    return _sentences(phrase, result, levels, loud)


def _candidate(recent):
    # 只合并连续的完整原句，过长的停顿不应进入音色参考。
    end = recent[-1].end
    weight = 0.0
    for i in reversed(range(len(recent))):
        phrase = recent[i]
        weight += phrase.quality * (phrase.end - phrase.first)
        length = end - phrase.first
        seconds = length / RATE
        score = weight / length - abs(seconds - 14) / 40
        if seconds < 8:
            score -= (8 - seconds) / 8
        elif seconds > 22:
            score -= (seconds - 22) / 20
        if not phrase.clean_start or not recent[-1].clean_end:
            score -= 0.6
        yield score, i


def _append(lines, phrase):
    if lines:
        if phrase.clean_start:
            lines.append("\n")
        elif lines[-1][-1].isascii() and phrase.text[0].isascii():
            lines.append(" ")
    lines.append(phrase.text)


def _transcribe(wav, first, count, cancelled):
    model = None
    lines = []
    recent = []
    best = None
    best_score = -math.inf
    for frames, clean_start, clean_end in _phrases(wav, first, count, cancelled):
        _check(cancelled)
        if model is None:
            directory = _model_dir()
            try:
                model = assistant_asr.load_model(directory)
            except Exception as exc:
                raise RuntimeError("X-ASR 模型加载失败，请检查本机模型和语音环境。") from exc
        try:
            phrases = _recognize(model, frames, clean_start, clean_end, cancelled)
        except Exception as exc:
            _check(cancelled)
            raise RuntimeError("录音转写中断，请重试或重新选择片段。") from exc
        if not phrases:
            recent.clear()
        for phrase in phrases:
            _append(lines, phrase)
            if recent and phrase.first - recent[-1].end > 2 * RATE:
                recent.clear()
            recent = [p for p in recent if phrase.end - p.first <= 45 * RATE]
            recent.append(phrase)
            score, i = max(_candidate(recent))
            if score > best_score:
                best_score = score
                excerpt = []
                for part in recent[i:]:
                    _append(excerpt, part)
                best = {
                    "start": recent[i].first / RATE,
                    "duration": (phrase.end - recent[i].first) / RATE,
                    "text": "".join(excerpt),
                }
    _check(cancelled)
    if best is None:
        raise ValueError("没有识别到清晰的人声，请选择包含人声的片段。")
    return {"text": "".join(lines), "sample": best}


def transcribe(path, start, duration, cancelled):
    _check(cancelled)
    try:
        start, duration = float(start), float(duration)
        if not (0 <= start < MAX_SECONDS and 0 < duration <= MAX_SECONDS):
            raise ValueError
    except (TypeError, ValueError, OverflowError):
        raise ValueError("参考片段的起点或时长无效，请重新选择。") from None
    try:
        with wave.open(str(path), "rb") as wav:
            if (wav.getframerate(), wav.getsampwidth(), wav.getnchannels()) != (RATE, 2, 1):
                raise ValueError("录音需要是 24 kHz 单声道 WAV，请重新导入。")
            first, count = reference_range(wav, start, duration)
            return _transcribe(wav, first, count, cancelled)
    except (OSError, EOFError, wave.Error) as exc:
        raise ValueError("无法读取录音，请检查文件后重新导入。") from exc
