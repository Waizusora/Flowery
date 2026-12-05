package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import java.io.File

internal object LyricsRepository {
    private fun audioStem(track: AudioTrackItem): String {
        val name = Uri.decode(track.uri.lastPathSegment.orEmpty()).substringAfterLast('/')
        return name.substringBeforeLast('.', name)
    }

    private fun trackDirectory(context: Context, track: AudioTrackItem): DocumentFile? {
        val stored = context.getSharedPreferences("library", Context.MODE_PRIVATE)
            .getStringSet("folders", emptySet()).orEmpty()
        val roots = stored.mapNotNull { entry ->
            val parts = entry.split("|", limit = 3)
            if (parts.size == 3 && parts[2].toBoolean()) Triple(parts[0], parts[1], Uri.parse(parts[0])) else null
        }
        val root = roots.firstOrNull { (_, name, _) ->
            track.folder == name || track.folder.startsWith("$name/")
        } ?: return null
        var directory = DocumentFile.fromTreeUri(context, root.third) ?: return null
        val relative = track.folder.removePrefix(root.second).trim('/')
        if (relative.isNotBlank()) {
            relative.split('/').forEach { segment ->
                directory = directory.findFile(segment)?.takeIf { it.isDirectory } ?: return null
            }
        }
        return directory
    }

    private fun loadSidecar(context: Context, track: AudioTrackItem, extension: String): List<LyricLine>? {
        val expectedName = "${audioStem(track)}.$extension"
        val directory = trackDirectory(context, track)
        val files = directory?.listFiles().orEmpty().filter { it.isFile }
        val sidecar = files.firstOrNull { it.name.equals(expectedName, ignoreCase = true) }
            // Read legacy files created by SAF providers that appended .txt to .lrc.
            ?: files.firstOrNull { it.name.equals("$expectedName.txt", ignoreCase = true) }
        val uri = sidecar?.uri ?: (if (extension == "lrc") track.sidecarLyricsUri else null) ?: return null
        return runCatching {
            context.contentResolver.openInputStream(uri)?.bufferedReader(Charsets.UTF_8)?.use {
                LrcParser.parseDownloaded(it.readText(), extension)
            }?.takeIf { lines -> lines.isNotEmpty() }
        }.getOrNull()
    }

    private fun saveSidecar(context: Context, track: AudioTrackItem, extension: String, content: String) {
        val directory = trackDirectory(context, track)
            ?: throw IllegalStateException("Unable to locate the song folder in the selected library.")
        if (!directory.canWrite()) {
            throw SecurityException("Flowery does not have write access to the song folder. Re-add the library folder and grant write access.")
        }
        val name = "${audioStem(track)}.$extension"
        val files = directory.listFiles().filter { it.isFile }
        val legacyName = if (extension == "lrc") "$name.txt" else "$name.txt"
        val existing = files.firstOrNull { it.name.equals(name, ignoreCase = true) }
            ?: files.firstOrNull { it.name.equals(legacyName, ignoreCase = true) }
        val target = if (existing != null) {
            // Older builds used text/plain for .lrc creation; some SAF providers appended
            // an unwanted .txt suffix. Rename that sidecar when the provider permits it.
            if (!existing.name.equals(name, ignoreCase = true)) existing.renameTo(name)
            existing
        } else {
            // A generic binary MIME type prevents SAF providers from silently appending .txt.
            directory.createFile("application/octet-stream", name)
                ?: throw IllegalStateException("Unable to create $name in the song folder.")
        }
        context.contentResolver.openOutputStream(target.uri, "wt")?.bufferedWriter(Charsets.UTF_8)?.use {
            it.write(content)
            it.flush()
        } ?: throw IllegalStateException("The selected folder provider does not allow writing the .$extension lyrics file.")
    }

    fun save(context: Context, track: AudioTrackItem, extension: String, content: String): List<LyricLine> {
        require(extension in setOf("lrc", "txt", "lyricsfile.yaml")) { "Unsupported lyrics format" }
        require(content.isNotBlank()) { "Downloaded lyrics are empty." }
        val parsed = runCatching { LrcParser.parseDownloaded(content, extension) }
            .getOrElse { error ->
                throw IllegalArgumentException("Downloaded lyrics could not be parsed as .$extension.", error)
            }
        require(parsed.isNotEmpty()) { "Downloaded lyrics contain no readable lyric lines." }
        saveSidecar(context, track, extension, content)
        return parsed
    }

    fun load(context: Context, track: AudioTrackItem?): List<LyricLine>? {
        track ?: return null
        val directory = File(context.filesDir, "lyrics")
        val stableId = track.uri.toString().hashCode().toUInt().toString(16)
        val lrcSidecar = loadSidecar(context, track, "lrc")
        if (!lrcSidecar.isNullOrEmpty()) return lrcSidecar
        val textSidecar = loadSidecar(context, track, "txt")
        if (!textSidecar.isNullOrEmpty()) return textSidecar

        // Keep compatibility with downloads saved in app-private storage by older builds.
        val privateLyrics = listOf("lyricsfile.yaml", "txt")
            .asSequence()
            .map { extension -> extension to File(directory, "$stableId.$extension") }
            .firstOrNull { (_, file) -> file.isFile }
            ?.let { (extension, file) ->
                runCatching {
                    LrcParser.parseDownloaded(file.readText(Charsets.UTF_8), extension)
                }.getOrNull()
            }
        if (!privateLyrics.isNullOrEmpty()) return privateLyrics

        // Preserve LRC files downloaded by versions that stored every format privately.
        val legacyLrc = File(directory, "$stableId.lrc")
        return runCatching {
            if (legacyLrc.isFile) LrcParser.parseDownloaded(legacyLrc.readText(Charsets.UTF_8), "lrc") else null
        }.getOrNull()?.takeIf { it.isNotEmpty() }
    }
}
