package cn.qingye.cast

import java.io.Closeable
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.nio.ByteBuffer
import java.nio.ByteOrder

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

internal class Sender(ip: String, port: Int, key: ByteArray, source: Int, val modern: Boolean) :
    Closeable {
    private val crypto = Srtp(key, source)
    private val socket = DatagramSocket()
    private val datagram = DatagramPacket(ByteArray(0), 0, InetAddress.getByName(ip), port)
    private var lastSend = 0L

    private fun transmit(data: ByteArray, count: Int) {
        val n = crypto.seal(data, count)
        datagram.setData(data, 0, n)
        socket.send(datagram)
    }

    private val repair = if (modern) RepairPackets(source, ::transmit) else null
    private val packets =
        Packetizer(source) { data, count ->
            if (repair != null) repair.add(data, count) else transmit(data, count)
        }

    init {
        socket.sendBufferSize = 1024 * 1024
    }

    fun keepAlive() {
        val now = android.os.SystemClock.elapsedRealtime()
        if (now - lastSend > 800) {
            packets.heartbeat()
            lastSend = now
        }
    }

    fun telemetry(screen: Int, capture: Int, encoded: Int, rate: Int) =
        repair?.telemetry(screen, capture, encoded, rate)

    fun send(mode: VideoMode, timeUs: Long, units: List<Nal>, key: Boolean) {
        packets.frame(mode, timeUs, units, key)
        lastSend = android.os.SystemClock.elapsedRealtime()
    }

    override fun close() {
        socket.close()
        crypto.close()
    }
}
