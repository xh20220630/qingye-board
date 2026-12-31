import ctypes as c
import json
import os
import re
import unicodedata
from pathlib import Path

import numpy as np
from pypinyin import Style, lazy_pinyin

from breeze import pcm16

# Kokoro expects one tone marker after the vowel, before any final nasal.
INITIALS = dict(zip(
    "b p m f d t n l g k h j q x zh ch sh r z c s".split(),
    "p pʰ m f t tʰ n l k kʰ x ʨ ʨʰ ɕ ꭧ ꭧʰ ʂ ɻ ʦ ʦʰ s".split(),
    strict=True,
))
FINALS = dict(zip(
    ("a ai an ang ao e ei en eng er o ong ou i ia ian iang iao ie in ing iong iou "
     "u ua uai uan uang uei uen ueng uo ü üan üe ün m n ng").split(),
    ("a* ai* a*n a*ŋ au* ɤ* ei* ə*n ə*ŋ ɚ* wo* ʊ*ŋ ou* i* ja* jɛ*n ja*ŋ jau* je* i*n i*ŋ jʊ*ŋ jou* "
     "u* wa* wai* wa*n wa*ŋ wei* wə*n wə*ŋ wo* y* ɥɛ*n ɥe* y*n m* n* ŋ*").split(),
    strict=True,
))
DIGITS = str.maketrans("0123456789", "零一二三四五六七八九")


def phoneme(syllable):
    tone = ""
    if syllable[-1] in "12345":
        tone = ["", "→", "↗", "↓", "↘", ""][int(syllable[-1])]
        syllable = syllable[:-1]
    full = re.sub("^yu", "ü", syllable.replace("v", "ü"))
    full = re.sub("^yi?", "i", re.sub("^wu?", "u", full))
    full = re.sub("^([jqx])u", r"\1ü", full)
    full = re.sub("iu$", "iou", re.sub("ui$", "uei", re.sub("un$", "uen", full)))
    initial = re.match(r"[zcs]h|[bpmfdtnlgkhjqxrzcs]?", full).group()
    if full in ("m", "n", "ng"):
        initial = ""
    final = full[len(initial):]
    sound = FINALS.get(final, "")
    if final == "i" and initial in ("zh", "ch", "sh", "z", "c", "s", "r"):
        sound = "ɨ*"
    if full == "o":
        sound = "ɔ*"
    return INITIALS.get(initial, "") + sound.replace("*", tone)


class English:
    def __init__(self):
        import espeakng_loader
        self.lib = lib = espeakng_loader.load_library()
        # The Windows eSpeak DLL expects a narrow path. This worker owns its cwd.
        folder = Path(espeakng_loader.get_data_path())
        os.chdir(folder.parent)
        if not lib or lib.espeak_Initialize(2, 0, b"./espeak-ng-data", 0x8000) < 0:
            raise RuntimeError("Kokoro 英文发音库加载失败。")
        if lib.espeak_SetVoiceByName(b"en-us") != 0:
            raise RuntimeError("Kokoro 找不到英文词典。")
        lib.espeak_TextToPhonemes.restype = c.c_char_p
        lib.espeak_TextToPhonemes.argtypes = [c.POINTER(c.c_char_p), c.c_int, c.c_int]

    def say(self, text):
        remaining = c.c_char_p(text.encode())
        parts = []
        while remaining.value:
            part = self.lib.espeak_TextToPhonemes(c.byref(remaining), 1, 2)
            if part is None:
                break
            parts.append(part.decode())
        return " ".join(parts).replace("ʲ", "").replace("r", "ɹ").replace("tʃ", "ʧ").replace("dʒ", "ʤ")


class Kokoro:
    def __init__(self, model, tokenizer):
        import onnxruntime as ort
        opts = ort.SessionOptions()
        opts.intra_op_num_threads = 4
        opts.inter_op_num_threads = 1
        self.session = ort.InferenceSession(str(model), sess_options=opts, providers=["CPUExecutionProvider"])
        self.vocab = json.loads(Path(tokenizer).read_text("utf8"))["model"]["vocab"]
        self.english = None

    def translate(self, text):
        text = unicodedata.normalize("NFKC", text).translate(str.maketrans("。、", ".,"))
        if re.search("[一-鿿]", text):
            text = text.translate(DIGITS)
        parts = []
        for word in re.findall(r"[一-鿿]+|[a-zA-Z0-9]+(?:[ '\-][a-zA-Z0-9]+)*|[!?,.:;…—]", text):
            if "一" <= word[0] <= "鿿":
                items = lazy_pinyin(word, style=Style.TONE3, neutral_tone_with_five=True, tone_sandhi=True)
                parts.append("".join(phoneme(item) for item in items if item))
            elif word[0].isalnum():
                self.english = self.english or English()
                parts.append(self.english.say(word))
            else:
                parts.append(word)
        return re.sub(r"\s+([.,!?;:])", r"\1", " ".join(parts)).strip()

    def generate(self, text, voice, emit):
        sounds = self.translate(text)
        if not sounds:
            raise ValueError("Kokoro 没有找到可以朗读的文字。")
        styles = np.fromfile(voice["path"], dtype="<f4").reshape(-1, 256)
        while sounds:
            cut = min(len(sounds), 350)
            # ONNX 每次调用完成才返回波形，优先在句末送出可播放的音频。
            sentence = re.search(r"[.!?]+(?=\s)", sounds[:cut])
            if sentence:
                cut = sentence.end()
            elif len(sounds) > cut:
                borders = [m.end() for m in re.finditer(r"[.,!?;: ]", sounds[:cut])]
                if borders and borders[-1] > 80:
                    cut = borders[-1]
            ids = [self.vocab[ch] for ch in sounds[:cut] if ch in self.vocab]
            sounds = sounds[cut:].strip()
            if not ids:
                continue
            inputs = {
                "input_ids": np.array([[0, *ids, 0]], dtype=np.int64),
                "style": styles[len(ids) - 1:len(ids)],
                "speed": np.ones(1, dtype=np.float32),
            }
            values = self.session.run(["waveform"], inputs)[0].ravel()
            if not emit(pcm16(values)):
                break

    def close(self):
        self.session = None

