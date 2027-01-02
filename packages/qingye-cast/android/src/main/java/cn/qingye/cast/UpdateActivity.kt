package cn.qingye.cast

import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.ClipDrawable
import android.graphics.drawable.LayerDrawable
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.widget.*
import java.util.Locale

@Suppress("DEPRECATION")
class UpdateActivity : CastActivity() {
    private val center by lazy { UpdateCenter.from(this) }
    private lateinit var body: LinearLayout
    private lateinit var footer: LinearLayout
    private lateinit var refresh: ImageButton
    private lateinit var scroll: ScrollView
    private lateinit var meter: ProgressBar
    private lateinit var percent: TextView
    private lateinit var amount: TextView
    private var rendered: UpdateState? = null
    private var awaitingPermission = false
    private var awaitingInstaller = false
    private val compact get() = resources.configuration.screenHeightDp < 700

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        awaitingPermission = saved?.getBoolean("permission") == true
        awaitingInstaller = saved?.getBoolean("installer") == true
        val page = column()
        page.row(line().apply {
            addView(iconButton("返回", R.drawable.ic_back) { finish() })
            expand(centered("应用更新", 18, ink, true))
            refresh = iconButton("重新检查更新", R.drawable.ic_refresh) { center.check(true) }
            addView(refresh)
            setPadding(dp(8), dp(4), dp(8), dp(4))
        }, 0)
        body = column().apply { setPadding(dp(22), 0, dp(22), dp(16)) }
        scroll = ScrollView(this).apply { addView(body) }
        page.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        footer = column().apply { setPadding(dp(22), dp(6), dp(22), dp(if (compact) 12 else 22)) }
        page.row(footer, 0)
        setContentView(FrameLayout(this).apply {
            setOnApplyWindowInsetsListener { v, i ->
                v.setPadding(i.systemWindowInsetLeft, i.systemWindowInsetTop,
                    i.systemWindowInsetRight, i.systemWindowInsetBottom)
                i
            }
            val width = if (resources.configuration.screenWidthDp > 520) dp(520) else -1
            addView(page, FrameLayout.LayoutParams(width, -1, Gravity.CENTER_HORIZONTAL))
        })
        if (saved == null && intent.getBooleanExtra("check", false)) center.check(true, center.local.channel)
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        out.putBoolean("permission", awaitingPermission)
        out.putBoolean("installer", awaitingInstaller)
    }

    override fun onResume() {
        super.onResume()
        if (Status.active) return finish()
        center.refreshLocal()
        center.observe = ::render
        if (awaitingPermission) {
            awaitingPermission = false
            if (packageManager.canRequestPackageInstalls()) center.install()
        }
        if (awaitingInstaller) {
            awaitingInstaller = false
            // 少数安装器返回前没有发送最终广播，留出回调时间，再恢复可重试入口。
            footer.postDelayed({
                if (!isFinishing && !isDestroyed && hasWindowFocus() &&
                    center.state.phase == Phase.CONFIRMING
                ) {
                    center.refreshLocal()
                    if (center.state.phase == Phase.CONFIRMING) center.installerUnavailable()
                }
            }, 4000)
        }
        render(center.state)
    }

    override fun onPause() {
        center.observe = null
        if (isFinishing) center.leavePage()
        super.onPause()
    }

    private fun settings() {
        awaitingPermission = true
        try {
            startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
        } catch (_: Exception) {
            awaitingPermission = false
            Toast.makeText(this, "请在系统设置中允许青野设备安装应用。", Toast.LENGTH_LONG).show()
        }
    }

    private fun column() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

    private fun centered(title: String, sp: Int, color: Int, bold: Boolean = false) =
        text(title, sp, color, bold).apply { gravity = Gravity.CENTER }

    private fun mark(small: Boolean) = FrameLayout(this).apply {
        val diameter = if (small) 92 else 124
        val accent = if (dark) 0xff6de2ba.toInt() else 0xff07825e.toInt()
        for (d in listOf(diameter, diameter - 24)) {
            addView(View(context).apply {
                background = rounded(Color.argb(if (dark) 19 else 14,
                    Color.red(accent), Color.green(accent), Color.blue(accent)), d)
            }, FrameLayout.LayoutParams(dp(d), dp(d), Gravity.CENTER))
        }
        val size = dp(if (small) 54 else 72)
        addView(ImageView(context).apply { setImageResource(R.drawable.ic_cast) },
            FrameLayout.LayoutParams(size, size, Gravity.CENTER))
    }

    private fun size(bytes: Long) = String.format(Locale.ROOT, "%.2f MB", bytes / 1_000_000.0)

    private fun progress(bytes: Long, total: Long) {
        val value = (bytes * 1000 / total).toInt().coerceIn(0, 1000)
        meter.progress = value
        percent.text = getString(R.string.update_percentage, value / 10)
        amount.text = getString(R.string.update_amount, size(bytes), size(total))
    }

    private fun downloadPanel(release: Release) = group().apply {
        percent = text("", 20, green, true).apply { fontFeatureSettings = "tnum" }
        amount = text("", 14, muted).apply { fontFeatureSettings = "tnum" }
        row(line().apply {
            expand(text("正在下载", 16, ink, true))
            addView(percent)
        }, 0)
        meter = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 1000
            contentDescription = "下载进度"
            val fill = ClipDrawable(rounded(green, 5), Gravity.START, ClipDrawable.HORIZONTAL)
            progressDrawable = LayerDrawable(arrayOf(rounded(soft, 5), fill)).apply {
                setId(0, android.R.id.background)
                setId(1, android.R.id.progress)
            }
        }
        addView(meter, LinearLayout.LayoutParams(-1, dp(8)).apply { topMargin = dp(12) })
        row(amount, 10)
        progress(0, release.length)
    }

    private fun notes(changes: List<String>) = group().apply {
        row(text("本次更新", 17, ink, true), 0)
        for (change in changes) {
            row(line().apply {
                gravity = Gravity.TOP
                addView(View(context).apply { background = rounded(green, 4) },
                    LinearLayout.LayoutParams(dp(6), dp(6)).apply {
                        topMargin = dp(8)
                        marginEnd = dp(12)
                    })
                expand(text(change, 15, ink))
            }, 12)
        }
    }

    private fun status(title: String, message: String, loading: Boolean, error: Boolean) =
        group().apply {
            val color = if (error) warning else green
            row(line().apply {
                if (loading) addView(ProgressBar(context).apply {
                    indeterminateTintList = ColorStateList.valueOf(green)
                }, LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(10) })
                expand(text(title, 16, color, true).apply {
                    accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
                })
            }, 0)
            if (message.isNotEmpty()) row(text(message, 15, muted), 7)
        }

    private fun channels(state: UpdateState) = line().apply {
        background = rounded(soft, 16)
        setPadding(dp(4), dp(4), dp(4), dp(4))
        for (channel in Channel.entries) {
            val selected = channel == state.channel
            expand(centered(channel.title, 15, if (selected) green else muted, selected).apply {
                minimumHeight = dp(48)
                isSelected = selected
                isFocusable = true
                isEnabled = !state.busy
                if (selected) background = rounded(paper, 12)
                setOnClickListener { center.switchTo(channel) }
            })
        }
    }

    private fun render(state: UpdateState) {
        if (rendered?.copy(bytes = state.bytes) == state) {
            if (state.phase == Phase.DOWNLOADING) progress(state.bytes, requireNotNull(state.release).length)
            return
        }
        rendered = state
        val phase = state.phase
        val local = center.local
        val release = state.release?.takeUnless { phase == Phase.CHECKING }
        val current = phase == Phase.CURRENT || phase == Phase.INSTALLED || phase == Phase.NO_PREVIEW
        refresh.visibility = if (state.busy || current || phase == Phase.FAILED || phase == Phase.IDLE)
            View.INVISIBLE else View.VISIBLE
        body.removeAllViews()
        footer.removeAllViews()
        scroll.scrollTo(0, 0)
        val focused = release != null && phase != Phase.OFFER
        val small = compact || focused || resources.configuration.fontScale > 1.2f
        body.row(channels(state), 6)
        if (resources.configuration.screenHeightDp > 500) body.row(mark(small), if (small) 4 else 16)
        val returning = state.channel == Channel.STABLE && local.channel == Channel.PREVIEW
        val heading = when (phase) {
            Phase.CURRENT -> "已是最新" + state.channel.title
            Phase.NO_PREVIEW -> "暂无预测试版"
            Phase.INSTALLED -> "更新成功"
            Phase.CHECKING -> "正在检查" + state.channel.title
            else -> release?.let { state.channel.title + " " + it.name } ?: "青野设备"
        }
        body.row(centered(heading, if (small) 21 else 24, ink, true), if (small) 6 else 12)
        val subtitle = "当前" + local.channel.title + " " + local.name +
            if (release != null) "   ·   " + size(release.length) else ""
        body.row(centered(subtitle, 14, muted), 6)
        val guide = when {
            phase == Phase.NO_PREVIEW -> "最新正式版下还没有预测试包，可切换到正式版查看更新。"
            phase != Phase.OFFER && phase != Phase.CURRENT -> null
            returning -> "切回后保留配对和设置，后续只提醒正式版更新。"
            state.channel == Channel.PREVIEW -> "预测试功能可能不稳定。你可以随时切回正式版。"
            else -> "正式版只提醒稳定更新。想试用新功能，可切换到预测试版。"
        }
        if (guide != null) body.row(centered(guide, 14, muted), 12)

        val panel = when (phase) {
            Phase.CHECKING -> status("正在获取发布信息…", "", true, false)
            Phase.DOWNLOADING -> downloadPanel(requireNotNull(release)).also { progress(state.bytes, release.length) }
            Phase.VERIFYING -> status("正在校验安装包", "核对文件完整性、应用签名和版本号。", true, false)
            Phase.PERMISSION -> status("允许安装更新", "请在系统设置中允许青野设备安装应用。返回后，在系统弹窗中确认更新。", false, false)
            Phase.READY -> status("安装包已下载", state.detail.ifEmpty { "安装前将再次核对版本和签名。" }, false, false)
            Phase.PREPARING -> status("正在准备安装", "校验完成后将打开系统安装界面。", true, false)
            Phase.CONFIRMING -> status("等待系统确认", "请在系统安装界面确认更新。", true, false)
            Phase.DOWNLOAD_FAILED -> status("下载未完成", state.detail, false, true)
            Phase.FAILED -> status(if (release == null) "检查失败" else "更新未完成", state.detail, false, true)
            else -> null
        }
        if (panel != null) body.row(panel, if (small) 16 else 28)
        if (!release?.changes.isNullOrEmpty()) body.row(notes(release.changes), if (panel == null) 28 else 14)

        val hint = when (phase) {
            Phase.OFFER -> "安装前会校验版本和应用签名"
            Phase.DOWNLOADING -> "返回首页后会继续下载"
            Phase.PERMISSION -> "安装包已通过校验"
            Phase.READY -> "无需重新下载"
            else -> null
        }
        if (hint != null) footer.row(centered(hint, 13, muted).apply {
            if (phase == Phase.OFFER || phase == Phase.PERMISSION) {
                val icon = symbol(R.drawable.ic_verified, green)
                icon?.setBounds(0, 0, dp(17), dp(17))
                compoundDrawablePadding = dp(5)
                setCompoundDrawables(icon, null, null, null)
                gravity = Gravity.CENTER_VERTICAL
            }
        }.let { label -> line().apply { gravity = Gravity.CENTER; addView(label) } }, 0)

        val button = when (phase) {
            Phase.CHECKING -> action("取消检查", R.drawable.ic_close, fn = center::cancel)
            Phase.DOWNLOADING -> action("取消下载", R.drawable.ic_close, fn = center::cancel)
            Phase.DOWNLOAD_FAILED -> action("重新下载", R.drawable.ic_refresh, true, center::download)
            Phase.OFFER -> action(when {
                returning -> "下载并切回正式版"
                state.channel == Channel.PREVIEW -> "下载预测试版"
                else -> "下载更新"
            }, R.drawable.ic_update, true, center::download)
            Phase.READY -> action("继续安装", R.drawable.ic_install, true, center::install)
            Phase.PERMISSION -> action("前往设置", R.drawable.ic_next, true, ::settings)
            Phase.INSTALLED -> action("完成", R.drawable.ic_install, true) { finish() }
            Phase.IDLE, Phase.FAILED, Phase.CURRENT, Phase.NO_PREVIEW ->
                action("重新检查", R.drawable.ic_refresh, true) { center.check(true) }
            else -> null
        }
        if (button != null) footer.row(button, if (hint != null) 12 else 0)
        if (phase == Phase.CONFIRMING) {
            val prompt = center.takeConfirmation() ?: return
            awaitingInstaller = true
            try {
                startActivity(prompt)
            } catch (_: Exception) {
                awaitingInstaller = false
                center.installerUnavailable()
            }
        }
    }
}
