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
        val queue = SendQueue()
        val delta = Sample(VideoMode(2560, 1440, 120, 60_000_000), 1, emptyList(), false)
        repeat(4) { queue.offer(delta) }
        assertTrue(queue.congested.get() && queue.requestKey.get())
        repeat(3) { assertEquals(delta, queue.poll(0)) }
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
}
