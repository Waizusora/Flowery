package com.waizusora.flowery

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteException
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LibraryIndexStoreLyricsIntegrationTest {
    @Test
    fun persistsBothSourcesAndPreservesThemOnMetadataOnlySave() {
        val context = freshContext()
        val track = track()
        val key = LibraryIndexStore.stableKey(track)
        val embedded = TrackLyricsRecord.create("embedded", "lrc", "[00:01.00]embedded", true)
        val sidecar = TrackLyricsRecord.create(
            "sidecar", "vtt", "00:00:01.000 --> 00:00:02.000\nsidecar",
            true, "content://lyrics/track.vtt", 1234L, 42L,
        )
        val store = LibraryIndexStore(context)
        try {
            store.save(listOf(track), mapOf(key to TrackLyricsUpdate(setOf("embedded", "sidecar"), listOf(embedded, sidecar))))
            assertEquals(listOf(embedded, sidecar), store.loadLyrics(track))
            assertEquals(setOf(key), store.loadAllLyricsMetadata().keys)
            assertEquals(2, store.loadAllLyricsMetadata()[key]?.size)

            // Same stable key must update the parent row in place and retain
            // both child lyric rows without a delete/reinsert cascade.
            store.save(listOf(track.copy(title = "Edited title")))
            assertEquals(listOf(embedded, sidecar), store.loadLyrics(track))
            assertEquals("Edited title", store.load().single().title)
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    @Test
    fun sourceInvalidationDeletesOnlyTheReplacedLyricsSource() {
        val context = freshContext()
        val track = track()
        val key = LibraryIndexStore.stableKey(track)
        val embedded = TrackLyricsRecord.create("embedded", "text", "embedded", false)
        val sidecar = TrackLyricsRecord.create(
            "sidecar", "lrc", "[00:01.00]sidecar", true,
            "content://lyrics/track.lrc", 1234L, 42L,
        )
        val store = LibraryIndexStore(context)
        try {
            store.save(
                listOf(track),
                mapOf(key to TrackLyricsUpdate(setOf("embedded", "sidecar"), listOf(embedded, sidecar))),
            )
            store.save(
                listOf(track),
                mapOf(key to TrackLyricsUpdate(setOf("sidecar"), emptyList())),
            )

            assertEquals(listOf(embedded), store.loadLyrics(track))
            assertEquals(
                listOf(TrackLyricsMetadata("embedded", null, null, null)),
                store.loadAllLyricsMetadata()[key],
            )
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    @Test
    fun lyricWriteFailureRollsBackTrackAndLyricsTogether() {
        val context = freshContext()
        val original = track()
        val key = LibraryIndexStore.stableKey(original)
        val originalLyrics = TrackLyricsRecord.create("embedded", "text", "original", false)
        val replacementLyrics = TrackLyricsRecord.create("sidecar", "lrc", "[00:01.00]replacement", true)
        val store = LibraryIndexStore(context)
        try {
            store.save(listOf(original), mapOf(key to TrackLyricsUpdate(setOf("embedded"), listOf(originalLyrics))))
            SQLiteDatabase.openDatabase(
                context.getDatabasePath(DATABASE_NAME).path, null, SQLiteDatabase.OPEN_READWRITE,
            ).use { database ->
                database.execSQL(
                    """
                    CREATE TRIGGER fail_lyrics_insert
                    BEFORE INSERT ON track_lyrics
                    WHEN NEW.source = 'sidecar'
                    BEGIN
                        SELECT RAISE(ABORT, 'forced lyrics insert failure');
                    END
                    """.trimIndent(),
                )
            }

            var failed = false
            try {
                store.save(
                    listOf(original.copy(title = "Should roll back")),
                    mapOf(key to TrackLyricsUpdate(setOf("sidecar"), listOf(replacementLyrics))),
                )
            } catch (_: SQLiteException) {
                failed = true
            }
            assertTrue("A lyric insert failure must abort the catalog transaction", failed)
            assertEquals("Original title", store.load().single().title)
            assertEquals(listOf(originalLyrics), store.loadLyrics(original))
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    @Test
    fun deletingTrackCascadesItsLyrics() {
        val context = freshContext()
        val track = track()
        val key = LibraryIndexStore.stableKey(track)
        val store = LibraryIndexStore(context)
        try {
            store.save(
                listOf(track),
                mapOf(key to TrackLyricsUpdate(
                    setOf("embedded"),
                    listOf(TrackLyricsRecord.create("embedded", "text", "lyrics", false)),
                )),
            )
            store.save(emptyList())
            assertTrue(store.loadAllLyricsMetadata().isEmpty())
            assertEquals(0, store.load().size)
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    @Test
    fun versionFiveUpgradeAddsSourceSizeAndPreservesIndexedLyrics() {
        val context = freshContext()
        val file = context.getDatabasePath(DATABASE_NAME)
        val legacyTrack = AudioTrackItem(
            uri = Uri.parse("content://music/v5"),
            title = "Version Five",
            folder = "/v5",
            mimeType = "audio/flac",
        )
        val legacyKey = LibraryIndexStore.stableKey(legacyTrack)
        SQLiteDatabase.openOrCreateDatabase(file, null).use { database ->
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
            database.execSQL(
                """
                CREATE TABLE track_lyrics (
                    stable_key TEXT NOT NULL,
                    source TEXT NOT NULL CHECK(source IN ('embedded', 'sidecar')),
                    format TEXT NOT NULL,
                    content TEXT NOT NULL,
                    synchronized INTEGER NOT NULL,
                    content_hash TEXT NOT NULL,
                    source_uri TEXT,
                    last_modified_ms INTEGER,
                    PRIMARY KEY(stable_key, source),
                    FOREIGN KEY(stable_key) REFERENCES tracks(stable_key) ON DELETE CASCADE
                )
                """.trimIndent(),
            )
            database.execSQL(
                """
                INSERT INTO tracks (
                    stable_key, uri, title, artist, album_artist, album, genre, metadata_version, folder
                ) VALUES (?, 'content://music/v5', 'Version Five', '', '', '', '', 1, '/v5')
                """.trimIndent(),
                arrayOf(legacyKey),
            )
            database.execSQL(
                """
                INSERT INTO track_lyrics (
                    stable_key, source, format, content, synchronized, content_hash, source_uri, last_modified_ms
                ) VALUES (
                    ?, 'sidecar', 'lrc', '[00:01.00]legacy', 1,
                    'legacy-hash', 'content://lyrics/legacy.lrc', 5678
                )
                """.trimIndent(),
                arrayOf(legacyKey),
            )
            database.execSQL("PRAGMA user_version = 5")
        }

        val store = LibraryIndexStore(context)
        try {
            val lyrics = store.loadLyrics(legacyTrack).single()
            assertEquals("legacy-hash", lyrics.contentHash)
            assertEquals("content://lyrics/legacy.lrc", lyrics.sourceUri)
            assertEquals(5678L, lyrics.lastModifiedMs)
            assertEquals(null, lyrics.sourceSizeBytes)
            assertEquals(1, store.countFolder("/v5"))

            val columns = SQLiteDatabase.openDatabase(
                file.path, null, SQLiteDatabase.OPEN_READONLY,
            ).use { database ->
                database.rawQuery("PRAGMA table_info(track_lyrics)", null).use { cursor ->
                    buildSet {
                        val nameColumn = cursor.getColumnIndexOrThrow("name")
                        while (cursor.moveToNext()) add(cursor.getString(nameColumn))
                    }
                }
            }
            assertTrue("v6 migration must add source_size_bytes", "source_size_bytes" in columns)
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    @Test
    fun versionFourCatalogUpgradeAddsLyricsTableWithoutDroppingTracks() {
        val context = freshContext()
        val file = context.getDatabasePath(DATABASE_NAME)
        SQLiteDatabase.openOrCreateDatabase(file, null).use { database ->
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
            database.execSQL(
                """
                INSERT INTO tracks (
                    stable_key, uri, title, artist, album_artist, album, genre, metadata_version, folder
                ) VALUES ('legacy-key', 'content://music/legacy', 'Legacy', '', '', '', '', 1, '/legacy')
                """.trimIndent(),
            )
            database.execSQL("PRAGMA user_version = 4")
        }

        val store = LibraryIndexStore(context)
        try {
            assertEquals(1, store.countFolder("/legacy"))
            assertTrue(store.loadAllLyricsMetadata().isEmpty())
            val database = SQLiteDatabase.openDatabase(file.path, null, SQLiteDatabase.OPEN_READONLY)
            val tableExists = database.rawQuery(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='track_lyrics'", null,
            ).use { it.moveToFirst() }
            database.close()
            assertTrue("v4 migration must create track_lyrics", tableExists)
        } finally {
            store.close()
            context.deleteDatabase(DATABASE_NAME)
        }
    }

    private fun freshContext(): Context {
        val context = ApplicationProvider.getApplicationContext<Context>()
        context.deleteDatabase(DATABASE_NAME)
        context.getSharedPreferences("library", Context.MODE_PRIVATE).edit().clear().commit()
        return context
    }

    private fun track() = AudioTrackItem(
        uri = Uri.parse("content://music/one"),
        title = "Original title",
        folder = "/music",
        mimeType = "audio/flac",
        artist = "Artist",
        albumArtist = "Artist",
        album = "Album",
        genre = "Jazz",
        metadataVersion = LibraryScanner.METADATA_VERSION,
    )

    companion object {
        private const val DATABASE_NAME = "flowery_music_catalog.db"
    }
}
