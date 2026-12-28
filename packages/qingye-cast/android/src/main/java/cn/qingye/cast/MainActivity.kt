package cn.qingye.cast

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.media.projection.MediaProjectionManager
import android.net.wifi.WifiManager
import android.os.*
import android.view.*
import android.widget.*
import java.util.concurrent.Executors

private const val SCAN = 1
private const val CAMERA = 2
private const val SHARE = 3
private const val NOTICE = 4

internal fun Activity.dp(n: Int) = (n * resources.displayMetrics.density).toInt()

private val ink = Color.rgb(28, 35, 35)
private val muted = Color.rgb(82, 95, 96)
private val green = Color.rgb(12, 110, 79)

@Suppress("DEPRECATION")
class MainActivity : Activity() {
    private val pairs by lazy { Pairs(this) }
    private val main = Handler(Looper.getMainLooper())
    private val scanNet = Executors.newSingleThreadExecutor()
    private val connector = Executors.newSingleThreadExecutor()
    private val updater = Executors.newSingleThreadExecutor()
    private val updates by lazy { Updates(this) }
    private var updateBusy = false
    private var updateNotice = ""
    private var awaitingPermission = false
    private var checked = false
    private val nearby = linkedMapOf<String, Host>()
    private val updated = mutableMapOf<String, Long>()
    private lateinit var content: LinearLayout
    private var updateText: TextView? = null
    private var choice: Host? = null
    private var running = false
    private var scanning = false
    private var pairing = false
    private var message = ""
    private var active = false
    private var lastSeen = ""
    private val prefs by lazy { getSharedPreferences("view", MODE_PRIVATE) }
    private var quality = Quality.AUTO
    private var lock: WifiManager.MulticastLock? = null

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        quality = Quality.entries.getOrNull(prefs.getInt("quality", 0)) ?: Quality.AUTO
        if (saved != null) {
            val id = saved.getString("pending")
            choice =
                pairs
                    .saved()
                    .find { it.id == id }
                    ?.let { it.copy(ip = saved.getString("ip") ?: it.ip) }
        }
        content =
            LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(22), dp(22), dp(22), dp(25))
            }
        setContentView(
            ScrollView(this).apply {
                isFillViewport = true
                setOnApplyWindowInsetsListener { v, i ->
                    v.setPadding(
                        i.systemWindowInsetLeft,
                        i.systemWindowInsetTop,
                        i.systemWindowInsetRight,
                        i.systemWindowInsetBottom,
                    )
                    i
                }
                addView(content, FrameLayout.LayoutParams(-1, -2))
            }
        )
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        out.putString("pending", choice?.id)
        out.putString("ip", choice?.ip)
    }

    override fun onResume() {
        super.onResume()
        running = true
        preferRefreshRate()
        if (awaitingPermission) {
            awaitingPermission = false
            if (packageManager.canRequestPackageInstalls() && !Status.active) installUpdate()
            else updateNotice = "可在系统设置中允许安装，再点更新按钮继续。"
        }
        if (!checked && !Status.active && updates.due()) checkForUpdate(false)
        if (!Status.active && lastSeen != Status.text) message = Status.text
        render()
        main.post(update)
        runCatching {
            lock =
                applicationContext
                    .getSystemService(WifiManager::class.java)
                    ?.createMulticastLock("qingye-discovery")
                    ?.apply { acquire() }
        }
        main.post(browse)
    }

    override fun onPause() {
        running = false
        main.removeCallbacks(update)
        main.removeCallbacks(browse)
        lock?.let { if (it.isHeld) it.release() }
        lock = null
        super.onPause()
    }

    override fun onDestroy() {
        scanNet.shutdownNow()
        connector.shutdownNow()
        updater.shutdownNow()
        super.onDestroy()
    }

    private val update =
        object : Runnable {
            override fun run() {
                if (!running) return
                if (active != Status.active || (!active && lastSeen != Status.text)) {
                    if (!Status.active) message = Status.text
                    render()
                } else if (active) updateText?.text = Status.text
                main.postDelayed(this, 500)
            }
        }
    private val browse =
        object : Runnable {
            override fun run() {
                if (!running) return
                if (!scanning && !Status.active) {
                    scanning = true
                    scanNet.execute {
                        val found = linkedMapOf<String, Host>()
                        runCatching { discover { if (found.size < 32) found[it.id] = it } }
                        main.post {
                            scanning = false
                            if (!running) return@post
                            val now = SystemClock.elapsedRealtime()
                            updated.entries.removeAll { now - it.value >= 9000 }
                            found.keys.forEach { updated[it] = now }
                            val changed =
                                (nearby + found).filterKeys { now - (updated[it] ?: 0) < 9000 }
                            if (changed != nearby) {
                                nearby.clear()
                                nearby.putAll(changed)
                                render()
                            }
                        }
                    }
                }
                main.postDelayed(this, 3000)
            }
        }

    private fun preferRefreshRate() {
        val display = windowManager.defaultDisplay
        val m = display.mode
        val best =
            display.supportedModes
                .filter {
                    it.physicalWidth == m.physicalWidth && it.physicalHeight == m.physicalHeight
                }
                .minByOrNull { kotlin.math.abs(it.refreshRate - quality.fps) } ?: return
        val params = window.attributes
        params.preferredDisplayModeId = if (quality.fps >= 90) best.modeId else 0
        window.attributes = params
    }

    private fun checkForUpdate(manual: Boolean) {
        if (updateBusy || Status.active) return
        checked = true
        updateBusy = true
        if (manual) {
            updateNotice = "正在检查 GitHub 发布版本…"
            render()
        }
        updater.execute {
            val result = runCatching { updates.check() }
            main.post {
                if (isDestroyed) return@post
                updateBusy = false
                if (manual)
                    updateNotice =
                        result.fold(
                            { if (it == null) "当前已是最新版本" else "发现新版本 " + it.name },
                            { "暂时无法访问 GitHub，请检查网络后重试" },
                        )
                if (!Status.active) {
                    render()
                    if (manual) (content.parent as? ScrollView)?.smoothScrollTo(0, 0)
                }
            }
        }
    }

    private fun downloadUpdate(release: Release) {
        if (updateBusy || Status.active) return
        updateBusy = true
        updateNotice = "正在下载并校验安装包…"
        render()
        updater.execute {
            val result = runCatching { updates.download(release) }
            main.post {
                if (isDestroyed) return@post
                updateBusy = false
                updateNotice =
                    result.fold(
                        { "安装包已就绪，点更新按钮继续。" },
                        {
                            if (it is IllegalStateException) it.message.orEmpty()
                            else "下载失败，请检查 GitHub 连接后重试。"
                        },
                    )
                if (result.isSuccess && running && !Status.active) installUpdate()
                render()
            }
        }
    }

    private fun installUpdate() {
        runCatching {
                awaitingPermission = !updates.install()
                updateNotice = if (awaitingPermission) "请允许青野投屏安装更新，再返回应用。" else "请在系统安装界面确认更新。"
            }
            .onFailure { updateNotice = "无法打开安装程序，请检查系统的应用安装权限。" }
    }

    private fun text(value: String, sp: Int, color: Int = ink, bold: Boolean = false) =
        TextView(this).apply {
            text = value
            textSize = sp.toFloat()
            setTextColor(color)
            setLineSpacing(dp(4).toFloat(), 1f)
            if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }

    private fun LinearLayout.row(v: View, gap: Int = 12) {
        addView(v, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(gap) })
    }

    private fun panel() =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(18), dp(18), dp(18), dp(18))
            background =
                GradientDrawable().apply {
                    cornerRadius = dp(18).toFloat()
                    setColor(Color.WHITE)
                }
        }

    private fun action(
        title: String,
        icon: Int,
        primary: Boolean = false,
        fn: () -> Unit,
    ): TextView {
        val color = if (primary) Color.WHITE else ink
        return text(title, 16, color, true).apply {
            gravity = Gravity.CENTER_VERTICAL
            minHeight = dp(54)
            isFocusable = true
            setPadding(dp(16), dp(8), dp(16), dp(8))
            compoundDrawablePadding = dp(12)
            setCompoundDrawablesWithIntrinsicBounds(
                getDrawable(icon)?.mutate()?.apply { setTint(color) },
                null,
                null,
                null,
            )
            background =
                RippleDrawable(
                    ColorStateList.valueOf(0x33888888),
                    GradientDrawable().apply {
                        setColor(if (primary) ink else Color.rgb(236, 240, 239))
                        cornerRadius = dp(12).toFloat()
                    },
                    null,
                )
            setOnClickListener { fn() }
        }
    }

    private fun render() {
        if (isDestroyed || isFinishing) return
        active = Status.active
        lastSeen = Status.text
        content.removeAllViews()
        content.row(
            text("青野投屏", 28, ink, true).apply {
                setCompoundDrawablesWithIntrinsicBounds(R.drawable.ic_cast, 0, 0, 0)
                compoundDrawablePadding = dp(12)
                gravity = Gravity.CENTER_VERTICAL
            },
            6,
        )
        if (active) {
            content.row(
                panel().apply {
                    row(text("正在共享屏幕", 14, green, true), 0)
                    row(text(Status.device, 23, ink, true))
                    updateText = text(Status.text, 14, muted)
                    row(updateText!!)
                    row(
                        action("停止投屏", R.drawable.ic_stop, true) {
                            startService(
                                Intent(this@MainActivity, ProjectionService::class.java)
                                    .setAction("cn.qingye.cast.STOP")
                            )
                        },
                        22,
                    )
                },
                28,
            )
            content.row(text("可以切换到要展示的应用。随时从通知栏或电脑端停止共享。", 14, muted))
            return
        }
        if (message.isNotEmpty()) content.row(text(message, 15, green, true), 18)
        val available = updates.available()
        if (available != null)
            content.row(
                action("更新至 " + available.name, R.drawable.ic_update) { downloadUpdate(available) }
            )
        if (updateNotice.isNotEmpty()) content.row(text(updateNotice, 14, muted))
        val linked = pairs.saved()
        val unpaired = nearby.values.filter { h -> linked.none { it.id == h.id } }
        content.row(text("我的电脑", 17, ink, true), 24)
        if (linked.isEmpty()) {
            content.row(
                panel().apply {
                    row(text("先在电脑打开青野投屏", 19, ink, true), 0)
                    row(text("进入青野工具箱，打开「青野投屏」。两台设备连接同一局域网后，扫描电脑上的二维码。", 15, muted))
                    row(
                        action(if (pairing) "配对中…" else "扫码配对", R.drawable.ic_scan, true, ::scan),
                        20,
                    )
                }
            )
        }
        for (saved in linked) {
            val online = nearby[saved.id]
            val host = saved.copy(ip = online?.ip ?: saved.ip)
            content.row(
                panel().apply {
                    row(text(host.name, 21, ink, true), 0)
                    row(
                        text(
                            (if (online == null) "上次地址" else "在线") + "  ·  " + host.ip,
                            14,
                            if (online == null) muted else green,
                        ),
                        6,
                    )
                    row(action("开始投屏", R.drawable.ic_play, true) { start(host) })
                    row(
                        action("移除电脑", R.drawable.ic_unlink) {
                            AlertDialog.Builder(this@MainActivity)
                                .setTitle("移除 " + host.name + "？")
                                .setMessage("移除后，这台手机需要重新扫码配对。")
                                .setNegativeButton("取消", null)
                                .setPositiveButton("移除") { _, _ ->
                                    pairs.forget(host.id)
                                    render()
                                }
                                .show()
                        },
                        8,
                    )
                }
            )
        }
        if (linked.isNotEmpty())
            content.row(
                action(if (pairing) "配对中…" else "扫码添加电脑", R.drawable.ic_scan, false, ::scan)
            )
        content.row(text("投屏画质", 17, ink, true), 22)
        content.row(
            action(quality.label, R.drawable.ic_sliders) {
                AlertDialog.Builder(this)
                    .setTitle("画面长边与帧率上限")
                    .setSingleChoiceItems(
                        Quality.entries.map { it.label }.toTypedArray(),
                        quality.ordinal,
                    ) { d, i ->
                        quality = Quality.entries[i]
                        preferRefreshRate()
                        prefs.edit().putInt("quality", i).apply()
                        d.dismiss()
                        render()
                    }
                    .show()
            }
        )
        content.row(text("2K 和 4K 按屏幕原始比例采集，不放大低分辨率画面。实际帧率受系统、游戏和编码能力影响。仅共享画面。", 13, muted))
        content.row(text("附近的电脑", 17, ink, true), 22)
        for (host in unpaired) content.row(
            action(host.name + "   ·   扫码配对", R.drawable.ic_screen, false, ::scan)
        )
        if (unpaired.isEmpty()) content.row(text("正在自动查找。未发现新电脑时也可以直接扫码。", 14, muted))
        content.row(
            action("检查更新  ·  v" + updates.version, R.drawable.ic_update) { checkForUpdate(true) },
            24,
        )
        content.row(text("打开应用时定期检查 GitHub 新版本，安装前会请你确认。", 13, muted))
    }

    private fun scan() {
        if (pairing) return
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED)
            requestPermissions(arrayOf(Manifest.permission.CAMERA), CAMERA)
        else startActivityForResult(Intent(this, ScannerActivity::class.java), SCAN)
    }

    private fun start(host: Host) {
        if (Status.active || pairing || awaitingPermission) return
        choice = host
        if (
            Build.VERSION.SDK_INT >= 33 &&
                checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
                    PackageManager.PERMISSION_GRANTED &&
                !prefs.getBoolean("asked", false)
        ) {
            prefs.edit().putBoolean("asked", true).apply()
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTICE)
        } else project()
    }

    private fun project() {
        startActivityForResult(
            getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent(),
            SHARE,
        )
    }

    override fun onRequestPermissionsResult(
        code: Int,
        permissions: Array<out String>,
        grants: IntArray,
    ) {
        super.onRequestPermissionsResult(code, permissions, grants)
        if (code == NOTICE) {
            project()
            return
        }
        if (code == CAMERA && grants.firstOrNull() == PackageManager.PERMISSION_GRANTED) scan()
        else {
            message = "扫码需要相机权限，请在应用设置中允许后重试"
            render()
        }
    }

    override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        super.onActivityResult(code, result, data)
        if (code == SHARE) {
            val target = choice
            choice = null
            if (target == null || result != RESULT_OK || data == null) {
                message = "已取消屏幕共享"
                return
            }
            message = "正在连接 " + target.name
            runCatching {
                    startForegroundService(
                        Intent(this, ProjectionService::class.java)
                            .putExtra("permission", data)
                            .putExtra("quality", quality.ordinal)
                            .putExtra("ip", target.ip)
                            .putExtra("id", target.id)
                    )
                }
                .onFailure { message = "无法启动屏幕共享，请返回前台重试" }
        }
        if (code == SCAN && result == RESULT_OK) {
            val raw = data?.getStringExtra("qr") ?: return
            val hosts = nearby.toMap()
            pairing = true
            message = "正在验证电脑身份…"
            connector.execute {
                val info =
                    runCatching { "已配对 " + pairs.pair(raw, hosts).name }
                        .getOrElse { it.message ?: "配对失败，请重新扫码" }
                main.post {
                    pairing = false
                    message = info
                    render()
                }
            }
        }
    }
}
