package com.waizusora.flowery

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteException
import android.database.sqlite.SQLiteOpenHelper
import android.net.Uri
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Persistent, queryable music catalog.
 *
 * SQLite is the primary source after migration. The JSON index and legacy
 * preferences are read only as one-time migration inputs so existing libraries
 * survive the storage transition. SAF is not touched by normal catalog reads.
 */
internal data class LibraryFolderSummary(
    val path: String,
    val trackCount: Int,
)

internal data class LibraryCategorySummary(
    val name: String,
    val trackCount: Int,
    val artistLabel: String = "",
)

internal class LibraryIndexStore(context: Context) {
    private val appContext = context.applicationContext
    private val helper = CatalogDatabase(appContext)
    private val legacyIndexFile = File(appContext.filesDir, "library_index.json")
    private val legacyPreferences = appContext.getSharedPreferences("library", Context.MODE_PRIVATE)
    private val coverDirectory = File(appContext.filesDir, "cover_cache").also { it.mkdirs() }

    /** Release the SQLite helper when the catalog owner is disposed. */
    fun close() = helper.close()

    fun load(): List<AudioTrackItem> {
        val database = helper.readableDatabase
        if (countTracks(database) > 0 || legacyPreferences.getBoolean("sqlite_catalog_migrated", false)) {
            return readTracks(database)
        }
        val legacy = readIndexFile() ?: migrateLegacyPreferences()
        if (legacy.isNotEmpty()) save(legacy)
        else legacyPreferences.edit().putBoolean("sqlite_catalog_migrated", true).apply()
        return legacy
    }

    /** Replace the catalog atomically. A null lyrics map preserves existing indexed lyrics. */
    fun save(
        tracks: List<AudioTrackItem>,
        lyricsUpdates: Map<String, TrackLyricsUpdate>? = null,
        wavpackCorrections: List<WavpackCorrectionFile>? = null,
        correctionFolderScopes: Set<String>? = null,
    ) {
        val database = helper.writableDatabase
        database.beginTransaction()
        try {
            database.execSQL("CREATE TEMP TABLE IF NOT EXISTS scan_track_keys (stable_key TEXT PRIMARY KEY NOT NULL)")
            database.delete("scan_track_keys", null, null)
            tracks.forEach { track ->
                val key = stableKey(track)
                database.insertWithOnConflict(
                    "scan_track_keys", null,
                    ContentValues().apply { put("stable_key", key) },
                    SQLiteDatabase.CONFLICT_IGNORE,
                )
                val values = track.toContentValues()
                // Attempt the insert first. A primary-key conflict identifies an
                // existing stable identity without a separate SELECT per track.
                // Updating in place preserves the parent row and its lyric FK rows.
                val rowId = database.insertWithOnConflict(
                    TABLE_TRACKS, null, values, SQLiteDatabase.CONFLICT_IGNORE
                )
                if (rowId == -1L) {
                    val updated = database.update(TABLE_TRACKS, values, "stable_key = ?", arrayOf(key))
                    if (updated != 1) {
                        throw SQLiteException("Failed to persist catalog track: ${track.uri}")
                    }
                }
                lyricsUpdates?.get(key)?.let { update ->
                    update.sources.forEach { source ->
                        database.delete(
                            TABLE_TRACK_LYRICS, "stable_key = ? AND source = ?", arrayOf(key, source)
                        )
                    }
                    update.records.forEach { record ->
                        val lyricId = database.insertWithOnConflict(
                            TABLE_TRACK_LYRICS, null, record.toContentValues(key),
                            SQLiteDatabase.CONFLICT_ABORT,
                        )
                        if (lyricId == -1L) throw SQLiteException("Failed to persist lyrics for track: ${track.uri}")
                    }
                }
            }
            database.execSQL(
                "DELETE FROM $TABLE_TRACKS WHERE stable_key NOT IN (SELECT stable_key FROM scan_track_keys)"
            )
            if (wavpackCorrections != null) {
                if (correctionFolderScopes == null) database.delete(TABLE_WAVPACK_CORRECTIONS, null, null)
                else correctionFolderScopes.forEach { scope ->
                    database.delete(TABLE_WAVPACK_CORRECTIONS,
                        "folder = ? OR folder LIKE ?",
                        arrayOf(scope, "$scope/%"))
                }
                wavpackCorrections.forEach { correction ->
                    val inserted = database.insertWithOnConflict(TABLE_WAVPACK_CORRECTIONS, null,
                        ContentValues().apply {
                            put("uri", correction.uri.toString())
                            put("folder", correction.folder)
                            put("basename", correction.basename)
                        }, SQLiteDatabase.CONFLICT_REPLACE)
                    if (inserted == -1L) throw SQLiteException("Failed to persist WavPack correction: ${correction.uri}")
                }
            }
            database.setTransactionSuccessful()
        } finally {
            database.endTransaction()
        }
        if (wavpackCorrections != null) {
            Log.i("FloweryWavPack", "INDEX_SAVE corrections=${wavpackCorrections.size} folderScopes=${correctionFolderScopes?.size ?: -1}")
        }
        legacyPreferences.edit()
            .putLong("last_scan_time", System.currentTimeMillis())
            .putBoolean("sqlite_catalog_migrated", true)
            .remove("scanned_tracks")
            .apply()
    }

    /** Resolve by the indexed audio folder and exact basename, never basename alone. */
    fun findWavpackCorrection(audioUri: Uri): Uri? {
        // SAF document IDs may encode the entire relative path in the final URI
        // segment (for example volume:Music/Album/Track.wv), not just the file name.
        // Strip the document path before removing the extension so the value matches
        // the basename captured by LibraryScanner from DocumentFile.name.
        val documentName = Uri.decode(audioUri.lastPathSegment.orEmpty())
            .substringAfterLast('/')
        if (!documentName.endsWith(".wv", ignoreCase = true)) {
            Log.d("FloweryWavPack", "RESOLVE_SKIPPED_NON_WAVPACK audio=$documentName")
            return null
        }
        val basename = documentName.substringBeforeLast('.', "")
            .takeIf { it.isNotBlank() } ?: return null
        val folder = helper.readableDatabase.rawQuery(
            "SELECT folder FROM $TABLE_TRACKS WHERE uri = ? ORDER BY stable_key LIMIT 1",
            arrayOf(audioUri.toString()),
        ).use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
        if (folder == null) {
            Log.w("FloweryWavPack", "RESOLVE_TRACK_NOT_INDEXED audio=${audioUri.lastPathSegment}")
            return null
        }
        val correction = helper.readableDatabase.rawQuery(
            "SELECT uri FROM $TABLE_WAVPACK_CORRECTIONS WHERE folder = ? AND basename = ? LIMIT 1",
            arrayOf(folder, basename),
        ).use { cursor -> if (cursor.moveToFirst()) Uri.parse(cursor.getString(0)) else null }
        Log.i("FloweryWavPack", "RESOLVE audio=${audioUri.lastPathSegment} folder=$folder basename=$basename matched=${correction != null}")
        return correction
    }

    /** Load only source identity/freshness metadata for incremental scans. */
    fun loadAllLyricsMetadata(): Map<String, List<TrackLyricsMetadata>> =
        helper.readableDatabase.rawQuery(
            "SELECT stable_key, source, source_uri, last_modified_ms, source_size_bytes FROM $TABLE_TRACK_LYRICS ORDER BY stable_key, source",
            null,
        ).use { cursor ->
            val grouped = HashMap<String, MutableList<TrackLyricsMetadata>>()
            while (cursor.moveToNext()) {
                val key = cursor.getString(0)
                grouped.getOrPut(key) { ArrayList(2) }.add(
                    TrackLyricsMetadata(
                        source = cursor.getString(1),
                        sourceUri = cursor.getStringOrNull("source_uri"),
                        lastModifiedMs = cursor.getLongOrNull("last_modified_ms"),
                        sourceSizeBytes = cursor.getLongOrNull("source_size_bytes"),
                    )
                )
            }
            grouped.mapValues { (_, metadata) -> metadata.toList() }
        }

    /** Read cached lyrics for one playable queue identity. */
    fun loadLyrics(track: AudioTrackItem): List<TrackLyricsRecord> =
        helper.readableDatabase.rawQuery(
            "SELECT source, format, content, synchronized, content_hash, source_uri, last_modified_ms, source_size_bytes FROM $TABLE_TRACK_LYRICS WHERE stable_key = ? ORDER BY CASE source WHEN 'embedded' THEN 0 ELSE 1 END",
            arrayOf(stableKey(track)),
        ).use { cursor -> buildList {
            while (cursor.moveToNext()) {
                add(TrackLyricsRecord(
                    source = cursor.getString(0),
                    format = cursor.getString(1),
                    content = cursor.getString(2),
                    synchronized = cursor.getInt(3) != 0,
                    contentHash = cursor.getString(4),
                    sourceUri = cursor.getStringOrNull("source_uri"),
                    lastModifiedMs = cursor.getLongOrNull("last_modified_ms"),
                    sourceSizeBytes = cursor.getLongOrNull("source_size_bytes"),
                ))
            }
        } }

    /** Query-plan details exposed internally for instrumentation regression tests. */
    internal fun explainQueryPlan(sql: String, args: Array<String>): List<String> =
        helper.readableDatabase.rawQuery("EXPLAIN QUERY PLAN $sql", args).use { cursor ->
            buildList {
                val detailColumn = cursor.getColumnIndexOrThrow("detail")
                while (cursor.moveToNext()) add(cursor.getString(detailColumn))
            }
        }

    /** Folder paths and counts from one indexed query; avoids per-row count queries. */
    fun loadFolderSummaries(): List<LibraryFolderSummary> = helper.readableDatabase.rawQuery(
        """
        SELECT folder, COUNT(*)
        FROM $TABLE_TRACKS
        WHERE folder <> '' AND cue_playlist IS NULL AND playlist_name IS NULL
        GROUP BY folder
        ORDER BY folder COLLATE NOCASE
        """.trimIndent(),
        null
    ).use { cursor ->
        buildList {
            while (cursor.moveToNext()) {
                add(LibraryFolderSummary(cursor.getString(0), cursor.getInt(1)))
            }
        }
    }

    /** Category summaries are aggregated by SQLite without materializing every track. */
    fun loadFolderCategorySummaries(folder: String, category: String): List<LibraryCategorySummary> {
        val query = LibraryCategoryTrackQuery.summaries(TABLE_TRACKS, folder, category)
            ?: return emptyList()
        return helper.readableDatabase.rawQuery(query.sql, query.args).use { cursor ->
            buildList {
                while (cursor.moveToNext()) {
                    add(LibraryCategorySummary(cursor.getString(0), cursor.getInt(1), cursor.getString(2)))
                }
            }
        }
    }

    /** Keyset-paginated tracks belonging to one virtual category group. */
    fun loadFolderCategoryPage(folder: String, category: String, groupName: String, afterTitle: String? = null, afterUri: String? = null, limit: Int = DEFAULT_PAGE_SIZE): List<AudioTrackItem> {
        val query = LibraryCategoryTrackQuery.page(
            table = TABLE_TRACKS,
            folder = folder,
            category = category,
            groupName = groupName,
            afterTitle = afterTitle,
            afterUri = afterUri,
            limit = limit,
        ) ?: return emptyList()
        return helper.readableDatabase.rawQuery(query.sql, query.args).use { cursor ->
            buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) }
        }
    }

    /** Complete folder playback queue, loaded only when playback is requested. */
    fun loadFolderTracks(folder: String): List<AudioTrackItem> = helper.readableDatabase.rawQuery(
        "SELECT * FROM $TABLE_TRACKS WHERE folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL ORDER BY title COLLATE NOCASE, uri",
        arrayOf(folder)
    ).use { cursor -> buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) } }

    /** Complete playable queue across one selected library root, ordered by folder then track. */
    fun loadFolderTreeTracks(rootFolder: String): List<AudioTrackItem> = helper.readableDatabase.rawQuery(
        """
        SELECT * FROM $TABLE_TRACKS
        WHERE (folder = ? OR folder LIKE ?)
          AND cue_playlist IS NULL AND playlist_name IS NULL
        ORDER BY folder COLLATE NOCASE, title COLLATE NOCASE, uri
        """.trimIndent(),
        arrayOf(rootFolder, "$rootFolder/%")
    ).use { cursor -> buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) } }

    /** Complete playable queue across every indexed storage root, in catalog folder order. */
    fun loadAllPlayableTracks(): List<AudioTrackItem> = helper.readableDatabase.rawQuery(
        """
        SELECT * FROM $TABLE_TRACKS
        WHERE folder <> '' AND cue_playlist IS NULL AND playlist_name IS NULL
        ORDER BY folder COLLATE NOCASE, title COLLATE NOCASE, uri
        """.trimIndent(),
        null
    ).use { cursor -> buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) } }

    /** Complete virtual-category playback queue, loaded only on user playback. */
    fun loadFolderCategoryTracks(folder: String, category: String, groupName: String): List<AudioTrackItem> {
        val expression = categoryExpression(category) ?: return emptyList()
        val sql = "SELECT * FROM $TABLE_TRACKS WHERE folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL AND ($expression) = ? ORDER BY title COLLATE NOCASE, uri"
        return helper.readableDatabase.rawQuery(sql, arrayOf(folder, groupName)).use { cursor -> buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) } }
    }

    private fun categoryExpression(category: String): String? =
        LibraryCategoryTrackQuery.categoryExpression(category)
    /** Distinct indexed physical folder paths, preserving the current browser model. */
    fun folderPaths(): List<String> = helper.readableDatabase.rawQuery(
        """
        SELECT DISTINCT folder
        FROM $TABLE_TRACKS
        WHERE folder <> '' AND cue_playlist IS NULL AND playlist_name IS NULL
        ORDER BY folder COLLATE NOCASE
        """.trimIndent(),
        null
    ).use { cursor -> buildList { while (cursor.moveToNext()) add(cursor.getString(0)) } }

    fun countFolder(folder: String): Int = helper.readableDatabase.rawQuery(
        """
        SELECT COUNT(*) FROM $TABLE_TRACKS
        WHERE folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL
        """.trimIndent(),
        arrayOf(folder)
    ).use { cursor -> if (cursor.moveToFirst()) cursor.getInt(0) else 0 }

    /**
     * Keyset-paginated folder query. A null cursor returns the first page.
     * Stable URI tie-breaking prevents rows from jumping between pages.
     */
    fun loadFolderPage(
        folder: String,
        afterTitle: String? = null,
        afterUri: String? = null,
        limit: Int = DEFAULT_PAGE_SIZE,
    ): List<AudioTrackItem> {
        val safeLimit = limit.coerceIn(1, MAX_PAGE_SIZE)
        val selection: String
        val args: Array<String>
        if (afterTitle == null || afterUri == null) {
            selection = "folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL"
            args = arrayOf(folder, safeLimit.toString())
        } else {
            selection = """
                folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL
                AND (title COLLATE NOCASE > ? OR (title COLLATE NOCASE = ? AND uri > ?))
            """.trimIndent()
            args = arrayOf(folder, afterTitle, afterTitle, afterUri, safeLimit.toString())
        }
        val sql = """
            SELECT * FROM $TABLE_TRACKS
            WHERE $selection
            ORDER BY title COLLATE NOCASE, uri
            LIMIT ?
        """.trimIndent()
        return helper.readableDatabase.rawQuery(sql, args).use { cursor ->
            buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) }
        }
    }

    private fun countTracks(database: SQLiteDatabase): Int = database.rawQuery("SELECT COUNT(*) FROM $TABLE_TRACKS", null).use { cursor ->
        if (cursor.moveToFirst()) cursor.getInt(0) else 0
    }

    private fun readTracks(database: SQLiteDatabase): List<AudioTrackItem> = database.rawQuery(
        "SELECT * FROM $TABLE_TRACKS ORDER BY folder COLLATE NOCASE, title COLLATE NOCASE, uri", null
    ).use { cursor -> buildList { while (cursor.moveToNext()) add(cursor.toAudioTrackItem()) } }

    fun coverFileFor(track: AudioTrackItem): File {
        val key = stableKey(track).hashCode().toUInt().toString(16)
        return File(coverDirectory, "$key.jpg")
    }

    private fun readIndexFile(): List<AudioTrackItem>? {
        if (!legacyIndexFile.isFile) return null
        return runCatching {
            val root = JSONObject(legacyIndexFile.readText())
            val tracks = root.getJSONArray("tracks")
            buildList(tracks.length()) {
                for (index in 0 until tracks.length()) {
                    add(tracks.getJSONObject(index).toAudioTrackItem())
                }
            }
        }.getOrNull()
    }

    private fun migrateLegacyPreferences(): List<AudioTrackItem> {
        val stored = legacyPreferences.getString("scanned_tracks", null) ?: return emptyList()
        return runCatching {
            val array = JSONArray(stored)
            buildList(array.length()) {
                for (index in 0 until array.length()) {
                    add(array.getJSONObject(index).toAudioTrackItem())
                }
            }
        }.getOrDefault(emptyList())
    }

    private class CatalogDatabase(context: Context) :
        SQLiteOpenHelper(context, DATABASE_NAME, null, DATABASE_VERSION) {
        override fun onConfigure(db: SQLiteDatabase) {
            db.setForeignKeyConstraintsEnabled(true)
        }

        override fun onCreate(db: SQLiteDatabase) {
            db.execSQL(
                """
                CREATE TABLE $TABLE_TRACKS (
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
                """.trimIndent()
            )
            db.execSQL("CREATE INDEX idx_tracks_folder_title ON $TABLE_TRACKS(folder, title COLLATE NOCASE, uri)")
            createCategoryIndexes(db)
            createLyricsTable(db)
            createWavpackCorrectionsTable(db)
        }

        override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
            // Upgrade catalogs created by the initial SQLite rollout without
            // dropping any indexed tracks. Check columns because development
            // builds may already contain some of the additive fields.
            if (oldVersion < 2) {
                ensureColumn(db, TABLE_TRACKS, "album_artist", "TEXT NOT NULL DEFAULT ''")
                ensureColumn(db, TABLE_TRACKS, "genre", "TEXT NOT NULL DEFAULT ''")
                ensureColumn(db, TABLE_TRACKS, "metadata_version", "INTEGER NOT NULL DEFAULT 0")
            }
            if (oldVersion < 3) {
                createCategoryIndexes(db)
            }
            if (oldVersion < 4) {
                // These single-column indexes do not serve the catalog's current
                // folder/category query shapes. Their composite replacements are
                // created above and retain the required ordering and filtering.
                db.execSQL("DROP INDEX IF EXISTS idx_tracks_artist")
                db.execSQL("DROP INDEX IF EXISTS idx_tracks_album_artist")
                db.execSQL("DROP INDEX IF EXISTS idx_tracks_album")
                db.execSQL("DROP INDEX IF EXISTS idx_tracks_genre")
                // The initial v1 schema used this placeholder instead of a
                // real genre index. It is not part of any current query path.
                db.execSQL("DROP INDEX IF EXISTS idx_tracks_genre_placeholder")
            }
            if (oldVersion < 5) createLyricsTable(db)
            if (oldVersion < 6) ensureColumn(db, TABLE_TRACK_LYRICS, "source_size_bytes", "INTEGER")
            if (oldVersion < 7) createWavpackCorrectionsTable(db)
        }

        private fun createWavpackCorrectionsTable(db: SQLiteDatabase) {
            db.execSQL(
                "CREATE TABLE IF NOT EXISTS $TABLE_WAVPACK_CORRECTIONS (uri TEXT PRIMARY KEY NOT NULL, folder TEXT NOT NULL, basename TEXT NOT NULL)"
            )
            db.execSQL("CREATE INDEX IF NOT EXISTS idx_wavpack_corrections_pair ON $TABLE_WAVPACK_CORRECTIONS(folder, basename)")
        }

        private fun createLyricsTable(db: SQLiteDatabase) {
            db.execSQL(
                """
                CREATE TABLE IF NOT EXISTS $TABLE_TRACK_LYRICS (
                    stable_key TEXT NOT NULL,
                    source TEXT NOT NULL CHECK(source IN ('embedded', 'sidecar')),
                    format TEXT NOT NULL,
                    content TEXT NOT NULL,
                    synchronized INTEGER NOT NULL,
                    content_hash TEXT NOT NULL,
                    source_uri TEXT,
                    last_modified_ms INTEGER,
                    source_size_bytes INTEGER,
                    PRIMARY KEY(stable_key, source),
                    FOREIGN KEY(stable_key) REFERENCES $TABLE_TRACKS(stable_key) ON DELETE CASCADE
                )
                """.trimIndent()
            )
            db.execSQL("CREATE INDEX IF NOT EXISTS idx_track_lyrics_hash ON $TABLE_TRACK_LYRICS(content_hash)")
        }

        private fun createCategoryIndexes(db: SQLiteDatabase) {
            // Match the exact category expressions used by summaries and pages.
            // The partial predicate keeps non-playable CUE/playlist rows out of
            // these indexes and lets SQLite satisfy the playable-row filter.
            db.execSQL(
                """
                CREATE INDEX IF NOT EXISTS idx_tracks_folder_category_artist_order
                ON $TABLE_TRACKS(
                    folder,
                    COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist'),
                    title COLLATE NOCASE,
                    uri
                )
                WHERE cue_playlist IS NULL AND playlist_name IS NULL
                """.trimIndent()
            )
            db.execSQL(
                """
                CREATE INDEX IF NOT EXISTS idx_tracks_folder_category_album_order
                ON $TABLE_TRACKS(
                    folder,
                    COALESCE(NULLIF(album, ''), 'Unknown album') || ' — ' ||
                        COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist'),
                    title COLLATE NOCASE,
                    uri
                )
                WHERE cue_playlist IS NULL AND playlist_name IS NULL
                """.trimIndent()
            )
            db.execSQL(
                """
                CREATE INDEX IF NOT EXISTS idx_tracks_folder_category_genre_order
                ON $TABLE_TRACKS(
                    folder,
                    COALESCE(NULLIF(genre, ''), 'Unknown genre'),
                    title COLLATE NOCASE,
                    uri
                )
                WHERE cue_playlist IS NULL AND playlist_name IS NULL
                """.trimIndent()
            )
        }

        private fun ensureColumn(db: SQLiteDatabase, table: String, name: String, definition: String) {
            val exists = db.rawQuery("PRAGMA table_info($table)", null).use { cursor ->
                val nameColumn = cursor.getColumnIndexOrThrow("name")
                var found = false
                while (cursor.moveToNext()) {
                    if (cursor.getString(nameColumn) == name) {
                        found = true
                        break
                    }
                }
                found
            }
            if (!exists) db.execSQL("ALTER TABLE $table ADD COLUMN $name $definition")
        }


    }

    companion object {
        const val INDEX_VERSION = 7
        const val DEFAULT_PAGE_SIZE = 50
        const val MAX_PAGE_SIZE = 500
        private const val DATABASE_NAME = "flowery_music_catalog.db"
        private const val DATABASE_VERSION = 7
        private const val TABLE_TRACKS = "tracks"
        private const val TABLE_TRACK_LYRICS = "track_lyrics"
        private const val TABLE_WAVPACK_CORRECTIONS = "wavpack_corrections"

        fun stableKey(track: AudioTrackItem): String =
            listOf(
                track.uri.toString(),
                track.cueStartMs?.toString().orEmpty(),
                track.cuePlaylist.orEmpty(),
                track.playlistName.orEmpty(),
                track.playlistOrder?.toString().orEmpty(),
            ).joinToString("\u0000")
    }
}

private fun TrackLyricsRecord.toContentValues(stableKey: String): ContentValues = ContentValues().apply {
    put("stable_key", stableKey)
    put("source", source)
    put("format", format)
    put("content", content)
    put("synchronized", if (synchronized) 1 else 0)
    put("content_hash", contentHash)
    putNullable("source_uri", sourceUri)
    putNullable("last_modified_ms", lastModifiedMs)
    putNullable("source_size_bytes", sourceSizeBytes)
}

private fun AudioTrackItem.toContentValues(): ContentValues = ContentValues().apply {
    put("stable_key", LibraryIndexStore.stableKey(this@toContentValues))
    put("uri", uri.toString())
    put("title", title)
    put("artist", artist)
    put("album_artist", albumArtist)
    put("album", album)
    put("genre", genre)
    put("metadata_version", metadataVersion)
    put("folder", folder)
    putNullable("mime_type", mimeType)
    putNullable("lyrics_uri", sidecarLyricsUri?.toString())
    putNullable("cue_start_ms", cueStartMs)
    putNullable("cue_end_ms", cueEndMs)
    putNullable("cue_playlist", cuePlaylist)
    putNullable("playlist_name", playlistName)
    putNullable("playlist_order", playlistOrder)
    putNullable("duration_ms", durationMs)
    putNullable("size_bytes", sizeBytes)
    putNullable("last_modified_ms", lastModifiedMs)
    putNullable("cover_cache_path", coverCachePath)
}

private fun ContentValues.putNullable(key: String, value: String?) {
    if (value == null) putNull(key) else put(key, value)
}
private fun ContentValues.putNullable(key: String, value: Long?) {
    if (value == null) putNull(key) else put(key, value)
}
private fun ContentValues.putNullable(key: String, value: Int?) {
    if (value == null) putNull(key) else put(key, value)
}

private fun Cursor.toAudioTrackItem(): AudioTrackItem = AudioTrackItem(
    uri = Uri.parse(getString(getColumnIndexOrThrow("uri"))),
    title = getString(getColumnIndexOrThrow("title")),
    folder = getString(getColumnIndexOrThrow("folder")),
    mimeType = getStringOrNull("mime_type"),
    sidecarLyricsUri = getStringOrNull("lyrics_uri")?.let(Uri::parse),
    cueStartMs = getLongOrNull("cue_start_ms"),
    cueEndMs = getLongOrNull("cue_end_ms"),
    cuePlaylist = getStringOrNull("cue_playlist"),
    playlistName = getStringOrNull("playlist_name"),
    playlistOrder = getIntOrNull("playlist_order"),
    artist = getString(getColumnIndexOrThrow("artist")),
    albumArtist = getString(getColumnIndexOrThrow("album_artist")),
    album = getString(getColumnIndexOrThrow("album")),
    genre = getString(getColumnIndexOrThrow("genre")),
    metadataVersion = getInt(getColumnIndexOrThrow("metadata_version")),
    durationMs = getLongOrNull("duration_ms"),
    sizeBytes = getLongOrNull("size_bytes"),
    lastModifiedMs = getLongOrNull("last_modified_ms"),
    coverCachePath = getStringOrNull("cover_cache_path"),
)

private fun Cursor.getStringOrNull(column: String): String? =
    getColumnIndexOrThrow(column).let { index -> if (isNull(index)) null else getString(index) }
private fun Cursor.getLongOrNull(column: String): Long? =
    getColumnIndexOrThrow(column).let { index -> if (isNull(index)) null else getLong(index) }
private fun Cursor.getIntOrNull(column: String): Int? =
    getColumnIndexOrThrow(column).let { index -> if (isNull(index)) null else getInt(index) }

private fun JSONObject.toAudioTrackItem(): AudioTrackItem = AudioTrackItem(
    uri = Uri.parse(getString("uri")),
    title = optString("title"),
    folder = optString("folder"),
    mimeType = optString("mimeType").takeIf { it.isNotBlank() && it != "null" },
    sidecarLyricsUri = optString("lyricsUri").takeIf { it.isNotBlank() && it != "null" }?.let(Uri::parse)
        ?: optString("sidecarLyricsUri").takeIf { it.isNotBlank() && it != "null" }?.let(Uri::parse),
    cueStartMs = nullableLong("cueStartMs"),
    cueEndMs = nullableLong("cueEndMs"),
    cuePlaylist = optString("cuePlaylist").takeIf { it.isNotBlank() && it != "null" },
    playlistName = optString("playlistName").takeIf { it.isNotBlank() && it != "null" },
    playlistOrder = nullableInt("playlistOrder"),
    artist = optString("artist"),
    albumArtist = optString("albumArtist"),
    album = optString("album"),
    genre = optString("genre"),
    metadataVersion = optInt("metadataVersion"),
    durationMs = nullableLong("durationMs"),
    sizeBytes = nullableLong("sizeBytes"),
    lastModifiedMs = nullableLong("lastModifiedMs"),
    coverCachePath = optString("coverCachePath").takeIf { it.isNotBlank() && it != "null" },
)

private fun JSONObject.nullableLong(key: String): Long? =
    if (!has(key) || isNull(key)) null else optLong(key)
private fun JSONObject.nullableInt(key: String): Int? =
    if (!has(key) || isNull(key)) null else optInt(key)
