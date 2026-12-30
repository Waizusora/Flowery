package com.waizusora.flowery

import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.util.Log
import androidx.documentfile.provider.DocumentFile
import org.json.JSONArray
import org.json.JSONObject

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

internal data class WavpackCorrectionFile(val uri: Uri, val folder: String, val basename: String)

internal data class LibraryScanResult(
    val tracks: List<AudioTrackItem>,
    val lyricsUpdates: Map<String, TrackLyricsUpdate>,
    val wavpackCorrections: List<WavpackCorrectionFile>,
)

/** SAF adapter. Rust owns catalog policy; Kotlin enumerates documents and maps results. */
internal class LibraryScanner(private val context: Context) {
    companion object { const val METADATA_VERSION = 2 }

    fun scan(
        roots: List<LibraryFolder>,
        previousIndex: List<AudioTrackItem> = emptyList(),
        previousLyrics: Map<String, List<TrackLyricsMetadata>> = emptyMap(),
    ): LibraryScanResult {
        val previousByKey = previousIndex.associateBy { LibraryIndexStore.stableKey(it) }
        val documentStats = HashMap<String, Pair<Long?, Long?>>()
        val wavpackCorrections = mutableListOf<WavpackCorrectionFile>()
        val snapshot = JSONArray()
        roots.filter { it.enabled }.forEach { root ->
            val rootUri = Uri.parse(root.uri)
            val hasReadGrant = context.contentResolver.persistedUriPermissions.any {
                it.uri == rootUri && it.isReadPermission
            }
            if (!hasReadGrant) throw SecurityException(
                "Missing persisted read access for folder ${root.name}; select the folder again"
            )
            val document = DocumentFile.fromTreeUri(context, rootUri)
                ?: throw IllegalStateException("Unable to open selected folder: ${root.name}")
            if (!document.exists() || !document.canRead()) {
                throw SecurityException("Selected folder is no longer readable: ${root.name}")
            }
            val entries = JSONArray()
            collect(document, "", entries, documentStats, wavpackCorrections, root.name)
            snapshot.put(JSONObject().put("name", root.name).put("entries", entries))
        }

        val catalog = JSONObject(
            NativeAudio.nativeBuildLibraryCatalog(JSONObject().put("roots", snapshot).toString())
        ).getJSONArray("tracks")
        val lyricsUpdates = linkedMapOf<String, TrackLyricsUpdate>()
        val embeddedByUri = HashMap<String, TrackLyricsRecord?>()
        val sidecarByUri = HashMap<String, TrackLyricsRecord?>()
        val displayMetadataByUri = HashMap<String, DisplayMetadata>()
        val scannedTracks = buildList(catalog.length()) {
            for (index in 0 until catalog.length()) {
                val item = catalog.getJSONObject(index)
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
                    artist = if (item.isNull("artist")) "" else item.optString("artist").takeIf { it.isNotBlank() }.orEmpty(),
                    sizeBytes = sizeBytes,
                    lastModifiedMs = lastModifiedMs,
                )
                val key = LibraryIndexStore.stableKey(candidate)
                val previous = previousByKey[key]
                val unchanged = previous != null &&
                    previous.sizeBytes == sizeBytes &&
                    previous.lastModifiedMs == lastModifiedMs &&
                    previous.title.isNotBlank() &&
                    previous.metadataVersion >= METADATA_VERSION
                val track = if (isVirtual) {
                    val sourceMetadata = displayMetadataByUri.getOrPut(uri.toString()) {
                        readDisplayMetadata(uri, catalogTitle)
                    }
                    candidate.copy(
                        // CUE track titles are authoritative. For M3U/M3U8/PLS,
                        // audio tags take priority and catalogTitle is the playlist fallback.
                        title = if (candidate.playlistName != null) sourceMetadata.title else catalogTitle,
                        artist = candidate.artist.ifBlank {
                            sourceMetadata.artist.ifBlank { previous?.artist?.takeIf { it.isNotBlank() }.orEmpty() }
                        },
                        album = previous?.album?.takeIf { it.isNotBlank() } ?: sourceMetadata.album,
                        albumArtist = previous?.albumArtist?.takeIf { it.isNotBlank() } ?: sourceMetadata.albumArtist,
                        genre = previous?.genre?.takeIf { it.isNotBlank() } ?: sourceMetadata.genre,
                        metadataVersion = METADATA_VERSION,
                        durationMs = previous?.durationMs ?: sourceMetadata.durationMs,
                        coverCachePath = previous?.coverCachePath,
                    )
                } else if (unchanged) {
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

                val priorSources = previousLyrics[key].orEmpty()
                val sourcesToReplace = linkedSetOf<String>()
                val recordsToWrite = mutableListOf<TrackLyricsRecord>()
                val previousEmbedded = priorSources.firstOrNull {
                    it.source == TrackLyricsRecord.SOURCE_EMBEDDED
                }
                val embeddedUnchanged = previousEmbedded?.matches(
                    uri.toString(), lastModifiedMs, sizeBytes,
                ) == true
                if (!embeddedUnchanged) {
                    val embedded = embeddedByUri.getOrPut(uri.toString()) {
                        readEmbeddedLyrics(uri, sizeBytes, lastModifiedMs)
                    }
                    if (embedded != null) {
                        sourcesToReplace += TrackLyricsRecord.SOURCE_EMBEDDED
                        recordsToWrite += embedded
                    } else if (previousEmbedded != null && (
                            previousEmbedded.differsFromKnown(uri.toString(), lastModifiedMs, sizeBytes)
                            )) {
                        // The audio source is observably different; do not keep lyrics
                        // extracted from its previous contents when re-extraction fails.
                        sourcesToReplace += TrackLyricsRecord.SOURCE_EMBEDDED
                    }
                }

                val sidecarUri = candidate.sidecarLyricsUri
                val previousSidecar = priorSources.firstOrNull {
                    it.source == TrackLyricsRecord.SOURCE_SIDECAR
                }
                if (sidecarUri == null) {
                    if (previousSidecar != null) sourcesToReplace += TrackLyricsRecord.SOURCE_SIDECAR
                } else {
                    val uriText = sidecarUri.toString()
                    val sidecarStats = documentStats[uriText]
                    val modified = sidecarStats?.second
                    val sidecarSize = sidecarStats?.first
                    val unchangedSidecar = previousSidecar?.matches(
                        uriText, modified, sidecarSize,
                    ) == true
                    if (!unchangedSidecar) {
                        val sidecar = sidecarByUri.getOrPut(uriText) {
                            readSidecarLyrics(sidecarUri, modified, sidecarSize)
                        }
                        if (sidecar != null) {
                            sourcesToReplace += TrackLyricsRecord.SOURCE_SIDECAR
                            recordsToWrite += sidecar
                        } else if (previousSidecar != null && (
                                previousSidecar.differsFromKnown(uriText, modified, sidecarSize)
                                )) {
                            // A changed source that cannot be read must invalidate
                            // its old record; unchanged/unverifiable sources are preserved.
                            sourcesToReplace += TrackLyricsRecord.SOURCE_SIDECAR
                        }
                    }
                }
                if (sourcesToReplace.isNotEmpty()) {
                    lyricsUpdates[key] = TrackLyricsUpdate(sourcesToReplace, recordsToWrite)
                }
                add(track)
            }
        }
        Log.i("FloweryWavPack", "SCAN_COMPLETE tracks=${scannedTracks.size} correctionFiles=${wavpackCorrections.size}")
        wavpackCorrections.forEach { correction ->
            Log.d("FloweryWavPack", "SCAN_CORRECTION folder=${correction.folder} basename=${correction.basename} uri=${correction.uri}")
        }
        return LibraryScanResult(scannedTracks, lyricsUpdates, wavpackCorrections)
    }

    private data class DisplayMetadata(
        val title: String, val artist: String, val album: String,
        val albumArtist: String, val genre: String, val durationMs: Long?,
    )

    private fun readDisplayMetadata(uri: Uri, fallbackTitle: String): DisplayMetadata {
        // Keep the library scanner on the same Lofty metadata path used by
        // Audio File Information and Tag Editor. Android's retriever does not
        // consistently expose tags for AAC, APE, AIFF, WAV, DSF, and DFF.
        val extension = Uri.decode(uri.lastPathSegment.orEmpty())
            .substringAfterLast('.', "").lowercase()
        val loftyMetadata = runCatching {
            context.contentResolver.openFileDescriptor(uri, "r")?.use { descriptor ->
                JSONObject(
                    NativeAudio.nativeReadTagsFromFd(
                        descriptor.fd, extension, context.cacheDir.absolutePath
                    )
                )
            }
        }.getOrNull()

        // Retain Android's retriever as a fallback for metadata not exposed by
        // Lofty for a particular file/provider. Lofty values always take priority.
        val retrieverMetadata = runCatching {
            val retriever = MediaMetadataRetriever()
            try {
                retriever.setDataSource(context, uri)
                DisplayMetadata(
                    retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE)?.trim().orEmpty(),
                    retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)?.trim().orEmpty(),
                    retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)?.trim().orEmpty(),
                    retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST)?.trim().orEmpty(),
                    retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_GENRE)?.trim().orEmpty(),
                    retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
                        ?.toLongOrNull()?.takeIf { it > 0L },
                )
            } finally {
                retriever.release()
            }
        }.getOrNull()

        val lofty = loftyMetadata
        val fallback = retrieverMetadata
        return DisplayMetadata(
            title = lofty?.optString("title").orEmpty().ifBlank {
                fallback?.title?.ifBlank { fallbackTitle } ?: fallbackTitle
            },
            artist = lofty?.optString("artist").orEmpty().ifBlank { fallback?.artist.orEmpty() },
            album = lofty?.optString("album").orEmpty().ifBlank { fallback?.album.orEmpty() },
            albumArtist = lofty?.optString("albumArtist").orEmpty().ifBlank { fallback?.albumArtist.orEmpty() },
            genre = lofty?.optString("genre").orEmpty().ifBlank { fallback?.genre.orEmpty() },
            durationMs = lofty?.optLong("durationMs")?.takeIf { it > 0L } ?: fallback?.durationMs,
        )
    }

    private fun readEmbeddedLyrics(uri: Uri, sizeBytes: Long?, lastModifiedMs: Long?): TrackLyricsRecord? = runCatching {
        val extension = Uri.decode(uri.lastPathSegment.orEmpty()).substringAfterLast('.', "").lowercase()
        val content = context.contentResolver.openFileDescriptor(uri, "r")?.use { descriptor ->
            NativeAudio.nativeReadEmbeddedLyricsFromFd(descriptor.fd, extension, context.cacheDir.absolutePath)
        }.orEmpty()
        if (content.toByteArray(Charsets.UTF_8).size > LyricsInputLimits.MAX_LYRICS_BYTES) {
            return@runCatching null
        }
        // Persist an empty sentinel so files without embedded lyrics are not
        // re-opened by Lofty on every subsequent library scan.
        val synchronized = content.isNotBlank() &&
            runCatching { LrcParser.parse(content).isNotEmpty() }.getOrDefault(false)
        TrackLyricsRecord.create(
            TrackLyricsRecord.SOURCE_EMBEDDED,
            if (synchronized) "lrc" else "text",
            content,
            synchronized,
            sourceUri = uri.toString(),
            lastModifiedMs = lastModifiedMs,
            sourceSizeBytes = sizeBytes,
        )
    }.getOrNull()

    private fun readSidecarLyrics(uri: Uri, lastModifiedMs: Long?, sizeBytes: Long?): TrackLyricsRecord? = runCatching {
        val extension = LyricsRepository.sidecarFormat(uri.lastPathSegment.orEmpty())
        val bytes = context.contentResolver.openInputStream(uri)?.use { LyricsInputLimits.readBounded(it) }
            ?: return@runCatching null
        val content = LyricsRepository.decodeLyricsText(bytes)
        if (content.isBlank()) return@runCatching null
        val parsed = LrcParser.parseDownloaded(content, extension)
        if (parsed.isEmpty()) return@runCatching null
        TrackLyricsRecord.create(
            TrackLyricsRecord.SOURCE_SIDECAR, extension, content, extension != "txt",
            sourceUri = uri.toString(), lastModifiedMs = lastModifiedMs,
            sourceSizeBytes = sizeBytes,
        )
    }.getOrNull()

    private fun collect(
        directory: DocumentFile,
        parentPath: String,
        output: JSONArray,
        documentStats: MutableMap<String, Pair<Long?, Long?>>,
        wavpackCorrections: MutableList<WavpackCorrectionFile>,
        rootFolder: String,
    ) {
        val children = runCatching { directory.listFiles() }.getOrElse { emptyArray() }
        children.forEach { child ->
            val name = child.name ?: return@forEach
            val path = if (parentPath.isEmpty()) name else "$parentPath/$name"
            if (child.isFile) {
                documentStats[child.uri.toString()] =
                    child.length().takeIf { it >= 0L } to child.lastModified().takeIf { it > 0L }
                if (name.substringAfterLast('.', "").equals("wvc", ignoreCase = true)) {
                    val basename = name.substringBeforeLast('.', name).trim()
                    if (basename.isNotEmpty()) wavpackCorrections += WavpackCorrectionFile(
                        child.uri,
                        if (path.contains('/')) "$rootFolder/${path.substringBeforeLast('/')}" else rootFolder,
                        basename,
                    )
                }
            }
            val entry = JSONObject()
                .put("path", path).put("name", name).put("uri", child.uri.toString())
                .put("mimeType", child.type ?: JSONObject.NULL)
                .put("directory", child.isDirectory).put("text", JSONObject.NULL)
            if (child.isFile && isPlaylistText(name)) {
                val encoding = if (name.endsWith(".m3u8", ignoreCase = true)) "UTF-8"
                else context.getSharedPreferences("flowery_preferences", Context.MODE_PRIVATE)
                    .getString("library_text_encoding", "UTF-8") ?: "UTF-8"
                runCatching {
                    context.contentResolver.openInputStream(child.uri)?.use {
                        LibraryTextEncoding.decode(LibraryTextInputLimits.readBounded(it), encoding)
                    }
                }.getOrNull()?.let { entry.put("text", it) }
            }
            output.put(entry)
            if (child.isDirectory) collect(child, path, output, documentStats, wavpackCorrections, rootFolder)
        }
    }

    private fun isPlaylistText(name: String): Boolean =
        name.substringAfterLast('.', "").lowercase() in setOf("cue", "m3u", "m3u8", "pls")

    private fun JSONObject.nullableLong(key: String): Long? = if (isNull(key)) null else optLong(key)
    private fun JSONObject.nullableInt(key: String): Int? = if (isNull(key)) null else optInt(key)
}
