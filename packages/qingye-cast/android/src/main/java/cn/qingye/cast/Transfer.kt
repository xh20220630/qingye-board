package cn.qingye.cast

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import java.io.*
import java.security.MessageDigest
import org.json.JSONObject

internal const val MAX_FILE = 2L * 1024 * 1024 * 1024
internal const val MAX_TEXT = 8192
private const val MAX_REPLY = 2 * 1024 * 1024

internal data class DeviceMessage(
    val id: Long,
    val phone: Boolean,
    val body: String,
    val size: Long,
    val state: String,
)

internal data class MessageHistory(val revision: Long, val code: String, val items: List<DeviceMessage>?)

internal class TransferError(message: String) : IOException(message)

internal fun copyVerifiedBytes(
    input: InputStream,
    output: OutputStream,
    size: Long,
    progress: (Int) -> Unit,
): ByteArray {
    require(size in 0..MAX_FILE)
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(65536)
    var done = 0L
    var percent = -1
    while (done < size) {
        val n = input.read(buffer, 0, minOf(size - done, buffer.size.toLong()).toInt())
        if (n <= 0) throw EOFException()
        digest.update(buffer, 0, n)
        output.write(buffer, 0, n)
        done += n
        val next = (100 * done / size).toInt()
        if (next != percent) {
            progress(next)
            percent = next
        }
    }
    return digest.digest()
}

internal fun readFrame(input: InputStream): ByteArray {
    val data = ByteArrayOutputStream()
    while (data.size() < MAX_REPLY) {
        when (val b = input.read()) {
            -1 -> throw EOFException()
            10 -> return data.toByteArray()
            else -> data.write(b)
        }
    }
    throw TransferError("回复过长，请更新电脑端")
}

private fun response(input: InputStream): JSONObject {
    val reply = JSONObject(String(readFrame(input), Charsets.UTF_8))
    if (reply.optInt("v") != 1) throw TransferError("请将电脑上的青野设备更新到支持互传的版本")
    if (reply.has("error")) throw TransferError(reply.getString("error").take(80))
    return reply
}

internal class DeviceTransfer(private val host: Host, private val pairs: Pairs) {
    @Volatile private var active: Link? = null
    @Volatile var cancelled = false
        private set

    fun cancel() {
        cancelled = true
        active?.let { link -> Thread { link.close() }.start() }
    }

    private fun <T> exchange(
        action: String,
        args: JSONObject,
        run: (DataInputStream, OutputStream) -> T,
    ): T {
        val request = args.put("op", "share").put("v", 1).put("action", action)
            .put("token", pairs.token(host.id))
        if (cancelled) throw InterruptedIOException()
        Link(host.ip, host.id).use { link ->
            active = link
            try {
                if (cancelled) throw InterruptedIOException()
                link.socket.soTimeout = 12000
                val output = link.socket.outputStream
                output.write((request.toString() + "\n").toByteArray())
                output.flush()
                // 下载时 JSON 和文件可能来自同一条 TLS 记录，始终复用同一个缓冲流。
                val input = DataInputStream(BufferedInputStream(link.socket.inputStream, 65536))
                return run(input, output)
            } finally {
                active = null
            }
        }
    }

    fun sync(since: Long) = exchange("sync", JSONObject().put("since", since)) { input, _ ->
        val data = response(input)
        val items = data.optJSONArray("items")?.let { array ->
            List(array.length()) { i ->
                val item = array.getJSONObject(i)
                DeviceMessage(item.getLong("id"), item.getBoolean("phone"), item.getString("body"),
                    item.optLong("size", -1), item.optString("state"))
            }
        }
        MessageHistory(data.getLong("revision"), data.getString("device"), items)
    }

    fun send(text: String) {
        if (text.isBlank()) throw TransferError("请输入文字")
        if (text.toByteArray().size > MAX_TEXT) throw TransferError("文字过长，请分段发送（最多 8 KB）")
        exchange("text", JSONObject().put("text", text)) { input, _ ->
            check(response(input).getBoolean("ok"))
        }
    }

    fun upload(resolver: ContentResolver, uri: Uri, progress: (Int) -> Unit) {
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val (name, size) = resolver.query(uri, columns, null, null, null)?.use { cursor ->
            if (!cursor.moveToFirst()) throw TransferError("无法读取文件信息，请重新选择")
            val index = cursor.getColumnIndex(OpenableColumns.SIZE)
            val size = if (index >= 0 && !cursor.isNull(index)) cursor.getLong(index) else -1
            cursor.getString(cursor.getColumnIndexOrThrow(OpenableColumns.DISPLAY_NAME)) to size
        } ?: throw TransferError("无法读取文件，请检查权限")
        if (size < 0) throw TransferError("无法确定文件大小，请先保存到手机再发送")
        if (size > MAX_FILE) throw TransferError("单个文件不能超过 2 GB")
        if (name.isNullOrEmpty() || name.length > 240) throw TransferError("请修改文件名后重试")
        val args = JSONObject().put("name", name).put("size", size)
        exchange("upload", args) { input, output ->
            var status = response(input)
            while (status.optBoolean("wait")) status = response(input)
            check(status.getBoolean("ready"))
            val hash = resolver.openInputStream(uri)?.use { source ->
                val hash = copyVerifiedBytes(source, output, size, progress)
                if (source.read() != -1) throw TransferError("文件大小已变化，请重新选择")
                hash
            } ?: throw TransferError("无法打开文件，请检查权限")
            output.write(hash)
            output.flush()
            check(response(input).getBoolean("ok"))
        }
    }

    fun download(item: DeviceMessage, progress: (Int) -> Unit, open: () -> OutputStream) {
        exchange("download", JSONObject().put("id", item.id)) { input, output ->
            check(response(input).getLong("size") == item.size)
            val actual = open().use { copyVerifiedBytes(input, it, item.size, progress) }
            val expected = ByteArray(32)
            input.readFully(expected)
            if (!MessageDigest.isEqual(actual, expected)) throw TransferError("校验失败，请让电脑重新发送")
            if (cancelled) throw InterruptedIOException()
            // 文件已经校验并关闭，丢失最后的回执不应删除本机的完整文件。
            runCatching {
                output.write(1)
                output.flush()
            }
        }
    }
}
