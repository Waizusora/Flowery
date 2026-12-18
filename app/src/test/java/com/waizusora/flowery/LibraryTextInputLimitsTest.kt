package com.waizusora.flowery

import java.io.ByteArrayInputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class LibraryTextInputLimitsTest {
    @Test
    fun acceptsPlaylistAtConfiguredLimit() {
        val bytes = ByteArray(LibraryTextInputLimits.MAX_PLAYLIST_BYTES) { (it % 251).toByte() }
        assertArrayEquals(bytes, LibraryTextInputLimits.readBounded(ByteArrayInputStream(bytes)))
    }

    @Test
    fun rejectsPlaylistLargerThanConfiguredLimit() {
        val bytes = ByteArray(LibraryTextInputLimits.MAX_PLAYLIST_BYTES + 1)
        assertThrows(IllegalArgumentException::class.java) {
            LibraryTextInputLimits.readBounded(ByteArrayInputStream(bytes))
        }
    }

    @Test
    fun acceptsEmptyPlaylist() {
        assertEquals(0, LibraryTextInputLimits.readBounded(ByteArrayInputStream(byteArrayOf())).size)
    }
}
