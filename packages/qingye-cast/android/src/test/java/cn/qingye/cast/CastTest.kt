package cn.qingye.cast

import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test

class CastTest {
    @Test
    fun modesPreserveScreenAndHighRefresh() {
        val four = modes(Quality.UHD, 0, true).first()
        assertEquals(3840 to 2160, four.dimensions(3840, 2160, 2, 2))
        assertEquals(2160 to 3840, four.dimensions(2160, 3840, 2, 2))
        assertEquals(2780 to 1264, four.dimensions(2780, 1264, 2, 2))
        val qhd = modes(Quality.QHD, 0, true).first()
        assertEquals(2560 to 1440, qhd.dimensions(3840, 2160, 2, 2))
        assertEquals(3168 to 1440, qhd.dimensions(3168, 1440, 2, 2))
        assertEquals(120, qhd.fps)
        assertTrue(modes(Quality.UHD, 0, false).all { it.edge <= 2400 })
        assertTrue(targetRate(1920, 872, 120, Quality.AUTO) > 30000000)
        assertTrue(targetRate(3840, 2160, 120, Quality.UHD) > 60000000)
    }

    @Test
    fun highBitrateReductionsAreProportional() {
        for (target in listOf(32_000_000, 68_000_000, 100_000_000)) {
            val gradual = RateControl()
            assertEquals(target, gradual.update(0, 3, false, target, target))
            assertEquals(target / 100 * 84, gradual.update(500, 3, false, target, target))
            val severe = RateControl()
            assertEquals(target / 100 * 70, severe.update(0, 10, false, target, target))
            val previous = target / 4
            assertEquals(previous, severe.update(1500, 10, false, previous, target))
        }
    }

    @Test
    fun rateControlIgnoresTransientLossAndRecovers() {
        val ctl = RateControl()
        val target = 36000000
        assertEquals(target, ctl.update(0, 4, false, target, target))
        var rate = target
        for (i in 1..40) rate = ctl.update(i * 500L, if (i % 2 == 1) 0 else 3, false, rate, target)
        assertEquals(target, rate)
        for (i in 41..81) rate = ctl.update(i * 500L, 15, false, rate, target)
        assertTrue(ctl.tier > 0)
        assertTrue(rate >= target * 2 / 5)
        for (i in 82..401) rate = ctl.update(i * 500L, 0, false, rate, target)
        assertEquals(target, rate)
        assertEquals(0, ctl.tier)
        ctl.thermal(true, 210000)
        assertTrue(modes(Quality.AUTO, ctl.tier, true).all { it.fps <= 60 })
    }

    @Test
    fun parityCoversPartialGroupsAndMarker() {
        val wire = mutableListOf<ByteArray>()
        val repair = RepairPackets(42) { bytes, n -> wire += bytes.copyOf(n) }
        val packetizer = Packetizer(42, repair::add)
        val data = ByteArray(2400) { it.toByte() }.also { it[0] = 101 }
        packetizer.frame(
            VideoMode(3840, 2160, 120, 70000000),
            1000000,
            listOf(Nal(data, 0, data.size)),
            true,
        )
        assertEquals(listOf(100, 100, 100, 100, 101), wire.map { it[1].toInt() })
        for (i in 0 until wire.lastIndex) {
            val parity = wire.last()
            var len = ByteBuffer.wrap(parity).getShort(15).toInt()
            val recovered = parity.copyOfRange(17, parity.size)
            for (j in 0 until wire.lastIndex) if (j != i) {
                val p = wire[j]
                len = len xor (p.size - 13)
                for (k in 13 until p.size) recovered[k - 13] =
                    (recovered[k - 13].toInt() xor p[k].toInt()).toByte()
            }
            assertArrayEquals(wire[i].copyOfRange(13, wire[i].size), recovered.copyOf(len))
        }
        repair.telemetry(120, 120, 119, 36000000)
        assertEquals(102, wire.last()[1].toInt())
    }
}
