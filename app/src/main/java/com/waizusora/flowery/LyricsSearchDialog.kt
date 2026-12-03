package com.waizusora.flowery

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
                            hasPlain = !item.isNull("plainLyrics") && item.optString("plainLyrics").isNotBlank(),
                            hasSynced = !item.isNull("syncedLyrics") && item.optString("syncedLyrics").isNotBlank(),
                            hasWordSync = item.optBoolean("hasWordSync")
                        ))
                    }
                }
                results = hits
                if (hits.isEmpty()) error = "No matching lyrics found."
            } catch (failure: Throwable) {
                error = failure.message ?: "Lyrics search failed."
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
                error = failure.message ?: "Unable to retrieve selected lyrics."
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
        title = { Text("Search Lyric LRC LIB", fontWeight = FontWeight.SemiBold) },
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
                        label = { Text("Song title or artist") },
                        trailingIcon = {
                            IconButton(onClick = { search(query) }, enabled = query.isNotBlank() && !loading) {
                                Icon(Icons.Default.Search, contentDescription = "Search lyrics", tint = colors.primary)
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
                    val lyricsFile = record.optString("lyricsfile").takeUnless { it == "null" }.orEmpty()
                    val synced = record.optString("syncedLyrics").takeUnless { it == "null" }.orEmpty()
                    val plain = record.optString("plainLyrics").takeUnless { it == "null" }.orEmpty()
                    if (record.optBoolean("hasWordSync") && lyricsFile.isNotBlank()) {
                        TextButton(onClick = { onDownload(lyricsFile, "lyricsfile.yaml") }, modifier = Modifier.fillMaxWidth()) {
                            Text("Save word-synced lyrics")
                        }
                    }
                    if (synced.isNotBlank()) {
                        TextButton(onClick = { onDownload(synced, "lrc") }, modifier = Modifier.fillMaxWidth()) {
                            Text("Save .LRC to song folder")
                        }
                    }
                    if (plain.isNotBlank()) {
                        TextButton(onClick = { onDownload(plain, "txt") }, modifier = Modifier.fillMaxWidth()) {
                            Text("Save plain lyrics")
                        }
                    }
                    TextButton(onClick = { selected = null }, modifier = Modifier.fillMaxWidth()) {
                        Text("Back to results")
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
                                        if (hit.hasSynced) add("LRC")
                                        if (hit.hasWordSync) add("Word sync")
                                        if (hit.hasPlain) add("Plain")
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
            TextButton(onClick = onDismiss) { Text("Close", color = colors.primary) }
        }
    )
}
