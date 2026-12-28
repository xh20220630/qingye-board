package cn.qingye.cast

import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test

class PacketizerTest {
    @Test
    fun annexBAndLengthPrefixedSamples() {
        val a = splitNal(byteArrayOf(0, 0, 0, 1, 103, 10, 0, 0, 1, 104, 20))
        val b = splitNal(byteArrayOf(0, 0, 0, 2, 103, 10, 0, 0, 0, 2, 104, 20))
        assertEquals(listOf(7, 8), a.map { it.kind })
        assertEquals(a.map { it.kind }, b.map { it.kind })
        val sample = ByteArray(304)
        ByteBuffer.wrap(sample).putInt(300).put(101)
        assertEquals(5, splitNal(sample).single().kind)
        assertEquals(5, splitNal(byteArrayOf(0, 0, 1, 101, 70)).single().kind)
        assertTrue(splitNal(byteArrayOf()).isEmpty())
    }

    @Test
    fun fragmentedKeyframeAndSequenceWrap() {
        val packets = mutableListOf<ByteArray>()
        val sender = Packetizer(1234) { b, n -> packets.add(b.copyOf(n)) }
        val data = ByteArray(2631) { (it % 191).toByte() }.apply { this[0] = 101 }
        sender.frame(
            VideoMode(864, 1920, 120, 20000000),
            1_000_000,
            listOf(Nal(data, 0, data.size)),
            true,
        )
        assertEquals(4, packets.size)
        val header = ByteBuffer.wrap(packets[0])
        assertEquals(97, header.get(1).toInt())
        assertEquals(90000, header.getInt(4))
        assertEquals(1234, header.getInt(8))
        assertEquals(864, header.getShort(12).toInt())
        assertEquals(1920, header.getShort(14).toInt())
        assertEquals(120, header.get(16).toInt())
        assertEquals(0x85, packets[1][13].toInt() and 255)
        assertEquals(0x45, packets.last()[13].toInt() and 255)
        assertEquals(224, packets.last()[1].toInt() and 255)
        val joined =
            packets.drop(1).fold(byteArrayOf(101)) { r, p -> r + p.copyOfRange(14, p.size) }
        assertArrayEquals(data, joined)
        var last = 0
        val stream =
            Packetizer(77) { b, _ -> last = ByteBuffer.wrap(b).getShort(2).toInt() and 65535 }
        repeat(65537) { stream.heartbeat() }
        assertEquals(0, last)
    }
}
