package cn.qingye.cast

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.net.URL
import java.security.MessageDigest
import javax.net.ssl.HttpsURLConnection
import org.json.JSONArray

private const val REPO = "xh20220630/qingye-board"
private const val MAX_APK = 48 * 1024 * 1024
private const val ASSET = "QingyeCast.apk"

internal data class Release(val code: Long, val name: String, val sha: String, val length: Long) {
    val url
        get() = "https://github.com/$REPO/releases/download/cast-android-v$name/$ASSET"
}

internal fun releases(json: String): List<Release> {
    val all = JSONArray(json)
    return buildList {
        for (i in 0 until all.length()) {
            val item = all.getJSONObject(i)
            if (item.optBoolean("draft") || item.optBoolean("prerelease")) continue
            val match =
                Regex("""cast-android-v(\d+\.\d+\.\d+)""").matchEntire(item.optString("tag_name"))
                    ?: continue
            val files = item.optJSONArray("assets") ?: continue
            for (j in 0 until files.length()) {
                val asset = files.getJSONObject(j)
                if (asset.optString("name") != ASSET) continue
                val label =
                    Regex("""android-(\d+)-([a-f0-9]{64})""").matchEntire(asset.optString("label"))
                        ?: continue
                val code = label.groupValues[1].toLongOrNull() ?: continue
                val length = asset.optLong("size")
                if (length in 1L..MAX_APK.toLong())
                    add(Release(code, match.groupValues[1], label.groupValues[2], length))
            }
        }
    }
}

@Suppress("DEPRECATION")
private fun PackageInfo.code() =
    if (Build.VERSION.SDK_INT >= 28) longVersionCode else versionCode.toLong()

@Suppress("DEPRECATION")
private fun PackageInfo.signers() =
    if (Build.VERSION.SDK_INT >= 28) signingInfo?.apkContentsSigners?.toSet()
    else signatures?.toSet()

@Suppress("DEPRECATION")
internal class Updates(private val activity: Activity) {
    private val pm = activity.packageManager
    private val flags =
        if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES
        else PackageManager.GET_SIGNATURES
    private val current = pm.getPackageInfo(activity.packageName, flags)
    private val prefs = activity.getSharedPreferences("cast.updates", Activity.MODE_PRIVATE)
    val version
        get() = current.versionName

    private val folder
        get() = File(activity.cacheDir, "updates")

    private val apk
        get() = File(folder, ASSET)

    fun available(): Release? {
        val code = prefs.getLong("releaseCode", 0)
        if (code <= current.code()) return null
        return Release(
            code,
            prefs.getString("name", "")!!,
            prefs.getString("hash", "")!!,
            prefs.getLong("length", 0),
        )
    }

    fun due(): Boolean =
        (System.currentTimeMillis() - prefs.getLong("checked", 0L)) !in 0L until 12 * 3600000L

    private fun read(address: String, limit: Int, out: OutputStream) {
        var url = URL(address)
        repeat(6) {
            // GitHub 的下载重定向使用短期签名地址。任何跳转都不得降级到明文或离开 GitHub。
            require(
                url.protocol == "https" &&
                    url.port in listOf(-1, 443) &&
                    url.userInfo == null &&
                    (url.host == "github.com" ||
                        url.host == "api.github.com" ||
                        url.host.endsWith(".githubusercontent.com"))
            )
            val c = url.openConnection() as HttpsURLConnection
            try {
                c.instanceFollowRedirects = false
                c.connectTimeout = 7000
                c.readTimeout = 15000
                c.setRequestProperty("User-Agent", "QingyeCast-Android")
                c.setRequestProperty("Accept-Encoding", "identity")
                if (c.responseCode in listOf(301, 302, 303, 307, 308)) {
                    url = URL(url, c.getHeaderField("Location") ?: throw IOException())
                    return@repeat
                }
                if (c.responseCode != 200 || c.contentLengthLong > limit) throw IOException()
                c.inputStream.use { input ->
                    val buf = ByteArray(32768)
                    var size = 0
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        size += n
                        if (Thread.currentThread().isInterrupted || size > limit)
                            throw IOException()
                        out.write(buf, 0, n)
                    }
                }
                return
            } finally {
                c.disconnect()
            }
        }
        throw IOException()
    }

    fun check(): Release? {
        // 独立的静态清单不占用局域网共享出口的 GitHub API 配额。
        val latest = listOf(
            "https://raw.githubusercontent.com/$REPO/cast-updates/latest.json",
            "https://api.github.com/repos/$REPO/releases?per_page=30",
        ).firstNotNullOfOrNull { endpoint ->
            runCatching {
                val data = ByteArrayOutputStream()
                read(endpoint, 2 * 1024 * 1024, data)
                releases(data.toString("UTF-8")).maxByOrNull { it.code }
            }.getOrNull()
        } ?: throw IOException()
        prefs
            .edit()
            .putLong("checked", System.currentTimeMillis())
            .putLong("releaseCode", latest.code)
            .putString("name", latest.name)
            .putString("hash", latest.sha)
            .putLong("length", latest.length)
            .apply()
        return latest.takeIf { it.code > current.code() }
    }

    private fun verify(file: File, release: Release) {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { stream ->
            val b = ByteArray(32768)
            while (true) {
                val count = stream.read(b)
                if (count < 0) break
                digest.update(b, 0, count)
            }
        }
        check(
            file.length() == release.length &&
                digest.digest().joinToString("") { "%02x".format(it) } == release.sha
        ) {
            "更新包校验失败，请重新下载"
        }
        val info = pm.getPackageArchiveInfo(file.absolutePath, flags) ?: error("无法读取更新包")
        check(
            info.packageName == activity.packageName &&
                info.code() == release.code &&
                info.code() > current.code() &&
                info.versionName == release.name
        ) {
            "更新包版本不匹配"
        }
        check(!current.signers().isNullOrEmpty() && current.signers() == info.signers()) {
            "安装签名不同，请使用青野投屏迁移包升级"
        }
    }

    fun download(release: Release) {
        folder.mkdirs()
        if (apk.exists() && runCatching { verify(apk, release) }.isSuccess) return
        val tmp = File.createTempFile("cast-", ".apk", folder)
        try {
            tmp.outputStream().buffered().use { read(release.url, release.length.toInt(), it) }
            verify(tmp, release)
            check(tmp.renameTo(apk)) { "更新包保存失败，请检查空间" }
        } finally {
            tmp.delete()
        }
    }

    fun install(): Boolean {
        if (!pm.canRequestPackageInstalls()) {
            activity.startActivity(
                Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + activity.packageName),
                )
            )
            return false
        }
        val uri = FileProvider.getUriForFile(activity, activity.packageName + ".updates", apk)
        activity.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        )
        return true
    }
}
