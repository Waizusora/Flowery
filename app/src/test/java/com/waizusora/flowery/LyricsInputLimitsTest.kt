package com.waizusora.flowery

import java.io.ByteArrayInputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class LyricsInputLimitsTest {
    @Test
    fun acceptsInputAtConfiguredLimit() {
        val bytes = ByteArray(LyricsInputLimits.MAX_LYRICS_BYTES) { (it % 251).toByte() }
        assertArrayEquals(bytes, LyricsInputLimits.readBounded(ByteArrayInputStream(bytes)))
    }

    @Test
    fun rejectsInputLargerThanConfiguredLimit() {
        val bytes = ByteArray(LyricsInputLimits.MAX_LYRICS_BYTES + 1)
        assertThrows(IllegalArgumentException::class.java) {
            LyricsInputLimits.readBounded(ByteArrayInputStream(bytes))
        }
    }

    @Test
    fun acceptsEmptyInput() {
        assertEquals(0, LyricsInputLimits.readBounded(ByteArrayInputStream(byteArrayOf())).size)
    }
}