package cn.qingye.cast

import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.net.Socket
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLongArray
import kotlin.concurrent.thread

// 只在双方协商后复用已有心跳。时间差在手机本地计算，不依赖电脑和手机对时。
internal class LinkProbe {
    private val sent = AtomicLongArray(256)
    private val pressure = AtomicInteger()
    private var base = 1000
    private var previousLost = 0
    private var previousRepaired = 0
    @Volatile private var lastReply = 0L
    @Volatile private var rtt = -1

    fun start(id: Int, now: Long) {
        sent.set(id, now)
        if (lastReply == 0L) lastReply = now
        if (now - lastReply >= 450) {
            pressure.set(2)
            rtt = -1
        }
    }

    fun reply(id: Int, repaired: Int, lost: Int, now: Long) {
        if (id !in 2..255) return
        val start = sent.getAndSet(id, 0L)
        if (start == 0L || now < start) return
        lastReply = now
        val measured = (now - start).coerceAtMost(65534L).toInt()
        base = minOf(base, measured)
        val unrecovered = lost - previousLost
        val fec = repaired - previousRepaired
        previousLost = lost
        previousRepaired = repaired
        val severity = when {
            measured >= 85 || measured - base >= 55 || unrecovered >= 8 -> 2
            measured - base >= 20 || unrecovered >= 2 || fec >= 6 -> 1
            else -> 0
        }
        if (severity > 0) pressure.accumulateAndGet(severity) { a, b -> maxOf(a, b) }
        rtt = measured
    }

    fun pressure() = pressure.getAndSet(0)
    fun delay() = rtt
}

internal class Control(private val socket: Socket, paced: Boolean = false) : Closeable {
    val probe = if (paced) LinkProbe() else null
    private fun millis() = System.nanoTime() / 1_000_000L
    val loss = AtomicInteger(-1)
    val force = AtomicBoolean()
    val slow = AtomicBoolean()
    val closed = AtomicBoolean()
    @Volatile var resend: ((Int, Int) -> Unit)? = null
    @Volatile
    var stopped = false
        private set

    private val input = DataInputStream(socket.getInputStream())
    private val output = socket.getOutputStream()

    init {
        socket.soTimeout = 12_000
    }

    private val feedback =
        thread(name = "qingye-feedback") {
            try {
                val message = ByteArray(512)
                while (!closed.get()) {
                    val length = input.readUnsignedShort()
                    if (length !in 8..message.size) break
                    input.readFully(message, 0, length)
                    when (message[1].toInt() and 255) {
                        201 -> if (length >= 32) loss.set(message[12].toInt() and 255)
                        203 -> {
                            stopped = true
                            break
                        }
                        205 -> if (length == 16 && message[0].toInt() and 31 == 1) {
                            val seq = ((message[12].toInt() and 255) shl 8) or (message[13].toInt() and 255)
                            val mask = ((message[14].toInt() and 255) shl 8) or (message[15].toInt() and 255)
                            resend?.invoke(seq, mask)
                        }
                        206 -> force.set(true)
                        204 -> {
                            val app = ByteBuffer.wrap(message)
                            if (length == 24 && app.getInt(8) == 0x51525454) {
                                probe?.reply(app.getInt(12), app.getInt(16), app.getInt(20), millis())
                            } else if (length == 12 && app.getInt(8) == 0x534c4f57) {
                                slow.set(true)
                            }
                        }
                    }
                }
            } catch (_: IOException) {
                // 由会话层判断是否还允许在本次共享授权中恢复。
            } finally {
                closed.set(true)
            }
        }

    // 编码器重建、UDP 背压、等待反馈都不应该阻塞保活。
    private val heartbeat =
        thread(name = "qingye-heartbeat") {
            try {
                var id = 2
                while (!closed.get()) {
                    probe?.start(id, millis())
                    output.write(if (probe == null) 1 else id)
                    output.flush()
                    id = if (id == 255) 2 else id + 1
                    Thread.sleep(if (probe == null) 250L else 200L)
                }
            } catch (_: InterruptedException) {} catch (_: IOException) {
                closed.set(true)
            }
        }

    override fun close() {
        val localStop = !closed.getAndSet(true)
        heartbeat.interrupt()
        heartbeat.join(300)
        if (localStop && !heartbeat.isAlive)
            runCatching {
                output.write(0)
                output.flush()
            }
        runCatching { socket.close() }
        feedback.join(300)
    }
}
