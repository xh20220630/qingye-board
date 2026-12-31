import sys
import threading
import unittest
from contextlib import contextmanager, nullcontext
from pathlib import Path
from queue import Queue
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packages/voice-studio"))

import assistant_asr as asr


class MicrophoneTests(unittest.TestCase):
    def setUp(self):
        self.driver = Mock()
        for name in ("Open", "PrepareHeader", "AddBuffer", "Start", "Stop", "Reset",
                     "UnprepareHeader", "Close"):
            getattr(self.driver, "waveIn" + name).return_value = 0
        self.enterContext(patch.object(asr.ct, "WinDLL", return_value=self.driver, create=True))

    def test_manual_finish_keeps_unread_audio_in_order(self):
        with asr.Microphone() as mic:
            self.assertIsNone(mic.read())
            for i, pcm in enumerate((b"abcd", b"efgh", b"ij")):
                header, data = mic.queue[i]
                data[:len(pcm)] = pcm
                header.recorded = len(pcm)
                header.flags = mic.DONE
            self.assertEqual(mic.read(), b"abcd")
            self.assertEqual(mic.finish(), b"efghij")
        self.driver.waveInStop.assert_called_once()
        self.assertEqual(self.driver.waveInUnprepareHeader.call_count, len(mic.queue))
        self.driver.waveInClose.assert_called_once()

    def test_failed_setup_releases_each_prepared_buffer(self):
        self.driver.waveInAddBuffer.side_effect = [0, 1]
        with self.assertRaisesRegex(asr.VoiceError, "麦克风"):
            with asr.Microphone():
                self.fail("设备初始化失败时不能开始识别")
        self.driver.waveInReset.assert_called_once()
        self.assertEqual(self.driver.waveInUnprepareHeader.call_count, 2)
        self.driver.waveInClose.assert_called_once()


@unittest.skipIf(asr.np is None, "需要青野语音环境中的 NumPy")
class ListeningTests(unittest.TestCase):
    def setUp(self):
        self.control = asr.Control()
        self.recognizer = Mock()
        self.recognizer.is_ready.return_value = False
        self.recognizer.is_endpoint.return_value = False
        self.recognizer.get_result.return_value = "开始"
        self.mic = Mock()
        self.mic.read.return_value = b"\x00\x20" * asr.BLOCK
        self.emit = self.enterContext(patch.object(asr, "emit"))

    def listen(self):
        return asr.listen(self.recognizer, self.control, lambda: nullcontext(self.mic))

    def test_pause_reports_level_even_without_text_changes(self):
        self.mic.read.side_effect = [self.mic.read.return_value] + [bytes(asr.BLOCK * 2)] * 12
        self.assertEqual(self.listen(), "开始")
        events = self.emit.call_args_list
        self.assertEqual(events[0].args, ("ready",))
        self.assertEqual(len(events), 14)
        self.assertGreater(events[1].kwargs["level"], 0)
        self.assertEqual(events[-1].kwargs["level"], 0)

    def test_no_speech_or_limit_never_returns_a_clipped_command(self):
        for text, frames, error in [("", 120, asr.NO_SPEECH), ("开始", 600, asr.TOO_LONG)]:
            self.mic.reset_mock()
            self.recognizer.get_result.return_value = text
            with self.assertRaisesRegex(asr.VoiceError, error):
                self.listen()
            self.assertEqual(self.mic.read.call_count, frames)
            self.recognizer.create_stream.return_value.input_finished.assert_not_called()

    def test_eof_and_cancel_do_not_flush_a_result(self):
        for line in (b"", b"cancel\n", b"finish"):
            with patch.object(asr.os, "read", side_effect=[bytes([ch]) for ch in line] + [b""]):
                self.control.monitor()
            self.assertEqual(self.control.command, "cancel")
            self.assertIsNone(self.listen())
            self.mic.finish.assert_not_called()

    def test_session_waits_without_a_microphone_and_reuses_only_the_model(self):
        control = asr.Control(session=True)
        self.mic.read.return_value = None
        self.mic.finish.return_value = b""
        events = Queue()
        active = False

        @contextmanager
        def microphone():
            nonlocal active
            active = True
            try:
                yield self.mic
            finally:
                active = False

        self.emit.side_effect = lambda kind, **fields: events.put((kind, active))
        self.enterContext(patch.object(asr, "Microphone", microphone))
        load = self.enterContext(patch.object(asr, "load_model", return_value=self.recognizer))
        worker = threading.Thread(target=asr.run, args=("model", control), daemon=True)
        worker.start()
        try:
            for turn in range(2):
                if turn:
                    control.receive(b"finish")
                    self.assertTrue(control.paused)
                    control.receive(b"resume")
                self.assertEqual(events.get(timeout=2), ("ready", True))
                control.receive(b"resume")
                control.receive(b"finish")
                self.assertEqual(events.get(timeout=2), ("final", False))
                self.assertTrue(control.paused)
        finally:
            control.receive(b"cancel")
            worker.join(timeout=2)
        self.assertFalse(worker.is_alive())
        load.assert_called_once()
        self.assertEqual(self.recognizer.create_stream.call_count, 2)
        self.assertTrue(events.empty())

    def test_session_exits_on_error(self):
        control = asr.Control(session=True)
        self.enterContext(patch.object(asr, "load_model", return_value=self.recognizer))
        source = self.enterContext(patch.object(asr, "Microphone", side_effect=asr.VoiceError(asr.MIC_ERROR)))
        asr.run("model", control)
        source.assert_called_once()
        self.emit.assert_called_once_with("error", text=asr.MIC_ERROR)


if __name__ == "__main__":
    unittest.main()
