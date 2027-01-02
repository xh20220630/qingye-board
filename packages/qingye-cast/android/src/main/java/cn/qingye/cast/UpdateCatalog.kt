package cn.qingye.cast

import org.json.JSONArray

internal const val REPO = "xh20220630/qingye-board"
private const val STABLE_APK = "QingyeCast.apk"
private val version = Regex("""(\d+\.\d+\.\d+)(?:-preview\.([1-9]\d{0,8}))?""")
private val label = Regex("""android-(\d+)-([a-f0-9]{64})""")

internal enum class Channel(val title: String) {
    STABLE("正式版"), PREVIEW("预测试版")
}

internal data class Installed(val code: Long, val name: String) {
    val base = name.substringBefore("-preview.")
    val preview = version.matchEntire(name)?.groupValues?.get(2)?.toIntOrNull()
    val channel get() = if (preview == null) Channel.STABLE else Channel.PREVIEW

    fun matchesTarget(target: Long, targetName: String?) =
        target > 0 && (code > target || (code == target && (targetName == null || name == targetName)))
}

internal data class Release(
    val code: Long,
    val name: String,
    val sha: String,
    val length: Long,
    val changes: List<String> = emptyList(),
) {
    val build = Installed(code, name)
    val asset get() = if (build.preview == null) STABLE_APK else "QingyeCast-$name.apk"
    val url get() = "https://github.com/$REPO/releases/download/cast-android-v${build.base}/$asset"
    val filename get() = "QingyeCast-$code-$sha.apk"

    fun canInstallOver(local: Installed): Boolean {
        if (code < local.code || name == local.name) return false
        if (code > local.code) return build.base != local.base
        // 同一正式版下的安装包共享 versionCode，仅允许双向切换渠道或推进预测试序号。
        if (build.base != local.base || !version.matches(local.name)) return false
        return build.channel != local.channel || (build.preview ?: 0) > (local.preview ?: 0)
    }

    fun valid() =
        code in 1..2_100_000_000L && length in 1L..(48L * 1024 * 1024) &&
            version.matches(name) && label.matches("android-$code-$sha")
}

internal data class UpdateCatalog(val stable: Release, val preview: Release?) {
    fun forChannel(channel: Channel) = if (channel == Channel.PREVIEW) preview else stable
}

internal fun catalog(releases: List<Release>): UpdateCatalog? {
    val stable = releases.filter { it.build.channel == Channel.STABLE }.maxByOrNull { it.code } ?: return null
    val preview = releases.filter {
        it.build.base == stable.name && it.code == stable.code && it.build.preview != null
    }.maxByOrNull { it.build.preview ?: 0 }
    return UpdateCatalog(stable, preview)
}

private fun changes(notes: JSONArray?) = (0 until minOf(notes?.length() ?: 0, 4)).mapNotNull {
    notes?.optString(it)?.trim()?.take(90)?.takeIf(String::isNotEmpty)
}

internal fun assetRelease(base: String, asset: String, metadata: String, size: Long, notes: List<String>): Release? {
    val name = if (asset == STABLE_APK) base else asset.removePrefix("QingyeCast-").removeSuffix(".apk")
    val parts = label.matchEntire(metadata)?.groupValues ?: return null
    val code = parts[1].toLongOrNull() ?: return null
    return Release(code, name, parts[2], size, notes).takeIf {
        it.valid() && it.build.base == base && it.asset == asset
    }
}

internal fun releases(json: String): List<Release> {
    val all = JSONArray(json)
    return buildList {
        for (i in 0 until all.length()) {
            val item = all.optJSONObject(i) ?: continue
            if (item.optBoolean("draft") || item.optBoolean("prerelease")) continue
            val tag = item.optString("tag_name")
            if (!tag.startsWith("cast-android-v")) continue
            val base = tag.removePrefix("cast-android-v")
            val files = item.optJSONArray("assets") ?: continue
            for (j in 0 until files.length()) {
                val asset = files.optJSONObject(j) ?: continue
                val filename = asset.optString("name")
                val notes = if (filename == STABLE_APK) item else asset
                assetRelease(base, filename, asset.optString("label"), asset.optLong("size"),
                    changes(notes.optJSONArray("changes")))?.let { add(it) }
            }
        }
    }
}
