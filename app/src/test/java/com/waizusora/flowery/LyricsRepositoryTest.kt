package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LyricsRepositoryTest {
    @Test
    fun resolvesExactSidecarNameCaseInsensitively() {
        assertEquals(
            "faint.LRC",
            LyricsRepository.resolveSidecarName("Faint.lrc", listOf("cover.jpg", "faint.LRC"))
        )
    }

    @Test
    fun prefersExactSidecarBeforeLegacyTxtSuffix() {
        assertEquals(
            "Faint.srt",
            LyricsRepository.resolveSidecarName("Faint.srt", listOf("Faint.srt.txt", "Faint.srt"))
        )
    }

    @Test
    fun resolvesLegacySidecarWithTxtSuffix() {
        assertEquals(
            "Faint.vtt.txt",
            LyricsRepository.resolveSidecarName("Faint.vtt", listOf("cover.jpg", "Faint.vtt.txt"))
        )
    }

    @Test
    fun restoresUnderlyingFormatWhenProviderAppendsTxtSuffix() {
        assertEquals("lrc", LyricsRepository.sidecarFormat("song.lrc.txt"))
        assertEquals("vtt", LyricsRepository.sidecarFormat("song.vtt.txt"))
        assertEquals("txt", LyricsRepository.sidecarFormat("song.txt"))
    }

    @Test
    fun sidecarFormatDecodesPercentEncodedFileNamesWithoutChangingPlusSigns() {
        assertEquals("lrc", LyricsRepository.sidecarFormat("song%2Elrc.txt"))
        assertEquals("lrc", LyricsRepository.sidecarFormat("song+mix.lrc"))
    }

    @Test
    fun returnsNullWhenNoMatchingSidecarExists() {
        assertNull(
            LyricsRepository.resolveSidecarName("Faint.ass", listOf("Faint.lrc", "cover.jpg"))
        )
    }
}
