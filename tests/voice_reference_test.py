import os
import sys
import tempfile
import threading
import unittest
from contextlib import nullcontext
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

try:
    import numpy as np
except ImportError:
    raise unittest.SkipTest("需要语音工作室的 NumPy 环境")

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packages/voice-studio"))
import media
import reference_asr as ref


def pcm(seconds, value=0):
    return np.full(round(seconds * media.RATE), value, dtype="<i2").tobytes()


class Stream:
    def __init__(self):
        self.length = 0
        self.finished = False

    def accept_waveform(self, rate, samples):
        assert rate == media.RATE
        if len(samples) != rate:  # 排除用于冲刷流式编码器的尾部静音。
            self.length += len(samples)

    def input_finished(self):
        self.finished = True


class Model:
    def __init__(self):
        self.streams = []

    def create_stream(self):
        self.streams.append(Stream())
        return self.streams[-1]

    def is_ready(self, stream):
        return False

    def get_result(self, stream):
        return f"第{len(self.streams)}句"

    def get_result_all(self, stream):
        return SimpleNamespace(ys_probs=[-0.15], tokens=[], timestamps=[])


class ReferenceTests(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.path = self.folder / "录音.wav"
        self.model = Model()
        self.cancel = threading.Event()
        self.load = self.enterContext(patch.object(ref.assistant_asr, "load_model", return_value=self.model))
        self.directory = self.enterContext(patch.object(ref, "_model_dir", return_value=self.folder))

    def transcribe(self, data, start=0, duration=media.MAX_SECONDS):
        self.path.write_bytes(media.wav_bytes(data))
        return ref.transcribe(self.path, start, duration, self.cancel)

    def test_offset_full_transcript_and_clean_aligned_sample(self):
        selection = pcm(1) + pcm(10, 32767) + pcm(48) + pcm(6, 6000) + pcm(1) + pcm(6, 5000) + pcm(1)
        result = self.transcribe(pcm(4, 4000) + selection + pcm(5, 4000), 4, 73)
        self.assertEqual(result["text"], "第1句\n第2句\n第3句")
        self.assertEqual(result["sample"], {"text": "第2句\n第3句", "start": 62.8, "duration": 13.4})
        self.load.assert_called_once()

    def test_no_silence_resets_streams_without_dropping_audio(self):
        result = self.transcribe(pcm(67.125, 4000))
        streams = self.model.streams
        self.assertGreater(len(streams), 3)
        self.assertTrue(all(s.finished and s.length <= 20 * media.RATE for s in streams))
        self.assertEqual(sum(s.length for s in streams), round(67.125 * media.RATE))
        self.assertEqual(result["text"], "".join(f"第{i + 1}句" for i in range(len(streams))))
        self.assertLessEqual(result["sample"]["duration"], 45)

    def test_forced_cut_uses_sentence_time_and_local_audio_minimum(self):
        first = 7 * media.RATE
        phrase = ref.Phrase(first, first + 12 * media.RATE, "第一句。第二句", 0.9, True, False)
        result = SimpleNamespace(tokens=[" 。"], timestamps=[5.34])
        levels = np.full(600, 0.04)
        levels[244] = 0.0001
        parts = ref._sentences(phrase, result, levels, 0.04)
        self.assertEqual([p.text for p in parts], ["第一句。", "第二句"])
        self.assertEqual(parts[0].end, first + 245 * ref.FRAME)
        self.assertEqual(parts[0].end, parts[1].first)
        self.assertTrue(parts[0].clean_end and parts[1].clean_start)

    def test_two_hour_recording_reads_bounded_blocks_and_retains_the_end(self):
        class Recording:
            def getframerate(self): return media.RATE
            def getnchannels(self): return 1
            def getsampwidth(self): return 2
            def getnframes(self): return 7200 * media.RATE
            def setpos(self, pos): self.pos = pos

            def readframes(self, count):
                assert count <= media.RATE
                self.pos += count
                return pcm(1, 5000 if self.pos == self.getnframes() else 0)

        with patch.object(ref.wave, "open", return_value=nullcontext(Recording())):
            result = ref.transcribe(self.path, 0, 7200, self.cancel)
        self.assertEqual(result["text"], "第1句")
        self.assertEqual(result["sample"]["start"], 7198.8)
        self.assertEqual(result["sample"]["duration"], 1.2)

    def test_cancellation_interrupts_current_phrase(self):
        def interrupt(stream):
            self.cancel.set()
            return False

        self.model.is_ready = interrupt
        with self.assertRaisesRegex(RuntimeError, "已取消"):
            self.transcribe(pcm(15, 4000))
        self.assertFalse(self.model.streams[0].finished)
        self.assertEqual(self.model.streams[0].length, media.RATE // 2)

    def test_invalid_selection_silence_and_missing_transcript(self):
        for start, duration in [(5, 1), (-1, 1), (0, float("nan")), (0, 0), (0, 7201)]:
            with self.assertRaises(ValueError):
                self.transcribe(pcm(1), start, duration)
        with self.assertRaisesRegex(ValueError, "人声"):
            self.transcribe(pcm(3))
        self.load.assert_not_called()
        self.model.get_result = lambda stream: "。"
        with self.assertRaisesRegex(ValueError, "人声"):
            self.transcribe(pcm(1, 4000))
        self.load.side_effect = RuntimeError("private path")
        with self.assertRaisesRegex(RuntimeError, "模型加载失败"):
            self.transcribe(pcm(1, 4000))


class ModelLookupTests(unittest.TestCase):
    def test_precedence_and_incomplete_directories(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            preferred, runtime = root / "model", root / "runtime"
            env = {"LOCALAPPDATA": temp, "QINGYE_ASR_MODEL_DIR": str(preferred),
                   "QINGYE_VOICE_RUNTIME": str(runtime)}
            with patch.dict(os.environ, env):
                with self.assertRaisesRegex(RuntimeError, "未找到 X-ASR.*QINGYE_ASR_MODEL_DIR"):
                    ref._model_dir()
                for folder in (root / "Programs/Apellea/Hearing", runtime / "models/assistant-asr", preferred):
                    folder.mkdir(parents=True)
                    for name in ref.MODEL_FILES:
                        (folder / name).write_bytes(b"x")
                    self.assertEqual(ref._model_dir(), folder)
                (preferred / "tokens.txt").write_bytes(b"")
                self.assertEqual(ref._model_dir(), runtime / "models/assistant-asr")


if __name__ == "__main__":
    unittest.main()
