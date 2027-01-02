package cn.qingye.cast

import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test

class PatternTest {
    @Test
    fun scheduleUsesOneMinuteAndRespectsPanelLimit() {
        val run = testSequence(120)
        assertEquals(60, run.sumOf { it.seconds })
        assertEquals(listOf(30, 60, 120, 120), run.filter { it.pattern.moving }.map { it.fps })
        assertTrue(run.filterNot { it.pattern.moving }.all { it.fps == 0 })
        assertTrue(testSequence(50).all { it.fps <= 50 })
        assertEquals(TestPattern.entries.toSet(), run.map { it.pattern }.toSet())
    }

    @Test
    fun clockDoesNotInventMissedFramesOrOvershootDisplay() {
        for (fps in listOf(30, 60, 90, 120, 240)) {
            val clock = PatternClock(fps)
            assertEquals(minOf(fps, 120), (0 until 120).count { clock.advance(it * 1_000_000_000L / 120) })
            assertTrue(clock.advance(2_000_000_000L))
            assertEquals(fps * 2L, clock.slot)
            assertFalse(clock.advance(2_000_000_000L))
        }
    }

    @Test
    fun diagnosticsAreSeparateFromExistingFlowAndClearAfterExit() {
        val frames = mutableListOf<ByteBuffer>()
        val packets = RepairPackets(2) { data, count -> frames.add(ByteBuffer.wrap(data.copyOf(count))) }
        packets.diagnostics(PatternStats(1, 240, 119, 3500), 245000, 34000)
        packets.diagnostics(null, 0, 32)
        val bytes = frames.first()
        assertEquals(104, bytes.get(1).toInt())
        assertEquals(28, bytes.limit())
        assertEquals(1, bytes.get(12).toInt())
        assertEquals(240, bytes.get(13).toInt() and 255)
        assertEquals(119, bytes.getShort(14).toInt())
        assertEquals(3500, bytes.getInt(16))
        assertEquals(245000, bytes.getInt(20))
        assertEquals(34000, bytes.getInt(24))
        assertEquals(0L, frames.last().getLong(12))
    }
}
