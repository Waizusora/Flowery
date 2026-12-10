package com.waizusora.flowery

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/**
 * Database-index-backed folder browser.
 *
 * The visible folder names, relative paths, counts, and navigation semantics
 * intentionally remain unchanged. The catalog snapshot is grouped once per
 * library update, and LazyColumn composes only visible rows.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun FoldersDestination(
    folders: List<LibraryFolder>,
    tracks: List<AudioTrackItem>,
    selectedFolder: LibraryFolder?,
    virtualCueFolder: Boolean,
    selectedTrack: AudioTrackItem?,
    foreground: Color,
    muted: Color,
    libraryScanActive: Boolean,
    refreshRotation: Float,
    onBackToPlayer: () -> Unit,
    onScan: () -> Unit,
    onRefreshFolder: (LibraryFolder) -> Unit,
    onSelectedFolder: (LibraryFolder?) -> Unit,
    onVirtualCueFolder: (Boolean) -> Unit,
    onPlay: (AudioTrackItem, List<AudioTrackItem>) -> Unit
) {
    val libraryTracks = remember(tracks) {
        tracks.filter { it.cuePlaylist == null && it.playlistName == null }
    }
    val scannedFolderPaths = remember(libraryTracks) {
        libraryTracks.asSequence()
            .map { it.folder }
            .filter { it.isNotBlank() }
            .distinct()
            .sortedBy { it.lowercase() }
            .toList()
    }
    val folderTrackGroups = remember(libraryTracks) { libraryTracks.groupBy { it.folder } }
    val cueTracks = remember(tracks) { tracks.filter { it.cuePlaylist != null } }
    val playlistTracks = remember(tracks) { tracks.filter { it.playlistName != null } }
    val cueEntries = remember(cueTracks) {
        cueTracks.groupBy { it.cuePlaylist }
            .toSortedMap(compareBy { it?.lowercase() ?: "" })
            .values.flatMap { entries -> entries.sortedBy { it.cueStartMs ?: 0L }.map { it to entries } }
    }
    val playlistEntries = remember(playlistTracks) {
        playlistTracks.groupBy { it.playlistName }
            .toSortedMap(compareBy { it?.lowercase() ?: "" })
            .values.flatMap { entries -> entries.sortedBy { it.playlistOrder ?: 0 }.map { it to entries } }
    }

    if (selectedFolder == null && !virtualCueFolder) {
        LazyColumn(modifier = Modifier.fillMaxSize()) {
            item(key = "folder-header") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = onBackToPlayer) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "Now playing", tint = foreground)
                    }
                    Text(
                        "Library",
                        color = foreground,
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f)
                    )
                    IconButton(onClick = onScan, enabled = !libraryScanActive) {
                        Icon(
                            Icons.Default.Refresh,
                            if (libraryScanActive) "Scanning library" else "Scan library",
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.graphicsLayer {
                                rotationZ = if (libraryScanActive) refreshRotation else 0f
                            }
                        )
                    }
                }
                Text(
                    "SCANNED FOLDERS",
                    color = muted,
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(top = 4.dp, bottom = 4.dp)
                )
            }

            if (cueTracks.isNotEmpty() || playlistTracks.isNotEmpty()) {
                item(key = "cue-playlist-folder") {
                    val virtualCount = cueTracks.size + playlistTracks.size
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable { onVirtualCueFolder(true) }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                "CUE & Playlists",
                                color = foreground,
                                fontWeight = FontWeight.Medium,
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1
                            )
                            Text(
                                "Virtual library entries",
                                color = muted,
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 1
                            )
                        }
                        Text(
                            "$virtualCount",
                            color = muted,
                            style = MaterialTheme.typography.labelLarge
                        )
                    }
                }
            }

            if (scannedFolderPaths.isEmpty() && folders.isEmpty()) {
                item(key = "empty-folders") {
                    Text(
                        "No folders added. Add music folders in Settings → Library.",
                        color = muted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            } else if (scannedFolderPaths.isEmpty()) {
                item(key = "empty-index") {
                    Text(
                        "No songs indexed yet. Scan the Library after adding music folders in Settings → Library.",
                        color = muted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            }

            items(scannedFolderPaths, key = { "folder:$it" }) { path ->
                val folderCount = folderTrackGroups[path]?.size ?: 0
                val displayName = path.substringAfterLast('/').ifBlank { path }
                val parentPath = path.substringBeforeLast('/', missingDelimiterValue = "")
                    .ifBlank { "FLOWERY LIBRARY" }
                Row(
                    Modifier.fillMaxWidth()
                        .clickable {
                            onSelectedFolder(LibraryFolder(uri = "", name = path, enabled = true))
                        }
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                        Text(
                            displayName,
                            color = foreground,
                            fontWeight = FontWeight.Medium,
                            style = MaterialTheme.typography.titleMedium,
                            maxLines = 1,
                            modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
                        )
                        Text(
                            parentPath,
                            color = muted,
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 1,
                            modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
                        )
                    }
                    Text(
                        "$folderCount",
                        color = muted,
                        style = MaterialTheme.typography.labelLarge
                    )
                }
            }
        }
    } else if (virtualCueFolder) {
        LazyColumn(modifier = Modifier.fillMaxSize()) {
            item(key = "cue-header") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { onVirtualCueFolder(false) }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to Library", tint = foreground)
                    }
                    Text(
                        "CUE & Playlists",
                        color = foreground,
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.SemiBold
                    )
                }
            }

            if (cueEntries.isNotEmpty()) {
                item(key = "cue-label") {
                    Text(
                        "CUE",
                        color = muted,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(top = 8.dp, bottom = 2.dp)
                    )
                }
                items(cueEntries, key = { "cue:${LibraryIndexStore.stableKey(it.first)}" }) { (item, entries) ->
                    TrackTextRow(
                        title = item.title,
                        subtitle = item.cuePlaylist ?: "CUE playlist",
                        foreground = foreground,
                        muted = muted,
                        playing = selectedTrack?.let {
                            it.uri == item.uri && it.cueStartMs == item.cueStartMs
                        } == true,
                        onClick = { onPlay(item, entries) }
                    )
                }
            }

            if (playlistEntries.isNotEmpty()) {
                item(key = "playlist-label") {
                    Text(
                        "PLAYLISTS",
                        color = muted,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(top = 8.dp, bottom = 2.dp)
                    )
                }
                items(playlistEntries, key = { "playlist:${LibraryIndexStore.stableKey(it.first)}" }) { (item, entries) ->
                    TrackTextRow(
                        title = item.title,
                        subtitle = item.playlistName ?: "Playlist",
                        foreground = foreground,
                        muted = muted,
                        playing = selectedTrack?.let {
                            it.uri == item.uri && it.playlistName == item.playlistName
                        } == true,
                        onClick = { onPlay(item, entries) }
                    )
                }
            }
        }
    } else {
        val currentPath = selectedFolder?.name.orEmpty()
        val folderTracks = remember(libraryTracks, currentPath) {
            folderTrackGroups[currentPath].orEmpty()
        }
        val displayName = currentPath.substringAfterLast('/').ifBlank { currentPath }
        val parentPath = currentPath.substringBeforeLast('/', missingDelimiterValue = "")
            .ifBlank { "FLOWERY LIBRARY" }
        val rootFolder = folders.firstOrNull {
            currentPath == it.name || currentPath.startsWith("${it.name}/")
        }

        LazyColumn(modifier = Modifier.fillMaxSize()) {
            item(key = "selected-folder-header") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { onSelectedFolder(null) }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to folders", tint = foreground)
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            displayName,
                            color = foreground,
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
                        )
                        Text(
                            parentPath,
                            color = muted,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1
                        )
                    }
                    IconButton(
                        onClick = { rootFolder?.let(onRefreshFolder) },
                        enabled = rootFolder != null && !libraryScanActive
                    ) {
                        Icon(
                            Icons.Default.Refresh,
                            "Refresh folder",
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.graphicsLayer {
                                rotationZ = if (libraryScanActive) refreshRotation else 0f
                            }
                        )
                    }
                }
                Text(
                    "${folderTracks.size} songs",
                    color = muted,
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(bottom = 2.dp)
                )
            }

            items(folderTracks, key = { "track:${LibraryIndexStore.stableKey(it)}" }) { track ->
                val displayArtist = track.artist.ifBlank { "Unknown artist" }
                TrackTextRow(
                    title = track.title,
                    subtitle = displayArtist,
                    foreground = foreground,
                    muted = muted,
                    playing = selectedTrack?.let {
                        it.uri == track.uri && it.cueStartMs == null && it.playlistName == null
                    } == true,
                    emphasizePlayingTitle = true,
                    onClick = { onPlay(track, folderTracks) }
                )
            }

            if (folderTracks.isEmpty()) {
                item(key = "empty-folder") {
                    Text(
                        "No songs indexed in this folder. Use Refresh to update the library.",
                        color = muted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TrackTextRow(
    title: String,
    subtitle: String,
    foreground: Color,
    muted: Color,
    playing: Boolean,
    emphasizePlayingTitle: Boolean = false,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Column(Modifier.weight(1f).padding(end = 10.dp)) {
            Text(
                title,
                color = if (playing && emphasizePlayingTitle) MaterialTheme.colorScheme.primary else foreground,
                fontWeight = if (playing) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
            )
            Text(
                subtitle,
                color = muted,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
            )
        }
        if (playing) {
            Icon(
                Icons.Default.GraphicEq,
                "Playing",
                tint = MaterialTheme.colorScheme.primary
            )
        }
    }
}
