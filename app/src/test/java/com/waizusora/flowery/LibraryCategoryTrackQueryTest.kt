package com.waizusora.flowery

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryCategoryTrackQueryTest {
    @Test
    fun supportsOnlyKnownVirtualCategories() {
        assertTrue(LibraryCategoryTrackQuery.categoryExpression("ARTISTS")!!.contains("album_artist"))
        assertTrue(LibraryCategoryTrackQuery.categoryExpression("ALBUMS")!!.contains("album"))
        assertTrue(LibraryCategoryTrackQuery.categoryExpression("GENRES")!!.contains("genre"))
        assertNull(LibraryCategoryTrackQuery.categoryExpression("UNKNOWN"))
        assertNull(LibraryCategoryTrackQuery.page("tracks", "/music", "UNKNOWN", "x"))
    }

    @Test
    fun firstPageHasNoCursorPredicateAndUsesBoundArguments() {
        val query = LibraryCategoryTrackQuery.page(
            table = "tracks",
            folder = "/music",
            category = "GENRES",
            groupName = "Rock",
            limit = 20,
        )!!

        assertFalse(query.sql.contains("title COLLATE NOCASE > ?"))
        assertTrue(query.sql.contains("cue_playlist IS NULL AND playlist_name IS NULL"))
        assertTrue(query.sql.contains("ORDER BY title COLLATE NOCASE, uri LIMIT ?"))
        assertArrayEquals(arrayOf("/music", "Rock", "20"), query.args)
    }

    @Test
    fun cursorPageUsesTitleAndUriTieBreakerInCorrectArgumentOrder() {
        val query = LibraryCategoryTrackQuery.page(
            table = "tracks",
            folder = "/music",
            category = "ARTISTS",
            groupName = "Band",
            afterTitle = "Same title",
            afterUri = "content://media/42",
            limit = 50,
        )!!

        assertTrue(query.sql.contains("title COLLATE NOCASE > ? OR (title COLLATE NOCASE = ? AND uri > ?)"))
        assertArrayEquals(
            arrayOf("/music", "Band", "Same title", "Same title", "content://media/42", "50"),
            query.args,
        )
    }

    @Test
    fun incompleteCursorStartsFromFirstPage() {
        val query = LibraryCategoryTrackQuery.page(
            table = "tracks",
            folder = "/music",
            category = "ALBUMS",
            groupName = "Album — Artist",
            afterTitle = "Partial cursor",
            afterUri = null,
            limit = 10,
        )!!

        assertFalse(query.sql.contains("title COLLATE NOCASE > ?"))
        assertArrayEquals(arrayOf("/music", "Album — Artist", "10"), query.args)
    }

    @Test
    fun pageLimitIsClampedToSafeBounds() {
        val tooSmall = LibraryCategoryTrackQuery.page("tracks", "/", "GENRES", "Jazz", limit = 0)!!
        val tooLarge = LibraryCategoryTrackQuery.page("tracks", "/", "GENRES", "Jazz", limit = Int.MAX_VALUE)!!

        assertEquals("1", tooSmall.args.last())
        assertEquals(LibraryIndexStore.MAX_PAGE_SIZE.toString(), tooLarge.args.last())
    }
}
