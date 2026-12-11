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
        store.close()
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
        val artistCounts = store.loadFolderCategorySummaries("/music", "ARTISTS")
            .associate { it.name to it.trackCount }
        assertEquals(mapOf("Band" to 3, "Unknown artist" to 1), artistCounts)
    }


    @Test
    fun everyVirtualCategorySummaryPageAndPlaybackQueueShareTheSameEligibleTracks() {
        for (category in listOf("ARTISTS", "ALBUMS", "GENRES")) {
            val summaries = store.loadFolderCategorySummaries("/music", category)
            assertEquals(4, summaries.sumOf { it.trackCount })

            for (summary in summaries) {
                val queue = store.loadFolderCategoryTracks("/music", category, summary.name)
                val collected = mutableListOf<AudioTrackItem>()
                var afterTitle: String? = null
                var afterUri: String? = null
                while (true) {
                    val page = store.loadFolderCategoryPage(
                        "/music",
                        category,
                        summary.name,
                        afterTitle = afterTitle,
                        afterUri = afterUri,
                        limit = 2,
                    )
                    if (page.isEmpty()) break
                    collected += page
                    afterTitle = page.last().title
                    afterUri = page.last().uri.toString()
                }

                assertEquals("$category / ${summary.name} summary count", summary.trackCount, queue.size)
                assertEquals("$category / ${summary.name} paged rows", queue, collected)
                assertTrue(queue.all { it.folder == "/music" && it.cuePlaylist == null && it.playlistName == null })
            }
        }
    }

    @Test
    fun paginationPreservesCaseInsensitiveTitleTiesAcrossEveryPage() {
        store.save(
            listOf(
                track("content://music/z", "Alpha", artist = "Band"),
                track("content://music/a", "alpha", artist = "Band"),
                track("content://music/m", "ALPHA", artist = "Band"),
                track("content://music/b", "Beta", artist = "Band"),
                track("content://music/outside", "Alpha", folder = "/other", artist = "Band"),
            )
        )

        val expected = store.loadFolderCategoryTracks("/music", "ARTISTS", "Band")
        val collected = mutableListOf<AudioTrackItem>()
        var afterTitle: String? = null
        var afterUri: String? = null
        while (true) {
            val page = store.loadFolderCategoryPage(
                "/music",
                "ARTISTS",
                "Band",
                afterTitle = afterTitle,
                afterUri = afterUri,
                limit = 1,
            )
            if (page.isEmpty()) break
            collected += page
            afterTitle = page.last().title
            afterUri = page.last().uri.toString()
        }

        assertEquals(4, expected.size)
        assertEquals(expected, collected)
        assertEquals(4, collected.map { it.uri }.distinct().size)
    }

    @Test
    fun categorySummariesAndPagesUseAlbumArtistPrecedenceAndFolderIsolation() {
        store.save(
            listOf(
                track("content://music/1", "One", artist = "Track Artist", albumArtist = "Album Artist", album = "Shared", genre = "Jazz"),
                track("content://music/2", "Two", artist = "Track Artist", albumArtist = "Album Artist", album = "Shared", genre = "Jazz"),
                track("content://other/3", "Three", folder = "/other", artist = "Album Artist", album = "Shared", genre = "Jazz"),
            )
        )

        val artistSummary = store.loadFolderCategorySummaries("/music", "ARTISTS").single()
        val albumSummary = store.loadFolderCategorySummaries("/music", "ALBUMS").single()
        val genreSummary = store.loadFolderCategorySummaries("/music", "GENRES").single()

        assertEquals("Album Artist", artistSummary.name)
        assertEquals(2, artistSummary.trackCount)
        assertEquals("Shared — Album Artist", albumSummary.name)
        assertEquals(2, albumSummary.trackCount)
        assertEquals("Jazz", genreSummary.name)
        assertEquals(2, genreSummary.trackCount)
        assertEquals(2, store.loadFolderCategoryPage("/music", "ARTISTS", "Album Artist").size)
        assertTrue(store.loadFolderCategoryPage("/music", "ARTISTS", "Track Artist").isEmpty())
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
