import asyncio
import io
import subprocess
import tempfile
import wave
from pathlib import Path

RATE = 24000
BASE = Path(__file__).resolve().parent
ASSETS = BASE / "assets"
PCM_ARGS = ["-f", "s16le", "-ar", str(RATE), "-ac", "1"]
MAX_OUTPUT_BYTES = 48000 * 60 * 15
MAX_INPUT_BYTES = 1024 ** 3
MAX_SECONDS = 2 * 60 * 60
MAX_REFERENCE = MAX_SECONDS
SYNTH_REFERENCE_SECONDS = 60
HIDDEN = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def wav_bytes(pcm):
    output = io.BytesIO()
    with wave.open(output, "wb") as wav:
        wav.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        wav.writeframes(pcm)
    return output.getvalue()


def ffmpeg_path():
    from imageio_ffmpeg import get_ffmpeg_exe
    binary = BASE / "ffmpeg.exe"
    return str(binary) if binary.is_file() else get_ffmpeg_exe()


def ffmpeg(data, args, timeout=45):
    try:
        result = subprocess.run([ffmpeg_path(), "-loglevel", "error", "-nostdin", *args], input=data,
                                capture_output=True, timeout=timeout,
                                creationflags=HIDDEN)
    except subprocess.TimeoutExpired:
        raise ValueError("音频处理超时，请换一段较短的音频。") from None
    if result.returncode:
        raise ValueError("音频处理失败，请检查格式、时长和磁盘空间。")
    return result.stdout


async def process(args, timeout, failure):
    proc = await asyncio.create_subprocess_exec(
        *args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        creationflags=HIDDEN)
    try:
        output, _ = await asyncio.wait_for(proc.communicate(), timeout)
    except TimeoutError:
        raise ValueError("处理超时，请缩短素材后重试。") from None
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
    if proc.returncode:
        raise ValueError(failure)
    return output


async def normalize(source, target, analysis=None):
    outputs = [(target, RATE)]
    if analysis is not None:
        # 从源文件直接得到分人模型的 16 kHz 输入，避免二次重采样改变聚类结果。
        outputs.append((analysis, 16000))
    args = []
    for path, rate in outputs:
        args.extend(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1",
                     "-t", str(MAX_SECONDS + 1), "-ac", "1", "-ar", str(rate), "-c:a", "pcm_s16le", str(path)])
    # 使用可寻址的临时文件读取尾部带索引的 MP4。禁用播放列表和网络协议。
    await process([
        ffmpeg_path(), "-v", "error", "-nostdin", "-protocol_whitelist", "file",
        "-format_whitelist", "wav,mp3,flac,ogg,matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,aac,avi,flv,mpeg,mpegts,asf",
        "-i", str(source), *args
    ], 600, "未能读取音轨。请检查文件格式、是否含有声音及剩余磁盘空间。")
    with wave.open(str(target), "rb") as wav:
        seconds = wav.getnframes() / RATE
        if seconds > MAX_SECONDS:
            raise ValueError("素材超过 2 小时，请分段导入。")
        if seconds <= 0:
            raise ValueError("音轨为空。")
        return seconds


def reference_range(wav, start, duration):
    first = round(start * RATE)
    count = min(wav.getnframes() - first, round(duration * RATE))
    if first < 0 or count <= 0:
        raise ValueError("参考片段超出录音范围，请调整起点和时长。")
    return first, count


def span_blocks(wav, spans):
    previous = 0
    for start, end in spans:
        if not previous <= start < end <= wav.getnframes():
            raise ValueError("发言时间不在录音范围内，请重新识别。")
        previous = end
        wav.setpos(start)
        remaining = end - start
        while remaining:
            size = min(remaining, RATE * 5)
            data = wav.readframes(size)
            if len(data) != size * 2:
                raise ValueError("原音文件不完整，请重新导入。")
            yield data
            remaining -= size


def reference_pcm(path, start, duration, spans=None):
    with wave.open(str(path), "rb") as wav:
        if (wav.getframerate(), wav.getsampwidth(), wav.getnchannels()) != (RATE, 2, 1):
            raise ValueError("录音需要是 24 kHz 单声道 WAV，请重新导入。")
        if spans is None:
            first, count = reference_range(wav, start, duration)
            spans = [(first, first + count)]
        if sum(end - first for first, end in spans) > RATE * SYNTH_REFERENCE_SECONDS:
            raise ValueError("缺少与原文对应的合成样本，请重新导入这段录音。")
        return b"".join(span_blocks(wav, spans))


def read_reference(path, start=0, duration=SYNTH_REFERENCE_SECONDS, spans=None):
    import numpy as np
    pcm = np.frombuffer(reference_pcm(path, start, duration, spans), dtype="<i2").astype(np.float32)
    if not pcm.size or np.abs(pcm).max() < 120:
        raise ValueError("参考片段接近静音，请检查麦克风或调整片段。")
    return pcm / np.float32(32768)


def encode(pcm, fmt):
    if fmt == "wav":
        return wav_bytes(pcm)
    if fmt == "mp4":
        with tempfile.TemporaryDirectory(prefix="sj-") as directory:
            path = Path(directory) / "audio.mp4"
            ffmpeg(pcm, [*PCM_ARGS, "-i", "pipe:0", "-c:a", "aac", "-b:a", "96k",
                         "-movflags", "+faststart", str(path)], timeout=90)
            return path.read_bytes()
    raise ValueError("导出格式应为 mp4 或 wav。")


def overlay(primary, second, share):
    import numpy as np
    a = np.frombuffer(primary, dtype="<i2").astype(np.float32)
    if not len(a) or not second:
        raise ValueError("有一路音频为空，请分别试听两个音色。")
    # Match the second take to the length of the first without shifting pitch.
    ratio = len(second) / len(primary)
    if not 0.35 <= ratio <= 2.8:
        raise ValueError("两次朗读的长度相差太多，请缩短文字再试。")
    if abs(ratio - 1) > 0.005:
        rate = ratio ** 0.5
        second = ffmpeg(second, [*PCM_ARGS, "-i", "pipe:0", "-af",
                                f"atempo={rate},atempo={rate}", *PCM_ARGS, "pipe:1"])
    b = np.frombuffer(second, dtype="<i2").astype(np.float32)
    size = min(a.size, b.size)
    a[:size] = a[:size] * (1 - share) + b[:size] * share
    return np.clip(a, -32768, 32767).astype("<i2").tobytes()

