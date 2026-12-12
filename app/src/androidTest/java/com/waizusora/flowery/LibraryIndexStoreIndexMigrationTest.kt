package com.waizusora.flowery

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LibraryIndexStoreIndexMigrationTest {
    @Test
    fun versionThreeCatalogDropsRedundantIndexesWithoutLosingTracks() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val databaseFile = context.getDatabasePath(DATABASE_NAME)
        context.deleteDatabase(DATABASE_NAME)
        databaseFile.parentFile?.mkdirs()

        SQLiteDatabase.openOrCreateDatabase(databaseFile, null).use { database ->
            database.execSQL(
                """
                CREATE TABLE tracks (
                    stable_key TEXT PRIMARY KEY NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL,
                    artist TEXT NOT NULL,
                    album_artist TEXT NOT NULL,
                    album TEXT NOT NULL,
                    genre TEXT NOT NULL,
                    metadata_version INTEGER NOT NULL,
                    folder TEXT NOT NULL,
                    mime_type TEXT,
                    lyrics_uri TEXT,
                    cue_start_ms INTEGER,
                    cue_end_ms INTEGER,
                    cue_playlist TEXT,
                    playlist_name TEXT,
                    playlist_order INTEGER,
                    duration_ms INTEGER,
                    size_bytes INTEGER,
                    last_modified_ms INTEGER,
                    cover_cache_path TEXT
                )
                """.trimIndent(),
            )
            database.execSQL("CREATE INDEX idx_tracks_folder_title ON tracks(folder, title COLLATE NOCASE, uri)")
            database.execSQL("CREATE INDEX idx_tracks_artist ON tracks(artist COLLATE NOCASE)")
            database.execSQL("CREATE INDEX idx_tracks_album_artist ON tracks(album_artist COLLATE NOCASE)")
            database.execSQL("CREATE INDEX idx_tracks_album ON tracks(album COLLATE NOCASE)")
            database.execSQL("CREATE INDEX idx_tracks_genre ON tracks(genre COLLATE NOCASE)")
            database.execSQL(
                """
                CREATE INDEX idx_tracks_folder_category_artist_order
                ON tracks(
                    folder,
                    COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist'),
                    title COLLATE NOCASE,
                    uri
                )
                WHERE cue_playlist IS NULL AND playlist_name IS NULL
                """.trimIndent(),
            )
            database.execSQL(
                """
                CREATE INDEX idx_tracks_folder_category_album_order
                ON tracks(
                    folder,
                    COALESCE(NULLIF(album, ''), 'Unknown album') || ' — ' ||
                        COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist'),
                    title COLLATE NOCASE,
                    uri
                )
                WHERE cue_playlist IS NULL AND playlist_name IS NULL
                """.trimIndent(),
            )
            database.execSQL(
                """
                CREATE INDEX idx_tracks_folder_category_genre_order
                ON tracks(
                    folder,
                    COALESCE(NULLIF(genre, ''), 'Unknown genre'),
                    title COLLATE NOCASE,
                    uri
                )
                WHERE cue_playlist IS NULL AND playlist_name IS NULL
                """.trimIndent(),
            )
            database.execSQL(
                """
                INSERT INTO tracks (
                    stable_key, uri, title, artist, album_artist, album, genre,
                    metadata_version, folder
                ) VALUES (
                    'legacy-key', 'content://music/legacy', 'Legacy track', 'Track artist',
                    'Album artist', 'Legacy album', 'Rock', 1, '/music'
                )
                """.trimIndent(),
            )
            database.execSQL("PRAGMA user_version = 3")
        }

        val store = LibraryIndexStore(context)
        try {
            assertEquals(1, store.countFolder("/music"))
            val artistSummary = store.loadFolderCategorySummaries("/music", "ARTISTS").single()
            assertEquals("Album artist", artistSummary.name)
            assertEquals(1, artistSummary.trackCount)

            val database = SQLiteDatabase.openDatabase(
                databaseFile.path,
                null,
                SQLiteDatabase.OPEN_READONLY,
            )
            val indexes = database.rawQuery(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'tracks'",
                null,
            ).use { cursor ->
                buildSet {
                    while (cursor.moveToNext()) add(cursor.getString(0))
                }
            }
            database.close()

            listOf(
                "idx_tracks_artist",
                "idx_tracks_album_artist",
                "idx_tracks_album",
                "idx_tracks_genre",
            ).forEach { assertFalse("Redundant index remains: $it", it in indexes) }

            assertTrue("Folder ordering index is missing", "idx_tracks_folder_title" in indexes)
            assertTrue("Artist category index is missing", "idx_tracks_folder_category_artist_order" in indexes)
            assertTrue("Album category index is missing", "idx_tracks_folder_category_album_order" in indexes)
            assertTrue("Genre category index is missing", "idx_tracks_folder_category_genre_order" in indexes)
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    private companion object {
        const val DATABASE_NAME = "flowery_music_catalog.db"
    }
}
