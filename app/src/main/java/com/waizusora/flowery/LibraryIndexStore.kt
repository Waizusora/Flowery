package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Local library index stored in app-private storage.
 *
 * Folder and track lists are served from this index after a scan. SAF is used
 * to build or refresh the index and to open documents for playback or tagging,
 * not to re-list folder contents on every UI navigation.
 */
internal class LibraryIndexStore(context: Context) {
    private val indexFile = File(context.filesDir, "library_index.json")
    private val legacyPreferences = context.getSharedPreferences("library", Context.MODE_PRIVATE)
    private val coverDirectory = File(context.filesDir, "cover_cache").also { it.mkdirs() }

    fun load(): List<AudioTrackItem> {
        val fromFile = readIndexFile()
        if (fromFile != null) return fromFile
        return migrateLegacyPreferences()
    }

    fun save(tracks: List<AudioTrackItem>) {
        val array = JSONArray()
        tracks.forEach { track -> array.put(track.toJson()) }
        val payload = JSONObject()
            .put("version", INDEX_VERSION)
            .put("savedAt", System.currentTimeMillis())
            .put("tracks", array)
        val temporary = File(indexFile.absolutePath + ".tmp")
        temporary.writeText(payload.toString())
        if (!temporary.renameTo(indexFile)) {
            temporary.copyTo(indexFile, overwrite = true)
            temporary.delete()
        }
        legacyPreferences.edit()
            .putLong("last_scan_time", System.currentTimeMillis())
            .remove("scanned_tracks")
            .apply()
    }

    fun coverFileFor(track: AudioTrackItem): File {
        val key = stableKey(track).hashCode().toUInt().toString(16)
        return File(coverDirectory, "$key.jpg")
    }

    private fun readIndexFile(): List<AudioTrackItem>? {
        if (!indexFile.isFile) return null
        return runCatching {
            val root = JSONObject(indexFile.readText())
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
        val restored = runCatching {
            val array = JSONArray(stored)
            buildList(array.length()) {
                for (index in 0 until array.length()) {
                    add(array.getJSONObject(index).toAudioTrackItem())
                }
            }
        }.getOrDefault(emptyList())
        if (restored.isNotEmpty()) {
            save(restored)
        }
        return restored
    }

    companion object {
        const val INDEX_VERSION = 2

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

private fun AudioTrackItem.toJson(): JSONObject = JSONObject().apply {
    put("uri", uri.toString())
    put("title", title)
    put("artist", artist)
    put("album", album)
    put("folder", folder)
    put("mimeType", mimeType ?: JSONObject.NULL)
    put("lyricsUri", sidecarLyricsUri?.toString() ?: JSONObject.NULL)
    put("cueStartMs", cueStartMs ?: JSONObject.NULL)
    put("cueEndMs", cueEndMs ?: JSONObject.NULL)
    put("cuePlaylist", cuePlaylist ?: JSONObject.NULL)
    put("playlistName", playlistName ?: JSONObject.NULL)
    put("playlistOrder", playlistOrder ?: JSONObject.NULL)
    put("durationMs", durationMs ?: JSONObject.NULL)
    put("sizeBytes", sizeBytes ?: JSONObject.NULL)
    put("lastModifiedMs", lastModifiedMs ?: JSONObject.NULL)
    put("coverCachePath", coverCachePath ?: JSONObject.NULL)
}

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
    album = optString("album"),
    durationMs = nullableLong("durationMs"),
    sizeBytes = nullableLong("sizeBytes"),
    lastModifiedMs = nullableLong("lastModifiedMs"),
    coverCachePath = optString("coverCachePath").takeIf { it.isNotBlank() && it != "null" },
)

private fun JSONObject.nullableLong(key: String): Long? =
    if (!has(key) || isNull(key)) null else optLong(key)

private fun JSONObject.nullableInt(key: String): Int? =
    if (!has(key) || isNull(key)) null else optInt(key)
