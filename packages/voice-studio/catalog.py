import json
import math
import os
import re
import secrets
import sys
import uuid
import wave
from pathlib import Path

from media import ASSETS, BASE, MAX_REFERENCE, MAX_SECONDS, RATE, SYNTH_REFERENCE_SECONDS

APP = Path(sys.executable).resolve().parent.parent if getattr(sys, "frozen", False) else BASE.parent
ROOT = Path(os.getenv("LOCALAPPDATA") or Path.home()) / "GXboard"
DATA = Path(os.getenv("QINGYE_VOICE_HOME") or ROOT / "voice").resolve()
MODELS = Path(os.getenv("QINGYE_VOICE_MODELS") or ROOT / "voice-runtime/models")
LEGACY = Path(os.environ["SHENGJIAN_HOME"]) if os.getenv("SHENGJIAN_HOME") else None
SHARED = Path(os.getenv("SHENGJIAN_VOICE_DIR") or Path.home() / ".drawcast-agent" / "voice")
RECORDS = DATA / "voices"
KEY_FILE = DATA / "api.key"
SETTINGS = DATA / "settings.json"
BREEZE_DLL = "breeze-tts-2-v0.1.7-windows-x64-vulkan/libbreeze.dll"
BREEZE_FILE = "breeze-tts-2-q4_k.gguf"
KOKORO_DIR = "onnx-community/Kokoro-82M-v1.0-ONNX"
PRESET_TEXT = "清晨的阳光照进书房，我们翻开书，接着读昨天的故事。"


def init_data():
    RECORDS.mkdir(parents=True, exist_ok=True)
    (DATA / "models").mkdir(exist_ok=True)
    if not KEY_FILE.exists():
        try:
            with KEY_FILE.open("x", encoding="utf8") as out:
                out.write(secrets.token_urlsafe(32))
        except FileExistsError:
            pass
    key = KEY_FILE.read_text("utf8").strip()
    if not re.fullmatch("[a-zA-Z0-9_-]{32,128}", key):
        raise ValueError("api.key 格式错误，请检查本机密钥。")
    return key


def read_json(file):
    try:
        data = json.loads(file.read_text("utf-8-sig"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def write_json(path, value):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(value, ensure_ascii=False, indent=2), "utf8")
    temp.replace(path)


def scan_models():
    shared = SHARED / "breeze"
    local = DATA / "models"
    folders = [local, MODELS, APP / "models"]
    if LEGACY:
        folders.extend([LEGACY / "models", LEGACY.parent / "models"])
    libraries = [BASE / "libbreeze.dll", *(f / "libbreeze.dll" for f in folders), shared / BREEZE_DLL]
    library = next((f for f in libraries if f.is_file()), None)
    models = {}
    for folder in [*folders, shared]:
        for path in sorted(folder.glob("breeze-tts-2-*.gguf")):
            if not library or not path.is_file() or path.stat().st_size < 100_000_000:
                continue
            tag = path.stem.lower().removeprefix("breeze-tts-2-")
            mid = "breeze" if path.name.lower() == BREEZE_FILE else "breeze-" + tag
            models.setdefault(mid, dict(id=mid, engine="breeze", name="Breeze TTS 2",
                                         variant=tag.upper(), model=str(path), library=str(library),
                                         cloning=True))
    candidates = [*(f / "kokoro.onnx" for f in folders), SHARED / KOKORO_DIR / "onnx/model.onnx"]
    for path in candidates:
        if path.is_file():
            models["kokoro"] = dict(id="kokoro", name="Kokoro", engine="kokoro", variant="82M",
                                    model=str(path), tokenizer=str(ASSETS / "tokenizer.json"), cloning=False)
            break
    return models


def wav_seconds(path):
    with wave.open(str(path), "rb") as wav:
        if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (RATE, 1, 2):
            raise ValueError("需要 24 kHz 单声道音频。")
        return round(wav.getnframes() / RATE, 2)


def reference_options(start=0, duration=MAX_REFERENCE):
    start, duration = float(start), float(duration)
    if not (math.isfinite(start) and 0 <= start < MAX_SECONDS and 0 < duration <= MAX_REFERENCE):
        raise ValueError("参考起点应在录音内，时长应大于零且不超过 2 小时。")
    return start, duration


def transcript_text(text):
    if not isinstance(text, str) or not any(c.isalnum() for c in text) or "\x00" in text:
        raise ValueError("没有识别到有效原文，请选择有清晰说话声的片段后重试。")
    return text.strip()


def scan_voices():
    result = {}

    def add(vid, name, source, file, transcript="", engine="breeze", start=0,
            duration=SYNTH_REFERENCE_SECONDS, sample=None):
        seconds = wav_seconds(file) if engine == "breeze" else None
        result[vid] = dict(id=vid, name=name, source=source, path=str(file),
                           text=transcript, engine=engine, seconds=seconds, start=start, duration=duration)
        if sample:
            result[vid]["sample"] = sample

    folders = [(RECORDS, "local")]
    if LEGACY and LEGACY.resolve() != DATA:
        folders.append((LEGACY / "voices", "shengjian"))
    folders.append((SHARED / "breeze/narrators", "drawcast"))
    for folder, source in folders:
        for meta in sorted(folder.glob("*/clip.json"), key=lambda f: f.stat().st_mtime, reverse=True):
            clip = read_json(meta)
            vid = meta.parent.name
            if source == "drawcast" and not clip.get("sound"):
                continue
            if vid in result or not re.fullmatch(r"(?:sj-[0-9a-f]{32}|clip-[0-9a-f]{64})", vid):
                continue
            text = clip.get("text")
            if not isinstance(text, str) or not text.strip():
                continue
            try:
                start, duration = reference_options(clip.get("start", 0), clip.get("duration", SYNTH_REFERENCE_SECONDS))
                add(vid, str(clip.get("name") or "我的声音")[:48], source,
                    meta.parent / "voice.wav", text, start=start, duration=duration, sample=clip.get("sample"))
                if source == "local" and isinstance(clip.get("speaker"), dict):
                    result[vid]["speaker"] = clip["speaker"].get("number")
                    result[vid]["retained"] = clip.get("retained")
            except (OSError, EOFError, wave.Error, ValueError, TypeError):
                continue
    add("lin", "小林 · 温和女声", "preset", ASSETS / "lin.wav", PRESET_TEXT)
    add("yuan", "阿远 · 低沉男声", "preset", ASSETS / "yuan.wav", PRESET_TEXT)
    for sid, name in (("zf_xiaoxiao", "晓晓 · 中文女声"), ("zm_yunxi", "云希 · 中文男声"),
                      ("af_heart", "Heart · 英文女声"), ("am_michael", "Michael · 英文男声")):
        add(sid, name, "preset", ASSETS / (sid + ".bin"), engine="kokoro")
    return result


class Catalog:
    def __init__(self):
        self.refresh()

    def refresh(self):
        self.models = scan_models()
        self.voices = scan_voices()
        settings = read_json(SETTINGS)
        self.model = settings.get("model")
        if self.model not in self.models:
            self.model = "breeze" if "breeze" in self.models else next(iter(self.models), None)
        self.voice = settings.get("voice")
        self.device = settings.get("device", "auto")
        if self.device not in ("auto", "gpu", "cpu"):
            self.device = "auto"
        if self.model:
            engine = self.models[self.model]["engine"]
            if self.voices.get(self.voice, {}).get("engine") != engine:
                self.voice = self.first(engine)

    def first(self, engine):
        return next(v["id"] for v in self.voices.values() if v["engine"] == engine)

    def resolve(self, mid, vid=None):
        mid = self.model if mid in (None, "default") else mid
        if not isinstance(mid, str) or mid not in self.models:
            raise ValueError("未找到该模型，请检查本机模型目录。")
        model = self.models[mid]
        if vid in (None, "default"):
            vid = self.voice if mid == self.model else self.first(model["engine"])
        if not isinstance(vid, str) or vid not in self.voices:
            raise ValueError("找不到这个音色，请重新选择。")
        voice = self.voices[vid]
        if voice["engine"] != model["engine"]:
            raise ValueError("音色与模型不兼容。使用个人录音请选择 Breeze。")
        return model, voice

    def select(self, model, voice, device):
        model, voice = self.resolve(model, voice)
        if device not in ("auto", "gpu", "cpu"):
            raise ValueError("请选择自动、显卡或处理器。")
        self.model, self.voice, self.device = model["id"], voice["id"], device
        write_json(SETTINGS, dict(model=self.model, voice=self.voice, device=device))

    def public_voice(self, vid):
        return {k: v for k, v in self.voices[vid].items() if k != "path"}

    def public(self):
        return dict(models=[{k: v for k, v in m.items() if k not in ("library", "tokenizer")}
                            for m in self.models.values()],
                    voices=[self.public_voice(vid) for vid in self.voices],
                    model=self.model, voice=self.voice, device=self.device, assistant_voice=self.assistant_voice(),
                    folder=str(DATA / "models"), shared=str(SHARED))

    def assistant_voice(self):
        selected = read_json(DATA / "assistant-voice.json").get("voice")
        return selected if isinstance(selected, str) else None

    def assistant_model(self, vid):
        if not isinstance(vid, str) or vid not in self.voices:
            raise ValueError("找不到这个回复音色，请重新选择。")
        voice = self.voices[vid]
        current = self.models.get(self.model)
        if current and current["engine"] == voice["engine"]:
            return current, voice
        for model in self.models.values():
            if model["engine"] == voice["engine"]:
                return model, voice
        raise ValueError(f"未找到 {voice['engine'].title()} 模型，请先安装匹配的语音引擎。")

    def assistant_selection(self):
        selected = self.assistant_voice()
        return self.assistant_model(selected) if selected else None

    def select_assistant(self, vid):
        path = DATA / "assistant-voice.json"
        if vid is None:
            path.unlink(missing_ok=True)
        else:
            _, voice = self.assistant_model(vid)
            write_json(path, {"voice": vid, "name": voice["name"]})

    def store(self, name, text, wav, start, duration, sample=None):
        name = name.strip()
        text = transcript_text(text)
        if not 1 <= len(name) <= 40:
            raise ValueError("音色名称需要 1 到 40 个字。")
        vid = "sj-" + uuid.uuid4().hex
        target = RECORDS / vid
        target.mkdir()
        try:
            wav.replace(target / "voice.wav")
            clip = dict(id=vid, name=name, text=text, start=start, duration=duration)
            if sample:
                clip["sample"] = sample
            write_json(target / "clip.json", clip)
        except OSError:
            for file in ("clip.json", "clip.tmp", "voice.wav"):
                (target / file).unlink(missing_ok=True)
            target.rmdir()
            raise
        self.voices = scan_voices()
        return vid

    def local_folder(self, vid):
        if not re.fullmatch(r"sj-[a-f0-9]{32}", vid) or self.voices.get(vid, {}).get("source") != "local":
            raise ValueError("只能修改在青野语音工作室中保存的录音。")
        folder = RECORDS / vid
        if folder.resolve() != RECORDS.resolve() / vid or any(
                (folder / name).is_symlink() for name in ("voice.wav", "clip.json", "clip.tmp")):
            raise ValueError("录音路径异常。")
        return folder

    def remove(self, vid):
        folder = self.local_folder(vid)
        (folder / "voice.wav").unlink()
        (folder / "clip.json").unlink()
        folder.rmdir()
        if self.assistant_voice() == vid:
            self.select_assistant(None)
        self.refresh()
        if self.model:
            self.select(self.model, self.voice, self.device)
