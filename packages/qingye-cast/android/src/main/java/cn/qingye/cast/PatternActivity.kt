package cn.qingye.cast

import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView

@Suppress("DEPRECATION")
class PatternActivity : CastActivity() {
    private lateinit var root: FrameLayout
    private var chart: PatternView? = null
    private var limit = 0
    private var summary = ""
    private var sequence = emptyList<TestStage>()
    private var index = 0
    private val results = mutableListOf<String>()
    private val advance = Runnable { next() }
    private val peak: Int
        get() {
            val display = windowManager.defaultDisplay
            val active = display.mode
            val hz = display.supportedModes.filter {
                it.physicalWidth == active.physicalWidth && it.physicalHeight == active.physicalHeight
            }.maxOfOrNull { it.refreshRate } ?: active.refreshRate
            return (hz + .5f).toInt().coerceIn(1, 240)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        root = FrameLayout(this)
        setContentView(root)
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT
            ) { if (chart == null) finish() else menu() }
        }
        menu()
    }

    private fun menu() {
        finishStage()
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.attributes = window.attributes.apply { preferredRefreshRate = 0f }
        window.decorView.systemUiVisibility = if (dark) View.SYSTEM_UI_FLAG_VISIBLE else
            View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        root.removeAllViews()
        val page = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        page.row(line().apply {
            addView(iconButton("返回", R.drawable.ic_back) { finish() })
            expand(text("画面测试", 18, ink, true).apply { gravity = Gravity.CENTER })
            addView(View(context), LinearLayout.LayoutParams(dp(48), dp(48)))
        }, 0)
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(18), dp(6), dp(18), dp(22))
        }
        val max = peak
        val status = if (Status.active) "正在投屏 · 建议先在电脑开始性能录制" else "本机预览 · 开始投屏后可在电脑同步查看"
        body.row(group().apply {
            row(text(status, 14, green, true), 0)
            row(text("60 秒综合测试", 23, ink, true), 10)
            row(text("先看色阶、360p 与原生细节，再依次测试 30、60、最高帧率和快速滚动。静态图不持续送帧。", 14, muted), 6)
            row(action("开始综合测试", R.drawable.ic_play, true) { start(testSequence(max)) }, 16)
        }, 4)
        if (summary.isNotEmpty()) body.row(group().apply {
            row(text("上次测试 · 本机绘制", 15, ink, true), 0)
            row(text(summary, 14, muted), 8)
        })
        body.row(text("单项测试", 17, ink, true), 22)
        body.row(text("动态目标 · 当前分辨率支持最高 $max Hz。点击画面返回，横屏可放大测试图。", 14, muted), 5)
        body.row(line().apply {
            background = rounded(soft, 16)
            setPadding(dp(4), dp(4), dp(4), dp(4))
            for (rate in listOf(30, 60, 90, 120).filter { it < max } + 0) {
                expand(text(if (rate == 0) "最高" else "$rate", 15, if (rate == limit) green else muted, true).apply {
                    gravity = Gravity.CENTER
                    minimumHeight = dp(48)
                    isSelected = rate == limit
                    contentDescription = if (rate == 0) "最高 $max FPS" else "$rate FPS"
                    if (isSelected) background = rounded(paper, 12)
                    setOnClickListener {
                        limit = rate
                        val rates = parent as LinearLayout
                        for (i in 0 until rates.childCount) {
                            val button = rates.getChildAt(i) as android.widget.TextView
                            button.isSelected = button === this
                            button.setTextColor(if (button.isSelected) green else muted)
                            button.background = if (button.isSelected) rounded(paper, 12) else null
                        }
                    }
                })
            }
        }, 10)
        for (pattern in TestPattern.entries) {
            body.row(option(pattern.title, pattern.hint, if (pattern.moving) R.drawable.ic_play else R.drawable.ic_screen) {
                val fps = if (pattern.moving) limit.takeIf { it in 1..max } ?: max else 0
                start(listOf(TestStage(pattern, fps)))
            }, 9)
        }
        body.row(text("绘制 FPS 是手机生成的新画面数。接收和显示数据请看电脑性能看板。", 13, muted), 14)
        page.addView(ScrollView(this).apply { addView(body) }, LinearLayout.LayoutParams(-1, 0, 1f))
        page.setOnApplyWindowInsetsListener { v, insets ->
            v.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            insets
        }
        val width = if (resources.configuration.screenWidthDp > 550) dp(550) else -1
        root.addView(page, FrameLayout.LayoutParams(width, -1, Gravity.CENTER_HORIZONTAL))
        page.requestApplyInsets()
    }

    private fun start(stages: List<TestStage>) {
        sequence = stages
        index = 0
        results.clear()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_FULLSCREEN or
            View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
        showStage()
    }

    private fun showStage() {
        root.removeAllViews()
        val stage = sequence[index]
        val step = if (sequence.size > 1) "${index + 1}/${sequence.size}  ·  ${stage.seconds} 秒" else "单项测试"
        val view = PatternView(this, stage, step)
        view.setOnClickListener { menu() }
        chart = view
        root.addView(view)
        val rate = if (stage.pattern.moving) peak.toFloat() else 0f
        window.attributes = window.attributes.apply { preferredRefreshRate = rate }
        if (Build.VERSION.SDK_INT >= 35) view.requestedFrameRate = rate
        view.begin()
        if (stage.seconds > 0) root.postDelayed(advance, stage.seconds * 1000L)
    }

    private fun next() {
        finishStage()
        if (++index < sequence.size) showStage() else menu()
    }

    private fun finishStage() {
        root.removeCallbacks(advance)
        val current = chart ?: return
        current.stop()?.let { results.add(it) }
        chart = null
        summary = results.joinToString("\n")
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (chart == null) menu()
    }

    override fun onPause() {
        if (chart != null) menu()
        super.onPause()
    }

    override fun onKeyUp(keyCode: Int, event: android.view.KeyEvent): Boolean {
        if (Build.VERSION.SDK_INT < 33 && keyCode == android.view.KeyEvent.KEYCODE_BACK &&
            !event.isCanceled && chart != null) {
            menu()
            return true
        }
        return super.onKeyUp(keyCode, event)
    }
}
