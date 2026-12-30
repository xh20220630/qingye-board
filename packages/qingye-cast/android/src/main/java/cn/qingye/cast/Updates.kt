package cn.qingye.cast

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import android.os.storage.StorageManager
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.CancellationException
import javax.net.ssl.HttpsURLConnection
import org.json.JSONArray

private const val REPO = "xh20220630/qingye-board"
private const val MAX_APK = 48 * 1024 * 1024
private const val ASSET = "QingyeCast.apk"
private val tag = Regex("""cast-android-v(\d+\.\d+\.\d+)""")
private val label = Regex("""android-(\d+)-([a-f0-9]{64})""")

internal data class Installed(val code: Long, val name: String)

internal data class Release(
    val code: Long,
    val name: String,
    val sha: String,
    val length: Long,
    val changes: List<String> = emptyList(),
) {
    val url
        get() = "https://github.com/$REPO/releases/download/cast-android-v$name/$ASSET"

    val filename
        get() = "QingyeCast-$code-$sha.apk"

    fun newerThan(local: Installed) = code > local.code && name != local.name

    fun valid() =
        code in 1..2_100_000_000L && length in 1L..MAX_APK.toLong() &&
            tag.matches("cast-android-v$name") && label.matches("android-$code-$sha")
}

internal fun releases(json: String): List<Release> {
    val all = JSONArray(json)
    return buildList {
        for (i in 0 until all.length()) {
            val item = all.optJSONObject(i) ?: continue
            if (item.optBoolean("draft") || item.optBoolean("prerelease")) continue
            val name = tag.matchEntire(item.optString("tag_name"))?.groupValues?.get(1) ?: continue
            val files = item.optJSONArray("assets") ?: continue
            val notes = item.optJSONArray("changes")
            val changes = (0 until minOf(notes?.length() ?: 0, 4)).mapNotNull {
                notes?.optString(it)?.trim()?.take(90)?.takeIf(String::isNotEmpty)
            }
            for (j in 0 until files.length()) {
                val asset = files.optJSONObject(j) ?: continue
                if (asset.optString("name") != ASSET) continue
                val parts = label.matchEntire(asset.optString("label"))?.groupValues ?: continue
                val code = parts[1].toLongOrNull() ?: continue
                val release = Release(code, name, parts[2], asset.optLong("size"), changes)
                if (release.valid()) add(release)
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

internal class UpdateError(message: String) : IOException(message)

internal fun copyPackage(
    input: InputStream,
    output: OutputStream,
    size: Long,
    cancelled: () -> Boolean,
    progress: (Long) -> Unit,
) {
    val buf = ByteArray(32768)
    var received = 0L
    while (true) {
        if (cancelled()) throw CancellationException()
        val n = input.read(buf)
        if (n == -1) break
        if (cancelled()) throw CancellationException()
        received += n
        if (received > size) throw UpdateError("安装包大小与发布记录不符，请重新检查更新。")
        output.write(buf, 0, n)
        progress(received)
    }
    if (received != size) throw UpdateError("下载中断，安装包不完整。请检查网络后重试。")
}

internal class Transfer {
    @Volatile var cancelled = false
        private set
    @Volatile var connection: HttpsURLConnection? = null

    fun cancel() {
        cancelled = true
        val active = connection ?: return
        // 有的系统在关闭 HTTPS 流时会等待当前读取结束，不能阻塞界面线程。
        kotlin.concurrent.thread(name = "cast-cancel") { runCatching { active.disconnect() } }
    }

    fun ensureActive() {
        if (cancelled) throw CancellationException()
    }
}

@Suppress("DEPRECATION")
internal class Updates(private val app: Context) {
    private val pm = app.packageManager
    private val flags =
        if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES
        else PackageManager.GET_SIGNATURES
    val prefs = app.getSharedPreferences("cast.updates", Context.MODE_PRIVATE)
    private val folder = File(app.cacheDir, "updates")
    private fun file(release: Release) = File(folder, release.filename)

    fun installed(): Installed {
        val info = pm.getPackageInfo(app.packageName, 0)
        return Installed(info.code(), info.versionName.orEmpty())
    }

    fun firstOpenAfterUpgrade(local: Installed): Boolean {
        if (prefs.getLong("openedVersion", 0) >= local.code) return false
        val info = pm.getPackageInfo(app.packageName, 0)
        prefs.edit().putLong("openedVersion", local.code).apply()
        return info.lastUpdateTime > info.firstInstallTime
    }

    fun available(local: Installed = installed()): Release? =
        Release(
            prefs.getLong("releaseCode", 0),
            prefs.getString("name", "").orEmpty(),
            prefs.getString("hash", "").orEmpty(),
            prefs.getLong("length", 0),
            prefs.getString("changes", "").orEmpty().lines().filter(String::isNotBlank),
        ).takeIf { it.valid() && it.newerThan(local) }

    fun due(): Boolean =
        (System.currentTimeMillis() - prefs.getLong("checked", 0L)) !in 0L until 12 * 3600000L

    private fun read(address: String, limit: Long, transfer: Transfer, readBody: (InputStream) -> Unit) {
        var url = URL(address)
        repeat(6) {
            // GitHub 的签名下载地址会重定向，仅允许原站及其 HTTPS 资源域名。
            require(
                url.protocol == "https" && url.port in listOf(-1, 443) && url.userInfo == null &&
                    (url.host == "github.com" || url.host == "api.github.com" ||
                        url.host.endsWith(".githubusercontent.com"))
            )
            val c = url.openConnection() as HttpsURLConnection
            transfer.connection = c
            try {
                transfer.ensureActive()
                c.instanceFollowRedirects = false
                c.useCaches = false
                c.connectTimeout = 7000
                c.readTimeout = 15000
                c.setRequestProperty("User-Agent", "QingyeCast-Android")
                c.setRequestProperty("Cache-Control", "no-cache")
                c.setRequestProperty("Accept-Encoding", "identity")
                if (c.responseCode in listOf(301, 302, 303, 307, 308)) {
                    url = URL(url, c.getHeaderField("Location") ?: throw IOException())
                    return@repeat
                }
                if (c.responseCode != 200 || c.contentLengthLong > limit) throw IOException()
                c.inputStream.use(readBody)
                return
            } finally {
                transfer.connection = null
                c.disconnect()
            }
        }
        throw IOException()
    }

    fun check(manual: Boolean, transfer: Transfer): Release? {
        val fresh = if (manual) "?t=" + System.currentTimeMillis() else ""
        val endpoints = listOf(
            "https://raw.githubusercontent.com/$REPO/cast-updates/latest.json$fresh",
            "https://api.github.com/repos/$REPO/releases?per_page=30",
        )
        val local = installed()
        var latest: Release? = null
        for (endpoint in endpoints) {
            transfer.ensureActive()
            val result = runCatching {
                val limit = 2L * 1024 * 1024
                val data = ByteArrayOutputStream()
                read(endpoint, limit, transfer) { input ->
                    val buffer = ByteArray(16384)
                    while (true) {
                        transfer.ensureActive()
                        val n = input.read(buffer)
                        if (n < 0) break
                        if (data.size() + n > limit) throw IOException()
                        data.write(buffer, 0, n)
                    }
                }
                releases(data.toString("UTF-8")).maxByOrNull { it.code }
            }.getOrNull() ?: continue
            if (latest == null || result.code > latest.code) latest = result
            if (result.code >= local.code) break
        }
        transfer.ensureActive()
        val published = latest ?: throw IOException()
        if ((published.code == local.code) != (published.name == local.name))
            throw UpdateError("发布信息与本机版本不一致，请稍后重新检查。")
        prefs.edit()
            .putLong("checked", System.currentTimeMillis())
            .putLong("releaseCode", published.code)
            .putString("name", published.name)
            .putString("hash", published.sha)
            .putLong("length", published.length)
            .putString("changes", published.changes.joinToString("\n"))
            .apply()
        return published.takeIf { it.newerThan(installed()) }
    }

    fun cached(release: Release) = file(release).length() == release.length

    fun cleanCache(keep: Release?) {
        folder.listFiles()?.forEach {
            if (it.name != keep?.filename && it.isFile && it.extension in listOf("apk", "part"))
                it.delete()
        }
    }

    private fun verify(apk: File, release: Release) {
        val digest = MessageDigest.getInstance("SHA-256")
        apk.inputStream().use { stream ->
            val b = ByteArray(32768)
            while (true) {
                val count = stream.read(b)
                if (count < 0) break
                digest.update(b, 0, count)
            }
        }
        if (apk.length() != release.length ||
            digest.digest().joinToString("") { "%02x".format(it) } != release.sha
        ) throw UpdateError("安装包校验失败，请重新下载。")

        val info = pm.getPackageArchiveInfo(apk.absolutePath, flags)
            ?: throw UpdateError("无法读取安装包，请重新下载。")
        val current = pm.getPackageInfo(app.packageName, flags)
        if (info.packageName != app.packageName || info.code() != release.code ||
            info.versionName != release.name || !release.newerThan(Installed(current.code(), current.versionName.orEmpty()))
        ) throw UpdateError("安装包版本与发布记录不符，或已安装此版本。请重新检查更新。")
        if (current.signers().isNullOrEmpty() || current.signers() != info.signers())
            throw UpdateError("安装包和当前应用的签名不同，无法覆盖安装。请确认使用的是青野设备正式版。")
    }

    fun obtain(release: Release, transfer: Transfer, progress: (Long) -> Unit, verifying: () -> Unit) {
        folder.mkdirs()
        cleanCache(release)
        val apk = file(release)
        if (cached(release)) {
            verifying()
            if (runCatching { verify(apk, release) }.isSuccess) return
        }
        apk.delete()
        transfer.ensureActive()
        val storage = app.getSystemService(Context.STORAGE_SERVICE) as StorageManager
        val space = runCatching { storage.getAllocatableBytes(storage.getUuidForPath(folder)) }.getOrNull()
        if (space != null && space < release.length * 2)
            throw UpdateError("存储空间不足，请清理空间后重新下载。")
        val tmp = File.createTempFile("cast-", ".tmp.apk", folder)
        try {
            progress(0L)
            tmp.outputStream().buffered().use { out ->
                read(release.url, release.length, transfer) { input ->
                    copyPackage(input, out, release.length, { transfer.cancelled }, progress)
                }
            }
            transfer.ensureActive()
            verifying()
            verify(tmp, release)
            transfer.ensureActive()
            if (!tmp.renameTo(apk)) throw UpdateError("无法保存安装包，请检查存储空间。")
        } finally {
            tmp.delete()
        }
    }

    private val installer = pm.packageInstaller

    fun pendingSession() = prefs.getInt("session", -1)

    fun clearSession() {
        prefs.edit().remove("session").remove("target").apply()
    }

    fun abandon() {
        val id = pendingSession()
        clearSession()
        if (id >= 0) runCatching { installer.abandonSession(id) }
    }

    fun install(release: Release) {
        val apk = file(release)
        // 授权页面可能停留很久，恢复后重新核对本机版本、文件和签名。
        verify(apk, release)
        abandon()
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(app.packageName)
            setSize(release.length)
            if (Build.VERSION.SDK_INT >= 31)
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
        }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                session.openWrite("base.apk", 0, release.length).use { output ->
                    apk.inputStream().use { it.copyTo(output) }
                    session.fsync(output)
                }
                val callback = Intent(app, UpdateReceiver::class.java)
                    .setAction(app.packageName + ".install." + id)
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                val result = PendingIntent.getBroadcast(app, id, callback, flags)
                if (!release.newerThan(installed())) throw UpdateError("本机已安装相同或更高版本。")
                if (Status.active) throw UpdateError("请结束投屏后再安装更新。")
                check(prefs.edit().putInt("session", id).putLong("target", release.code).commit())
                session.commit(result.intentSender)
            }
        } catch (e: Exception) {
            clearSession()
            runCatching { installer.abandonSession(id) }
            throw e
        }
    }
}
