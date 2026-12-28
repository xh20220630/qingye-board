package cn.qingye.cast

import java.io.ByteArrayOutputStream
import java.util.concurrent.CancellationException
import org.junit.Assert.*
import org.junit.Test

class UpdateTest {
    private val next = Release(10007, "1.1.7", "a".repeat(64), 100003)

    @Test
    fun onlyOfferDistinctHigherVersions() {
        assertTrue(next.newerThan(Installed(10005, "1.1.5")))
        assertTrue(next.newerThan(Installed(10006, "1.1.6")))
        assertFalse(next.newerThan(Installed(10007, "1.1.7")))
        assertFalse(next.newerThan(Installed(10007, "1.1.5")))
        assertFalse(next.newerThan(Installed(10006, "1.1.7")))
        assertFalse(next.newerThan(Installed(10008, "1.1.8")))
    }

    @Test
    fun rejectMalformedReleasesAndIsolateCachedFiles() {
        assertTrue(next.valid())
        assertFalse(next.copy(length = 0).valid())
        assertFalse(next.copy(length = 49L * 1024 * 1024).valid())
        assertFalse(next.copy(name = "../1.1.7").valid())
        assertFalse(next.copy(sha = "b").valid())
        assertFalse(next.copy(code = 0).valid())
        assertNotEquals(next.filename, next.copy(sha = "b".repeat(64)).filename)
        assertNotEquals(next.filename, next.copy(code = 10006).filename)
    }

    @Test
    fun progressUsesBytesWrittenIncludingLastPartialBuffer() {
        val data = ByteArray(next.length.toInt()) { it.toByte() }
        val out = ByteArrayOutputStream()
        val seen = mutableListOf<Long>()
        copyPackage(data.inputStream(), out, next.length, { false }) {
            assertEquals(out.size().toLong(), it)
            seen += it
        }
        assertTrue(seen.size > 1 && seen.zipWithNext().all { (a, b) -> b > a })
        assertEquals(next.length, seen.last())
        assertArrayEquals(data, out.toByteArray())
    }

    @Test
    fun truncatedAndOversizedDownloadsAreRejected() {
        for (length in listOf(9L, 11L)) {
            assertThrows(UpdateError::class.java) {
                copyPackage(ByteArray(10).inputStream(), ByteArrayOutputStream(), length, { false }) {}
            }
        }
    }

    @Test
    fun cancellationStopsBeforeNextWrite() {
        val out = ByteArrayOutputStream()
        val data = ByteArray(next.length.toInt())
        assertThrows(CancellationException::class.java) {
            copyPackage(data.inputStream(), out, next.length, { out.size() > 0 }) {}
        }
        assertTrue(out.size().toLong() in 1 until next.length)
    }
}
