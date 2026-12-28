package com.waizusora.flowery

import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration

import androidx.compose.ui.res.stringResource

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

private data class LyricsSearchHit(
    val id: Long,
    val title: String,
    val artist: String,
    val album: String,
    val hasPlain: Boolean,
    val hasSynced: Boolean,
    val hasWordSync: Boolean
)

private val enhancedWordMarker = Regex("""<\d{1,3}:\d{2}\.\d{1,3}>""")
private val lyricsFileLinesMarker = Regex("""(?m)^lines:\s*$""")

private fun hasEnhancedWordMarkers(content: String): Boolean =
    enhancedWordMarker.containsMatchIn(content)

private fun formatLrcTime(timeMs: Long): String {
    val safe = timeMs.coerceAtLeast(0L)
    val minutes = safe / 60_000L
    val seconds = (safe % 60_000L) / 1_000L
    val millis = safe % 1_000L
    return "%02d:%02d.%03d".format(java.util.Locale.ROOT, minutes, seconds, millis)
}

private fun renderLrc(lines: List<LyricLine>, enhanced: Boolean): String =
    lines.joinToString("\n") { line ->
        buildString {
            append('[').append(formatLrcTime(line.timeMs)).append(']')
            if (enhanced && line.words.isNotEmpty()) {
                line.words.forEach { word ->
                    append('<').append(formatLrcTime(word.timeMs)).append('>').append(word.text)
                }
            } else {
                append(line.text)
            }
        }
    }

private fun lyricsFileLines(record: JSONObject): List<LyricLine> {
    val yaml = record.optString("lyricsfile").takeUnless { it == "null" }.orEmpty()
    if (yaml.isBlank()) return emptyList()
    return runCatching { LrcParser.parseLyricsFile(yaml) }.getOrDefault(emptyList())
}

private fun enhancedLyrics(record: JSONObject, fileLines: List<LyricLine>): String {
    val synced = record.optString("syncedLyrics").takeUnless { it == "null" }.orEmpty()
    if (hasEnhancedWordMarkers(synced)) return synced
    return if (fileLines.any { it.words.isNotEmpty() }) renderLrc(fileLines, enhanced = true) else ""
}

private fun lineSyncedLyrics(
    content: String,
    enhanced: String,
    fileLines: List<LyricLine>
): String {
    val source = content.ifBlank { enhanced }
    if (source.isNotBlank()) {
        val lines = runCatching { LrcParser.parse(source) }.getOrDefault(emptyList())
        if (lines.isNotEmpty()) return renderLrc(lines, enhanced = false)
    }
    return if (fileLines.any { it.synchronized }) renderLrc(fileLines, enhanced = false) else ""
}

private fun plainLyrics(record: JSONObject, fileLines: List<LyricLine>): String {
    val plain = record.optString("plainLyrics").takeUnless { it == "null" }.orEmpty()
    if (plain.isNotBlank()) return plain
    return fileLines.joinToString("\n") { it.text }.trim()
}

@Composable
internal fun LyricsSearchDialog(
    initialQuery: String,
    onDismiss: () -> Unit,
    onDownload: (content: String, extension: String) -> Unit
) {
    var query by remember { mutableStateOf(initialQuery) }
    var results by remember { mutableStateOf<List<LyricsSearchHit>>(emptyList()) }
    var selected by remember { mutableStateOf<JSONObject?>(null) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    val resourceContext = remember(context, configuration) { context.createConfigurationContext(configuration) }

    fun search(value: String) {
        if (value.isBlank() || loading) return
        scope.launch {
            loading = true
            error = ""
            selected = null
            try {
                val body = withContext(Dispatchers.IO) { NativeAudio.nativeSearchLyrics(value.trim()) }
                val array = JSONArray(body)
                val hits = buildList {
                    for (index in 0 until array.length()) {
                        val item = array.getJSONObject(index)
                        add(LyricsSearchHit(
                            id = item.getLong("id"),
                            title = item.optString("trackName", item.optString("name")),
                            artist = item.optString("artistName"),
                            album = item.optString("albumName"),
                            hasPlain = (!item.isNull("plainLyrics") && item.optString("plainLyrics").isNotBlank()) ||
                                (!item.isNull("lyricsfile") && item.optString("lyricsfile").isNotBlank()),
                            hasSynced = (!item.isNull("syncedLyrics") && item.optString("syncedLyrics").isNotBlank()) ||
                                item.optBoolean("hasWordSync") ||
                                lyricsFileLinesMarker.containsMatchIn(item.optString("lyricsfile")),
                            hasWordSync = item.optBoolean("hasWordSync") ||
                                hasEnhancedWordMarkers(item.optString("syncedLyrics"))
                        ))
                    }
                }
                results = hits
                if (hits.isEmpty()) error = resourceContext.getString(R.string.no_matching_lyrics_found)
            } catch (failure: Throwable) {
                error = failure.message ?: resourceContext.getString(R.string.lyrics_search_failed)
                results = emptyList()
            } finally {
                loading = false
            }
        }
    }

    fun select(hit: LyricsSearchHit) {
        scope.launch {
            loading = true
            error = ""
            try {
                val body = withContext(Dispatchers.IO) { NativeAudio.nativeGetLyrics(hit.id) }
                selected = JSONObject(body)
            } catch (failure: Throwable) {
                error = failure.message ?: resourceContext.getString(R.string.unable_retrieve_selected_lyrics)
            } finally {
                loading = false
            }
        }
    }

    LaunchedEffect(initialQuery) {
        query = initialQuery
        if (initialQuery.isNotBlank()) search(initialQuery)
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = colors.surface,
        titleContentColor = colors.onSurface,
        textContentColor = colors.onSurfaceVariant,
        title = { Text(stringResource(R.string.search_lyric_lrc_lib), fontWeight = FontWeight.SemiBold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it },
                        modifier = Modifier.weight(1f),
                        singleLine = true,
                        shape = RoundedCornerShape(14.dp),
                        label = { Text(stringResource(R.string.song_title_or_artist)) },
                        trailingIcon = {
                            IconButton(onClick = { search(query) }, enabled = query.isNotBlank() && !loading) {
                                Icon(Icons.Default.Search, contentDescription = stringResource(R.string.search_lyrics), tint = colors.primary)
                            }
                        }
                    )
                }
                if (loading) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
                        CircularProgressIndicator(color = colors.primary)
                    }
                }
                if (error.isNotBlank()) {
                    Text(error, color = colors.error, style = MaterialTheme.typography.bodySmall)
                }
                val record = selected
                if (record != null) {
                    Text(record.optString("trackName"), color = colors.onSurface, fontWeight = FontWeight.SemiBold)
                    Text(record.optString("artistName"), color = colors.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall)
                    val synced = record.optString("syncedLyrics").takeUnless { it == "null" }.orEmpty()
                    val fileLines = remember(record) { lyricsFileLines(record) }
                    val plain = remember(record) { plainLyrics(record, fileLines) }
                    val enhanced = remember(record) { enhancedLyrics(record, fileLines) }
                    val hasLineSync = synced.isNotBlank() || enhanced.isNotBlank() ||
                        fileLines.any { it.synchronized }
                    if (enhanced.isNotBlank()) {
                        TextButton(
                            onClick = { onDownload(enhanced, "lrc") },
                            modifier = Modifier.fillMaxWidth()
                        ) { Text(stringResource(R.string.save_lrc_enhanced)) }
                    }
                    if (hasLineSync) {
                        val lineLrc = remember(synced, enhanced, fileLines) {
                            lineSyncedLyrics(synced, enhanced, fileLines)
                        }
                        TextButton(
                            onClick = { onDownload(lineLrc, "lrc") },
                            modifier = Modifier.fillMaxWidth()
                        ) { Text(stringResource(R.string.save_lrc_synced)) }
                    }
                    if (plain.isNotBlank()) {
                        TextButton(
                            onClick = { onDownload(plain, "lrc") },
                            modifier = Modifier.fillMaxWidth()
                        ) { Text(stringResource(R.string.save_lrc_plain)) }
                        TextButton(
                            onClick = { onDownload(plain, "txt") },
                            modifier = Modifier.fillMaxWidth()
                        ) { Text(stringResource(R.string.save_txt_plain)) }
                    }
                    TextButton(onClick = { selected = null }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.back_to_results))
                    }
                } else {
                    LazyColumn(
                        modifier = Modifier.fillMaxWidth().height(300.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp)
                    ) {
                        items(results, key = { it.id }) { hit ->
                            Surface(
                                modifier = Modifier.fillMaxWidth().clickable(enabled = !loading) { select(hit) },
                                color = colors.surface,
                                shape = RoundedCornerShape(12.dp)
                            ) {
                                Column(Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                    verticalArrangement = Arrangement.spacedBy(3.dp)) {
                                    Text(hit.title, color = colors.onSurface,
                                        style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                                    Text(hit.artist, color = colors.onSurfaceVariant,
                                        style = MaterialTheme.typography.bodySmall)
                                    val available = buildList {
                                        if (hit.hasWordSync) add(resourceContext.getString(R.string.enhanced))
                                        if (hit.hasSynced) add(resourceContext.getString(R.string.synced))
                                        if (hit.hasPlain) add(resourceContext.getString(R.string.plain))
                                    }.joinToString(" · ")
                                    if (available.isNotBlank()) {
                                        Text(available, color = colors.primary,
                                            style = MaterialTheme.typography.labelSmall)
                                    }
                                }
                            }
                            HorizontalDivider(color = colors.outlineVariant.copy(alpha = 0.55f))
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text(stringResource(R.string.close), color = colors.primary) }
        }
    )
}
