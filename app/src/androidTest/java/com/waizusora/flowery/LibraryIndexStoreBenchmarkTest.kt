package com.waizusora.flowery

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.net.Uri
import android.os.Debug
import android.os.Process
import android.os.SystemClock
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * Diagnostic SQLite workload benchmark. Timings are emitted as logcat data,
 * not pass/fail thresholds, because emulator and device storage vary widely.
 */
@RunWith(AndroidJUnit4::class)
class LibraryIndexStoreBenchmarkTest {
    private lateinit var context: Context
    private lateinit var store: LibraryIndexStore

    @Before
    fun setUp() {
        context = InstrumentationRegistry.getInstrumentation().targetContext
        context.deleteDatabase(DATABASE_NAME)
        context.deleteFile(REPORT_NAME)
        context.openFileOutput(REPORT_NAME, Context.MODE_PRIVATE).bufferedWriter().use { writer ->
            writer.appendLine(
                "rows,insert_ms,metadata_rewrite_ms,artist_summary_ms,first_page_ms," +
                    "summary_groups,first_page_rows,database_bytes,wal_bytes,total_file_bytes," +
                    "page_count,page_size,freelist_count,workload_cpu_ms,pss_before_kb," +
                    "pss_after_kb,pss_delta_kb,rchar_delta_bytes,read_bytes_delta,wchar_delta_bytes,write_bytes_delta"
            )
        }
        store = LibraryIndexStore(context)
    }

    @After
    fun tearDown() {
        store.close()
        context.deleteDatabase(DATABASE_NAME)
    }

    @Test
    fun benchmarkCatalogWriteMetadataRewriteAndIndexedReadsAtScale() {
        for (count in CATALOG_SIZES) {
            val tracks = ArrayList<AudioTrackItem>(count)
            repeat(count) { index ->
                tracks += track(index, metadataRevision = 0)
            }

            val resourcesBefore = processSnapshot()
            val insertStarted = SystemClock.elapsedRealtimeNanos()
            store.save(tracks)
            val insertMs = elapsedMillis(insertStarted)
            assertEquals(count, store.countFolder(FOLDER))

            val updateStarted = SystemClock.elapsedRealtimeNanos()
            for (index in tracks.indices) {
                tracks[index] = tracks[index].copy(
                    artist = "Updated Artist ${index % 32}",
                    albumArtist = "Updated Album Artist ${index % 16}",
                    genre = "Updated Genre ${index % 8}",
                    metadataVersion = LibraryScanner.METADATA_VERSION,
                )
            }
            store.save(tracks)
            val rewriteMs = elapsedMillis(updateStarted)
            assertEquals(count, store.countFolder(FOLDER))

            val summaryStarted = SystemClock.elapsedRealtimeNanos()
            val summaries = store.loadFolderCategorySummaries(FOLDER, "ARTISTS")
            val summaryMs = elapsedMillis(summaryStarted)
            assertEquals(count, summaries.sumOf { it.trackCount })

            val pageStarted = SystemClock.elapsedRealtimeNanos()
            val firstPage = store.loadFolderCategoryPage(
                folder = FOLDER,
                category = "ARTISTS",
                groupName = summaries.first().name,
                limit = 64,
            )
            val pageMs = elapsedMillis(pageStarted)
            assertTrue(firstPage.isNotEmpty())

            val dbFile = context.getDatabasePath(DATABASE_NAME)
            val walFile = File(dbFile.path + "-wal")
            val pages = pragmaLong("page_count")
            val pageSize = pragmaLong("page_size")
            val freePages = pragmaLong("freelist_count")
            val totalBytes = dbFile.length() + walFile.length()
            val resourcesAfter = processSnapshot()

            val databaseBytes = dbFile.length()
            val walBytes = walFile.length()
            val reportRow = listOf(
                count,
                insertMs,
                rewriteMs,
                summaryMs,
                pageMs,
                summaries.size,
                firstPage.size,
                databaseBytes,
                walBytes,
                totalBytes,
                pages,
                pageSize,
                freePages,
                resourcesAfter.cpuMs - resourcesBefore.cpuMs,
                resourcesBefore.pssKb,
                resourcesAfter.pssKb,
                resourcesAfter.pssKb - resourcesBefore.pssKb,
                ioDelta(resourcesAfter, resourcesBefore, "rchar"),
                ioDelta(resourcesAfter, resourcesBefore, "read_bytes"),
                ioDelta(resourcesAfter, resourcesBefore, "wchar"),
                ioDelta(resourcesAfter, resourcesBefore, "write_bytes"),
            ).joinToString(",")
            context.openFileOutput(REPORT_NAME, Context.MODE_APPEND).bufferedWriter().use { writer ->
                writer.appendLine(reportRow)
            }
            Log.i(
                TAG,
                "SQLITE_CATALOG_BENCHMARK rows=$count insertMs=$insertMs metadataRewriteMs=$rewriteMs " +
                    "artistSummaryMs=$summaryMs firstPageMs=$pageMs summaryGroups=${summaries.size} " +
                    "firstPageRows=${firstPage.size} dbBytes=$databaseBytes walBytes=$walBytes " +
                    "totalFileBytes=$totalBytes pageCount=$pages pageSize=$pageSize freePages=$freePages " +
                        "workloadCpuMs=${resourcesAfter.cpuMs - resourcesBefore.cpuMs} " +
                        "pssBeforeKb=${resourcesBefore.pssKb} pssAfterKb=${resourcesAfter.pssKb} " +
                        "rcharDelta=${ioDelta(resourcesAfter, resourcesBefore, "rchar")} " +
                        "readBytesDelta=${ioDelta(resourcesAfter, resourcesBefore, "read_bytes")}",
            )
        }
        val reportLines = context.openFileInput(REPORT_NAME).bufferedReader().use { it.readLines() }
        assertEquals(CATALOG_SIZES.size + 1, reportLines.size)
        reportLines.forEach { line -> Log.i(TAG, "SQLITE_CATALOG_CSV,$line") }
    }

    private fun pragmaLong(name: String): Long =
        SQLiteDatabase.openDatabase(
            context.getDatabasePath(DATABASE_NAME).path,
            null,
            SQLiteDatabase.OPEN_READONLY,
        ).use { database ->
            database.rawQuery("PRAGMA $name", null).use { cursor ->
                check(cursor.moveToFirst()) { "PRAGMA $name returned no row" }
                cursor.getLong(0)
            }
        }

    private data class ProcessSnapshot(val cpuMs: Long, val pssKb: Long, val io: Map<String, Long>)

    private fun processSnapshot(): ProcessSnapshot {
        val io = runCatching {
            File("/proc/self/io").readLines().mapNotNull { line ->
                val parts = line.split(':', limit = 2)
                if (parts.size != 2) null else parts[0].trim() to parts[1].trim().toLong()
            }.toMap()
        }.getOrDefault(emptyMap())
        return ProcessSnapshot(Process.getElapsedCpuTime(), Debug.getPss().toLong(), io)
    }

    private fun ioDelta(after: ProcessSnapshot, before: ProcessSnapshot, key: String): Long =
        (after.io[key] ?: 0L) - (before.io[key] ?: 0L)

    private fun elapsedMillis(startedAtNanos: Long): Long =
        (SystemClock.elapsedRealtimeNanos() - startedAtNanos) / 1_000_000L

    private fun track(index: Int, metadataRevision: Int): AudioTrackItem {
        val suffix = "%06d".format(index)
        return AudioTrackItem(
            uri = Uri.parse("content://benchmark/track-$suffix"),
            title = "Track $suffix",
            folder = FOLDER,
            mimeType = "audio/flac",
            artist = "Artist ${index % 32}",
            albumArtist = "Album Artist ${index % 16}",
            album = "Album ${index % 128}",
            genre = "Genre ${index % 8}",
            metadataVersion = metadataRevision,
            durationMs = 180_000L + index,
            sizeBytes = 10_000_000L + index,
            lastModifiedMs = 1_700_000_000_000L + index,
        )
    }

    private companion object {
        const val TAG = "FlowerySQLiteBench"
        const val DATABASE_NAME = "flowery_music_catalog.db"
        const val REPORT_NAME = "sqlite_catalog_benchmark.csv"
        const val FOLDER = "/benchmark"
        val CATALOG_SIZES = listOf(10_000, 50_000, 100_000)
    }
}
