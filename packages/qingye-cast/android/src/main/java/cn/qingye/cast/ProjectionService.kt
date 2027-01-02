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
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

internal object Status {
    @Volatile var active = false
    @Volatile var text = ""
    @Volatile var device = ""
    @Volatile var recovering = false
    @Volatile var failed = false
}

private const val STOP = "cn.qingye.cast.STOP"
private const val CHANNEL = "qingye.cast"
private const val NOTICE = 101

@Suppress("DEPRECATION")
class ProjectionService : Service() {
    private val stopping = AtomicBoolean(false)
    private val handler = Handler(Looper.getMainLooper())
    @Volatile private var size = 0L
    private var display: VirtualDisplay? = null
    private val controlRate = RateControl()
    private var previousRate: Int? = null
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
        Status.failed = false
        Status.recovering = false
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
                    .setContentTitle("青野设备 · " + host.name)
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
                        share(projection, host, quality)
                    } catch (e: Exception) {
                        if (!stopping.get())
                            result =
                                when (e) {
                                    is java.net.ConnectException,
                                    is java.net.SocketTimeoutException -> "连接超时，请打开电脑上的青野设备并检查局域网"
                                    is javax.net.ssl.SSLException -> "无法验证电脑身份，请重新扫码配对"
                                    else -> "投屏中断 · " + (e.message ?: "请重新连接")
                                }
                    } finally {
                        runCatching { display?.release() }
                        display = null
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
            Status.failed = message != "投屏已结束"
            Status.recovering = false
            Status.text = message
            Status.active = false
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
    }

    private fun stopCapture() {
        stopping.set(true)
        if (worker == null) stopSelf()
    }

    override fun onDestroy() {
        stopCapture()
        super.onDestroy()
    }

    private fun share(projection: MediaProjection, host: Host, quality: Quality) {
        val pairs = Pairs(this)
        val token = pairs.token(host.id)
        var ticket: String? = null
        var deadline = 0L
        var attempts = 0
        while (!stopping.get()) {
            var connectedAt = 0L
            try {
                Link(host.ip, host.id).use { link ->
                    if (stopping.get()) return
                    val cfg = link.request("cast", token, ticket)
                    if (stopping.get()) return
                    val resumable = cfg.optInt("media", 1) >= 3
                    ticket = if (resumable) cfg.getString("resume") else null
                    pairs.recent(host)
                    Control(link.socket, cfg.optBoolean("pace")).use { control ->
                        connectedAt = SystemClock.elapsedRealtime()
                        Status.recovering = false
                        Status.text = "正在准备画面"
                        Sender(
                                host.ip,
                                cfg.getInt("port"),
                                cfg.getString("key").unhex(),
                                cfg.getLong("ssrc").toInt(),
                                cfg.optInt("media", 1) >= 2,
                                cfg.optBoolean("flow"),
                                cfg.optBoolean("testStats"),
                            )
                            .use { sender ->
                                if (cfg.optBoolean("nack")) {
                                    sender.enableRetries()
                                    control.resend = sender::resend
                                }
                                try {
                                    stream(projection, control, sender, quality, cfg.optInt("maxFps", 120))
                                } catch (e: IOException) {
                                    control.closed.set(true)
                                    throw e
                                } finally {
                                    control.resend = null
                                }
                            }
                        if (stopping.get() || control.stopped) return
                        if (!resumable) error("连接已断开，请在手机上重新开始投屏")
                        throw IOException("控制连接已断开")
                    }
                }
            } catch (e: IOException) {
                if (stopping.get()) return
                if (
                    ticket == null ||
                        e is javax.net.ssl.SSLHandshakeException ||
                        e is javax.net.ssl.SSLPeerUnverifiedException
                )
                    throw e
                val now = SystemClock.elapsedRealtime()
                if (deadline == 0L || (connectedAt > 0 && now - connectedAt >= 3000)) {
                    deadline = now + 11_000
                    attempts = 0
                }
                if (now >= deadline) error("未能恢复连接，请检查 Wi-Fi 后重新开始投屏")
                Status.recovering = true
                Status.text = "正在重新连接 · 第 " + (++attempts) + " 次尝试"
                val wait = minOf(1000L, 250L * attempts, deadline - now)
                val end = now + wait
                while (!stopping.get() && SystemClock.elapsedRealtime() < end) Thread.sleep(50)
                if (SystemClock.elapsedRealtime() >= deadline) error("未能恢复连接，请检查 Wi-Fi 后重新开始投屏")
            }
        }
    }

    private fun stream(
        projection: MediaProjection,
        control: Control,
        sender: Sender,
        quality: Quality,
        receiverFps: Int,
    ) {
        val screen =
            getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
                ?: error("无法获取当前屏幕")
        val mode = screen.mode
        val panelFps = screen.supportedModes
            .filter { it.physicalWidth == mode.physicalWidth && it.physicalHeight == mode.physicalHeight }
            .maxOfOrNull { (it.refreshRate + 0.5f).toInt() } ?: 120
        val maxFps = minOf(panelFps, receiverFps)
        val metrics = DisplayMetrics()
        var encoder: Encoder? = null
        var lastSize = 0L
        var nextCheck = 0L
        var measured = SystemClock.elapsedRealtime()
        var frames = 0
        var appliedTier = -1
        var nextPressure = 0L
        val power = getSystemService(PowerManager::class.java)
        try {
            while (!stopping.get() && !control.closed.get()) {
                val now = SystemClock.elapsedRealtime()
                sender.check()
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
                        previousRate = encoder?.rate ?: previousRate
                        // Android 14 的一次授权只能创建一个 VirtualDisplay，旋转时只替换编码表面。
                        display?.surface = null
                        encoder?.close()
                        encoder = null
                        appliedTier = controlRate.tier
                        val opened = Encoder.open(w, h, quality, appliedTier, sender.modern, maxFps)
                        encoder = opened
                        val m = opened.mode
                        opened.bitrate(previousRate ?: initialRate(m))
                        sender.setRate(opened.rate)
                        val existing = display
                        if (existing == null) {
                            display =
                                projection.createVirtualDisplay(
                                    "青野设备",
                                    m.width,
                                    m.height,
                                    metrics.densityDpi,
                                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                                    opened.surface,
                                    null,
                                    handler,
                                ) ?: error("屏幕共享已结束")
                        } else {
                            existing.resize(m.width, m.height, metrics.densityDpi)
                            existing.surface = opened.surface
                        }
                        lastSize = raw
                        sender.resetWindow()
                        opened.keyframe()
                        frames = 0
                        measured = now
                        Status.text = "${m.width} × ${m.height} · 正在发送画面"
                    }
                }
                val enc = encoder ?: continue
                val requested = control.force.getAndSet(false)
                if (sender.needsKey() || requested) enc.keyframe()
                val ratio = control.loss.getAndSet(-1)
                val receiverSlow = control.slow.getAndSet(false)
                val overloaded = receiverSlow or sender.congested()
                if (ratio > 0 || receiverSlow) sender.networkPressure()
                var stress = 0
                if (now >= nextPressure) {
                    nextPressure = now + 100
                    val linkStress = control.probe?.pressure() ?: 0
                    if (linkStress > 0) sender.networkPressure()
                    stress = maxOf(sender.pressure(), linkStress)
                }
                if (ratio >= 0 || overloaded || stress > 0) {
                    enc.bitrate(controlRate.update(now, ratio, overloaded, enc.rate, enc.mode.rate, stress))
                    sender.setRate(enc.rate)
                }
                if (enc.step(sender)) frames++
                if (now - measured >= 1000) {
                    val m = enc.mode
                    val fps = ((frames * 1000.0 / (now - measured)) + 0.5).toInt()
                    val hz = (screen.mode.refreshRate + 0.5f).toInt()
                    val vd = ((display?.display?.refreshRate ?: 0f) + 0.5f).toInt()
                    controlRate.cadence(fps, m.fps)
                    sender.telemetry(
                        hz, vd, fps, enc.rate, appliedTier, now - measured, control.probe?.delay() ?: -1
                    )
                    val note =
                        when {
                            !sender.modern -> "\n电脑端版本较旧，升级后可启用高分辨率及丢包修复。"
                            controlRate.hot -> "\n手机温度偏高，已限制负载。"
                            appliedTier > 0 && m.fps == 120 ->
                                "\n网络繁忙，已调低分辨率，保留 120 FPS 上限。"
                            appliedTier > 0 -> "\n已降低负载，连接稳定后会逐级恢复画质。"
                            quality == Quality.FAST -> "\n本次上限 ${m.fps} FPS，实际帧率随内容和系统变化。"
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
            previousRate = encoder?.rate ?: previousRate
            runCatching { display?.surface = null }
            encoder?.close()
        }
    }
}
