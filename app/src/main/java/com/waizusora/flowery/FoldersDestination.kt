package com.waizusora.flowery

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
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
 * Folder browser for the scanned library index.
 *
 * Lists are text-first: folder rows show name, relative path, and track count;
 * track rows show title and artist. Row icons and full-width dividers are omitted
 * so the UI reads as a virtual catalog rather than a file manager. App-bar
 * controls and the playing indicator remain for navigation and status.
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
        libraryTracks
            .map { it.folder }
            .filter { it.isNotBlank() }
            .distinct()
            .sortedBy { it.lowercase() }
    }

    if (selectedFolder == null && !virtualCueFolder) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { onBackToPlayer() }) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Now playing", tint = foreground)
            }
            Text(
                "Folders",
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

        val cueVirtualTracks = tracks.filter { it.cuePlaylist != null }
        val playlistVirtualTracks = tracks.filter { it.playlistName != null }
        if (cueVirtualTracks.isNotEmpty() || playlistVirtualTracks.isNotEmpty()) {
            val virtualCount = cueVirtualTracks.size + playlistVirtualTracks.size
            Row(
                Modifier
                    .fillMaxWidth()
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

        if (scannedFolderPaths.isEmpty() && folders.isEmpty()) {
            Text(
                "No folders added. Add folders in Settings → Library.",
                color = muted,
                modifier = Modifier.padding(vertical = 12.dp)
            )
        } else if (scannedFolderPaths.isEmpty()) {
            Text(
                "No songs indexed yet. Use Refresh after adding folders in Settings → Library.",
                color = muted,
                modifier = Modifier.padding(vertical = 12.dp)
            )
        }

        scannedFolderPaths.forEach { path ->
            val folderTracks = libraryTracks.filter { it.folder == path }
            val displayName = path.substringAfterLast('/').ifBlank { path }
            val parentPath = path.substringBeforeLast('/', missingDelimiterValue = "").ifBlank { "FLOWERY LIBRARY" }
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable {
                        onSelectedFolder(
                            LibraryFolder(uri = "", name = path, enabled = true)
                        )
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
                    "${folderTracks.size}",
                    color = muted,
                    style = MaterialTheme.typography.labelLarge
                )
            }
        }
    } else if (virtualCueFolder) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { onVirtualCueFolder(false) }) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to folders", tint = foreground)
            }
            Text(
                "CUE & Playlists",
                color = foreground,
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.SemiBold
            )
        }

        val cueTracks = tracks.filter { it.cuePlaylist != null }
        val m3uTracks = tracks.filter { it.playlistName != null }

        if (cueTracks.isNotEmpty()) {
            Text(
                "CUE",
                color = muted,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.padding(top = 8.dp, bottom = 2.dp)
            )
            cueTracks
                .groupBy { it.cuePlaylist }
                .toSortedMap(compareBy { it?.lowercase() ?: "" })
                .forEach { (playlistName, entries) ->
                    entries.sortedBy { it.cueStartMs ?: 0L }.forEach { item ->
                        TrackTextRow(
                            title = item.title,
                            subtitle = playlistName ?: "CUE playlist",
                            foreground = foreground,
                            muted = muted,
                            playing = selectedTrack?.let {
                                it.uri == item.uri && it.cueStartMs == item.cueStartMs
                            } == true,
                            onClick = { onPlay(item, entries) }
                        )
                    }
                }
        }

        if (m3uTracks.isNotEmpty()) {
            Text(
                "PLAYLISTS",
                color = muted,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.padding(top = 8.dp, bottom = 2.dp)
            )
            m3uTracks
                .groupBy { it.playlistName }
                .toSortedMap(compareBy { it?.lowercase() ?: "" })
                .forEach { (playlistName, entries) ->
                    entries.sortedBy { it.playlistOrder ?: 0 }.forEach { item ->
                        TrackTextRow(
                            title = item.title,
                            subtitle = playlistName ?: "Playlist",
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
        val folderTracks = libraryTracks.filter { it.folder == currentPath }
        val displayName = currentPath.substringAfterLast('/').ifBlank { currentPath }
        val parentPath = currentPath.substringBeforeLast('/', missingDelimiterValue = "").ifBlank { "FLOWERY LIBRARY" }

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
            val rootFolder = folders.firstOrNull {
                currentPath == it.name || currentPath.startsWith("${it.name}/")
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

        folderTracks.forEach { track ->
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
            Text(
                "No songs indexed in this folder. Use Refresh to update the library.",
                color = muted,
                modifier = Modifier.padding(vertical = 12.dp)
            )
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
        Modifier
            .fillMaxWidth()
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
