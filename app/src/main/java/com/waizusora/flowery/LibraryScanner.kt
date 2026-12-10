package com.waizusora.flowery

import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import org.json.JSONArray
import org.json.JSONObject

/**
 * Indexed audio track from the library catalog.
 *
 * [title] and [artist] are filled from embedded tags when available (lossy and
 * lossless). When tags are missing, [title] falls back to the file stem and
 * [artist] is empty so the UI can show a neutral placeholder.
 */
data class AudioTrackItem(
    val uri: Uri,
    val title: String,
    val folder: String,
    val mimeType: String?,
    val sidecarLyricsUri: Uri? = null,
    val cueStartMs: Long? = null,
    val cueEndMs: Long? = null,
    val cuePlaylist: String? = null,
    val playlistName: String? = null,
    val playlistOrder: Int? = null,
    val artist: String = "",
    val album: String = "",
    val durationMs: Long? = null,
    val sizeBytes: Long? = null,
    val lastModifiedMs: Long? = null,
    val coverCachePath: String? = null,
    val albumArtist: String = "",
    val genre: String = "",
    val metadataVersion: Int = 0,
)

/** SAF adapter. Rust owns catalog policy; Kotlin enumerates documents and maps results. */
class LibraryScanner(private val context: Context) {
    companion object {
        const val METADATA_VERSION = 1
    }
    fun scan(
        roots: List<LibraryFolder>,
        previousIndex: List<AudioTrackItem> = emptyList(),
    ): List<AudioTrackItem> {
        val previousByKey = previousIndex.associateBy { LibraryIndexStore.stableKey(it) }
        val documentStats = HashMap<String, Pair<Long?, Long?>>()
        val snapshot = JSONArray()
        roots.filter { it.enabled }.forEach { root ->
            val rootUri = Uri.parse(root.uri)
            val hasReadGrant = context.contentResolver.persistedUriPermissions.any {
                it.uri == rootUri && it.isReadPermission
            }
            if (!hasReadGrant) {
                throw SecurityException("Missing persisted read access for folder ${root.name}; select the folder again")
            }
            val document = DocumentFile.fromTreeUri(context, rootUri)
                ?: throw IllegalStateException("Unable to open selected folder: ${root.name}")
            if (!document.exists() || !document.canRead()) {
                throw SecurityException("Selected folder is no longer readable: ${root.name}")
            }
            val entries = JSONArray()
            collect(document, "", entries, documentStats)
            snapshot.put(JSONObject().put("name", root.name).put("entries", entries))
        }
        val tracks = JSONObject(
            NativeAudio.nativeBuildLibraryCatalog(JSONObject().put("roots", snapshot).toString())
        ).getJSONArray("tracks")
        return buildList(tracks.length()) {
            for (index in 0 until tracks.length()) {
                val item = tracks.getJSONObject(index)
                val uri = Uri.parse(item.getString("uri"))
                val catalogTitle = item.getString("title")
                val isVirtual = !item.isNull("cuePlaylist") || !item.isNull("playlistName")
                val sizeBytes = documentStats[uri.toString()]?.first
                val lastModifiedMs = documentStats[uri.toString()]?.second
                val candidate = AudioTrackItem(
                    uri = uri,
                    title = catalogTitle,
                    folder = item.getString("folder"),
                    mimeType = if (item.isNull("mimeType")) null else item.optString("mimeType"),
                    sidecarLyricsUri = if (item.isNull("sidecarLyricsUri")) null else Uri.parse(item.getString("sidecarLyricsUri")),
                    cueStartMs = item.nullableLong("cueStartMs"),
                    cueEndMs = item.nullableLong("cueEndMs"),
                    cuePlaylist = if (item.isNull("cuePlaylist")) null else item.getString("cuePlaylist"),
                    playlistName = if (item.isNull("playlistName")) null else item.getString("playlistName"),
                    playlistOrder = item.nullableInt("playlistOrder"),
                    sizeBytes = sizeBytes,
                    lastModifiedMs = lastModifiedMs,
                )
                val previous = previousByKey[LibraryIndexStore.stableKey(candidate)]
                val unchanged = previous != null &&
                    previous.sizeBytes == sizeBytes &&
                    previous.lastModifiedMs == lastModifiedMs &&
                    previous.title.isNotBlank() &&
                    previous.metadataVersion >= METADATA_VERSION
                val track = if (isVirtual) {
                    candidate.copy(
                        title = catalogTitle,
                        artist = previous?.artist.orEmpty(),
                        album = previous?.album.orEmpty(),
                        albumArtist = previous?.albumArtist.orEmpty(),
                        genre = previous?.genre.orEmpty(),
                        metadataVersion = METADATA_VERSION,
                        durationMs = previous?.durationMs,
                        coverCachePath = previous?.coverCachePath,
                    )
                } else if (unchanged && previous != null) {
                    previous.copy(
                        folder = candidate.folder,
                        mimeType = candidate.mimeType,
                        sidecarLyricsUri = candidate.sidecarLyricsUri,
                        sizeBytes = sizeBytes,
                        lastModifiedMs = lastModifiedMs,
                    )
                } else {
                    val metadata = readDisplayMetadata(uri, catalogTitle)
                    candidate.copy(
                        title = metadata.title,
                        artist = metadata.artist,
                        album = metadata.album,
                        albumArtist = metadata.albumArtist,
                        genre = metadata.genre,
                        metadataVersion = METADATA_VERSION,
                        durationMs = metadata.durationMs,
                        coverCachePath = previous?.coverCachePath,
                    )
                }
                add(track)
            }
        }
    }

    /**
     * Reads title and artist from the audio document for list display.
     * Uses MediaMetadataRetriever so both lossy and lossless containers are
     * covered without staging a full Lofty temp file. Falls back to the
     * catalog file-stem title when tags are absent.
     */
    private data class DisplayMetadata(
        val title: String,
        val artist: String,
        val album: String,
        val albumArtist: String,
        val genre: String,
        val durationMs: Long?,
    )

    private fun readDisplayMetadata(uri: Uri, fallbackTitle: String): DisplayMetadata {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(context, uri)
            val taggedTitle = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE)
                ?.trim()
                .orEmpty()
            val taggedArtist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)
                ?.trim()
                .orEmpty()
            val taggedAlbum = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)
                ?.trim()
                .orEmpty()
            val taggedAlbumArtist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST)
                ?.trim()
                .orEmpty()
            val taggedGenre = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_GENRE)
                ?.trim()
                .orEmpty()
            val durationMs = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
                ?.toLongOrNull()
                ?.takeIf { it > 0L }
            DisplayMetadata(
                title = taggedTitle.ifBlank { fallbackTitle },
                artist = taggedArtist,
                album = taggedAlbum,
                albumArtist = taggedAlbumArtist,
                genre = taggedGenre,
                durationMs = durationMs,
            )
        } catch (_: Exception) {
            DisplayMetadata(fallbackTitle, "", "", "", "", null)
        } finally {
            runCatching { retriever.release() }
        }
    }

    private fun collect(
        directory: DocumentFile,
        parentPath: String,
        output: JSONArray,
        documentStats: MutableMap<String, Pair<Long?, Long?>>,
    ) {
        val children = runCatching { directory.listFiles().toList() }.getOrDefault(emptyList())
        children.forEach { child ->
            val name = child.name ?: return@forEach
            val path = if (parentPath.isEmpty()) name else "$parentPath/$name"
            if (child.isFile) {
                val size = child.length().takeIf { it >= 0L }
                val modified = child.lastModified().takeIf { it > 0L }
                documentStats[child.uri.toString()] = size to modified
            }
            val entry = JSONObject()
                .put("path", path)
                .put("name", name)
                .put("uri", child.uri.toString())
                .put("mimeType", child.type ?: JSONObject.NULL)
                .put("directory", child.isDirectory)
                .put("text", JSONObject.NULL)
            if (child.isFile && isPlaylistText(name)) {
                val encoding = if (name.endsWith(".m3u8", ignoreCase = true)) "UTF-8"
                else context.getSharedPreferences("flowery_preferences", Context.MODE_PRIVATE)
                    .getString("library_text_encoding", "UTF-8") ?: "UTF-8"
                runCatching {
                    context.contentResolver.openInputStream(child.uri)?.use {
                        LibraryTextEncoding.decode(it.readBytes(), encoding)
                    }
                }.getOrNull()?.let { entry.put("text", it) }
            }
            output.put(entry)
            if (child.isDirectory) collect(child, path, output, documentStats)
        }
    }

    private fun isPlaylistText(name: String): Boolean =
        name.substringAfterLast('.', "").lowercase() in setOf("cue", "m3u", "m3u8", "pls")

    private fun JSONObject.nullableLong(key: String): Long? =
        if (isNull(key)) null else optLong(key)

    private fun JSONObject.nullableInt(key: String): Int? =
        if (isNull(key)) null else optInt(key)
}
