package cn.qingye.cast

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.net.*
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.net.ssl.*
import org.json.JSONObject

internal const val PORT = 43991
private const val KEY = "qy-cast-pairing"

internal data class Host(val id: String, val name: String, val ip: String)

internal fun String.unhex(): ByteArray {
    require(length % 2 == 0 && matches(Regex("[0-9a-f]+")))
    return ByteArray(length / 2) { substring(it * 2, it * 2 + 2).toInt(16).toByte() }
}

internal fun lan(ip: String): Boolean {
    if (!ip.matches(Regex("[0-9]{1,3}(\\.[0-9]{1,3}){3}"))) return false
    val address = runCatching { InetAddress.getByName(ip) }.getOrNull() ?: return false
    return address is Inet4Address && (address.isSiteLocalAddress || address.isLinkLocalAddress)
}

internal class Pairs(context: Context) {
    private val prefs = context.getSharedPreferences("cast", Context.MODE_PRIVATE)

    private fun secret(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY, null) as? SecretKey)?.let {
            return it
        }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(
                    KEY,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return generator.generateKey()
    }

    fun remember(host: Host, token: String) {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, secret())
        cipher.updateAAD(host.id.toByteArray())
        val bytes = cipher.iv + cipher.doFinal(token.toByteArray())
        check(
            prefs
                .edit()
                .putString("token." + host.id, Base64.encodeToString(bytes, Base64.NO_WRAP))
                .putString("name." + host.id, host.name)
                .putString("ip." + host.id, host.ip)
                .putString("last", host.id)
                .commit()
        ) {
            "无法保存配对，请检查存储空间"
        }
    }

    fun token(id: String): String {
        val data =
            Base64.decode(prefs.getString("token.$id", null) ?: error("请重新扫码配对"), Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, secret(), GCMParameterSpec(128, data, 0, 12))
        cipher.updateAAD(id.toByteArray())
        return String(cipher.doFinal(data, 12, data.size - 12), Charsets.UTF_8)
    }

    fun saved(): List<Host> =
        prefs.all.keys
            .filter { it.startsWith("name.") }
            .map {
                val id = it.substringAfter('.')
                Host(id, prefs.getString(it, "")!!, prefs.getString("ip.$id", "")!!)
            }
            .sortedByDescending { it.id == prefs.getString("last", null) }

    fun recent(host: Host) {
        prefs.edit().putString("ip." + host.id, host.ip).putString("last", host.id).apply()
    }

    fun forget(id: String) {
        prefs.edit().remove("token.$id").remove("name.$id").remove("ip.$id").apply()
    }

    fun pair(qr: String, nearby: Map<String, Host>): Host {
        val parts = qr.split('|')
        require(
            parts.size == 4 && parts[0] == "QYC1" && parts[2].length == 64 && parts[3].length == 32
        ) {
            "请扫描青野电脑端的配对二维码"
        }
        val pin = parts[2]
        val hosts =
            (listOfNotNull(nearby[pin]?.ip) + parts[1].split(',')).distinct().filter(::lan).take(16)
        for (ip in hosts) {
            val link = runCatching { Link(ip, pin) }.getOrNull() ?: continue
            link.use {
                val data = it.request("pair", parts[3])
                val host = Host(pin, data.getString("name"), ip)
                remember(host, data.getString("token"))
                return host
            }
        }
        error("电脑无法连接。请确认在同一局域网，允许青野通过 Windows 防火墙后重新扫码")
    }
}

internal class Link(val ip: String, pin: String) : Closeable {
    val socket: SSLSocket

    init {
        require(lan(ip) && pin.length == 64)
        val expected = pin.unhex()
        // 二维码固定接收端证书。广播地址即使被替换，也必须先完成同一身份的握手。
        val trust =
            object : X509TrustManager {
                override fun getAcceptedIssuers() = emptyArray<X509Certificate>()

                override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
                    throw CertificateException("不接受客户端证书")
                }

                override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                    val cert = chain.firstOrNull() ?: throw CertificateException("缺少电脑证书")
                    if (
                        !MessageDigest.isEqual(
                            expected,
                            MessageDigest.getInstance("SHA-256").digest(cert.encoded),
                        )
                    )
                        throw CertificateException("电脑身份发生变化，请重新扫码")
                    cert.checkValidity()
                }
            }
        val ctx = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }
        socket = ctx.socketFactory.createSocket() as SSLSocket
        try {
            socket.enabledProtocols =
                socket.supportedProtocols
                    .filter { it == "TLSv1.2" || it == "TLSv1.3" }
                    .toTypedArray()
            socket.tcpNoDelay = true
            socket.soTimeout = 4000
            socket.connect(InetSocketAddress(ip, PORT), 1300)
            socket.startHandshake()
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    fun request(op: String, token: String, resume: String? = null): JSONObject {
        val req = JSONObject().put("op", op).put("token", token).put("phone", Build.MODEL.take(40))
        if (op == "cast") req.put("media", 3).put("resume", resume).put("nack", true)
        socket.outputStream.write((req.toString() + "\n").toByteArray())
        socket.outputStream.flush()
        val input = socket.inputStream
        val data = ByteArrayOutputStream()
        while (data.size() < 2048) {
            val b = input.read()
            check(b >= 0) { "连接被电脑关闭" }
            if (b == 10) {
                val reply = JSONObject(data.toString("UTF-8"))
                if (reply.optBoolean("retry")) throw java.io.IOException("等待上一条连接释放")
                if (reply.has("error")) error(reply.getString("error"))
                return reply
            }
            data.write(b)
        }
        error("电脑回复格式不正确")
    }

    override fun close() {
        runCatching { socket.close() }
    }
}

internal fun discover(result: (Host) -> Unit) {
    val targets = mutableSetOf(InetAddress.getByName("255.255.255.255"))
    NetworkInterface.getNetworkInterfaces()
        .toList()
        .filter { it.isUp && !it.isLoopback }
        .forEach { net -> net.interfaceAddresses.mapNotNullTo(targets) { it.broadcast } }
    DatagramSocket(null).use { socket ->
        socket.bind(InetSocketAddress("0.0.0.0", 0))
        socket.broadcast = true
        socket.soTimeout = 350
        val msg = "QYCAST1?".toByteArray()
        targets.forEach { address ->
            runCatching { socket.send(DatagramPacket(msg, msg.size, address, PORT)) }
        }
        val end = android.os.SystemClock.elapsedRealtime() + 850
        while (
            android.os.SystemClock.elapsedRealtime() < end && !Thread.currentThread().isInterrupted
        ) {
            val packet = DatagramPacket(ByteArray(512), 512)
            try {
                socket.receive(packet)
            } catch (e: SocketTimeoutException) {
                continue
            }
            val ip = packet.address.hostAddress ?: continue
            if (!lan(ip) || packet.port != PORT) continue
            val str = String(packet.data, 0, packet.length, Charsets.UTF_8)
            if (!str.startsWith("QYCAST1 ")) continue
            runCatching {
                val data = JSONObject(str.substringAfter(' '))
                val id = data.getString("id")
                if (id.matches(Regex("[0-9a-f]{64}")))
                    result(Host(id, data.getString("name").take(40), ip))
            }
        }
    }
}
