package cn.qingye.cast

import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Test

class TransportTest {
    @Test
    fun ultraHighRefreshNeedsBothPeersAndKeepsTheFallbacks() {
        val fast = modes(Quality.FAST, 0, true, 240)
        assertEquals(240, fast.first().fps)
        assertTrue(fast.any { it.fps == 120 })
        assertEquals(165, modes(Quality.FAST, 0, true, 165).first().fps)
        assertEquals(120, modes(Quality.FAST, 0, false, 240).first().fps)
        assertEquals(120, modes(Quality.FAST, 0, true).first().fps)
        assertEquals(120, modes(Quality.FAST, 1, true, 240).first().fps)
        assertEquals(120, modes(Quality.AUTO, 0, true, 240).first().fps)
        assertEquals(60, modes(Quality.FAST, 5, true, 240).first().fps)
    }

    @Test
    fun largeKeyframeLeavesRoomForTheNext30fpsFrameOnAHealthyLink() {
        val rate = 13_600_000
        val pacer = Pacer()
        val paced = pacer.frameRate(rate, 300_000, 30, 7, true)
        fun millis(bps: Int): Long {
            val clock = Pacer()
            var now = 1_000_000_000L
            repeat(300) { now += clock.delay(now, 1150, bps, true) }
            return (now - 1_000_000_000L) / 1_000_000L
        }
        assertTrue(millis(rate) > 33 + 45)
        assertTrue(millis(paced) in 55L..62L)
        assertEquals(rate, pacer.frameRate(rate, 300_000, 30, -1, true))
        assertEquals(rate, pacer.frameRate(rate, 300_000, 30, 80, true))
        assertEquals(rate, pacer.frameRate(rate, 300_000, 120, 7, true))
        assertEquals(rate, pacer.frameRate(rate, 50_000, 30, 7, true))
        assertEquals(24_000_000, pacer.frameRate(rate, 2_000_000, 30, 7, true))
    }

    @Test
    fun largeDeltaFramesOnlyAccelerateWithLowRttAndBoundedCadence() {
        val p = Pacer()
        val base = 14_000_000
        assertEquals(base, p.frameRate(base, 53_000, 31, 8, false))
        assertEquals(24_000_000, p.frameRate(base, 260_000, 51, 8, false))
        assertEquals(base, p.frameRate(base, 260_000, 51, 21, false))
        assertEquals(base, p.frameRate(base, 260_000, 120, 6, false))
    }

    @Test
    fun startupKeepsBandwidthForRepairs() {
        assertEquals(32_000_000, initialRate(VideoMode(1264, 2780, 120, 64_000_000)))
        assertEquals(50_000_000, initialRate(VideoMode(3840, 2160, 120, 100_000_000)))
        assertEquals(8_000_000, initialRate(VideoMode(1280, 720, 30, 8_000_000)))
    }

    @Test
    fun repeatedStaleAndExcessiveRepairRequestsAreIgnored() {
        val cache = RetryCache()
        val dest = ByteBuffer.allocate(1600)
        val bytes = byteArrayOf(1, 2, 3)
        for (i in 0..20) cache.keep(i, bytes, bytes.size, 0)
        bytes[0] = 9
        assertTrue(cache.take(0, 1, dest))
        assertEquals(1, dest.get().toInt())
        assertFalse(cache.take(0, 2, dest))
        for (i in 1..11) assertTrue(cache.take(i, 2, dest))
        assertFalse(cache.take(12, 3, dest))
        assertTrue(cache.take(12, 20_000_000, dest))
        assertFalse(cache.take(13, 41_000_000, dest))
        cache.keep(256, bytes, bytes.size, 42_000_000)
        assertFalse(cache.take(0, 42_000_000, dest))
    }

    @Test
    fun genericNackIsReadInNetworkOrder() {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { server ->
            Socket(server.inetAddress, server.localPort).use { socket ->
                server.accept().use { pc ->
                    Control(socket).use { control ->
                        val requests = ArrayBlockingQueue<Pair<Int, Int>>(2)
                        control.resend = { seq, mask -> requests.add(seq to mask) }
                        pc.getOutputStream().write(
                            byteArrayOf(0,16,-127,-51,0,3,0,0,0,1,0,0,0,2,-1,-2,-128,1)
                        )
                        assertEquals(65534 to 32769, requests.poll(2, TimeUnit.SECONDS))
                    }
                }
            }
        }
    }

    @Test
    fun backpressureBetweenReportsIsNotLost() {
        val ctl = RateControl()
        val rate = 60_000_000
        assertEquals(rate, ctl.update(0, 0, false, rate, rate))
        ctl.update(5, -1, true, rate, rate)
        assertEquals(rate, ctl.update(500, 0, false, rate, rate))
        ctl.update(505, -1, true, rate, rate)
        assertEquals(50_400_000, ctl.update(1000, 0, false, rate, rate))
    }

    @Test
    fun feedbackSilenceAndSlowVideoDoNotStopHeartbeat() {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { server ->
            Socket(server.inetAddress, server.localPort).use { socket ->
                server.accept().use { pc ->
                    pc.soTimeout = 1500
                    Control(socket).use { control ->
                        // 大于旧手机的 4 秒反馈超时，期间不调用编码或发送路径。
                        repeat(19) { assertEquals(1, pc.getInputStream().read()) }
                        assertFalse(control.closed.get())
                        val out = pc.getOutputStream()
                        out.write(byteArrayOf(0, 8, 0x81.toByte(), 203.toByte(), 0, 1, 0, 0, 0, 1))
                        out.flush()
                        for (i in 0..100) {
                            if (control.closed.get()) break
                            Thread.sleep(10)
                        }
                        assertTrue(control.stopped)
                    }
                }
            }
        }
    }

    @Test
    fun lostSocketDoesNotMeanUserStop() {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { server ->
            Socket(server.inetAddress, server.localPort).use { socket ->
                Control(socket).use { control ->
                    server.accept().close()
                    for (i in 0..100) {
                        if (control.closed.get()) break
                        Thread.sleep(10)
                    }
                    assertTrue(control.closed.get())
                    assertFalse(control.stopped)
                }
            }
        }
    }

    @Test
    fun backpressureRecoversOnlyOnKeyframe() {
        val queue = SendQueue { 0L }
        val delta = Sample(VideoMode(2560, 1440, 120, 60_000_000), 1, emptyList(), false)
        repeat(6) { queue.offer(delta) }
        assertTrue(queue.congested.get() && queue.requestKey.get())
        repeat(5) { assertEquals(delta, queue.poll(0)) }
        queue.offer(delta)
        assertNull(queue.poll(0))
        val key = delta.copy(key = true)
        queue.offer(key)
        queue.offer(delta)
        assertEquals(key, queue.poll(0))
        assertEquals(delta, queue.poll(0))
    }

    @Test
    fun burstPacingDoesNotAccumulateLag() {
        val pacer = Pacer()
        var now = 1_000_000_000L
        val start = now
        repeat(1000) { now += pacer.delay(now, 1150, 60_000_000) }
        assertTrue(now - start in 95_000_000L..105_000_000L)
        assertEquals(0L, pacer.delay(now + 1_000_000_000L, 1150, 60_000_000))
    }

    @Test
    fun burstWithinBudgetDoesNotBreakTheChain() {
        var now = 0L
        val queue = SendQueue { now }
        val frame = Sample(VideoMode(2560, 1440, 120, 60_000_000), 1, emptyList(), false, 0)
        repeat(4) { queue.offer(frame) }
        assertTrue(queue.congested.get())
        assertFalse(queue.requestKey.get())
        now = 22_000_000L
        repeat(4) { assertEquals(frame, queue.poll(0)) }
        assertEquals(22, queue.peakMs.get())
        assertEquals(0, queue.dropped.get())
        queue.offer(frame)
        now = 50_000_000L
        queue.offer(frame.copy(units = listOf(Nal(byteArrayOf(1), 0, 1))))
        assertFalse(queue.requestKey.get())
        queue.offer(frame)
        assertTrue(queue.requestKey.get())
        val key = frame.copy(key = true, queuedNs = now)
        queue.offer(key)
        assertFalse(queue.requestKey.get())
        assertEquals(key, queue.poll(0))
        assertEquals(3, queue.dropped.get())
    }

    @Test
    fun keyRequestsAreCoalescedUntilAnIdrArrives() {
        val sync = SyncRequest()
        sync.request()
        assertTrue(sync.due(0))
        sync.request()
        assertFalse(sync.due(25))
        assertTrue(sync.due(80))
        sync.received(85)
        assertFalse(sync.due(90))
        sync.request()
        assertFalse(sync.due(120))
        assertTrue(sync.due(145))
        sync.received(148)
        assertFalse(sync.due(500))
    }

    @Test
    fun flowIsIndependentOfTheMediaSequence() {
        val output = mutableListOf<ByteArray>()
        val repair = RepairPackets(1) { data, count -> output.add(data.copyOf(count)) }
        repair.telemetry(120, 60, 117, 30000000)
        repair.flow(110, 2, 35, 999)
        assertEquals(19, output[0].size)
        val bytes = ByteBuffer.wrap(output[1])
        assertEquals(20, bytes.limit())
        assertEquals(103, bytes.get(1).toInt())
        assertEquals(110, bytes.get(12).toInt())
        assertEquals(2, bytes.get(13).toInt())
        assertEquals(35, bytes.getShort(14).toInt())
        assertEquals(999, bytes.getInt(16))
    }

    @Test
    fun highRefreshOnlyStepsDownAfterSustainedPressureOrHeat() {
        for (preset in listOf(Quality.AUTO, Quality.FAST, Quality.QHD, Quality.UHD)) {
            for (tier in 0..3) assertEquals(120, modes(preset, tier, true).first().fps)
            assertEquals(90, modes(preset, 4, true).first().fps)
        }
        val ctl = RateControl()
        val target = 50_000_000
        var bitrate = target
        for (i in 0..7) bitrate = ctl.update(i * 500L, 20, false, bitrate, target)
        assertEquals(target * 2 / 5, bitrate)
        assertEquals(0, ctl.tier)
        for (i in 8..39) bitrate = ctl.update(i * 500L, 10, false, bitrate, target)
        assertTrue(ctl.tier in 1..3)
        ctl.thermal(true, 20000)
        assertTrue(ctl.hot)
        ctl.thermal(false, 29999)
        assertTrue(ctl.hot)
        ctl.thermal(false, 30000)
        assertFalse(ctl.hot)
        assertEquals(120, modes(Quality.AUTO, ctl.tier, true).first().fps)
    }

    @Test
    fun recoveryPacingIsFasterButStillBounded() {
        val pacer = Pacer()
        var now = 1_000_000_000L
        repeat(1000) { now += pacer.delay(now, 1150, 60_000_000, true) }
        assertTrue(now in 1_070_000_000L..1_080_000_000L)
    }

    @Test
    fun probeIgnoresDuplicatesAndDetectsRisingDelay() {
        val probe = LinkProbe()
        probe.start(2, 1000)
        probe.reply(2, 0, 0, 1005)
        probe.reply(2, 10, 8, 1105)
        assertEquals(5, probe.delay())
        assertEquals(0, probe.pressure())
        probe.start(3, 1200)
        probe.reply(3, 0, 0, 1232)
        assertEquals(1, probe.pressure())
        probe.start(4, 1400)
        probe.reply(4, 0, 10, 1410)
        assertEquals(2, probe.pressure())
        probe.start(5, 2000)
        assertEquals(2, probe.pressure())
        assertEquals(-1, probe.delay())
    }

    @Test
    fun probeUsesOnlyEchoedIdsAndPreservesSlowFeedback() {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { server ->
            Socket(server.inetAddress, server.localPort).use { socket ->
                server.accept().use { pc ->
                    pc.soTimeout = 1000
                    Control(socket, true).use { control ->
                        val id = pc.getInputStream().read()
                        assertEquals(2, id)
                        val echo = ByteBuffer.allocate(26)
                            .putShort(24).put(0x80.toByte()).put(204.toByte()).putShort(5)
                            .putInt(1).putInt(0x51525454).putInt(id).putInt(3).putInt(9)
                        pc.getOutputStream().write(echo.array())
                        val probe = control.probe!!
                        val end = System.nanoTime() + 1_000_000_000L
                        while (probe.delay() < 0 && System.nanoTime() < end) Thread.sleep(2)
                        assertTrue(probe.delay() >= 0)
                        assertFalse(control.slow.get())
                        assertEquals(2, probe.pressure())
                    }
                }
            }
        }
    }

    @Test
    fun flowWithRttKeepsTheOldPrefix() {
        val output = mutableListOf<ByteArray>()
        val repair = RepairPackets(1) { data, count -> output.add(data.copyOf(count)) }
        repair.flow(120, 1, 36, 55)
        repair.flow(120, 1, 36, 55, 311)
        assertEquals(22, output.last().size)
        assertArrayEquals(output.first().copyOfRange(12, 20), output.last().copyOfRange(12, 20))
        assertEquals(311, ByteBuffer.wrap(output.last()).getShort(20).toInt())
    }

    @Test
    fun severeQueuePressureCanBreakTheOldFloorWithoutChangingFps() {
        val ctl = RateControl()
        val target = 60_000_000
        var rate = target
        repeat(5) { rate = ctl.update(it * 400L, 0, false, rate, target, 2) }
        assertEquals(12_000_000, rate)
        assertEquals(0, ctl.tier)
        repeat(3) { rate = ctl.update(2000L + it * 500L, 0, false, rate, target) }
        assertEquals(12_000_000, rate)
        repeat(70) { rate = ctl.update(3500L + it * 500L, 0, false, rate, target) }
        assertEquals(target, rate)
    }

    @Test
    fun contentCadenceDoesNotToggleOnAnIsolatedSlowSecond() {
        val ctl = RateControl()
        val target = 60_000_000
        ctl.cadence(30, 120)
        assertEquals(target, ctl.update(0, 0, false, target, target))
        ctl.cadence(30, 120)
        var rate = target
        repeat(6) { rate = ctl.update(1000L + it * 1000L, 0, false, rate, target) }
        assertEquals(33_000_000, rate)
        ctl.cadence(118, 120)
        // 按真实的周期反馈间隔观察升码率，超过 1.5 秒的反馈中断需要先重新探测。
        assertTrue(ctl.update(7000L, 0, false, rate, target) > rate)
    }

    @Test
    fun sustainedKeyframeRequestsBackOffButRecoverAfterQuiet() {
        val sync = SyncRequest()
        sync.received(0)
        sync.received(100)
        sync.request()
        assertFalse(sync.due(160))
        assertTrue(sync.due(220))
        sync.received(700)
        sync.request()
        assertTrue(sync.due(760))
    }

    @Test
    fun packetBurstsScaleWithAvailableThroughput() {
        fun firstDelay(rate: Int): Int {
            val pacer = Pacer()
            for (i in 1..30) {
                if (pacer.delay(1_000_000_000L, 1000, rate) != 0L) return i
            }
            return -1
        }
        assertEquals(10, firstDelay(16_000_000))
        assertEquals(16, firstDelay(32_000_000))
        assertEquals(20, firstDelay(52_000_000))
    }
}
