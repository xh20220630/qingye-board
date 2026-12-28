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
                3, THERMAL_TIER -> 1600
                else -> 1280
            },
        )
    val cap = when (tier) {
        THERMAL_TIER -> 60
        4 -> 90
        else -> 120
    }
    val rates = listOf(120, 90, 60, 30).filter { it <= min(q.fps, cap) }
    val sizes = edges.filter { (w, h) -> w <= limit && h <= q.short }
    val candidates = sizes.flatMap { (w, h) -> rates.map { Candidate(w, h, it) } }
    return candidates
        .filter { it.edge >= 1280 || it.fps <= 60 }
        .sortedBy {
            when (q) {
                Quality.FAST -> -it.fps
                Quality.AUTO, Quality.QHD, Quality.UHD ->
                    if (it.edge >= min(1920, limit) && it.fps >= 60) -it.fps
                    else if (it.fps >= 60) 0 else 1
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

private const val THERMAL_TIER = 5

internal class RateControl {
    var tier = 0
        private set
    val hot get() = tier == THERMAL_TIER

    private var bad = 0
    private var good = 0
    private var atFloorSince = -1L
    private var lastChange = -30000L
    private var lastSample = -500L
    private var lastRate = -2000L
    private var pressure = false
    private var peakLoss = -1
    private var beforeHeat = 0
    private var lastHot = 0L

    fun thermal(severe: Boolean, now: Long) {
        if (severe) {
            lastHot = now
            if (!hot) {
                beforeHeat = tier
                change(THERMAL_TIER, now)
            }
        } else if (hot && now - lastHot >= 10000) {
            change(max(2, beforeHeat), now)
        }
    }

    private fun change(next: Int, now: Long) {
        tier = next
        lastChange = now
        good = 0
        bad = 0
        atFloorSince = -1
    }

    fun update(now: Long, fraction: Int, overloaded: Boolean, current: Int, target: Int): Int {
        // 背压和接收报告不同步，一个采样周期内以最差的一次为准。
        pressure = pressure || overloaded
        peakLoss = max(peakLoss, fraction)
        if (now - lastSample < 400 || (peakLoss < 0 && !pressure)) return current
        if (now - lastSample > 1500) {
            good = 0
            bad = 0
            atFloorSince = -1
        }
        lastSample = now
        val slow = pressure
        val loss = peakLoss
        pressure = false
        peakLoss = -1
        val floor = min(target, max(4_000_000, target * 2 / 5))
        if (loss >= 3 || slow) {
            good = 0
            bad = (bad + if (loss >= 10) 2 else 1).coerceAtMost(16)
            // 只有连续在码率下限仍跟不上才重建编码器。滚动与大关键帧常造成单次突峰。
            if (current <= floor && tier < 4) {
                if (atFloorSince < 0) atFloorSince = now
                val hold = if (tier == 3) 8000L else 3500L
                if (now - atFloorSince >= hold && now - lastChange >= 8000)
                    change(tier + 1, now)
            } else atFloorSince = -1
            if (bad >= 2 && now - lastRate >= 750 && current > floor) {
                lastRate = now
                val percent = if (loss >= 10) 70L else 84L
                return max(floor, (current * percent / 100).toInt())
            }
        } else {
            atFloorSince = -1
            bad = max(0, bad - 1)
            good++
            if (good >= 20 && tier > 0 && !hot && now - lastChange >= 12000 && current >= target)
                change(tier - 1, now)
            if (good >= 3 && now - lastRate >= 1000 && current < target) {
                lastRate = now
                return min(target, current + max(1_000_000, target / 16))
            }
        }
        return current
    }
}
