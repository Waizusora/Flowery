package com.waizusora.flowery

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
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
private enum class LibraryBrowseCategory(val label: String) {
    SONGS("Songs"),
    ARTISTS("Artists"),
    ALBUMS("Albums"),
    GENRES("Genres"),
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun FoldersDestination(
    context: Context,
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
    val catalog = remember(context) { LibraryIndexStore(context) }
    var folderSummaries by remember { mutableStateOf<List<LibraryFolderSummary>>(emptyList()) }
    var folderSummaryLoading by remember { mutableStateOf(false) }
    LaunchedEffect(tracks) {
        folderSummaryLoading = true
        folderSummaries = try {
            withContext(Dispatchers.IO) { catalog.loadFolderSummaries() }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            emptyList()
        } finally {
            folderSummaryLoading = false
        }
    }

    // Folder and category rows are queried from SQLite; do not build an in-memory
    // copy/groupBy of the complete playable catalog in this destination.
    val cueTracks = remember(tracks) { tracks.filter { it.cuePlaylist != null } }
    val playlistTracks = remember(tracks) { tracks.filter { it.playlistName != null } }
    val playlistGroups = remember(cueTracks, playlistTracks) {
        (cueTracks + playlistTracks)
            .groupBy { it.cuePlaylist ?: it.playlistName.orEmpty() }
            .filterKeys { it.isNotBlank() }
            .toSortedMap(compareBy<String> { it.lowercase() })
            .mapValues { (source, entries) ->
                if (entries.firstOrNull()?.cuePlaylist != null) {
                    entries.sortedBy { it.cueStartMs ?: 0L }
                } else {
                    entries.sortedBy { it.playlistOrder ?: 0 }
                }
            }
    }
    var selectedPlaylistSource by remember(virtualCueFolder) { mutableStateOf<String?>(null) }
    BackHandler(enabled = virtualCueFolder && selectedPlaylistSource != null) {
        selectedPlaylistSource = null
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

            if (folderSummaries.isEmpty() && folders.isEmpty() && !folderSummaryLoading) {
                item(key = "empty-folders") {
                    Text(
                        "No folders added. Add music folders in Settings → Library.",
                        color = muted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            } else if (folderSummaries.isEmpty() && !folderSummaryLoading) {
                item(key = "empty-index") {
                    Text(
                        "No songs indexed yet. Scan the Library after adding music folders in Settings → Library.",
                        color = muted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            }

            if (folderSummaryLoading && folderSummaries.isEmpty()) {
                item(key = "folder-summary-loading") {
                    Row(
                        Modifier.fillMaxWidth().padding(vertical = 14.dp),
                        horizontalArrangement = Arrangement.Center
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp)
                    }
                }
            }

            items(folderSummaries, key = { "folder:${it.path}" }) { summary ->
                val path = summary.path
                val folderCount = summary.trackCount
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
        val selectedEntries = selectedPlaylistSource?.let(playlistGroups::get)
        val selectedName = selectedPlaylistSource?.substringAfterLast('/')
        LazyColumn(modifier = Modifier.fillMaxSize()) {
            item(key = "playlist-header") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = {
                        if (selectedPlaylistSource != null) selectedPlaylistSource = null
                        else onVirtualCueFolder(false)
                    }) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            if (selectedPlaylistSource != null) "Back to Playlist" else "Back to Library",
                            tint = foreground
                        )
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            selectedName ?: "Playlist",
                            color = foreground,
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
                        )
                        Text(
                            if (selectedEntries != null) {
                                "${selectedPlaylistSource?.substringAfterLast('.')?.uppercase()} · ${selectedEntries.size} tracks"
                            } else {
                                "Imported playlists"
                            },
                            color = muted,
                            style = MaterialTheme.typography.labelMedium
                        )
                    }
                }
            }

            if (selectedEntries == null) {
                items(
                    playlistGroups.toList(),
                    key = { "playlist:${it.first}" }
                ) { (source, entries) ->
                    val displayName = source.substringAfterLast('/')
                    val format = source.substringAfterLast('.', "").uppercase()
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable { selectedPlaylistSource = source }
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
                                "$format · ${entries.size} tracks",
                                color = muted,
                                style = MaterialTheme.typography.bodySmall
                            )
                        }
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            "Open playlist",
                            tint = muted,
                            modifier = Modifier.graphicsLayer { rotationZ = 180f }
                        )
                    }
                }
                if (playlistGroups.isEmpty()) {
                    item(key = "empty-playlists") {
                        Text(
                            "No successfully scanned playlists. Scan the Library after adding music folders.",
                            color = muted,
                            modifier = Modifier.padding(vertical = 12.dp)
                        )
                    }
                }
            } else {
                items(
                    selectedEntries,
                    key = { "playlist-track:${LibraryIndexStore.stableKey(it)}" }
                ) { item ->
                    TrackTextRow(
                        title = item.title,
                        subtitle = item.artist.ifBlank { "Unknown artist" },
                        foreground = foreground,
                        muted = muted,
                        playing = selectedTrack?.let {
                            it.uri == item.uri &&
                                it.cueStartMs == item.cueStartMs &&
                                it.playlistName == item.playlistName &&
                                it.cuePlaylist == item.cuePlaylist
                        } == true,
                        onClick = { onPlay(item, selectedEntries) }
                    )
                }
            }
        }
    } else {
        val currentPath = selectedFolder?.name.orEmpty()
        var folderTrackCount by remember(currentPath) { mutableIntStateOf(0) }
        val displayName = currentPath.substringAfterLast('/').ifBlank { currentPath }
        val parentPath = currentPath.substringBeforeLast('/', missingDelimiterValue = "")
            .ifBlank { "FLOWERY LIBRARY" }
        val rootFolder = folders.firstOrNull {
            currentPath == it.name || currentPath.startsWith("${it.name}/")
        }
        var browseCategory by remember(currentPath) { mutableStateOf(LibraryBrowseCategory.SONGS) }
        var selectedVirtualGroup by remember(currentPath) { mutableStateOf<String?>(null) }
        var pagedSongs by remember(currentPath) { mutableStateOf<List<AudioTrackItem>>(emptyList()) }
        var hasMoreSongs by remember(currentPath) { mutableStateOf(false) }
        var pageLoading by remember(currentPath) { mutableStateOf(false) }
        var pageError by remember(currentPath) { mutableStateOf<String?>(null) }
        var virtualGroups by remember(currentPath) { mutableStateOf<List<LibraryCategorySummary>>(emptyList()) }
        var groupLoading by remember(currentPath) { mutableStateOf(false) }
        var pagedGroupTracks by remember(currentPath) { mutableStateOf<List<AudioTrackItem>>(emptyList()) }
        var hasMoreGroupTracks by remember(currentPath) { mutableStateOf(false) }
        var groupPageLoading by remember(currentPath) { mutableStateOf(false) }
        val playbackScope = rememberCoroutineScope()
        val folderListState = rememberLazyListState()

        LaunchedEffect(currentPath, tracks) {
            pagedSongs = emptyList()
            hasMoreSongs = false
            pageLoading = true
            pageError = null
            try {
                folderTrackCount = withContext(Dispatchers.IO) {
                    catalog.countFolder(currentPath)
                }
                val firstPage = withContext(Dispatchers.IO) {
                    catalog.loadFolderPage(
                        folder = currentPath,
                        limit = LibraryIndexStore.DEFAULT_PAGE_SIZE + 1
                    )
                }
                pagedSongs = firstPage.take(LibraryIndexStore.DEFAULT_PAGE_SIZE)
                hasMoreSongs = firstPage.size > LibraryIndexStore.DEFAULT_PAGE_SIZE
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                pageError = error.message ?: "Unable to load this folder from the library index."
            } finally {
                pageLoading = false
            }

            snapshotFlow {
                folderListState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: -1
            }.distinctUntilChanged().collect { lastVisibleIndex ->
                if (hasMoreSongs && !pageLoading &&
                    lastVisibleIndex >= (pagedSongs.size - 6).coerceAtLeast(0)
                ) {
                    val cursor = pagedSongs.lastOrNull() ?: return@collect
                    pageLoading = true
                    try {
                        val nextPage = withContext(Dispatchers.IO) {
                            catalog.loadFolderPage(
                                folder = currentPath,
                                afterTitle = cursor.title,
                                afterUri = cursor.uri.toString(),
                                limit = LibraryIndexStore.DEFAULT_PAGE_SIZE + 1
                            )
                        }
                        val visiblePage = nextPage.take(LibraryIndexStore.DEFAULT_PAGE_SIZE)
                        if (visiblePage.isNotEmpty()) {
                            pagedSongs = pagedSongs + visiblePage
                        }
                        hasMoreSongs = nextPage.size > LibraryIndexStore.DEFAULT_PAGE_SIZE
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (error: Exception) {
                        pageError = error.message ?: "Unable to load more songs."
                        hasMoreSongs = false
                    } finally {
                        pageLoading = false
                    }
                }
            }
        }

        LaunchedEffect(currentPath, browseCategory, tracks) {
            if (browseCategory == LibraryBrowseCategory.SONGS) {
                virtualGroups = emptyList()
                return@LaunchedEffect
            }
            groupLoading = true
            try {
                virtualGroups = withContext(Dispatchers.IO) {
                    catalog.loadFolderCategorySummaries(currentPath, browseCategory.name)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                pageError = error.message ?: "Unable to load category groups."
                virtualGroups = emptyList()
            } finally {
                groupLoading = false
            }
        }
        LaunchedEffect(currentPath, browseCategory, selectedVirtualGroup) {
            pagedGroupTracks = emptyList()
            hasMoreGroupTracks = false
            pageError = null
            val groupName = selectedVirtualGroup
            if (browseCategory == LibraryBrowseCategory.SONGS || groupName == null) return@LaunchedEffect
            groupPageLoading = true
            try {
                val firstPage = withContext(Dispatchers.IO) {
                    catalog.loadFolderCategoryPage(currentPath, browseCategory.name, groupName, limit = LibraryIndexStore.DEFAULT_PAGE_SIZE + 1)
                }
                pagedGroupTracks = firstPage.take(LibraryIndexStore.DEFAULT_PAGE_SIZE)
                hasMoreGroupTracks = firstPage.size > LibraryIndexStore.DEFAULT_PAGE_SIZE
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                pageError = error.message ?: "Unable to load category tracks."
            } finally {
                groupPageLoading = false
            }
            snapshotFlow { folderListState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: -1 }
                .distinctUntilChanged().collect { lastVisibleIndex ->
                    if (hasMoreGroupTracks && !groupPageLoading && lastVisibleIndex >= (pagedGroupTracks.size - 6).coerceAtLeast(0)) {
                        val cursor = pagedGroupTracks.lastOrNull() ?: return@collect
                        groupPageLoading = true
                        try {
                            val nextPage = withContext(Dispatchers.IO) {
                                catalog.loadFolderCategoryPage(currentPath, browseCategory.name, groupName, cursor.title, cursor.uri.toString(), LibraryIndexStore.DEFAULT_PAGE_SIZE + 1)
                            }
                            val visiblePage = nextPage.take(LibraryIndexStore.DEFAULT_PAGE_SIZE)
                            if (visiblePage.isNotEmpty()) pagedGroupTracks = pagedGroupTracks + visiblePage
                            hasMoreGroupTracks = nextPage.size > LibraryIndexStore.DEFAULT_PAGE_SIZE
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (error: Exception) {
                            pageError = error.message ?: "Unable to load more category tracks."
                            hasMoreGroupTracks = false
                        } finally {
                            groupPageLoading = false
                        }
                    }
                }
        }
        val visibleTracks = when {
            browseCategory == LibraryBrowseCategory.SONGS -> pagedSongs
            selectedVirtualGroup != null -> pagedGroupTracks
            else -> emptyList()
        }
        val visibleCountLabel = when {
            browseCategory == LibraryBrowseCategory.SONGS -> "$folderTrackCount songs"
            selectedVirtualGroup != null -> "${virtualGroups.firstOrNull { it.name == selectedVirtualGroup }?.trackCount ?: pagedGroupTracks.size} songs"
            else -> "${virtualGroups.size} ${browseCategory.label.lowercase()}"
        }

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            state = folderListState
        ) {
            item(key = "selected-folder-header") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = {
                        if (selectedVirtualGroup != null) selectedVirtualGroup = null
                        else onSelectedFolder(null)
                    }) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            if (selectedVirtualGroup != null) "Back to ${browseCategory.label}" else "Back to Library",
                            tint = foreground
                        )
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            selectedVirtualGroup ?: displayName,
                            color = foreground,
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
                        )
                        Text(
                            if (selectedVirtualGroup != null) displayName else parentPath,
                            color = muted,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1
                        )
                    }
                    IconButton(
                        onClick = { rootFolder?.let(onRefreshFolder) },
                        enabled = rootFolder != null && !libraryScanActive && selectedVirtualGroup == null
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
                    visibleCountLabel,
                    color = muted,
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(bottom = 8.dp)
                )
                Row(
                    modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    LibraryBrowseCategory.entries.forEach { category ->
                        FilterChip(
                            selected = browseCategory == category,
                            onClick = {
                                browseCategory = category
                                selectedVirtualGroup = null
                                folderListState.requestScrollToItem(0)
                            },
                            label = { Text(category.label) }
                        )
                    }
                }
            }

            if (browseCategory != LibraryBrowseCategory.SONGS && selectedVirtualGroup == null) {
                items(virtualGroups, key = { "${browseCategory.name}:${it.name}" }) { group ->
                    val groupName = group.name
                    val subtitle = when (browseCategory) {
                        LibraryBrowseCategory.ARTISTS -> "${group.trackCount} songs"
                        LibraryBrowseCategory.ALBUMS -> "${group.trackCount} songs · ${group.artistLabel}"
                        LibraryBrowseCategory.GENRES -> "${group.trackCount} songs"
                        LibraryBrowseCategory.SONGS -> ""
                    }
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable {
                                selectedVirtualGroup = groupName
                                folderListState.requestScrollToItem(0)
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                groupName,
                                color = foreground,
                                fontWeight = FontWeight.Medium,
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1,
                                modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE)
                            )
                            Text(subtitle, color = muted, style = MaterialTheme.typography.bodySmall)
                        }
                        Text("${group.trackCount}", color = muted, style = MaterialTheme.typography.labelLarge)
                    }
                }
            } else {
                items(visibleTracks, key = { "track:${LibraryIndexStore.stableKey(it)}" }) { track ->
                    val displayArtist = track.artist.ifBlank { "Unknown artist" }
                    val queueCategory = browseCategory.name
                    val queueGroup = selectedVirtualGroup
                    TrackTextRow(
                        title = track.title,
                        subtitle = displayArtist,
                        foreground = foreground,
                        muted = muted,
                        playing = selectedTrack?.let {
                            it.uri == track.uri && it.cueStartMs == null && it.playlistName == null
                        } == true,
                        emphasizePlayingTitle = true,
                        onClick = {
                            playbackScope.launch {
                                val queue = withContext(Dispatchers.IO) {
                                    if (browseCategory == LibraryBrowseCategory.SONGS) catalog.loadFolderTracks(currentPath)
                                    else catalog.loadFolderCategoryTracks(currentPath, queueCategory, queueGroup ?: return@withContext emptyList())
                                }
                                if (queue.isNotEmpty()) onPlay(track, queue)
                            }
                        }
                    )
                }
            }

            if (browseCategory != LibraryBrowseCategory.SONGS && pageError != null && !groupLoading) {
                item(key = "category-error") {
                    Text(pageError.orEmpty(), color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(vertical = 8.dp))
                }
            }
            if (browseCategory != LibraryBrowseCategory.SONGS && (groupLoading || groupPageLoading)) {
                item(key = "category-loading") {
                    Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), horizontalArrangement = Arrangement.Center) {
                        CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp)
                    }
                }
            }
            if (browseCategory == LibraryBrowseCategory.SONGS && pagedSongs.isEmpty() && !pageLoading) {
                item(key = "empty-folder") {
                    Text(
                        pageError ?: "No songs indexed in this folder. Use Refresh to update the library.",
                        color = muted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            }
            if (pageLoading && browseCategory == LibraryBrowseCategory.SONGS) {
                item(key = "folder-page-loading") {
                    Row(
                        Modifier.fillMaxWidth().padding(vertical = 14.dp),
                        horizontalArrangement = Arrangement.Center
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp)
                    }
                }
            }
            if (pageError != null && pagedSongs.isNotEmpty() && browseCategory == LibraryBrowseCategory.SONGS) {
                item(key = "folder-page-error") {
                    Text(pageError.orEmpty(), color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(vertical = 8.dp))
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
