package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import java.io.File

internal object LyricsRepository {
    private val sidecarExtensions = listOf("lrc", "srt", "vtt", "ass", "ssa", "ttml", "sami", "smi", "txt")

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

    internal fun resolveSidecarName(expectedName: String, availableNames: List<String>): String? =
        availableNames.firstOrNull { it.equals(expectedName, ignoreCase = true) }
            // Read legacy files created by SAF providers that appended .txt to a lyric extension.
            ?: availableNames.firstOrNull { it.equals("$expectedName.txt", ignoreCase = true) }

    internal fun sidecarFormat(fileName: String): String {
        // DocumentFile names are normally decoded already, but tolerate percent-encoded
        // names without depending on android.net.Uri (which is unavailable in JVM tests).
        val encodedName = fileName.substringAfterLast('/')
        val name = runCatching {
            java.net.URLDecoder.decode(encodedName.replace("+", "%2B"), Charsets.UTF_8.name())
        }.getOrDefault(encodedName)
        val extension = name.substringAfterLast('.', "txt").lowercase()
        if (extension != "txt") return extension
        val previousExtension = name.substringBeforeLast('.', "").substringAfterLast('.', "").lowercase()
        return previousExtension.takeIf { it in sidecarExtensions && it != "txt" } ?: "txt"
    }

    internal fun decodeLyricsText(bytes: ByteArray): String {
        if (bytes.size >= 3 &&
            bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() && bytes[2] == 0xBF.toByte()
        ) return bytes.copyOfRange(3, bytes.size).toString(Charsets.UTF_8)

        if (bytes.size >= 2 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) {
            return bytes.copyOfRange(2, bytes.size).toString(Charsets.UTF_16LE)
        }
        if (bytes.size >= 2 && bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()) {
            return bytes.copyOfRange(2, bytes.size).toString(Charsets.UTF_16BE)
        }

        // ASS/SSA files are commonly saved by desktop subtitle editors as UTF-16
        // or as a legacy Windows code page rather than UTF-8.
        val sampleSize = minOf(bytes.size, 4096)
        var evenNuls = 0
        var oddNuls = 0
        for (index in 0 until sampleSize) {
            if (bytes[index] == 0.toByte()) {
                if (index % 2 == 0) evenNuls++ else oddNuls++
            }
        }
        if (oddNuls > sampleSize / 8 && evenNuls < oddNuls / 2) {
            return bytes.toString(Charsets.UTF_16LE)
        }
        if (evenNuls > sampleSize / 8 && oddNuls < evenNuls / 2) {
            return bytes.toString(Charsets.UTF_16BE)
        }

        val utf8 = bytes.toString(Charsets.UTF_8)
        return if ('\uFFFD' in utf8) {
            runCatching { bytes.toString(java.nio.charset.Charset.forName("windows-1252")) }
                .getOrDefault(utf8)
        } else {
            utf8
        }
    }

    private fun loadSidecar(
        context: Context,
        track: AudioTrackItem,
        extension: String,
        files: List<DocumentFile>
    ): List<LyricLine>? {
        val expectedName = "${audioStem(track)}.$extension"
        val sidecarName = resolveSidecarName(expectedName, files.mapNotNull { it.name })
        val sidecar = sidecarName?.let { name -> files.firstOrNull { it.name == name } }
        val uri = sidecar?.uri ?: (if (extension == "lrc") track.sidecarLyricsUri else null)
        if (uri == null) {
            if (extension == "ass" || extension == "ssa") {
                android.util.Log.i("FloweryLyrics", "LYRICS_SIDECAR_CHECK extension=$extension expected=$expectedName result=not_found")
            }
            return null
        }

        return try {
            val parsed = context.contentResolver.openInputStream(uri)?.use { input ->
                val bytes = input.use { LyricsInputLimits.readBounded(it) }
                val decoded = decodeLyricsText(bytes)
                LrcParser.parseDownloaded(decoded, extension).also { lines ->
                    if (extension == "ass" || extension == "ssa") {
                        android.util.Log.i(
                            "FloweryLyrics",
                            "LYRICS_SIDECAR_PARSE extension=$extension file=${sidecarName ?: expectedName} bytes=${bytes.size} decodedChars=${decoded.length} lines=${lines.size} firstTimeMs=${lines.firstOrNull()?.timeMs}"
                        )
                    }
                }
            }
            if (parsed == null && (extension == "ass" || extension == "ssa")) {
                android.util.Log.w("FloweryLyrics", "LYRICS_SIDECAR_OPEN extension=$extension file=${sidecarName ?: expectedName} result=input_stream_unavailable")
            }
            parsed?.takeIf { lines -> lines.isNotEmpty() }
        } catch (error: Exception) {
            if (extension == "ass" || extension == "ssa") {
                android.util.Log.e(
                    "FloweryLyrics",
                    "LYRICS_SIDECAR_ERROR extension=$extension file=${sidecarName ?: expectedName} error=${error.javaClass.simpleName} message=${error.message}",
                    error
                )
            }
            null
        }
    }

    private fun saveSidecar(context: Context, track: AudioTrackItem, extension: String, content: String) {
        val directory = trackDirectory(context, track)
            ?: throw IllegalStateException("Unable to locate the song folder in the selected library.")
        if (!directory.canWrite()) {
            throw SecurityException("Flowery does not have write access to the song folder. Re-add the library folder and grant write access.")
        }
        val name = "${audioStem(track)}.$extension"
        val files = directory.listFiles().filter { it.isFile }
        val legacyName = "$name.txt"
        val existing = files.firstOrNull { it.name.equals(name, ignoreCase = true) }
            ?: files.firstOrNull { it.name.equals(legacyName, ignoreCase = true) }
        val target = if (existing != null) {
            if (!existing.name.equals(name, ignoreCase = true)) existing.renameTo(name)
            existing
        } else {
            directory.createFile("application/octet-stream", name)
                ?: throw IllegalStateException("Unable to create $name in the song folder.")
        }
        context.contentResolver.openOutputStream(target.uri, "wt")?.bufferedWriter(Charsets.UTF_8)?.use {
            it.write(content)
            it.flush()
        } ?: throw IllegalStateException("The selected folder provider does not allow writing the .$extension lyrics file.")
    }

    fun save(context: Context, track: AudioTrackItem, extension: String, content: String): List<LyricLine> {
        require(extension.lowercase().removePrefix(".") in sidecarExtensions + "lyricsfile.yaml") {
            "Unsupported lyrics format"
        }
        val normalizedExtension = extension.lowercase().removePrefix(".")
        require(content.isNotBlank()) { "Downloaded lyrics are empty." }
        val parsed = runCatching { LrcParser.parseDownloaded(content, normalizedExtension) }
            .getOrElse { error ->
                throw IllegalArgumentException("Downloaded lyrics could not be parsed as .$normalizedExtension.", error)
            }
        require(parsed.isNotEmpty()) { "Downloaded lyrics contain no readable lyric lines." }
        saveSidecar(context, track, normalizedExtension, content)
        return parsed
    }

    fun load(context: Context, track: AudioTrackItem?): List<LyricLine>? {
        track ?: return null
        val privateLyricsDirectory = File(context.filesDir, "lyrics")
        val stableId = track.uri.toString().hashCode().toUInt().toString(16)

        val directoryStartedAt = System.nanoTime()
        val safDirectory = trackDirectory(context, track)
        val directoryElapsedMs = (System.nanoTime() - directoryStartedAt) / 1_000_000L
        val listingStartedAt = System.nanoTime()
        val files = runCatching { safDirectory?.listFiles()?.filter { it.isFile }.orEmpty() }
            .getOrDefault(emptyList())
        val listingElapsedMs = (System.nanoTime() - listingStartedAt) / 1_000_000L
        android.util.Log.i(
            "FloweryLyrics",
            "LYRICS_SIDECAR_INDEX directoryResolveMs=$directoryElapsedMs listFilesMs=$listingElapsedMs entries=${files.size}"
        )

        for (extension in sidecarExtensions) {
            val sidecarLyrics = loadSidecar(context, track, extension, files)
            if (!sidecarLyrics.isNullOrEmpty()) return sidecarLyrics
        }

        // Keep compatibility with downloads saved in app-private storage by older builds.
        val privateLyrics = listOf("lyricsfile.yaml", "txt", "lrc", "srt", "vtt", "ass", "ssa", "ttml", "sami", "smi")
            .asSequence()
            .map { extension -> extension to File(privateLyricsDirectory, "$stableId.$extension") }
            .firstOrNull { (_, file) -> file.isFile }
            ?.let { (extension, file) ->
                runCatching {
                    LrcParser.parseDownloaded(file.inputStream().use { LyricsInputLimits.readBounded(it) }.toString(Charsets.UTF_8), extension)
                }.getOrNull()
            }
        return privateLyrics?.takeIf { it.isNotEmpty() }
    }
}
