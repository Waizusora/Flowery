package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class TrackLyricsRecordTest {
    @Test
    fun contentHashIsStableAndChangesWithContent() {
        val first = TrackLyricsRecord.create("embedded", "lrc", "[00:01.00]line", true)
        val same = TrackLyricsRecord.create("embedded", "lrc", "[00:01.00]line", true)
        val changed = TrackLyricsRecord.create("embedded", "lrc", "[00:02.00]line", true)

        assertEquals(first.contentHash, same.contentHash)
        assertNotEquals(first.contentHash, changed.contentHash)
        assertEquals(64, first.contentHash.length)
    }

    @Test
    fun rejectsUnsupportedSourcesAndOversizedContent() {
        assertThrows(IllegalArgumentException::class.java) {
            TrackLyricsRecord.create("remote", "lrc", "line", false)
        }
        assertThrows(IllegalArgumentException::class.java) {
            TrackLyricsRecord.create("embedded", "text", "x".repeat(LyricsInputLimits.MAX_LYRICS_BYTES + 1), false)
        }
    }
}
