package cn.qingye.cast

internal enum class TestPattern(val id: Int, val title: String, val hint: String, val moving: Boolean = false) {
    MOTION(1, "运动与跳帧", "跟踪方块和帧号", true),
    SCROLL(2, "快速滚动", "查看细字和拖影", true),
    VIDEO(3, "360p 模拟片源", "640 × 360 放大"),
    DETAIL(4, "原生清晰度", "同图对照 · 细线"),
    COLOR(5, "色彩与灰阶", "色条、暗部和渐变"),
}

internal data class TestStage(val pattern: TestPattern, val fps: Int, val seconds: Int = 0)

internal fun testSequence(peak: Int) = listOf(
    TestStage(TestPattern.COLOR, 0, 6),
    TestStage(TestPattern.VIDEO, 0, 7),
    TestStage(TestPattern.DETAIL, 0, 7),
    TestStage(TestPattern.MOTION, minOf(30, peak), 10),
    TestStage(TestPattern.MOTION, minOf(60, peak), 10),
    TestStage(TestPattern.MOTION, peak, 10),
    TestStage(TestPattern.SCROLL, peak, 10),
)

// 按垂直同步时间定位帧号。回调迟到时直接跳过错过的时隙，不补画、不累计计时误差。
internal class PatternClock(private val fps: Int) {
    private var start = -1L
    var slot = -1L
        private set

    fun advance(vsync: Long): Boolean {
        if (start < 0) start = vsync
        val elapsed = vsync - start
        val next = (elapsed * fps + 1_000_000L) / 1_000_000_000L
        if (next <= slot) return false
        slot = next
        return true
    }
}

internal data class PatternStats(val id: Int, val target: Int, val drawn: Int, val elapsedMs: Int)

internal object PatternMonitor {
    @Volatile var current: PatternStats? = null
}
