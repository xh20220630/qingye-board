package cn.qingye.cast

import android.content.Context
import android.graphics.*
import android.os.SystemClock
import android.view.Choreographer
import android.view.View
import kotlin.math.min
import kotlin.math.roundToInt

@android.annotation.SuppressLint("ViewConstructor")
internal class PatternView(
    context: Context,
    private val stage: TestStage,
    step: String,
) : View(context), Choreographer.FrameCallback {
    private val stepLabel = "$step    ·    点按返回"
    private val frameClock = PatternClock(stage.fps)
    private val choreographer = Choreographer.getInstance()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val mono = Typeface.create("monospace", Typeface.BOLD)
    private val area = RectF()
    private val low = if (stage.pattern == TestPattern.VIDEO)
        Bitmap.createBitmap(640, 360, Bitmap.Config.ARGB_8888).also { drawDetail(Canvas(it), 640, 360, Paint()) }
        else null
    private var started = 0L
    private var windowStart = 0L
    private var count = 0
    private var previousCount = 0
    private var measured = 0
    private var lastDrawn = -1L
    private var active = false
    private var counter = "000000"
    private var rate = "测量中"
    private var header = ""

    init {
        isFocusable = true
        contentDescription = stage.pattern.title + "，点按返回"
    }

    fun begin() {
        active = true
        started = SystemClock.elapsedRealtime()
        windowStart = started
        PatternMonitor.current = PatternStats(stage.pattern.id, stage.fps, 0, 0)
        if (stage.pattern.moving) choreographer.postFrameCallback(this)
        postDelayed(report, 1000)
    }

    // 静态图只更新诊断数据，不能为了刷新计时器让录屏持续产生新画面。
    private val report = object : Runnable {
        override fun run() {
            if (!active) return
            val now = SystemClock.elapsedRealtime()
            measured = ((count - previousCount) * 1000.0 / (now - windowStart).coerceAtLeast(1)).roundToInt()
            previousCount = count
            windowStart = now
            rate = "绘制 $measured FPS"
            PatternMonitor.current = PatternStats(stage.pattern.id, stage.fps, measured,
                (now - started).coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
            postDelayed(this, 1000)
        }
    }

    fun stop(): String? {
        active = false
        choreographer.removeFrameCallback(this)
        removeCallbacks(report)
        PatternMonitor.current = null
        val duration = SystemClock.elapsedRealtime() - started
        if (!stage.pattern.moving || duration < 500) return null
        val fps = (count * 1000.0 / duration).roundToInt()
        return "${stage.pattern.title}  ·  目标 ${stage.fps}  /  绘制 $fps FPS"
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!active) return
        if (frameClock.advance(frameTimeNanos)) invalidate()
        choreographer.postFrameCallback(this)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        val sw = min(w, (h * 16L / 9).toInt())
        val sh = min(h, (w * 9L / 16).toInt())
        val left = ((w - sw) / 2).toFloat()
        val top = ((h - sh) / 2).toFloat()
        area.set(left, top, left + sw, top + sh)
        val spec = when {
            stage.pattern.moving -> "目标 ${stage.fps} FPS"
            low != null -> "640 × 360"
            else -> "$sw × $sh"
        }
        header = "${stage.pattern.title}    $spec"
    }

    override fun onDraw(canvas: Canvas) {
        canvas.drawColor(Color.BLACK)
        if (stage.pattern.moving && lastDrawn != frameClock.slot && frameClock.slot >= 0) {
            lastDrawn = frameClock.slot
            count++
            counter = lastDrawn.toString().padStart(6, '0')
        }
        canvas.save()
        canvas.translate(area.left, area.top)
        val w = area.width().toInt()
        val h = area.height().toInt()
        canvas.clipRect(0, 0, w, h)
        if (low != null) {
            canvas.scale(w / 640f, h / 360f)
            canvas.drawBitmap(low, 0f, 0f, paint)
            canvas.restore()
            canvas.save()
            canvas.translate(area.left, area.top)
        } else when (stage.pattern) {
            TestPattern.DETAIL -> drawDetail(canvas, w, h, paint)
            TestPattern.COLOR -> drawColors(canvas, w, h, paint)
            else -> motion(canvas, w, h)
        }
        canvas.scale(w / 960f, h / 540f)
        paint.color = 0xff101b26.toInt()
        canvas.drawRect(0f, 0f, 960f, 54f, paint)
        paint.color = Color.WHITE
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textSize = 23f
        canvas.drawText(header, 20f, 36f, paint)
        paint.textAlign = Paint.Align.RIGHT
        paint.textSize = 20f
        canvas.drawText(stepLabel, 940f, 35f, paint)
        paint.textAlign = Paint.Align.LEFT
        canvas.restore()
    }

    private fun motion(c: Canvas, w: Int, h: Int) {
        val slot = lastDrawn.coerceAtLeast(0)
        val seconds = (slot % (stage.fps * 60)) / stage.fps.toFloat()
        c.save()
        c.scale(w / 960f, h / 540f)
        paint.color = 0xff102234.toInt()
        c.drawRect(0f, 0f, 960f, 540f, paint)
        paint.typeface = mono
        if (stage.pattern == TestPattern.SCROLL) {
            val offset = seconds * 480
            val first = (offset / 60).toInt()
            paint.textSize = 23f
            for (i in 0..8) {
                val n = (first + i) % 480
                val y = 55f + i * 60f - offset % 60
                paint.color = if (n % 2 == 0) 0xff21415a.toInt() else 0xff12283e.toInt()
                c.drawRect(0f, y, 960f, y + 60, paint)
                paint.color = Color.WHITE
                c.drawText(ROWS[n], 20f, y + 39, paint)
                for (j in 0..21) {
                    val x = 715f + j * 10
                    paint.color = COLORS[(j + n) % COLORS.size]
                    c.drawRect(x, y + 8, x + 6, y + 52, paint)
                }
            }
        } else {
            for (i in 0..2) {
                val y = 82f + 90 * i
                val x = 160f + (seconds * (180 shl i)) % 720
                paint.textSize = 20f
                paint.color = 0xffc6d9e7.toInt()
                c.drawText(SPEEDS[i], 18f, y + 36, paint)
                for (j in 0..12) c.drawRect(160f + j * 60, y + 12, 162f + j * 60, y + 42, paint)
                paint.color = COLORS[i + 1]
                c.drawRoundRect(x, y, x + 54, y + 54, 8f, 8f, paint)
                paint.color = Color.BLACK
                c.drawRect(x + 25, y + 7, x + 29, y + 47, paint)
            }
            for (i in 0 until 30) {
                paint.color = if (i.toLong() == slot % 30) Color.WHITE else 0xff31526b.toInt()
                c.drawRect(31f + i * 30, 366f, 57f + i * 30, 419f, paint)
            }
        }
        paint.color = 0xff0b151f.toInt()
        c.drawRect(0f, 444f, 960f, 540f, paint)
        paint.color = Color.WHITE
        paint.textSize = 45f
        c.drawText(counter, 24f, 509f, paint)
        paint.textSize = 25f
        c.drawText(rate, 253f, 502f, paint)
        for (i in 0..11) {
            paint.color = if ((slot shr (11 - i)) and 1L == 1L) 0xff59dfbc.toInt() else 0xff2b4754.toInt()
            c.drawRect(568f + 31 * i, 473f, 594f + 31 * i, 511f, paint)
        }
        c.restore()
    }

    companion object {
        private val SPEEDS = arrayOf("1/4 ×", "1/2 ×", "1 ×")
        private val ROWS = Array(480) { "${it.toString().padStart(3, '0')}    青野设备  /  QINGYE    0123456789    AaBbCc" }
        private val COLORS = intArrayOf(Color.LTGRAY, Color.YELLOW, Color.CYAN, Color.GREEN,
            Color.MAGENTA, Color.RED, Color.BLUE, Color.BLACK)
    }
}
