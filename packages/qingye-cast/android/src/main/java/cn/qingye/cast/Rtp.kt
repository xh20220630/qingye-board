package cn.qingye.cast

import java.io.Closeable
import java.io.IOException
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.DatagramChannel
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.locks.LockSupport
import kotlin.concurrent.thread

internal class Srtp(key: ByteArray, source: Int) : Closeable {
    companion object {
        init {
            System.loadLibrary("cast_srtp")
        }
    }

    private external fun create(key: ByteArray, source: Int): Long

    private external fun protect(handle: Long, packet: ByteArray, size: Int): Int

    private external fun release(handle: Long)

    private var handle =
        create(key, source).also {
            key.fill(0)
            check(it != 0L) { "视频加密初始化失败" }
        }

    fun seal(data: ByteArray, size: Int) =
        protect(handle, data, size).also { check(it > 0) { "视频包加密失败" } }

    override fun close() {
        release(handle)
        handle = 0
    }
}

internal data class VideoMode(val width: Int, val height: Int, val fps: Int, val rate: Int)

internal data class Nal(val buf: ByteArray, val start: Int, val end: Int) {
    val kind
        get() = buf[start].toInt() and 31
}

// Android 厂商编码器可能返回 Annex B、四字节长度前缀，或单独的一条 SPS / PPS。
internal fun splitNal(buf: ByteArray): List<Nal> {
    if (buf.isEmpty()) return emptyList()
    val units = mutableListOf<Nal>()
    fun prefix(i: Int): Int {
        if (i + 2 >= buf.size || buf[i].toInt() != 0 || buf[i + 1].toInt() != 0) return 0
        if (buf[i + 2].toInt() == 1) return 3
        return if (i + 3 < buf.size && buf[i + 2].toInt() == 0 && buf[i + 3].toInt() == 1) 4 else 0
    }
    // 256 到 511 字节的长度前缀也以 00 00 01 开头，此时需要验证完整样本边界。
    val first = prefix(0)
    if (first != 4) {
        var i = 0
        while (i + 4 < buf.size) {
            val n = ByteBuffer.wrap(buf, i, 4).int
            if (n <= 0 || n > buf.size - i - 4 || (buf[i + 4].toInt() and 0x80) != 0) break
            units.add(Nal(buf, i + 4, i + 4 + n))
            i += 4 + n
        }
        if (i == buf.size) return units
        if (first == 0) return listOf(Nal(buf, 0, buf.size))
        units.clear()
    }
    var start = first
    var i = start
    while (i + 2 < buf.size) {
        val n = prefix(i)
        if (n == 0) {
            i++
            continue
        }
        if (start < i) units.add(Nal(buf, start, i))
        i += n
        start = i
    }
    if (start < buf.size) units.add(Nal(buf, start, buf.size))
    return units
}

internal class Packetizer(private val ssrc: Int, private val emit: (ByteArray, Int) -> Unit) {
    private val packet = ByteArray(1600)
    private val header = ByteBuffer.wrap(packet).order(ByteOrder.BIG_ENDIAN)
    private var seq = 0
    private var stamp = 0

    private fun send(type: Int, marker: Boolean, len: Int) {
        header.put(0, 0x80.toByte())
        header.put(1, (type or (if (marker) 128 else 0)).toByte())
        header.putShort(2, (seq++).toShort())
        header.putInt(4, stamp)
        header.putInt(8, ssrc)
        emit(packet, len + 12)
    }

    fun heartbeat() {
        packet[12] = 1
        send(98, false, 1)
    }

    fun frame(mode: VideoMode, timeUs: Long, units: List<Nal>, key: Boolean) {
        stamp = (timeUs * 9 / 100).toInt()
        if (key) {
            header.putShort(12, mode.width.toShort())
            header.putShort(14, mode.height.toShort())
            packet[16] = mode.fps.toByte()
            send(97, false, 5)
        }
        units.forEachIndexed { index, nal ->
            val last = index == units.lastIndex
            if (nal.end - nal.start <= 1150) {
                nal.buf.copyInto(packet, 12, nal.start, nal.end)
                send(96, last, nal.end - nal.start)
            } else {
                var offset = nal.start + 1
                while (offset < nal.end) {
                    val n = minOf(1148, nal.end - offset)
                    val end = offset + n == nal.end
                    packet[12] = ((nal.buf[nal.start].toInt() and 0xe0) or 28).toByte()
                    packet[13] =
                        (nal.kind or
                                (if (offset == nal.start + 1) 128 else 0) or
                                (if (end) 64 else 0))
                            .toByte()
                    nal.buf.copyInto(packet, 14, offset, offset + n)
                    send(96, last && end, n + 2)
                    offset += n
                }
            }
        }
    }
}

// 每个组最多 10 个包，在帧尾提前封组。校验与遥测拥有独立的线序号，不会制造视频序号空洞。
internal class RepairPackets(private val ssrc: Int, private val emit: (ByteArray, Int) -> Unit) {
    private val wire = ByteArray(1600)
    private val header = ByteBuffer.wrap(wire)
    private val parity = ByteArray(1200)
    private var wireSeq = 0
    private var group = 0
    private var base = 0
    private var longest = 0
    private var lengthXor = 0
    private var stamp = 0

    private fun send(type: Int, size: Int) {
        header.put(0, 0x80.toByte())
        header.put(1, type.toByte())
        header.putShort(2, (wireSeq++).toShort())
        header.putInt(4, stamp)
        header.putInt(8, ssrc)
        emit(wire, size)
    }

    fun add(data: ByteArray, size: Int) {
        if (group == 0) base = ((data[2].toInt() and 255) shl 8) or (data[3].toInt() and 255)
        stamp =
            (data[4].toInt() shl 24) or
                ((data[5].toInt() and 255) shl 16) or
                ((data[6].toInt() and 255) shl 8) or
                (data[7].toInt() and 255)
        for (i in 0 until size) parity[i] = (parity[i].toInt() xor data[i].toInt()).toByte()
        longest = maxOf(longest, size)
        lengthXor = lengthXor xor size
        wire[12] = (group++).toByte()
        data.copyInto(wire, 13, 0, size)
        send(100, 13 + size)
        if (group == 10 || data[1].toInt() < 0 || data[1].toInt() == 98) {
            header.putShort(12, base.toShort())
            wire[14] = group.toByte()
            header.putShort(15, lengthXor.toShort())
            parity.copyInto(wire, 17, 0, longest)
            send(101, 17 + longest)
            parity.fill(0, 0, longest)
            longest = 0
            group = 0
            lengthXor = 0
        }
    }

    fun telemetry(screen: Int, capture: Int, encoded: Int, rate: Int) {
        wire[12] = screen.coerceIn(0, 255).toByte()
        wire[13] = capture.coerceIn(0, 255).toByte()
        wire[14] = encoded.coerceIn(0, 255).toByte()
        header.putInt(15, rate)
        send(102, 19)
    }
}

// 每次只放行一小批包，避免大帧瞬间填满无线队列。迟到后丢弃时间债，禁止补发式突发。
internal class Pacer {
    private var due = 0L
    private var bytes = 0

    fun delay(now: Long, size: Int, rate: Int): Long {
        bytes += size
        if (bytes < 10_000) return 0
        val wait = (due - now).coerceIn(0L, 4_000_000L)
        val wireRate = maxOf(20_000_000, rate + rate / 2)
        due = now + wait + bytes * 8_000_000_000L / wireRate
        bytes = 0
        return wait
    }
}

internal data class Sample(
    val mode: VideoMode,
    val timeUs: Long,
    val units: List<Nal>,
    val key: Boolean,
)

internal class SendQueue {
    private val frames = ArrayBlockingQueue<Sample>(3)
    private var resync = false
    val congested = AtomicBoolean()
    val requestKey = AtomicBoolean()

    // 单生产者。发生溢出时不发送缺少参考帧的 P 帧，等下一个独立帧再恢复。
    fun offer(frame: Sample) {
        if (frame.key) {
            if (resync || frames.remainingCapacity() == 0) frames.clear()
            resync = false
            requestKey.set(false)
        } else if (resync) {
            requestKey.set(true)
            return
        }
        if (!frames.offer(frame)) {
            resync = true
            requestKey.set(true)
            congested.set(true)
        }
    }

    fun poll(timeout: Long) = frames.poll(timeout, TimeUnit.MILLISECONDS)
}

internal class RetryCache {
    private class Slot {
        val bytes = ByteArray(1600)
        var seq = -1
        var length = 0
        var sent = 0L
    }

    private val slots = Array(256) { Slot() }
    private var start = 0L
    private var left = 12

    fun keep(seq: Int, bytes: ByteArray, length: Int, now: Long) {
        val slot = slots[seq and 255]
        synchronized(slot) {
            bytes.copyInto(slot.bytes, endIndex = length)
            slot.seq = seq
            slot.length = length
            slot.sent = now
        }
    }

    // 只在反馈线程读取。原样补发一次密文，超过播放期限的包不再占用带宽。
    fun take(seq: Int, now: Long, dest: ByteBuffer): Boolean {
        if (now - start >= 20_000_000L) {
            start = now
            left = 12
        }
        if (left == 0) return false
        val slot = slots[seq and 255]
        synchronized(slot) {
            if (slot.seq != seq || now - slot.sent !in 0L..40_000_000L) return false
            dest.clear()
            dest.put(slot.bytes, 0, slot.length)
            dest.flip()
            slot.seq = -1
            left--
        }
        return true
    }
}

internal class Sender(ip: String, port: Int, key: ByteArray, source: Int, val modern: Boolean) :
    Closeable {
    private val address = InetSocketAddress(ip, port)
    private val socket =
        DatagramChannel.open().apply {
            configureBlocking(false)
            socket().sendBufferSize = 256 * 1024
        }
    private val crypto = Srtp(key, source)
    private val queue = SendQueue()
    private val pacer = Pacer()
    private val packet = ByteBuffer.allocateDirect(1600)
    private val retryPacket = ByteBuffer.allocateDirect(1600)
    @Volatile private var retries: RetryCache? = null
    @Volatile private var rate = 0
    @Volatile private var failure: Exception? = null
    @Volatile private var metrics: IntArray? = null
    @Volatile private var closing = false
    private var failedAt = 0L

    fun setRate(value: Int) {
        rate = value
    }

    fun enableRetries() {
        if (modern) retries = RetryCache()
    }

    fun resend(first: Int, mask: Int) {
        val cache = retries ?: return
        var flags = (mask shl 1) or 1
        var seq = first
        while (flags != 0 && !closing) {
            if (flags and 1 != 0 && cache.take(seq, System.nanoTime(), retryPacket)) {
                try {
                    socket.send(retryPacket, address)
                } catch (_: IOException) {
                    return
                }
            }
            seq = (seq + 1) and 65535
            flags = flags ushr 1
        }
    }

    private fun transmit(data: ByteArray, count: Int) {
        if (closing) throw InterruptedException()
        val cache = if (data[1].toInt() == 100) retries else null
        val inner = if (cache == null) 0 else
            ((data[15].toInt() and 255) shl 8) or (data[16].toInt() and 255)
        val n = crypto.seal(data, count)
        val wait = pacer.delay(System.nanoTime(), n, rate)
        if (wait > 0) LockSupport.parkNanos(wait)
        cache?.keep(inner, data, n, System.nanoTime())
        packet.clear()
        packet.put(data, 0, n)
        packet.flip()
        try {
            if (socket.send(packet, address) == n) {
                failedAt = 0
                return
            }
        } catch (_: IOException) {
            if (closing) return
        }
        // 单包发送失败留给校验包修复，持续失败时交给会话层恢复。
        queue.congested.set(true)
        val now = System.nanoTime()
        if (failedAt == 0L) failedAt = now
        if (now - failedAt >= 1_000_000_000L) throw IOException("无线网络暂时无法发送视频")
    }

    private val repair = if (modern) RepairPackets(source, ::transmit) else null
    private val packets =
        Packetizer(source) { data, count ->
            if (repair != null) repair.add(data, count) else transmit(data, count)
        }

    private val writer =
        thread(name = "qingye-media") {
            try {
                var lastMetrics: IntArray? = null
                while (!closing) {
                    val frame = queue.poll(600)
                    if (frame == null) packets.heartbeat()
                    else packets.frame(frame.mode, frame.timeUs, frame.units, frame.key)
                    val sample = metrics
                    if (sample != null && sample !== lastMetrics) {
                        repair?.telemetry(sample[0], sample[1], sample[2], sample[3])
                        lastMetrics = sample
                    }
                }
            } catch (e: Exception) {
                if (!closing) failure = e
            } finally {
                crypto.close()
                socket.close()
            }
        }

    fun check() {
        failure?.let { throw it }
    }

    fun needsKey() = queue.requestKey.getAndSet(false)

    fun congested() = queue.congested.getAndSet(false)

    fun telemetry(screen: Int, capture: Int, encoded: Int, rate: Int) {
        this.rate = rate
        metrics = intArrayOf(screen, capture, encoded, rate)
    }

    fun send(mode: VideoMode, timeUs: Long, units: List<Nal>, key: Boolean) {
        if (rate == 0) rate = mode.rate
        queue.offer(Sample(mode, timeUs, units, key))
    }

    override fun close() {
        closing = true
        writer.interrupt()
        writer.join(400)
    }
}
