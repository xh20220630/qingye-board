"""Run native diarization in a disposable process so cancellation also stops inference."""
import json
import sys
import wave
from pathlib import Path


def diarize(path, models, count):
    import numpy as np
    import sherpa_onnx as sherpa

    config = sherpa.OfflineSpeakerDiarizationConfig(
        segmentation=sherpa.OfflineSpeakerSegmentationModelConfig(
            pyannote=sherpa.OfflineSpeakerSegmentationPyannoteModelConfig(
                model=str(models / "segmentation.onnx"), window_shift_ratio=0.1),
            num_threads=2),
        embedding=sherpa.SpeakerEmbeddingExtractorConfig(
            model=str(models / "embedding.onnx"), num_threads=2),
        clustering=sherpa.FastClusteringConfig(num_clusters=count or -1, threshold=0.5),
        min_duration_on=0.25, min_duration_off=0.35)
    if not config.validate():
        raise ValueError("分人模型配置无效。")
    engine = sherpa.OfflineSpeakerDiarization(config)
    with wave.open(str(path), "rb") as audio:
        if (audio.getframerate(), audio.getnchannels(), audio.getsampwidth()) != (engine.sample_rate, 1, 2):
            raise ValueError("分人输入格式无效。")
        samples = np.frombuffer(audio.readframes(audio.getnframes()), dtype="<i2").astype(np.float32)
    samples /= 32768
    result = engine.process(samples).sort_by_start_time()
    return [[s.speaker, s.start, s.end] for s in result]


if __name__ == "__main__":
    print(json.dumps(diarize(sys.argv[1], Path(sys.argv[2]), int(sys.argv[3])), allow_nan=False))
