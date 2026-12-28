package cn.qingye.cast

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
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

@Suppress("DEPRECATION")
class MainActivity : Activity() {
    private val dark by lazy {
        (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES
    }
    private val ink
        get() = if (dark) 0xfff4f6f5.toInt() else 0xff192625.toInt()

    private val muted
        get() = if (dark) 0xffb1bdbe.toInt() else 0xff556264.toInt()

    private val green
        get() = if (dark) 0xff6de2ba.toInt() else 0xff087253.toInt()

    private val warning
        get() = if (dark) 0xffffca8e.toInt() else 0xff97520f.toInt()

    private val paper
        get() = if (dark) 0xff222628.toInt() else Color.WHITE

    private val soft
        get() = if (dark) 0xff303638.toInt() else 0xffe8eeed.toInt()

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
    private var recovering = false
    private var selected: String? = null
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
                setPadding(dp(22), dp(10), dp(22), dp(25))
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
                val width = if (resources.configuration.screenWidthDp > 520) dp(520) else -1
                addView(content, FrameLayout.LayoutParams(width, -2, Gravity.CENTER_HORIZONTAL))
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
                if (
                    active != Status.active ||
                        recovering != Status.recovering ||
                        (!active && lastSeen != Status.text)
                ) {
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

    private fun rounded(color: Int, radius: Int = 16) =
        GradientDrawable().apply {
            cornerRadius = dp(radius).toFloat()
            setColor(color)
        }

    private fun group() =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(paper, 20)
            setPadding(dp(18), dp(16), dp(18), dp(18))
        }

    private fun line() = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }

    private fun LinearLayout.expand(v: View) = addView(v, LinearLayout.LayoutParams(0, -2, 1f))

    private fun symbol(icon: Int, color: Int) =
        getDrawable(icon)?.mutate()?.apply { setTint(color) }

    private fun iconButton(label: String, icon: Int, fn: () -> Unit) =
        ImageButton(this).apply {
            contentDescription = label
            setImageDrawable(symbol(icon, ink))
            minimumWidth = dp(48)
            minimumHeight = dp(48)
            background = RippleDrawable(ColorStateList.valueOf(0x33888888), null, rounded(ink, 24))
            setOnClickListener { fn() }
        }

    private fun action(title: String, icon: Int, primary: Boolean = false, fn: () -> Unit): View {
        val color = if (!primary) ink else if (dark) 0xff142120.toInt() else Color.WHITE
        return line().apply {
            gravity = Gravity.CENTER
            minimumHeight = dp(if (primary) 54 else 48)
            isFocusable = true
            contentDescription = title
            setPadding(dp(12), dp(8), dp(12), dp(8))
            background =
                RippleDrawable(
                    ColorStateList.valueOf(0x40888888),
                    rounded(if (primary) ink else soft, 14),
                    null,
                )
            addView(
                text(title, 16, color, true).apply {
                    gravity = Gravity.CENTER
                    compoundDrawablePadding = dp(9)
                    setCompoundDrawablesWithIntrinsicBounds(symbol(icon, color), null, null, null)
                }
            )
            setOnClickListener { fn() }
        }
    }

    private fun option(title: String, value: String, icon: Int, fn: () -> Unit) =
        line().apply {
            isFocusable = true
            minimumHeight = dp(62)
            setPadding(dp(16), dp(10), dp(12), dp(10))
            background = RippleDrawable(ColorStateList.valueOf(0x24888888), rounded(paper), null)
            addView(
                text(title, 15, ink, true).apply {
                    gravity = Gravity.CENTER_VERTICAL
                    compoundDrawablePadding = dp(10)
                    setCompoundDrawablesWithIntrinsicBounds(symbol(icon, ink), null, null, null)
                }
            )
            expand(
                text(value, 14, muted).apply {
                    gravity = Gravity.END or Gravity.CENTER_VERTICAL
                    setPadding(dp(8), 0, 0, 0)
                    compoundDrawablePadding = dp(6)
                    setCompoundDrawablesWithIntrinsicBounds(
                        null,
                        null,
                        symbol(R.drawable.ic_next, muted),
                        null,
                    )
                }
            )
            setOnClickListener { fn() }
        }

    private fun pickQuality() {
        AlertDialog.Builder(this)
            .setTitle("投屏画质")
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

    private fun deviceOptions(host: Host) {
        val dialog = AlertDialog.Builder(this).setTitle(host.name).create()
        dialog.setView(
            group().apply {
                row(text("上次连接地址  " + host.ip, 14, muted), 0)
                row(
                    action("移除这台电脑", R.drawable.ic_unlink) {
                        dialog.dismiss()
                        AlertDialog.Builder(this@MainActivity)
                            .setTitle("移除 " + host.name + "？")
                            .setMessage("只移除这部手机上的记录。下次使用需要重新扫码。")
                            .setNegativeButton("取消", null)
                            .setPositiveButton("移除") { _, _ ->
                                pairs.forget(host.id)
                                selected = null
                                message = ""
                                render()
                            }
                            .show()
                    },
                    18,
                )
            }
        )
        dialog.show()
    }

    private fun scene(height: Int) =
        ImageView(this).apply {
            setImageResource(R.drawable.cast_scene)
            scaleType = ImageView.ScaleType.FIT_CENTER
            adjustViewBounds = true
            maxHeight = dp(height)
        }

    private fun deviceCard(saved: Host) =
        group().apply {
            val online = nearby[saved.id]
            val host = saved.copy(ip = online?.ip ?: saved.ip)
            row(
                line().apply {
                    expand(
                        LinearLayout(this@MainActivity).apply {
                            orientation = LinearLayout.VERTICAL
                            row(text(host.name, 20, ink, true), 0)
                            val state = if (online == null) "上次连接" else "在线"
                            row(
                                text(
                                    state + "  ·  " + host.ip,
                                    14,
                                    if (online == null) muted else green,
                                ),
                                2,
                            )
                        }
                    )
                    addView(
                        iconButton("管理 " + host.name, R.drawable.ic_more) { deviceOptions(host) }
                    )
                },
                0,
            )
            row(action("开始投屏", R.drawable.ic_play, true) { start(host) }, 18)
        }

    private fun render() {
        if (isDestroyed || isFinishing) return
        active = Status.active
        recovering = Status.recovering
        lastSeen = Status.text
        updateText = null
        val linked = pairs.saved()
        val compact = resources.configuration.screenHeightDp < 740
        content.removeAllViews()
        content.row(
            line().apply {
                addView(
                    ImageView(this@MainActivity).apply { setImageResource(R.drawable.ic_cast) },
                    LinearLayout.LayoutParams(dp(32), dp(32)),
                )
                expand(text("青野投屏", 21, ink, true).apply { setPadding(dp(10), 0, 0, 0) })
                if (!active && linked.isNotEmpty())
                    addView(iconButton("扫码添加电脑", R.drawable.ic_scan, ::scan))
                minimumHeight = dp(50)
            },
            0,
        )
        val available = updates.available()
        if (available != null && !active) {
            content.row(
                action(
                    if (updateBusy) "正在处理更新…" else "更新至 " + available.name,
                    R.drawable.ic_update,
                ) {
                    downloadUpdate(available)
                }
            )
        }
        if (updateNotice.isNotEmpty() && !active) content.row(text(updateNotice, 14, muted))
        val empty = linked.isEmpty()
        content.row(
            scene(if (compact) 108 else if (empty || active) 176 else 148),
            if (compact) 10 else 24,
        )
        if (active) {
            content.row(
                text(if (recovering) "正在恢复连接" else "正在共享屏幕", 24, ink, true).apply {
                    gravity = Gravity.CENTER
                },
                18,
            )
            content.row(
                text(Status.device, 15, if (recovering) warning else green, true).apply {
                    gravity = Gravity.CENTER
                },
                4,
            )
            content.row(
                group().apply {
                    updateText = text(Status.text, 15, muted).apply { gravity = Gravity.CENTER }
                    row(updateText!!, 0)
                    row(
                        action(if (recovering) "取消重连" else "停止投屏", R.drawable.ic_stop, true) {
                            startService(
                                Intent(this@MainActivity, ProjectionService::class.java)
                                    .setAction("cn.qingye.cast.STOP")
                            )
                        },
                        20,
                    )
                },
                22,
            )
            val hint = if (recovering) "请保持 Wi-Fi 连接，恢复后将继续本次共享。" else "可以切换到其他应用，随时从通知栏结束共享。"
            content.row(text(hint, 14, muted).apply { gravity = Gravity.CENTER }, 16)
            return
        }

        if (message.isNotEmpty() && message != "投屏已结束") {
            val problem =
                (message == Status.text && Status.failed) ||
                    message.contains("失败") ||
                    message.contains("权限") ||
                    message.contains("过期")
            content.row(
                text(message, 14, if (problem) warning else muted, true).apply {
                    gravity = Gravity.CENTER
                },
                14,
            )
        }
        if (empty) {
            content.row(
                text("连接你的电脑", 25, ink, true).apply { gravity = Gravity.CENTER },
                if (compact) 12 else 18,
            )
            content.row(
                text("在同一局域网的电脑上打开「青野投屏」\n扫描窗口中的配对码", 15, muted).apply { gravity = Gravity.CENTER },
                8,
            )
            content.row(
                action(if (pairing) "正在配对…" else "扫码配对", R.drawable.ic_scan, true, ::scan),
                if (compact) 16 else 24,
            )
        } else {
            val host = linked.find { it.id == selected } ?: linked.first()
            content.row(
                line().apply {
                    expand(text("我的电脑", 16, ink, true))
                    if (linked.size > 1)
                        addView(
                            iconButton("切换电脑", R.drawable.ic_screen) {
                                AlertDialog.Builder(this@MainActivity)
                                    .setTitle("切换电脑")
                                    .setSingleChoiceItems(
                                        linked.map { it.name }.toTypedArray(),
                                        linked.indexOf(host),
                                    ) { d, i ->
                                        selected = linked[i].id
                                        message = ""
                                        d.dismiss()
                                        render()
                                    }
                                    .show()
                            }
                        )
                },
                if (compact) 12 else 20,
            )
            content.row(deviceCard(host), 9)
        }
        val mode = quality.label.substringBefore(" · ")
        val detail = if (quality == Quality.AUTO) "自动" else mode + " · " + quality.fps + " FPS"
        content.row(option("投屏画质", detail, R.drawable.ic_sliders, ::pickQuality), 16)
        val hint =
            when (quality) {
                Quality.FAST -> "优先帧率，实际帧率取决于系统和应用。"
                Quality.QHD,
                Quality.UHD -> "保留屏幕原始比例，画质最高为手机原生分辨率。"
                Quality.AUTO -> "按设备和网络调整画质，最高 120 FPS。"
                else -> "仅共享画面，实际帧率取决于手机和网络。"
            }
        content.row(text(hint, 13, muted).apply { setPadding(dp(5), 0, 0, 0) }, 7)
        val unpaired = nearby.values.filter { h -> linked.none { it.id == h.id } }
        if (empty || unpaired.isNotEmpty()) {
            content.row(text("附近的电脑", 16, ink, true), if (compact) 14 else 23)
            for (host in unpaired) content.row(
                option(host.name, "扫码配对", R.drawable.ic_screen, ::scan),
                8,
            )
            if (unpaired.isEmpty()) content.row(text("正在局域网中查找…", 14, muted), 7)
        }
        content.row(
            option("检查更新", "v" + updates.version, R.drawable.ic_update) { checkForUpdate(true) },
            if (compact) 14 else 22,
        )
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
                val result = runCatching { pairs.pair(raw, hosts) }
                main.post {
                    pairing = false
                    message =
                        result.fold(
                            {
                                selected = it.id
                                "配对成功，可以开始投屏"
                            },
                            { it.message ?: "配对失败，请重新扫码" },
                        )
                    render()
                }
            }
        }
    }
}
