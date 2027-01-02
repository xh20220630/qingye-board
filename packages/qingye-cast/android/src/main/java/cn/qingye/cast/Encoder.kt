package cn.qingye.cast

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Bundle
import android.view.Surface
import java.io.Closeable
import java.nio.ByteBuffer
import kotlin.math.*

private const val MIME = "video/avc"

private fun hardware(info: MediaCodecInfo): Boolean =
    if (Build.VERSION.SDK_INT >= 29) info.isHardwareAccelerated
    else !info.name.startsWith("OMX.google.") && !info.name.startsWith("c2.android.")

// 被限频的请求必须等到真正出现 IDR 才能撤销，避免一次丢帧一直等到下个 GOP。
internal class SyncRequest {
    private var pending = false
    private var next = 0L
    private var interval = 80L
    private var lastKey = -1000L
    private var cooldown = 60L

    fun request() {
        pending = true
    }

    fun received(now: Long) {
        pending = false
        // 连续的 PLI 和本机溢出可能同时请求关键帧，限制大 IDR 自身造成的二次拥塞。
        cooldown = if (now - lastKey < 320) min(240L, cooldown * 2) else 60L
        lastKey = now
        next = now + cooldown
        interval = max(80L, cooldown)
    }

    fun due(now: Long): Boolean {
        if (!pending || now < next) return false
        next = now + interval
        interval = min(240L, interval * 2)
        return true
    }
}

internal class Encoder
private constructor(val mode: VideoMode, private val codec: MediaCodec, val surface: Surface) :
    Closeable {
    companion object {
        fun open(w: Int, h: Int, q: Quality, level: Int, modern: Boolean, maxFps: Int): Encoder {
            val encoders =
                MediaCodecList(MediaCodecList.REGULAR_CODECS)
                    .codecInfos
                    .filter {
                        it.isEncoder && it.supportedTypes.any { type -> type.equals(MIME, true) }
                    }
                    .sortedByDescending(::hardware)
            val tried = mutableSetOf<String>()
            for (candidate in modes(q, level, modern, maxFps)) for (info in encoders) {
                val fps = candidate.fps
                if (!hardware(info) && (fps > 30 || candidate.edge > 1920)) continue
                val caps = runCatching { info.getCapabilitiesForType(MIME) }.getOrNull() ?: continue
                val vc = caps.videoCapabilities ?: continue
                if (MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface !in caps.colorFormats)
                    continue
                val (width, height) =
                    candidate.dimensions(w, h, vc.widthAlignment, vc.heightAlignment)
                if (!tried.add("${info.name}/$width/$height/$fps")) continue
                if (
                    min(width, height) < 64 ||
                        !vc.areSizeAndRateSupported(width, height, fps.toDouble())
                )
                    continue
                val rate = vc.bitrateRange.clamp(targetRate(width, height, fps, q))
                for (tuned in listOf(true, false)) {
                    val format =
                        MediaFormat.createVideoFormat(MIME, width, height).apply {
                            setInteger(
                                MediaFormat.KEY_COLOR_FORMAT,
                                MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface,
                            )
                            setInteger(MediaFormat.KEY_BIT_RATE, rate)
                            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2)
                            if (Build.VERSION.SDK_INT >= 29) {
                                setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                                if (fps < 120)
                                    setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, fps.toFloat())
                            }
                            // 静帧由独立心跳保活，避免编码器复制上一帧计入实际帧率。
                            if (!modern) setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 500_000L)
                            if (tuned) {
                                setInteger(MediaFormat.KEY_PRIORITY, 0)
                                setInteger(MediaFormat.KEY_LATENCY, 0)
                                setInteger(
                                    MediaFormat.KEY_COLOR_STANDARD,
                                    MediaFormat.COLOR_STANDARD_BT709,
                                )
                                setInteger(
                                    MediaFormat.KEY_COLOR_RANGE,
                                    MediaFormat.COLOR_RANGE_LIMITED,
                                )
                                setInteger(
                                    MediaFormat.KEY_COLOR_TRANSFER,
                                    MediaFormat.COLOR_TRANSFER_SDR_VIDEO,
                                )
                                if (
                                    caps.profileLevels.any {
                                        it.profile ==
                                            MediaCodecInfo.CodecProfileLevel.AVCProfileHigh
                                    }
                                )
                                    setInteger(
                                        MediaFormat.KEY_PROFILE,
                                        MediaCodecInfo.CodecProfileLevel.AVCProfileHigh,
                                    )
                                setInteger(MediaFormat.KEY_OPERATING_RATE, fps)
                                if (
                                    caps.encoderCapabilities?.isBitrateModeSupported(
                                        MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR
                                    ) == true
                                )
                                    setInteger(
                                        MediaFormat.KEY_BITRATE_MODE,
                                        MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR,
                                    )
                            }
                        }
                    val codec =
                        runCatching { MediaCodec.createByCodecName(info.name) }.getOrNull() ?: break
                    var surface: Surface? = null
                    try {
                        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                        surface = codec.createInputSurface()
                        codec.start()
                        return Encoder(VideoMode(width, height, fps, rate), codec, surface)
                    } catch (_: Exception) {
                        surface?.release()
                        codec.release()
                    }
                }
            }
            error("找不到可用的 H.264 屏幕编码器，请选择省电档重试")
        }
    }

    private val info = MediaCodec.BufferInfo()
    private var sps: Nal? = null
    private var pps: Nal? = null
    private val sync = SyncRequest()
    var rate = mode.rate
        private set

    private fun bytes(buf: ByteBuffer) = ByteArray(buf.remaining()).also { buf.get(it) }

    private fun learn(units: List<Nal>) {
        for (nal in units) if (nal.kind == 7 || nal.kind == 8) {
            val copy = nal.buf.copyOfRange(nal.start, nal.end)
            val value = Nal(copy, 0, copy.size)
            if (nal.kind == 7) sps = value else pps = value
        }
    }

    fun keyframe() = sync.request()

    private fun requestSyncIfDue() {
        if (!sync.due(android.os.SystemClock.elapsedRealtime())) return
        runCatching {
            codec.setParameters(
                Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }
            )
        }
    }

    fun bitrate(request: Int) {
        val next = request.coerceIn(min(mode.rate, 3000000), mode.rate)
        if (next != rate)
            runCatching {
                codec.setParameters(
                    Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, next) }
                )
                rate = next
            }
    }

    fun step(sender: Sender): Boolean {
        requestSyncIfDue()
        val slot = codec.dequeueOutputBuffer(info, 6000)
        if (slot == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
            val fmt = codec.outputFormat
            for (key in listOf("csd-0", "csd-1")) fmt.getByteBuffer(key)?.let {
                learn(splitNal(bytes(it.duplicate())))
            }
            return false
        }
        if (slot < 0) return false
        val buf =
            try {
                val buffer = codec.getOutputBuffer(slot) ?: return false
                buffer.position(info.offset)
                buffer.limit(info.offset + info.size)
                bytes(buffer)
            } finally {
                codec.releaseOutputBuffer(slot, false)
            }
        val units = splitNal(buf)
        learn(units)
        if (units.none { it.kind in 1..5 }) return false
        val key = units.any { it.kind == 5 }
        if (key) sync.received(android.os.SystemClock.elapsedRealtime())
        val payload =
            if (key) listOfNotNull(sps, pps) + units.filterNot { it.kind == 7 || it.kind == 8 }
            else units
        sender.send(mode, info.presentationTimeUs, payload, key)
        return true
    }

    override fun close() {
        runCatching { codec.stop() }
        codec.release()
        surface.release()
    }
}
