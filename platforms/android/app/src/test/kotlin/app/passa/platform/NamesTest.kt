package app.passa.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** MediaStoreStorage's naming, the same as the core's (passa-storage names.rs). */
class NamesTest {
    @Test
    fun numberedNamesMatchTheCore() {
        assertEquals("photo.jpg", MediaStoreStorage.numbered("photo.jpg", 0))
        assertEquals("photo (1).jpg", MediaStoreStorage.numbered("photo.jpg", 1))
        assertEquals("archive.tar (2).gz", MediaStoreStorage.numbered("archive.tar.gz", 2))
        assertEquals("Photos (12)", MediaStoreStorage.numbered("Photos", 12))
        assertEquals(".bashrc (1)", MediaStoreStorage.numbered(".bashrc", 1))
    }

    @Test
    fun longNamesStayWithinTheLimit() {
        val long = "é".repeat(127) + ".txt" // 258 bytes
        val numbered = MediaStoreStorage.numbered(long, 7)
        assertTrue(numbered.toByteArray().size <= 255)
        assertTrue(numbered, numbered.endsWith(" (7).txt"))
    }

    @Test
    fun componentsAndSanitizing() {
        assertEquals(listOf("Photos", "2024", "a.jpg"), MediaStoreStorage.components("Photos/2024/a.jpg"))
        assertEquals("a_b_.txt", MediaStoreStorage.sanitize("a:b?.txt"))
        assertEquals("_", MediaStoreStorage.sanitize("   "))
        assertEquals("100\\% done\\_", MediaStoreStorage.escapeLike("100% done_"))
    }
}
