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

    @Test
    fun largeCatalogUsesFolderCategoryIndexesAndKeepsKeysetPagesStable() {
        val largeCatalog = (0 until 12_000).map { index ->
            track(
                uri = "content://bulk/track%05d".format(index),
                title = "Track %05d".format(index),
                folder = "/bulk",
                artist = "Track Artist ${index % 5}",
                albumArtist = "Artist ${index % 8}",
                album = "Album ${index % 16}",
                genre = "Genre ${index % 4}",
                cuePlaylist = if (index % 97 == 0) "large.cue" else null,
                playlistName = if (index % 113 == 0) "Large playlist" else null,
            )
        }
        store.save(largeCatalog)

        val cases = listOf(
            Triple("ARTISTS", "Artist 3", "idx_tracks_folder_category_artist_order"),
            Triple("ALBUMS", "Album 3 — Artist 3", "idx_tracks_folder_category_album_order"),
            Triple("GENRES", "Genre 1", "idx_tracks_folder_category_genre_order"),
        )

        for ((category, groupName, indexName) in cases) {
            val summaryQuery = LibraryCategoryTrackQuery.summaries("tracks", "/bulk", category)!!
            val summaryPlan = store.explainQueryPlan(summaryQuery.sql, summaryQuery.args)
            assertTrue(
                "$category summary should use $indexName; plan=$summaryPlan",
                summaryPlan.any { it.contains(indexName) },
            )

            val pageQuery = LibraryCategoryTrackQuery.page(
                table = "tracks",
                folder = "/bulk",
                category = category,
                groupName = groupName,
                limit = 64,
            )!!
            val pagePlan = store.explainQueryPlan(pageQuery.sql, pageQuery.args)
            assertTrue(
                "$category page should use $indexName; plan=$pagePlan",
                pagePlan.any { it.contains(indexName) },
            )
            assertTrue(
                "$category page should not need a temporary ORDER BY B-tree; plan=$pagePlan",
                pagePlan.none { it.contains("USE TEMP B-TREE FOR ORDER BY") },
            )
        }

        val expectedQueue = store.loadFolderCategoryTracks("/bulk", "ARTISTS", "Artist 3")
        val pagedTracks = mutableListOf<AudioTrackItem>()
        var afterTitle: String? = null
        var afterUri: String? = null
        while (true) {
            val page = store.loadFolderCategoryPage(
                folder = "/bulk",
                category = "ARTISTS",
                groupName = "Artist 3",
                afterTitle = afterTitle,
                afterUri = afterUri,
                limit = 64,
            )
            if (page.isEmpty()) break
            pagedTracks += page
            afterTitle = page.last().title
            afterUri = page.last().uri.toString()
        }

        assertTrue(expectedQueue.size > 1_000)
        assertEquals(expectedQueue, pagedTracks)
        assertEquals(expectedQueue.size, pagedTracks.map { it.uri }.distinct().size)
        assertTrue(pagedTracks.all {
            it.folder == "/bulk" && it.cuePlaylist == null && it.playlistName == null
        })
    }

    @Test
    fun folderSummariesAndSongPagesMatchTheCompletePlaybackQueue() {
        store.save(
            listOf(
                track("content://music/z", "Alpha"),
                track("content://music/a", "alpha"),
                track("content://music/m", "ALPHA"),
                track("content://music/b", "Beta"),
                track("content://music/c", "Gamma"),
                track("content://other/1", "Outside", folder = "/other"),
                track("content://music/cue", "Cue entry", cuePlaylist = "disc.cue"),
                track("content://music/playlist", "Playlist entry", playlistName = "Favorites"),
            )
        )

        val summaries = store.loadFolderSummaries().associate { it.path to it.trackCount }
        assertEquals(mapOf("/music" to 5, "/other" to 1), summaries)
        assertEquals(5, store.countFolder("/music"))

        val expectedQueue = store.loadFolderTracks("/music")
        val collected = mutableListOf<AudioTrackItem>()
        var afterTitle: String? = null
        var afterUri: String? = null
        while (true) {
            val page = store.loadFolderPage(
                folder = "/music",
                afterTitle = afterTitle,
                afterUri = afterUri,
                limit = 2,
            )
            if (page.isEmpty()) break
            collected += page
            afterTitle = page.last().title
            afterUri = page.last().uri.toString()
        }

        assertEquals(5, expectedQueue.size)
        assertEquals(expectedQueue, collected)
        assertEquals(5, collected.map { it.uri }.distinct().size)

        val pagePlan = store.explainQueryPlan(
            """
            SELECT * FROM tracks
            WHERE folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL
            ORDER BY title COLLATE NOCASE, uri LIMIT ?
            """.trimIndent(),
            arrayOf("/music", "3"),
        )
        assertTrue("Songs page should use folder/title index; plan=$pagePlan",
            pagePlan.any { it.contains("idx_tracks_folder_title") })
        assertTrue("Songs page should not need a temporary sort; plan=$pagePlan",
            pagePlan.none { it.contains("USE TEMP B-TREE FOR ORDER BY") })
    }

    @Test
    fun rootFolderPlaybackQueueIncludesPlayableDescendantsAndSkipsVirtualEntries() {
        store.save(
            listOf(
                track("content://music/root", "Root track", folder = "/music"),
                track("content://music/album-b", "Beta", folder = "/music/Album B"),
                track("content://music/album-a", "Alpha", folder = "/music/Album A"),
                track("content://music/empty-virtual", "Cue only", folder = "/music/Album C", cuePlaylist = "disc.cue"),
                track("content://other/outside", "Outside", folder = "/other"),
            )
        )

        val queue = store.loadFolderTreeTracks("/music")

        assertEquals(
            listOf(
                "content://music/root",
                "content://music/album-a",
                "content://music/album-b",
            ),
            queue.map { it.uri.toString() },
        )
        assertTrue(queue.all { it.cuePlaylist == null && it.playlistName == null })
    }

    @Test
    fun globalPlaybackQueueSpansSiblingFoldersAndMultipleStorageRootsInCatalogOrder() {
        store.save(
            listOf(
                track("content://sdcard/on/last", "Last on", folder = "SDCARD/on"),
                track("content://sdcard/testaudio/a/first", "First a", folder = "SDCARD/testaudio/a"),
                track("content://sdcard/testaudio/b/first", "First b", folder = "SDCARD/testaudio/b"),
                track("content://internal/Music/first", "Internal first", folder = "Internal/Music"),
                track("content://sdcard/testaudio/c/cue", "Cue only", folder = "SDCARD/testaudio/c", cuePlaylist = "disc.cue"),
                track("content://sdcard/testaudio/d/playlist", "Playlist only", folder = "SDCARD/testaudio/d", playlistName = "Favorites"),
                track("content://sdcard/testaudio/e/last", "Last e", folder = "SDCARD/testaudio/e"),
            )
        )

        val queue = store.loadAllPlayableTracks()

        assertEquals(
            listOf(
                "content://internal/Music/first",
                "content://sdcard/on/last",
                "content://sdcard/testaudio/a/first",
                "content://sdcard/testaudio/b/first",
                "content://sdcard/testaudio/e/last",
            ),
            queue.map { it.uri.toString() },
        )
        assertTrue(queue.all { it.cuePlaylist == null && it.playlistName == null })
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
