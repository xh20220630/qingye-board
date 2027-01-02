package cn.qingye.cast

import android.app.Application
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import java.util.concurrent.Executors

internal enum class Phase {
    IDLE, CHECKING, CURRENT, NO_PREVIEW, OFFER, DOWNLOADING, VERIFYING, PERMISSION, READY,
    PREPARING, CONFIRMING, INSTALLED, DOWNLOAD_FAILED, FAILED
}

internal data class UpdateState(
    val phase: Phase,
    val release: Release? = null,
    val bytes: Long = 0,
    val detail: String = "",
    val channel: Channel = release?.build?.channel ?: Channel.STABLE,
) {
    val busy get() = when (phase) {
        Phase.CHECKING, Phase.DOWNLOADING, Phase.VERIFYING, Phase.PREPARING, Phase.CONFIRMING -> true
        else -> false
    }
}

// 同一进程只允许一份下载。界面销毁时只解绑观察者，旋转屏幕不会重复提交安装。
class CastApplication : Application() {
    internal val updates by lazy { UpdateCenter(this) }
}

internal class UpdateCenter(private val app: CastApplication) {
    companion object {
        fun from(context: Context) = (context.applicationContext as CastApplication).updates
    }

    private val store = Updates(app)
    private val worker = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private var request: Transfer? = null
    private var confirmation: Intent? = null
    private var lastCheck: Long? = null
    private var catalog: UpdateCatalog? = null
    var local = store.installed()
        private set
    var state = offer()
        private set
    var observe: ((UpdateState) -> Unit)? = null
    var onHomeChange: (() -> Unit)? = null

    init {
        val keep = state.release
        worker.execute { store.cleanCache(keep) }
        refreshLocal()
        if (store.firstOpenAfterUpgrade(local) && state.phase == Phase.IDLE)
            show(UpdateState(Phase.INSTALLED, channel = local.channel))
    }

    private fun offer(release: Release? = store.available(local)): UpdateState {
        if (release == null) return UpdateState(Phase.IDLE, channel = local.channel)
        return UpdateState(if (store.cached(release)) Phase.READY else Phase.OFFER, release)
    }

    private fun select(versions: UpdateCatalog, channel: Channel) {
        val release = versions.forChannel(channel)
        val update = release?.takeIf { it.canInstallOver(local) }
        show(when {
            update != null -> offer(update)
            release == null -> UpdateState(Phase.NO_PREVIEW, channel = channel)
            else -> UpdateState(Phase.CURRENT, channel = channel)
        })
    }

    fun switchTo(channel: Channel) {
        if (Status.active || state.busy || channel == state.channel) return
        val versions = catalog
        if (versions == null) check(true, channel) else select(versions, channel)
    }

    fun leavePage() {
        if (state.phase in listOf(Phase.OFFER, Phase.CURRENT, Phase.NO_PREVIEW, Phase.FAILED) &&
            state.channel != local.channel) {
            catalog?.let { select(it, local.channel) }
        }
    }

    private fun show(next: UpdateState) {
        val old = state
        state = next
        if (old.phase != next.phase || old.release != next.release) onHomeChange?.invoke()
        observe?.invoke(next)
    }

    fun refreshLocal() {
        local = store.installed()
        val target = store.prefs.getLong("target", 0)
        if (local.matchesTarget(target, store.prefs.getString("targetName", null)) ||
            state.release?.canInstallOver(local) == false) {
            request?.cancel()
            request = null
            confirmation = null
            store.clearSession()
            worker.execute { store.cleanCache(null) }
            catalog = null
            show(UpdateState(Phase.INSTALLED, channel = local.channel))
        }
    }

    fun check(manual: Boolean, channel: Channel = if (manual) state.channel else local.channel) {
        if (Status.active || state.busy) return
        val now = SystemClock.elapsedRealtime()
        if (!manual && (lastCheck?.let { now - it < 12 * 3600000L } == true || !store.due())) return
        lastCheck = now
        val job = Transfer()
        request = job
        val previous = state
        catalog = null
        show(UpdateState(Phase.CHECKING, previous.release?.takeIf { it.build.channel == channel }, channel = channel))
        worker.execute {
            val result = runCatching { store.check(manual, job) }
            main.post {
                if (request !== job) return@post
                request = null
                result.fold(
                    {
                        catalog = it
                        val preferred = if (it.preview == null && it.stable.code > local.code)
                            Channel.STABLE else local.channel
                        store.remember(it.forChannel(preferred)?.takeIf { release -> release.canInstallOver(local) })
                        select(it, if (manual) channel else preferred)
                        if (!manual && previous.phase == Phase.INSTALLED && state.release == null)
                            show(previous)
                    },
                    {
                        if (!manual && observe == null) show(previous)
                        else show(UpdateState(Phase.FAILED, state.release, channel = channel, detail =
                            (it as? UpdateError)?.message ?: "暂时无法连接 GitHub，请检查网络后重试。"))
                    },
                )
            }
        }
    }

    fun cancel() {
        if (state.phase !in listOf(Phase.CHECKING, Phase.DOWNLOADING)) return
        request?.cancel()
        request = null
        show(if (state.phase == Phase.DOWNLOADING) offer(state.release) else offer())
    }

    fun download() {
        val release = state.release ?: return
        if (state.busy || Status.active) return
        val job = Transfer()
        request = job
        store.remember(release)
        show(UpdateState(Phase.DOWNLOADING, release))
        worker.execute {
            var last = 0L
            val result = runCatching {
                store.obtain(release, job, { bytes ->
                    val now = SystemClock.elapsedRealtime()
                    if (bytes == 0L || bytes == release.length || now - last >= 80) {
                        last = now
                        main.post {
                            if (request === job) show(UpdateState(Phase.DOWNLOADING, release, bytes))
                        }
                    }
                }, {
                    main.post { if (request === job) show(UpdateState(Phase.VERIFYING, release)) }
                })
            }
            main.post {
                if (request !== job) return@post
                request = null
                result.fold(
                    {
                        show(UpdateState(Phase.READY, release))
                        if (observe != null && !Status.active) install()
                    },
                    {
                        show(UpdateState(Phase.DOWNLOAD_FAILED, release, detail =
                            (it as? UpdateError)?.message ?: "下载中断，请检查网络和存储空间后重试。"))
                    },
                )
            }
        }
    }

    fun install() {
        refreshLocal()
        val release = state.release ?: return
        if (state.busy || Status.active) return
        if (!store.cached(release)) {
            show(UpdateState(Phase.DOWNLOAD_FAILED, release, detail = "安装包已被系统清理，请重新下载。"))
            return
        }
        if (!app.packageManager.canRequestPackageInstalls()) {
            show(UpdateState(Phase.PERMISSION, release))
            return
        }
        show(UpdateState(Phase.PREPARING, release))
        worker.execute {
            runCatching { store.install(release) }.onFailure {
                if (it is UpdateError && !Status.active) store.cleanCache(null)
                main.post {
                    show(UpdateState(Phase.FAILED, release, detail =
                        (it as? UpdateError)?.message ?: "无法启动安装，请检查安装权限和可用空间。"))
                }
            }
        }
    }

    fun takeConfirmation() = confirmation.also { confirmation = null }

    fun installerUnavailable() {
        show(UpdateState(Phase.READY, state.release, detail = "未能打开系统安装界面，请重试。"))
    }

    @Suppress("DEPRECATION")
    fun result(intent: Intent) {
        val id = store.pendingSession()
        if (id < 0 || intent.action != app.packageName + ".install." + id ||
            intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != id
        ) return
        val result = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        if (result == PackageInstaller.STATUS_SUCCESS) {
            refreshLocal()
            if (state.phase == Phase.INSTALLED) return
        }
        if (result == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            confirmation = intent.getParcelableExtra(Intent.EXTRA_INTENT) ?: return installerUnavailable()
            show(UpdateState(Phase.CONFIRMING, state.release))
            return
        }
        confirmation = null
        store.clearSession()
        val detail = when (result) {
            PackageInstaller.STATUS_FAILURE_ABORTED -> "已取消安装，安装包已保留。"
            PackageInstaller.STATUS_FAILURE_STORAGE -> "存储空间不足，请清理空间后重试。"
            PackageInstaller.STATUS_FAILURE_BLOCKED -> "系统限制了安装，请检查允许安装应用的设置。"
            PackageInstaller.STATUS_FAILURE_CONFLICT -> "安装与现有应用冲突，请核对版本和应用签名。"
            PackageInstaller.STATUS_FAILURE_INVALID -> "系统未接受此安装包，请重新检查更新。"
            else -> "系统未完成更新，请核对本机版本后重试。"
        }
        show(UpdateState(if (result == PackageInstaller.STATUS_FAILURE_ABORTED) Phase.READY else Phase.FAILED,
            state.release, detail = detail))
    }
}

class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        UpdateCenter.from(context).result(intent)
    }
}
