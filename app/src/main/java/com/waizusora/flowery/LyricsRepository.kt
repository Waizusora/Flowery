package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import java.io.File

internal object LyricsRepository {
    private fun privateFileFor(context: Context, track: AudioTrackItem, extension: String): File {
        val directory = File(context.filesDir, "lyrics").apply { mkdirs() }
        val stableId = track.uri.toString().hashCode().toUInt().toString(16)
        return File(directory, "$stableId.$extension")
    }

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

    private fun loadSidecar(context: Context, track: AudioTrackItem): List<LyricLine>? {
        val expectedName = "${audioStem(track)}.lrc"
        val directory = trackDirectory(context, track)
        val sidecar = directory?.listFiles()?.firstOrNull {
            it.isFile && it.name.equals(expectedName, ignoreCase = true)
        }
        val uri = sidecar?.uri ?: track.sidecarLyricsUri ?: return null
        return runCatching {
            context.contentResolver.openInputStream(uri)?.bufferedReader(Charsets.UTF_8)?.use {
                LrcParser.parse(it.readText())
            }?.takeIf { lines -> lines.isNotEmpty() }
        }.getOrNull()
    }

    private fun saveSidecar(context: Context, track: AudioTrackItem, content: String) {
        val directory = trackDirectory(context, track)
            ?: throw IllegalStateException("Unable to locate the song folder in the selected library.")
        if (!directory.canWrite()) {
            throw SecurityException("Flowery does not have write access to the song folder. Re-add the library folder and grant write access.")
        }
        val name = "${audioStem(track)}.lrc"
        val existing = directory.listFiles().firstOrNull {
            it.isFile && it.name.equals(name, ignoreCase = true)
        }
        val target = existing ?: directory.createFile("application/octet-stream", name)
            ?: throw IllegalStateException("Unable to create $name in the song folder.")
        context.contentResolver.openOutputStream(target.uri, "wt")?.bufferedWriter(Charsets.UTF_8)?.use {
            it.write(content)
            it.flush()
        } ?: throw IllegalStateException("The selected folder provider does not allow writing the LRC file.")
    }

    fun save(context: Context, track: AudioTrackItem, extension: String, content: String): List<LyricLine> {
        require(extension in setOf("lrc", "txt", "lyricsfile.yaml")) { "Unsupported lyrics format" }
        require(content.isNotBlank()) { "Downloaded lyrics are empty." }
        val parsed = runCatching { LrcParser.parseDownloaded(content, extension) }
            .getOrElse { error ->
                throw IllegalArgumentException("Downloaded lyrics could not be parsed as .$extension.", error)
            }
        require(parsed.isNotEmpty()) { "Downloaded lyrics contain no readable lyric lines." }
        if (extension == "lrc") {
            saveSidecar(context, track, content)
        } else {
            privateFileFor(context, track, extension).writeText(content, Charsets.UTF_8)
        }
        return parsed
    }

    fun load(context: Context, track: AudioTrackItem?): List<LyricLine>? {
        track ?: return null
        val directory = File(context.filesDir, "lyrics")
        val stableId = track.uri.toString().hashCode().toUInt().toString(16)
        val privateLyrics = listOf("lyricsfile.yaml", "txt")
            .asSequence()
            .map { extension -> extension to File(directory, "$stableId.$extension") }
            .firstOrNull { (_, file) -> file.isFile }
            ?.let { (extension, file) ->
                runCatching {
                    LrcParser.parseDownloaded(file.readText(Charsets.UTF_8), extension)
                }.getOrNull()
            }
        val sidecar = loadSidecar(context, track)
        if (!privateLyrics.isNullOrEmpty()) return privateLyrics
        if (!sidecar.isNullOrEmpty()) return sidecar

        // Preserve LRC files downloaded by versions that stored every format privately.
        val legacyLrc = File(directory, "$stableId.lrc")
        return runCatching {
            if (legacyLrc.isFile) LrcParser.parse(legacyLrc.readText(Charsets.UTF_8)) else null
        }.getOrNull()?.takeIf { it.isNotEmpty() }
    }
}
