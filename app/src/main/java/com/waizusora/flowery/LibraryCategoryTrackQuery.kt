package com.waizusora.flowery

/**
 * Pure SQL construction for virtual-category track queries.
 *
 * Keeping query generation independent from Android SQLite allows JVM
 * regression tests to verify cursor predicates, argument ordering and bounds.
 */
internal object LibraryCategoryTrackQuery {
    internal data class Query(val sql: String, val args: Array<String>)

    fun categoryExpression(category: String): String? = when (category) {
        "ARTISTS" -> "COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist')"
        "ALBUMS" -> "COALESCE(NULLIF(album, ''), 'Unknown album') || ' — ' || COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist')"
        "GENRES" -> "COALESCE(NULLIF(genre, ''), 'Unknown genre')"
        else -> null
    }

    fun summaries(table: String, folder: String, category: String): Query? {
        val expression = categoryExpression(category) ?: return null
        val sql = """
            SELECT ($expression) AS group_name, COUNT(*) AS track_count,
                   MIN(COALESCE(NULLIF(album_artist, ''), NULLIF(artist, ''), 'Unknown artist')) AS artist_label
            FROM $table
            WHERE folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL
            GROUP BY group_name
            ORDER BY group_name COLLATE NOCASE
        """.trimIndent()
        return Query(sql, arrayOf(folder))
    }

    fun page(
        table: String,
        folder: String,
        category: String,
        groupName: String,
        afterTitle: String? = null,
        afterUri: String? = null,
        limit: Int = LibraryIndexStore.DEFAULT_PAGE_SIZE,
    ): Query? {
        val expression = categoryExpression(category) ?: return null
        val safeLimit = limit.coerceIn(1, LibraryIndexStore.MAX_PAGE_SIZE)
        val cursorTitle = afterTitle
        val cursorUri = afterUri
        val hasCursor = cursorTitle != null && cursorUri != null
        val cursorClause = if (hasCursor) {
            "AND (title COLLATE NOCASE > ? OR (title COLLATE NOCASE = ? AND uri > ?))"
        } else {
            ""
        }
        val args = buildList {
            add(folder)
            add(groupName)
            if (cursorTitle != null && cursorUri != null) {
                add(cursorTitle)
                add(cursorTitle)
                add(cursorUri)
            }
            add(safeLimit.toString())
        }.toTypedArray()
        val sql = "SELECT * FROM $table WHERE folder = ? AND cue_playlist IS NULL AND playlist_name IS NULL AND ($expression) = ? $cursorClause ORDER BY title COLLATE NOCASE, uri LIMIT ?"
        return Query(sql, args)
    }
}
