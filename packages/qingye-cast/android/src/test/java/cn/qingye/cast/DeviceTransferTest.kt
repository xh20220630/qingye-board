package cn.qingye.cast

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.CertificateException
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager
import org.junit.Assert.*
import org.junit.Test

class DeviceTransferTest {
    @Test
    fun requiresLocalAddressAndExactPairedLeaf() {
        assertTrue(lan("192.168.1.2"))
        assertTrue(lan("169.254.2.20"))
        assertFalse(lan("203.0.113.10"))
        assertFalse(lan("example.com"))
        val factory = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
        factory.init(null as KeyStore?)
        val (paired, other) = factory.trustManagers.filterIsInstance<X509TrustManager>()
            .first().acceptedIssuers.filter { runCatching { it.checkValidity() }.isSuccess }
        val pin = MessageDigest.getInstance("SHA-256").digest(paired.encoded)
            .joinToString("") { "%02x".format(it) }
        val trust = PairedComputerTrust(pin)
        trust.checkServerTrusted(arrayOf(paired), "RSA")
        assertThrows(CertificateException::class.java) {
            trust.checkServerTrusted(arrayOf(other, paired), "RSA")
        }
        assertThrows(CertificateException::class.java) { trust.checkServerTrusted(emptyArray(), "RSA") }
        assertThrows(IllegalArgumentException::class.java) { PairedComputerTrust("ff") }
    }

    @Test
    fun framePreservesFollowingBinaryAndRejectsLongOrTruncatedReplies() {
        val header = """{"size":3,"name":"资料.txt"}""".toByteArray()
        val payload = byteArrayOf(0, 10, -1)
        val input = ByteArrayInputStream(header + 10.toByte() + payload)
        assertArrayEquals(header, readFrame(input))
        assertArrayEquals(payload, input.readBytes())
        assertThrows(EOFException::class.java) { readFrame(header.inputStream()) }
        assertThrows(TransferError::class.java) { readFrame(ByteArray(2097153).inputStream()) }
    }

    @Test
    fun copiesExactSizeAndLeavesTrailerForVerification() {
        for (n in listOf(0, 1, 65535, 65536, 131077)) {
            val data = ByteArray(n) { it.toByte() }
            val expected = MessageDigest.getInstance("SHA-256").digest(data)
            val input = ByteArrayInputStream(data + expected)
            val output = ByteArrayOutputStream()
            val progress = mutableListOf<Int>()
            val actual = copyVerifiedBytes(input, output, n.toLong()) { progress.add(it) }
            assertArrayEquals(expected, actual)
            assertArrayEquals(expected, input.readBytes())
            assertArrayEquals(data, output.toByteArray())
            if (n > 0) assertEquals(100, progress.last())
        }
    }

    @Test
    fun refusesInvalidSizesAndEarlyEnd() {
        for (size in listOf(-1, MAX_FILE + 1)) {
            assertThrows(IllegalArgumentException::class.java) {
                copyVerifiedBytes(byteArrayOf().inputStream(), ByteArrayOutputStream(), size) {}
            }
        }
        assertThrows(EOFException::class.java) {
            copyVerifiedBytes(byteArrayOf(1).inputStream(), ByteArrayOutputStream(), 2) {}
        }
    }
}
