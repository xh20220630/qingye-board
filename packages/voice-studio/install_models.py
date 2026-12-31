"""Install the two official sherpa-onnx exports without extracting archive paths."""
import hashlib
import io
import tarfile
import urllib.request
from pathlib import Path
import os
import sys
import tempfile

BASE = "https://github.com/k2-fsa/sherpa-onnx/releases/download/"
SEGMENT = "speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2"
EMBED = "speaker-recongition-models/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx"
SEGMENT_SHA = "220ad67ca923bef2fa91f2390c786097bf305bceb5e261d4af67b38e938e1079"
ARCHIVE_SHA = "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488"
EMBED_SHA = "f1ee61be04000b50392a63442e5dd9feaea7e81dddd494d3647cf1c3d88a1498"


def download(name, digest, local):
    if local:
        data = (local / Path(name).name).read_bytes()
    else:
        with urllib.request.urlopen(BASE + name + "?download=1", timeout=90) as response:
            data = response.read(50_000_000)
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"模型校验未通过，请重新下载 {name}")
    return data


def install(directory, local=None):
    directory.mkdir(parents=True, exist_ok=True)
    for filename, digest in (("segmentation.onnx", SEGMENT_SHA), ("embedding.onnx", EMBED_SHA)):
        path = directory / filename
        if path.is_file() and hashlib.sha256(path.read_bytes()).hexdigest() == digest:
            continue
        if digest == SEGMENT_SHA:
            archive = download(SEGMENT, ARCHIVE_SHA, local)
            with tarfile.open(fileobj=io.BytesIO(archive), mode="r:bz2") as tar:
                folder = "sherpa-onnx-pyannote-segmentation-3-0/"
                data = tar.extractfile(folder + "model.onnx").read()
                (directory / "segmentation.LICENSE").write_bytes(tar.extractfile(folder + "LICENSE").read())
        else:
            data = download(EMBED, EMBED_SHA, local)
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"模型校验未通过 {filename}")
        with tempfile.NamedTemporaryFile(dir=directory, delete=False) as file:
            file.write(data)
        Path(file.name).replace(path)
        print("已安装", path)


if __name__ == "__main__":
    install(Path(os.environ["LOCALAPPDATA"]) / "GXboard/voice-runtime/models",
            Path(sys.argv[1]) if len(sys.argv) > 1 else None)
