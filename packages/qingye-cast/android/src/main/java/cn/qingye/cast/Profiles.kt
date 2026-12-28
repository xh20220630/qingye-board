package cn.qingye.cast

import kotlin.math.*

// 前五项顺序与 1.0 中保存的偏好一致。
internal enum class Quality(
    val label: String,
    val edge: Int,
    val short: Int,
    val fps: Int,
    val mbps: Int,
) {
    AUTO("自动 · 原生优先 · 最高 120 FPS", 3200, 1440, 120, 64),
    FAST("极速 · 高帧优先 · 120 FPS", 2560, 1440, 120, 52),
    BALANCED("均衡 · 1080p / 90 FPS", 1920, 1080, 90, 32),
    CLEAR("高清 · 2K / 60 FPS", 3200, 1440, 60, 48),
    ECO("省电 · 720p / 30 FPS", 1280, 720, 30, 8),
    QHD("2K · 原生比例 · 最高 120 FPS", 3200, 1440, 120, 68),
    UHD("4K · 原生比例 · 最高 120 FPS", 3840, 2160, 120, 100),
}

internal data class Candidate(val edge: Int, val short: Int, val fps: Int) {
    fun dimensions(w: Int, h: Int, wAlign: Int, hAlign: Int): Pair<Int, Int> {
        val scale = minOf(1.0, edge.toDouble() / max(w, h), short.toDouble() / min(w, h))
        fun align(v: Int, a: Int) = floor(v * scale / a + 0.000001).toInt() * a
        return align(w, max(2, wAlign)) to align(h, max(2, hAlign))
    }
}

internal fun modes(q: Quality, tier: Int, modern: Boolean): List<Candidate> {
    val edges =
        listOf(
            3840 to 2160,
            3200 to 1440,
            2560 to 1440,
            2400 to 1080,
            1920 to 1080,
            1600 to 900,
            1280 to 720,
            960 to 540,
        )
    val limit =
        minOf(
            q.edge,
            if (modern) 3840 else 2400,
            when (tier) {
                0 -> 3840
                1 -> 2560
                2 -> 1920
                3 -> 1600
                else -> 1280
            },
        )
    val rates =
        listOf(120, 90, 60, 30).filter {
            it <= q.fps &&
                it <=
                    when (tier) {
                        0,
                        1 -> 120
                        2 -> 90
                        else -> 60
                    }
        }
    val sizes = edges.filter { (w, h) -> w <= limit && h <= q.short }
    val candidates = sizes.flatMap { (w, h) -> rates.map { Candidate(w, h, it) } }
    return candidates
        .filter { it.edge >= 1280 || it.fps <= 60 }
        .sortedBy {
            when (q) {
                Quality.FAST -> -it.fps
                Quality.AUTO ->
                    if (it.edge >= 1920 && it.fps >= 60) -it.fps else if (it.fps >= 60) 0 else 1
                else -> if (it.fps < 60) 1 else 0
            }
        }
}

internal fun targetRate(w: Int, h: Int, fps: Int, q: Quality): Int {
    val pixels = w.toDouble() * h
    val bitsPerPixel = if (pixels > 4800000) 0.145 else 0.202
    val rate = pixels * 60 * bitsPerPixel * (fps / 60.0).pow(0.74)
    return rate.roundToInt().coerceIn(4_000_000, q.mbps * 1_000_000)
}

// 重新投屏时先留出大关键帧与纠错包的空间，再按接收报告逐步探测带宽。
internal fun initialRate(mode: VideoMode): Int {
    val ceiling = if (mode.width.toLong() * mode.height > 5_000_000) 46_000_000 else 32_000_000
    return min(mode.rate, max(mode.rate / 2, ceiling))
}

// 用持续拥塞决定是否换档。收到关键帧请求本身不能说明带宽不足。
internal class RateControl {
    var tier = 0
        private set

    private var bad = 0
    private var good = 0
    private var lastChange = -30000L
    private var lastSample = -500L
    private var lastRate = -2000L
    private var pressure = false
    var hot = false
        private set

    fun thermal(severe: Boolean, now: Long) {
        hot = severe
        if (severe && tier < 3) change(3, now)
    }

    private fun change(next: Int, now: Long) {
        tier = next
        lastChange = now
        good = 0
        bad = 0
    }

    fun update(now: Long, fraction: Int, overloaded: Boolean, current: Int, target: Int): Int {
        // 拥塞通知和接收报告可能相隔几毫秒，保留本周期出现过的背压。
        pressure = pressure || overloaded
        if (now - lastSample < 400 || (fraction < 0 && !pressure)) return current
        lastSample = now
        val slow = pressure
        pressure = false
        val floor = min(target, max(4_000_000, target * 2 / 5))
        if (fraction >= 3 || slow) {
            good = 0
            bad = (bad + if (fraction >= 10) 2 else 1).coerceAtMost(16)
            if (bad >= 9 && tier < 4 && now - lastChange >= 10000 && (current <= floor || slow))
                change(tier + 1, now)
            if (bad >= 2 && now - lastRate >= 1200) {
                lastRate = now
                val percent = if (fraction >= 10) 70L else 84L
                return (current * percent / 100).toInt().coerceIn(min(floor, current), current)
            }
        } else {
            bad = max(0, bad - 1)
            good++
            if (good >= 28 && tier > 0 && !hot && now - lastChange >= 20000 && current >= target)
                change(tier - 1, now)
            if (good >= 3 && now - lastRate >= 1000 && current < target) {
                lastRate = now
                return min(target, current + max(1_000_000, target / 18))
            }
        }
        return current
    }
}
