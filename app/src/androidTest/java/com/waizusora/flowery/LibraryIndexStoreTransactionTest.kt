package com.waizusora.flowery

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteException
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LibraryIndexStoreTransactionTest {
    @Test
    fun failedInsertRollsBackWholeCatalogAndNextSaveRecovers() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val databaseName = "flowery_music_catalog.db"
        val databaseFile = context.getDatabasePath(databaseName)
        context.deleteDatabase(databaseName)
        databaseFile.parentFile?.mkdirs()

        val preferences = context.getSharedPreferences("library", Context.MODE_PRIVATE)
        preferences.edit().clear().commit()

        val originalTracks = listOf(
            track("content://music/original", "Original track", "/original"),
            track(
                uri = "content://music/cue",
                title = "CUE segment",
                folder = "/original",
            ).copy(cueStartMs = 12_000L, cueEndMs = 24_000L, cuePlaylist = "album.cue"),
            track(
                uri = "content://music/playlist",
                title = "Playlist entry",
                folder = "/original",
            ).copy(playlistName = "favorites.m3u", playlistOrder = 3),
        )
        val replacementTracks = listOf(
            track("content://music/recovered", "Recovered track", "/recovered"),
        )
        val failingTracks = listOf(
            track("content://music/partial", "Would be partial", "/replacement"),
            track("content://music/fail", "Forced failure", "/replacement"),
        )

        val store = LibraryIndexStore(context)
        try {
            store.save(originalTracks)
            val sentinelScanTime = 1_234_567L
            preferences.edit().putLong("last_scan_time", sentinelScanTime).commit()

            SQLiteDatabase.openDatabase(
                databaseFile.path,
                null,
                SQLiteDatabase.OPEN_READWRITE,
            ).use { database ->
                database.execSQL(
                    """
                    CREATE TRIGGER fail_catalog_insert
                    BEFORE INSERT ON tracks
                    WHEN NEW.uri = 'content://music/fail'
                    BEGIN
                        SELECT RAISE(ABORT, 'forced catalog write failure');
                    END
                    """.trimIndent(),
                )
            }

            var insertionFailed = false
            try {
                store.save(failingTracks)
            } catch (_: SQLiteException) {
                insertionFailed = true
            }
            assertTrue("A failed insert must abort save()", insertionFailed)

            val afterFailure = store.load()
            assertEquals(
                originalTracks.map(LibraryIndexStore::stableKey).toSet(),
                afterFailure.map(LibraryIndexStore::stableKey).toSet(),
            )
            assertEquals(
                sentinelScanTime,
                preferences.getLong("last_scan_time", -1L),
            )

            SQLiteDatabase.openDatabase(
                databaseFile.path,
                null,
                SQLiteDatabase.OPEN_READWRITE,
            ).use { database ->
                database.execSQL("DROP TRIGGER fail_catalog_insert")
            }

            store.save(replacementTracks)
            val afterRecovery = store.load()
            assertEquals(
                replacementTracks.map(LibraryIndexStore::stableKey).toSet(),
                afterRecovery.map(LibraryIndexStore::stableKey).toSet(),
            )
            assertEquals(1, store.countFolder("/recovered"))
            assertEquals(0, store.countFolder("/original"))
            assertTrue(
                "Successful recovery must update scan metadata",
                preferences.getLong("last_scan_time", 0L) > sentinelScanTime,
            )
        } finally {
            store.close()
            context.deleteDatabase(databaseName)
            preferences.edit().clear().commit()
        }
    }

    @Test
    fun correctionPairingUsesFolderAndBasenameAndRefreshScope() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val databaseName = "flowery_music_catalog.db"
        context.deleteDatabase(databaseName)
        val store = LibraryIndexStore(context)
        try {
            val trackA = track("content://music/a/Track%2001.wv", "Track 01", "Music/A")
            val trackB = track("content://music/b/Track%2001.wv", "Track 01", "Music/B")
            val correctionA = WavpackCorrectionFile(Uri.parse("content://music/a/Track%2001.wvc"), "Music/A", "Track 01")
            val correctionB = WavpackCorrectionFile(Uri.parse("content://music/b/Track%2001.wvc"), "Music/B", "Track 01")
            store.save(listOf(trackA, trackB), wavpackCorrections = listOf(correctionA, correctionB))
            assertEquals(correctionA.uri, store.findWavpackCorrection(trackA.uri))
            assertEquals(correctionB.uri, store.findWavpackCorrection(trackB.uri))

            // ExternalStorageProvider encodes the complete relative document path
            // into the final URI segment. Pairing must use only its final file name.
            val safAudio = Uri.parse(
                "content://com.android.externalstorage.documents/tree/6280-4971%3ATestaudio/document/6280-4971%3ATestaudio%2FDR0000_1521c%2FDR0000_1521c.wv"
            )
            val safCorrection = Uri.parse(
                "content://com.android.externalstorage.documents/tree/6280-4971%3ATestaudio/document/6280-4971%3ATestaudio%2FDR0000_1521c%2FDR0000_1521c.wvc"
            )
            val safTrack = track(safAudio.toString(), "DR0000_1521c", "Testaudio/DR0000_1521c")
            val safWav = Uri.parse(
                "content://com.android.externalstorage.documents/tree/6280-4971%3ATestaudio/document/6280-4971%3ATestaudio%2FDR0000_1521c%2FDR0000_1521c.wav"
            )
            val safWavTrack = track(safWav.toString(), "DR0000_1521c", "Testaudio/DR0000_1521c")
            val safSidecar = WavpackCorrectionFile(
                safCorrection, "Testaudio/DR0000_1521c", "DR0000_1521c"
            )
            store.save(
                listOf(trackA, trackB, safTrack, safWavTrack),
                wavpackCorrections = listOf(correctionA, correctionB, safSidecar),
            )
            assertEquals(safCorrection, store.findWavpackCorrection(safAudio))
            assertEquals(null, store.findWavpackCorrection(safWav))

            store.save(
                listOf(trackA, trackB),
                wavpackCorrections = emptyList(),
                correctionFolderScopes = setOf("Music/A"),
            )
            assertEquals(null, store.findWavpackCorrection(trackA.uri))
            assertEquals(correctionB.uri, store.findWavpackCorrection(trackB.uri))
        } finally {
            store.close()
            context.deleteDatabase(databaseName)
        }
    }

    private fun track(uri: String, title: String, folder: String) = AudioTrackItem(
        uri = Uri.parse(uri),
        title = title,
        folder = folder,
        mimeType = "audio/flac",
        artist = "Test artist",
        albumArtist = "Test album artist",
        album = "Test album",
        genre = "Test genre",
        metadataVersion = 1,
    )
}
