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

    @Test
    fun lyricsUpdateRequiresRecordsToMatchReplacedSources() {
        val record = TrackLyricsRecord.create("embedded", "lrc", "line", false)
        val update = TrackLyricsUpdate(setOf("embedded"), listOf(record))

        assertEquals(setOf("embedded"), update.sources)
        assertEquals(listOf(record), update.records)
        assertThrows(IllegalArgumentException::class.java) {
            TrackLyricsUpdate(setOf("sidecar"), listOf(record))
        }
        assertThrows(IllegalArgumentException::class.java) {
            TrackLyricsUpdate(setOf("remote"), emptyList())
        }
    }

    @Test
    fun sourceFreshnessUsesUriModificationTimeAndSize() {
        val metadata = TrackLyricsMetadata("sidecar", "content://lyrics/song.lrc", 1234L, 42L)

        assertEquals(true, metadata.matches("content://lyrics/song.lrc", 1234L, 42L))
        assertEquals(false, metadata.matches("content://lyrics/song.lrc", 1234L, 43L))
        assertEquals(true, metadata.differsFromKnown("content://lyrics/song.lrc", 1234L, 43L))
        assertEquals(false, metadata.differsFromKnown("content://lyrics/song.lrc", null, null))
    }

    @Test
    fun lyricsMetadataRetainsSourceFreshnessIdentity() {
        val metadata = TrackLyricsMetadata("sidecar", "content://lyrics/song.lrc", 1234L, 42L)

        assertEquals("sidecar", metadata.source)
        assertEquals("content://lyrics/song.lrc", metadata.sourceUri)
        assertEquals(1234L, metadata.lastModifiedMs)
        assertEquals(42L, metadata.sourceSizeBytes)
    }
}
