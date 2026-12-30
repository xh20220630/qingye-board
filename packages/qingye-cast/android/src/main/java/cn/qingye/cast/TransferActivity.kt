package cn.qingye.cast

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.*
import android.provider.DocumentsContract
import android.text.InputType
import android.text.format.Formatter
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.*
import java.util.concurrent.Executors

private const val OPEN = 10
private const val SAVE = 11

@Suppress("DEPRECATION")
class TransferActivity : CastActivity() {
    private val pairs by lazy { Pairs(this) }
    private lateinit var host: Host
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private lateinit var address: TextView
    private lateinit var status: TextView
    private lateinit var scroll: ScrollView
    private lateinit var list: LinearLayout
    private lateinit var reveal: ImageButton
    private lateinit var draft: EditText
    private lateinit var attach: ImageButton
    private lateinit var sendButton: ImageButton
    private lateinit var cancel: ImageButton
    private var visible = false
    private var revealed = false
    private var history = MessageHistory(-1, "", emptyList())
    private var save: DeviceMessage? = null
    private var operation: DeviceTransfer? = null
    private var polling = false
    private var online = false

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        val id = intent.getStringExtra("id")
        val paired = pairs.saved().find { it.id == id } ?: return finish()
        host = paired.copy(ip = intent.getStringExtra("ip")?.takeIf(::lan) ?: paired.ip)
        val page = column()
        page.row(line().apply {
            addView(iconButton("返回", R.drawable.ic_back) { finish() })
            expand(column().apply {
                row(text(host.name, 18, ink, true).apply { maxLines = 1 }, 0)
                address = text("正在连接…", 12, muted)
                row(address, 0)
            })
            reveal = iconButton("显示内容", R.drawable.ic_eye) {
                revealed = !revealed
                render()
            }
            addView(reveal)
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }, 0)
        list = column().apply { setPadding(dp(14), 0, dp(14), dp(14)) }
        scroll = ScrollView(this).apply { addView(list) }
        page.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        page.row(column().apply {
            setPadding(dp(10), dp(4), dp(10), dp(10))
            row(line().apply {
                status = text("互传使用局域网，关闭电脑端窗口将清空会话", 13, muted)
                expand(status)
                cancel = iconButton("取消文件传输", R.drawable.ic_close) {
                    operation?.cancel()
                    status.text = "正在取消…"
                }.apply { visibility = View.GONE }
                addView(cancel)
            }, 0)
            row(line().apply {
                attach = iconButton("发送文件", R.drawable.ic_upload) {
                    if (operation == null) pick(Intent.ACTION_OPEN_DOCUMENT, OPEN)
                }
                addView(attach)
                draft = EditText(this@TransferActivity).apply {
                    hint = "输入文字"
                    setHintTextColor(muted)
                    setTextColor(ink)
                    textSize = 16f
                    maxLines = 4
                    background = rounded(paper, 14)
                    setPadding(dp(12), dp(10), dp(12), dp(10))
                    inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                        InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    imeOptions = android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                    isSaveEnabled = false
                    importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
                }
                expand(draft)
                sendButton = iconButton("发送文字", R.drawable.ic_send, ::send)
                addView(sendButton)
            }, 6)
        }, 0)
        setContentView(FrameLayout(this).apply {
            setOnApplyWindowInsetsListener { v, i ->
                v.setPadding(i.systemWindowInsetLeft, i.systemWindowInsetTop,
                    i.systemWindowInsetRight, i.systemWindowInsetBottom)
                i
            }
            val width = if (resources.configuration.screenWidthDp > 560) dp(560) else -1
            addView(page, FrameLayout.LayoutParams(width, -1, Gravity.CENTER_HORIZONTAL))
        })
        render()
    }

    override fun onResume() {
        super.onResume()
        visible = true
        poll()
    }

    override fun onPause() {
        visible = false
        main.removeCallbacks(refresh)
        if (revealed) {
            revealed = false
            render()
        }
        super.onPause()
    }

    override fun onDestroy() {
        operation?.cancel()
        worker.shutdownNow()
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }

    private val refresh = Runnable { poll() }

    private fun poll() {
        main.removeCallbacks(refresh)
        if (!visible || polling || operation != null) return
        polling = true
        val revision = history.revision
        worker.execute {
            val result = runCatching { DeviceTransfer(host, pairs).sync(revision) }
            main.post {
                polling = false
                if (isDestroyed || isFinishing) return@post
                result.onSuccess { next ->
                    if (!online) pairs.recent(host)
                    online = true
                    address.setTextColor(green)
                    address.text = getString(R.string.transfer_device, next.code)
                    if (next.items != null) {
                        val changed = next.items.lastOrNull()?.id != history.items?.lastOrNull()?.id
                        history = next
                        render(changed)
                    }
                }.onFailure {
                    online = false
                    address.setTextColor(warning)
                    address.text = (it as? TransferError)?.message ?: "无法连接，请在同一局域网打开青野设备"
                    if (history.revision != -1L) {
                        history = MessageHistory(-1, "", emptyList())
                        revealed = false
                        render()
                    }
                }
                if (visible && operation == null) main.postDelayed(refresh, if (online) 2000 else 4000)
            }
        }
    }

    private fun column() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

    private fun render(toEnd: Boolean = true) {
        reveal.contentDescription = if (revealed) "隐藏内容" else "显示内容"
        reveal.setImageDrawable(symbol(if (revealed) R.drawable.ic_hide else R.drawable.ic_eye, ink))
        list.removeAllViews()
        val items = history.items.orEmpty()
        if (items.isEmpty()) {
            list.row(text("文件与消息", 20, ink, true).apply { gravity = Gravity.CENTER }, 46)
            list.row(text("用下方按钮发送文件或文字。\n收到的内容默认隐藏，点右上角查看。", 14, muted)
                .apply { gravity = Gravity.CENTER })
        }
        for (item in items) {
            val file = item.size >= 0
            val name = if (item.phone) "这部手机" else "电脑"
            val content = if (revealed) item.body else if (file) "文件名已隐藏" else "文字内容已隐藏"
            val meta = if (!file) name else {
                val state = when (item.state) {
                    "waiting" -> if (item.phone) "等待电脑接收" else "待保存 · 10 分钟内有效"
                    "moving" -> "传输中"
                    "saved" -> if (item.phone) "已保存到电脑" else "已保存到手机"
                    "expired" -> "已过期，请重新发送"
                    "cancelled" -> "已取消"
                    else -> "未确认，请检查文件后重试"
                }
                name + " · " + Formatter.formatShortFileSize(this, item.size) + " · " + state
            }
            list.row(group().apply {
                if (item.phone) background = rounded(soft, 18)
                setPadding(dp(14), dp(10), dp(12), dp(12))
                row(text(meta, 12, muted), 0)
                row(line().apply {
                    expand(text(content, 16, if (revealed) ink else muted))
                    if (!file && revealed) addView(iconButton("复制文字", R.drawable.ic_copy) {
                        val clip = ClipData.newPlainText("青野设备", item.body)
                        if (Build.VERSION.SDK_INT >= 33) {
                            clip.description.extras = PersistableBundle().apply {
                                putBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE, true)
                            }
                        }
                        getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
                        status.text = "已复制文字"
                    })
                }, 4)
                if (file && !item.phone && item.state == "waiting") {
                    row(action("另存为", R.drawable.ic_install) {
                        if (operation == null) {
                            save = item
                            pick(Intent.ACTION_CREATE_DOCUMENT, SAVE, item.body)
                        }
                    }, 8)
                }
            }, 8)
        }
        if (toEnd) scroll.post { scroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun pick(action: String, request: Int, name: String? = null) {
        val picker = Intent(action).addCategory(Intent.CATEGORY_OPENABLE)
            .putExtra(Intent.EXTRA_LOCAL_ONLY, true)
        picker.type = if (name == null) "*/*" else "application/octet-stream"
        if (name != null) picker.putExtra(Intent.EXTRA_TITLE, name)
        runCatching { startActivityForResult(picker, request) }
            .onFailure { status.text = "无法打开系统文件选择器" }
    }

    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        val item = save
        save = null
        val uri = data?.data ?: return
        if (result != RESULT_OK || uri.scheme != "content") return
        if (request == OPEN) {
            runTransfer("请在电脑上点「另存为」，2 分钟内有效", true) { call ->
                call.upload(contentResolver, uri, ::progress)
                "文件已保存到电脑"
            }
        } else if (request == SAVE && item != null) {
            runTransfer("正在接收文件…", true) { call ->
                download(call, item, uri)
                "文件已保存到手机"
            }
        }
    }

    private fun download(call: DeviceTransfer, item: DeviceMessage, uri: Uri) {
        try {
            call.download(item, ::progress) {
                contentResolver.openOutputStream(uri, "w")
                    ?: throw TransferError("无法写入文件，请更换保存位置")
            }
        } catch (e: Exception) {
            val removed = runCatching { DocumentsContract.deleteDocument(contentResolver, uri) }.getOrDefault(false)
            if (!removed) throw TransferError("接收中断，请检查所选位置并清理未完成的文件")
            throw e
        }
    }

    private fun send() {
        val text = draft.text.toString()
        if (text.isBlank() || operation != null) return
        runTransfer("正在发送…", false) { call ->
            call.send(text)
            main.post { if (draft.text.toString() == text) draft.text.clear() }
            "文字已发送"
        }
    }

    private fun progress(percent: Int) {
        main.post {
            if (!isDestroyed && operation?.cancelled == false) {
                status.text = if (percent == 100) "正在确认保存…" else getString(R.string.transfer_progress, percent)
            }
        }
    }

    private fun setBusy(busy: Boolean) {
        for (button in listOf(attach, sendButton)) {
            button.isEnabled = !busy
            button.alpha = if (busy) 0.4f else 1f
        }
    }

    private fun runTransfer(label: String, file: Boolean, run: (DeviceTransfer) -> String) {
        if (operation != null) return
        main.removeCallbacks(refresh)
        val call = DeviceTransfer(host, pairs)
        operation = call
        setBusy(true)
        status.text = label
        if (file) cancel.visibility = View.VISIBLE
        worker.execute {
            val result = runCatching { run(call) }
            main.post {
                if (isDestroyed || isFinishing) return@post
                operation = null
                setBusy(false)
                cancel.visibility = View.GONE
                status.text = result.getOrElse {
                    when {
                        it is TransferError -> it.message
                        call.cancelled -> "已取消传输"
                        it is SecurityException -> "没有文件访问权限，请重新选择"
                        else -> "发送或保存未确认，请检查连接和接收记录"
                    }
                }
                poll()
            }
        }
    }
}
