package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LibraryIndexStoreCategoryIntegrationTest {
    private lateinit var context: Context
    private lateinit var store: LibraryIndexStore

    @Before
    fun setUp() {
        context = ApplicationProvider.getApplicationContext()
        context.deleteDatabase(DATABASE_NAME)
        store = LibraryIndexStore(context)
        store.save(
            listOf(
                track("content://music/a", "Alpha", albumArtist = "Band", album = "Record", genre = "Rock"),
                track("content://music/b", "Alpha", albumArtist = "Band", album = "Record", genre = "Rock"),
                track("content://music/c", "Beta", artist = "Band", album = "Record", genre = "Rock"),
                track("content://music/d", "Delta", artist = "", album = "", genre = ""),
                track("content://music/e", "Other folder", folder = "/other", artist = "Band", album = "Record", genre = "Rock"),
                track("content://music/cue", "Cue entry", cuePlaylist = "disc.cue", artist = "Band", album = "Record", genre = "Rock"),
                track("content://music/playlist", "Playlist entry", playlistName = "Favorites", artist = "Band", album = "Record", genre = "Rock"),
            )
        )
    }

    @After
    fun tearDown() {
        context.deleteDatabase(DATABASE_NAME)
    }

    @Test
    fun categorySummariesAggregateOnlyPlayableTracksInSelectedFolder() {
        val genres = store.loadFolderCategorySummaries("/music", "GENRES")
            .associate { it.name to it.trackCount }
        val albums = store.loadFolderCategorySummaries("/music", "ALBUMS")
            .associate { it.name to it.trackCount }

        assertEquals(mapOf("Rock" to 3, "Unknown genre" to 1), genres)
        assertEquals(mapOf("Record — Band" to 3, "Unknown album — Unknown artist" to 1), albums)
        assertTrue(store.loadFolderCategorySummaries("/music", "UNSUPPORTED").isEmpty())
    }

    @Test
    fun keysetPagesAndPlaybackQueueReturnTheSameStableCategoryRows() {
        val all = store.loadFolderCategoryTracks("/music", "ARTISTS", "Band")
        val firstPage = store.loadFolderCategoryPage("/music", "ARTISTS", "Band", limit = 2)
        val last = firstPage.last()
        val secondPage = store.loadFolderCategoryPage(
            "/music",
            "ARTISTS",
            "Band",
            afterTitle = last.title,
            afterUri = last.uri.toString(),
            limit = 2,
        )

        assertEquals(3, all.size)
        assertEquals(listOf("content://music/a", "content://music/b", "content://music/c"), all.map { it.uri.toString() })
        assertEquals(all, firstPage + secondPage)
        assertEquals(3, store.loadFolderCategorySummaries("/music", "ARTISTS").single().trackCount)
    }

    private fun track(
        uri: String,
        title: String,
        folder: String = "/music",
        artist: String = "",
        albumArtist: String = "",
        album: String = "",
        genre: String = "",
        cuePlaylist: String? = null,
        playlistName: String? = null,
    ) = AudioTrackItem(
        uri = Uri.parse(uri),
        title = title,
        folder = folder,
        mimeType = "audio/flac",
        artist = artist,
        albumArtist = albumArtist,
        album = album,
        genre = genre,
        cuePlaylist = cuePlaylist,
        playlistName = playlistName,
    )

    private companion object {
        const val DATABASE_NAME = "flowery_music_catalog.db"
    }
}
