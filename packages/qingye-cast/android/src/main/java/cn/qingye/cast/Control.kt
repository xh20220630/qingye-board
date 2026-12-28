package cn.qingye.cast

import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.net.Socket
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

internal class Control(private val socket: Socket) : Closeable {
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
                        204 -> slow.set(true)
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
                while (!closed.get()) {
                    output.write(1)
                    output.flush()
                    Thread.sleep(250)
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
