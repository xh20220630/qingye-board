"""在同一通话中复用本机音色模型。每行请求对应一次完整的朗读。"""
import json
import os
import sys
from concurrent.futures import ThreadPoolExecutor

from catalog import Catalog
from media import MAX_OUTPUT_BYTES, wav_bytes
from speech import load_model, valid_text


def play(wav):
    import winsound
    winsound.PlaySound(wav, winsound.SND_MEMORY | winsound.SND_NODEFAULT)


class Reader:
    def __init__(self):
        self.model = self.engine = None

    def close(self):
        if self.engine is not None:
            self.engine.close()
            self.model = self.engine = None

    def speak(self, text, sink=play):
        text = valid_text(text)
        catalog = Catalog()
        selected = catalog.assistant_selection()
        if not selected:
            raise ValueError("回复音色已更改，请重新朗读。")
        model, voice = selected
        identity = (model["model"], catalog.device)
        if self.model != identity:
            self.close()
            self.engine, _ = load_model(model, catalog.device)
            self.model = identity
        total = 0
        previous = None
        # 生成下一段时播放上一段。最后一段离开设备后才能通知界面恢复收音。
        with ThreadPoolExecutor(max_workers=1) as player:
            def emit(pcm):
                nonlocal total, previous
                if pcm:
                    total += len(pcm)
                    if total > MAX_OUTPUT_BYTES:
                        raise ValueError("音频过长。")
                    if previous is not None:
                        previous.result()
                    previous = player.submit(sink, wav_bytes(pcm))
                return True

            self.engine.generate(text, voice, emit)
            if previous is None:
                raise ValueError("没有生成可播放的声音。")
            previous.result()


def serve(requests, replies, sink=play):
    reader = Reader()
    try:
        for line in requests:
            try:
                data = json.loads(line)
                if data.get("action") != "speak":
                    break
                reader.speak(data["text"], sink)
            except Exception:
                # 引擎异常可能附带路径、录音原文或请求内容。
                error = "工作室朗读失败，请检查回复音色、模型和播放设备，或改用系统语音。"
                replies.write(json.dumps({"type": "error", "text": error}) + "\n")
                replies.flush()
                break
            replies.write('{"type":"spoken"}\n')
            replies.flush()
    finally:
        reader.close()


def main(args):
    if args == ["--voices"]:
        catalog = Catalog()
        engines = {model["engine"] for model in catalog.models.values()}
        voices = [{key: voice[key] for key in ("id", "name", "engine", "source")}
                  for voice in catalog.voices.values() if voice["engine"] in engines]
        print(json.dumps(voices, ensure_ascii=False))
    elif len(args) == 2 and args[0] == "--select":
        Catalog().select_assistant(args[1] or None)
    elif args:
        raise SystemExit(2)
    else:
        # 原生推理库也可能写标准输出，独立管道只传递协议事件。
        with os.fdopen(os.dup(sys.stdout.fileno()), "w", encoding="utf8") as output:
            os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
            serve(sys.stdin, output)


if __name__ == "__main__":
    main(sys.argv[1:])
