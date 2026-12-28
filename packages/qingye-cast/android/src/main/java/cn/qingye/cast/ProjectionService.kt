package cn.qingye.cast

import android.app.*
import android.content.*
import android.content.pm.ServiceInfo
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.*
import android.util.DisplayMetrics
import android.view.Display
import java.io.DataInputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

internal object Status {
    @Volatile var active = false
    @Volatile var text = ""
    @Volatile var device = ""
}

private const val STOP = "cn.qingye.cast.STOP"
private const val CHANNEL = "qingye.cast"
private const val NOTICE = 101

@Suppress("DEPRECATION")
class ProjectionService : Service() {
    private val stopping = AtomicBoolean(false)
    private val handler = Handler(Looper.getMainLooper())
    @Volatile private var size = 0L
    @Volatile private var current: Link? = null
    private var worker: Thread? = null

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null || intent.action == STOP) {
            stopCapture()
            return START_NOT_STICKY
        }
        if (worker != null) return START_NOT_STICKY
        val data = intent.getParcelableExtra<Intent>("permission")
        val id = intent.getStringExtra("id")
        val ip = intent.getStringExtra("ip")
        val quality = Quality.entries.getOrNull(intent.getIntExtra("quality", 0)) ?: Quality.AUTO
        if (data == null || ip == null || id == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        val host = Pairs(this).saved().find { it.id == id }?.copy(ip = ip)
        if (host == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        Status.device = host.name
        Status.text = "正在连接 " + host.name
        Status.active = true
        try {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, "屏幕共享", NotificationManager.IMPORTANCE_LOW)
            )
            val open =
                PendingIntent.getActivity(
                    this,
                    1,
                    Intent(this, MainActivity::class.java),
                    PendingIntent.FLAG_IMMUTABLE,
                )
            val stop =
                PendingIntent.getService(
                    this,
                    2,
                    Intent(this, javaClass).setAction(STOP),
                    PendingIntent.FLAG_IMMUTABLE,
                )
            val notification =
                Notification.Builder(this, CHANNEL)
                    .setSmallIcon(R.drawable.ic_cast)
                    .setContentTitle("青野投屏 · " + host.name)
                    .setContentText("正在共享屏幕，点此查看状态")
                    .setOngoing(true)
                    .setContentIntent(open)
                    .addAction(
                        Notification.Action.Builder(
                                android.graphics.drawable.Icon.createWithResource(
                                    this,
                                    android.R.drawable.ic_menu_close_clear_cancel,
                                ),
                                "停止投屏",
                                stop,
                            )
                            .build()
                    )
                    .build()
            if (Build.VERSION.SDK_INT >= 29)
                startForeground(
                    NOTICE,
                    notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
                )
            else startForeground(NOTICE, notification)
            val projection =
                getSystemService(MediaProjectionManager::class.java)
                    .getMediaProjection(Activity.RESULT_OK, data) ?: error("未取得屏幕共享权限")
            projection.registerCallback(
                object : MediaProjection.Callback() {
                    override fun onStop() {
                        stopCapture()
                    }

                    override fun onCapturedContentResize(width: Int, height: Int) {
                        if (width >= 64 && height >= 64)
                            size = (width.toLong() shl 32) or height.toLong()
                    }
                },
                handler,
            )
            worker =
                thread(name = "qingye-encoder") {
                    var result = "投屏已结束"
                    try {
                        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
                        Link(ip, id).use { link ->
                            current = link
                            if (!stopping.get()) {
                                val config = link.request("cast", Pairs(this).token(id))
                                Pairs(this).recent(host)
                                Sender(
                                        ip,
                                        config.getInt("port"),
                                        config.getString("key").unhex(),
                                        config.getLong("ssrc").toInt(),
                                        config.optInt("media", 1) >= 2,
                                    )
                                    .use { stream(projection, link, it, quality) }
                            }
                        }
                    } catch (e: Exception) {
                        if (!stopping.get())
                            result =
                                when (e) {
                                    is java.net.ConnectException,
                                    is java.net.SocketTimeoutException -> "连接超时，请打开电脑端投屏窗口并检查局域网"
                                    is javax.net.ssl.SSLException -> "无法验证电脑身份，请重新扫码配对"
                                    else -> "投屏中断 · " + (e.message ?: "请重新连接")
                                }
                    } finally {
                        current = null
                        stopping.set(true)
                        runCatching { projection.stop() }
                        finish(result)
                    }
                }
        } catch (e: Exception) {
            finish("无法开始投屏，请重新授权屏幕共享")
        }
        return START_NOT_STICKY
    }

    private fun finish(message: String) {
        handler.post {
            Status.text = message
            Status.active = false
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
    }

    private fun stopCapture() {
        stopping.set(true)
        current?.close()
        if (worker == null) stopSelf()
    }

    override fun onDestroy() {
        stopCapture()
        super.onDestroy()
    }

    private fun stream(projection: MediaProjection, link: Link, sender: Sender, quality: Quality) {
        val loss = AtomicInteger(-1)
        val force = AtomicBoolean(false)
        val slow = AtomicBoolean(false)
        val closed = AtomicBoolean(false)
        val control =
            thread(name = "qingye-feedback") {
                try {
                    val input = DataInputStream(link.socket.inputStream)
                    val message = ByteArray(512)
                    while (!stopping.get()) {
                        val length = input.readUnsignedShort()
                        if (length !in 8..message.size) break
                        input.readFully(message, 0, length)
                        when (message[1].toInt() and 255) {
                            201 -> if (length >= 32) loss.set(message[12].toInt() and 255)
                            206 -> force.set(true)
                            204 -> slow.set(true)
                        }
                    }
                } catch (_: java.io.IOException) {} finally {
                    closed.set(true)
                }
            }
        val out = link.socket.outputStream
        val screen =
            getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
                ?: error("无法获取当前屏幕")
        val metrics = DisplayMetrics()
        var display: VirtualDisplay? = null
        var encoder: Encoder? = null
        var lastSize = 0L
        var nextCheck = 0L
        var heartbeat = 0L
        var measured = SystemClock.elapsedRealtime()
        var frames = 0
        val controlRate = RateControl()
        var appliedTier = -1
        val power = getSystemService(PowerManager::class.java)
        try {
            while (!stopping.get() && !closed.get()) {
                val now = SystemClock.elapsedRealtime()
                if (now - heartbeat >= 100) {
                    out.write(1)
                    out.flush()
                    heartbeat = now
                }
                sender.keepAlive()
                if (now >= nextCheck) {
                    nextCheck = now + 350
                    screen.getRealMetrics(metrics)
                    val raw =
                        size.takeIf { it != 0L }
                            ?: ((metrics.widthPixels.toLong() shl 32) or
                                metrics.heightPixels.toLong())
                    val hot =
                        Build.VERSION.SDK_INT >= 29 &&
                            power.currentThermalStatus >= PowerManager.THERMAL_STATUS_SEVERE
                    controlRate.thermal(hot, now)
                    if (raw != lastSize || appliedTier != controlRate.tier) {
                        val w = (raw ushr 32).toInt()
                        val h = raw.toInt()
                        // 降档或旋转时保留已探明的可用码率，避免编码器重建后立即冲回上限。
                        val previousRate = encoder?.rate
                        // Android 14 的一次授权只能创建一个 VirtualDisplay，旋转时只替换编码表面。
                        display?.surface = null
                        encoder?.close()
                        encoder = null
                        appliedTier = controlRate.tier
                        val opened = Encoder.open(w, h, quality, appliedTier, sender.modern)
                        encoder = opened
                        previousRate?.let(opened::bitrate)
                        val m = opened.mode
                        if (display == null) {
                            display =
                                projection.createVirtualDisplay(
                                    "青野投屏",
                                    m.width,
                                    m.height,
                                    metrics.densityDpi,
                                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                                    opened.surface,
                                    null,
                                    handler,
                                ) ?: error("屏幕共享已结束")
                        } else {
                            display.resize(m.width, m.height, metrics.densityDpi)
                            display.surface = opened.surface
                        }
                        lastSize = raw
                        opened.keyframe()
                        frames = 0
                        measured = now
                        Status.text = "${m.width} × ${m.height} · 正在发送画面"
                    }
                }
                val enc = encoder ?: continue
                if (force.getAndSet(false)) enc.keyframe()
                val ratio = loss.getAndSet(-1)
                val overloaded = slow.getAndSet(false)
                if (ratio >= 0 || overloaded)
                    enc.bitrate(controlRate.update(now, ratio, overloaded, enc.rate, enc.mode.rate))
                if (enc.step(sender)) frames++
                if (now - measured >= 1000) {
                    val m = enc.mode
                    val fps = ((frames * 1000.0 / (now - measured)) + 0.5).toInt()
                    val hz = (screen.mode.refreshRate + 0.5f).toInt()
                    val vd = ((display?.display?.refreshRate ?: 0f) + 0.5f).toInt()
                    sender.telemetry(hz, vd, fps, enc.rate)
                    val note =
                        when {
                            !sender.modern -> "\n电脑端版本较旧，升级后可启用高分辨率及丢包修复。"
                            controlRate.hot -> "\n手机温度偏高，已限制负载。"
                            m.fps < quality.fps -> "\n当前编码档位上限 ${m.fps} FPS，可切换极速档。"
                            hz in 1..65 && quality.fps > 65 ->
                                "\n当前手机屏幕模式为 ${hz} Hz，请检查系统和游戏的高帧率设置。"
                            else -> ""
                        }
                    Status.text =
                        "${m.width} × ${m.height} · 编码 $fps FPS · 目标 ${enc.rate/1000000} Mbps\n手机 $hz Hz · 虚拟屏 $vd Hz$note"
                    measured = now
                    frames = 0
                }
            }
        } finally {
            runCatching {
                out.write(0)
                out.flush()
            }
            link.close()
            runCatching { display?.release() }
            encoder?.close()
            control.join(500)
        }
    }
}
