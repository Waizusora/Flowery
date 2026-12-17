package com.waizusora.flowery

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackMetadataIdentityTest {
    private fun identity(
        uri: String = "content://music/album.flac",
        cueStartMs: Long = 0L,
        cuePlaylist: String? = null,
        playlistName: String? = null,
        playlistOrder: Int? = null,
    ) = PlaybackMetadataIdentity(uri, cueStartMs, cuePlaylist, playlistName, playlistOrder)

    @Test
    fun acceptsTheExactActiveTrackIdentity() {
        assertTrue(identity().matches(identity()))
    }

    @Test
    fun rejectsDelayedMetadataFromAnotherDocument() {
        assertFalse(identity(uri = "content://music/old.flac").matches(identity()))
    }

    @Test
    fun rejectsAnotherCueSegmentFromTheSameDocument() {
        assertFalse(identity(cueStartMs = 30_000L).matches(identity(cueStartMs = 60_000L)))
    }

    @Test
    fun rejectsAnotherPlaylistVirtualEntryFromTheSameDocument() {
        val active = identity(playlistName = "Favorites", playlistOrder = 2)
        val delayed = identity(playlistName = "Favorites", playlistOrder = 1)
        assertFalse(delayed.matches(active))
    }

    @Test
    fun rejectsMissingRequestedIdentity() {
        assertFalse(identity(uri = "").matches(identity()))
    }
}
