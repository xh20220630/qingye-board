import ctypes as c
import os
from pathlib import Path

import numpy as np

from media import RATE, read_reference

Floats = c.POINTER(c.c_float)
AudioCallback = c.CFUNCTYPE(c.c_int, Floats, c.c_int, c.c_void_p)


class Request(c.Structure):
    # Field order and widths are the C ABI in include/breeze/breeze.h v0.1.7.
    _fields_ = [
        ("text", c.c_char_p), ("instruction", c.c_char_p),
        ("ref_text", c.c_char_p), ("ref_audio", Floats), ("ref_audio_len", c.c_int),
        ("cfg_scale", c.c_float), ("seed", c.c_int), ("max_new_tokens", c.c_int),
        ("split_chars", c.c_int), ("temperature", c.c_float), ("top_k", c.c_int),
        ("top_p", c.c_float), ("repetition_penalty", c.c_float),
    ]


def pcm16(samples):
    if not np.isfinite(samples).all():
        raise RuntimeError("模型产生了无效音频，请换一段文字或录音。")
    return np.clip(samples * 32767, -32768, 32767).astype("<i2").tobytes()


class Breeze:
    def __init__(self, library, model, gpu=True):
        os.environ.setdefault("BREEZE_TE_CPU", "1")
        self.lib = lib = c.CDLL(str(Path(library).resolve()))
        lib.breeze_init.argtypes = (c.c_char_p, c.c_int)
        lib.breeze_init.restype = c.c_void_p
        lib.breeze_free.argtypes = (c.c_void_p,)
        lib.breeze_free.restype = None
        lib.breeze_last_error.restype = c.c_char_p
        lib.breeze_sample_rate.argtypes = (c.c_void_p,)
        lib.breeze_generate.argtypes = (c.c_void_p, c.POINTER(Request), AudioCallback, c.c_void_p)
        lib.breeze_generate.restype = c.c_int
        self.ctx = lib.breeze_init(str(model).encode(), int(gpu))
        if not self.ctx:
            raise RuntimeError(self.error("无法加载 Breeze，请检查模型和可用显存。"))
        if lib.breeze_sample_rate(self.ctx) != RATE:
            raise RuntimeError("该 Breeze 模型的采样率与 24 kHz 接口不兼容。")

    def error(self, default):
        return (self.lib.breeze_last_error() or default.encode()).decode(errors="replace")

    def generate(self, text, voice, emit):
        reference = voice.get("sample") or voice
        samples = read_reference(voice["path"], reference["start"], reference["duration"], reference.get("spans"))
        req = Request(text=text.encode(), ref_text=reference["text"].encode(),
                      ref_audio=samples.ctypes.data_as(Floats), ref_audio_len=samples.size,
                      cfg_scale=1, seed=42, split_chars=140)
        failures = []
        stopped = False

        @AudioCallback
        def stream(ptr, count, _):
            nonlocal stopped
            if count <= 0:
                return 0
            try:
                chunk = pcm16(np.ctypeslib.as_array(ptr, (count,)))
                stopped = not emit(chunk)
            except Exception as e:
                # ctypes cannot propagate exceptions through a C callback.
                failures.append(e)
                stopped = True
            return int(stopped)

        status = self.lib.breeze_generate(self.ctx, c.byref(req), stream, None)
        if failures:
            raise failures[0]
        if status and not stopped:
            raise RuntimeError(self.error("Breeze 未能生成语音，请检查录音原文。"))

    def close(self):
        if self.ctx:
            self.lib.breeze_free(self.ctx)
            self.ctx = None
