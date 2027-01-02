package cn.qingye.cast

import java.io.ByteArrayOutputStream
import java.util.concurrent.CancellationException
import org.junit.Assert.*
import org.junit.Test

class UpdateTest {
    private val next = Release(10007, "1.1.7", "a".repeat(64), 100003)

    @Test
    fun onlyOfferDistinctHigherVersions() {
        assertTrue(next.canInstallOver(Installed(10005, "1.1.5")))
        assertTrue(next.canInstallOver(Installed(10006, "1.1.6")))
        assertFalse(next.canInstallOver(Installed(10007, "1.1.7")))
        assertFalse(next.canInstallOver(Installed(10007, "1.1.5")))
        assertFalse(next.canInstallOver(Installed(10006, "1.1.7")))
        assertFalse(next.canInstallOver(Installed(10008, "1.1.8")))
    }

    private fun preview(index: Int) = next.copy(name = "1.1.7-preview.$index")

    @Test
    fun switchChannelsWithoutLoweringVersionCode() {
        val first = preview(1)
        val last = preview(12)
        assertTrue(first.canInstallOver(next.build))
        assertTrue(last.canInstallOver(first.build))
        assertFalse(first.canInstallOver(last.build))
        assertFalse(last.canInstallOver(last.build))
        assertTrue(next.canInstallOver(last.build))
        assertTrue(last.canInstallOver(next.build))
        assertFalse(last.canInstallOver(Installed(10008, "1.1.8")))
        assertFalse(last.canInstallOver(Installed(10007, "1.1.6")))
        assertFalse(last.canInstallOver(Installed(10007, "1.1.7-preview.0")))
        assertTrue(next.copy(code = 10008, name = "1.1.8").canInstallOver(last.build))
        assertNotEquals(next.filename, first.copy(sha = "f".repeat(64)).filename)
    }

    @Test
    fun matchingSessionRequiresTheInstalledNameForSameCode() {
        val first = preview(1)
        assertFalse(next.build.matchesTarget(first.code, first.name))
        assertTrue(first.build.matchesTarget(first.code, first.name))
        assertFalse(first.build.matchesTarget(next.code, next.name))
        assertTrue(next.build.matchesTarget(next.code, null))
        assertFalse(next.build.matchesTarget(0, null))
    }

    @Test
    fun newestPreviewIsNumericAndBelongsToCurrentStableOnly() {
        val list = listOf(preview(10), next, preview(2), preview(1),
            preview(98).copy(code = 10006), preview(99).copy(name = "1.1.6-preview.99"))
        assertEquals(UpdateCatalog(next, preview(10)), catalog(list))
        assertEquals(UpdateCatalog(next, null), catalog(listOf(next)))
        assertNull(catalog(listOf(preview(2))))
        val future = next.copy(code = 10008, name = "1.1.8")
        assertEquals(UpdateCatalog(future, null), catalog(list + future))
    }

    @Test
    fun onlyRecognizeStrictAssetsUnderTheirOwnTag() {
        val metadata = "android-10007-" + next.sha
        val first = preview(1)
        for (item in listOf(next, first)) {
            assertEquals(item, assetRelease(next.name, item.asset, metadata, next.length, emptyList()))
        }
        assertTrue(first.url.endsWith("/cast-android-v1.1.7/QingyeCast-1.1.7-preview.1.apk"))
        assertTrue(next.url.endsWith("/cast-android-v1.1.7/QingyeCast.apk"))
        for (bad in listOf("1.1.6-preview.1", "1.1.7", "1.1.7-preview.0", "1.1.7-preview.01",
            "1.1.7-preview.1234567890", "../1.1.7-preview.1", "1.1.7-preview.1.apk?file=x")) {
            assertNull(assetRelease(next.name, "QingyeCast-$bad.apk", metadata, next.length, emptyList()))
        }
        assertNull(assetRelease(next.name, first.asset, "android-10007-abcd", next.length, emptyList()))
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
