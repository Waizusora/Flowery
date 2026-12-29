package com.waizusora.flowery

import android.app.Activity
import android.content.Context
import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.hardware.usb.UsbManager
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.LifecycleOwner
import android.graphics.BitmapFactory
import android.util.Base64
import android.util.Log
import android.widget.Toast
import androidx.compose.foundation.Image
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale

private enum class Destination { WELCOME, PLAYER, FOLDERS, SETTINGS }
internal enum class SettingsPage { ROOT, AUDIO, INFO_AUDIO, LIBRARY, APPEARANCE, OTHER, ABOUT, OPEN_SOURCE, TRANSLATOR, CONTRIBUTORS }

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun FloweryNavigation(
    context: Context,
    onThemeChanged: (String) -> Unit,
    folders: List<LibraryFolder>, tracks: List<AudioTrackItem>,
    isPlaying: Boolean, shuffleEnabled: Boolean, repeatMode: Int, selectedTrack: AudioTrackItem?,
    currentTag: AudioTag?, albumArtBytes: ByteArray?, displayTitle: String, displayArtist: String,
    lyrics: List<LyricLine>, positionMs: Long, durationMs: Long,
    outputSampleRateHz: Int, outputBitDepth: Int, outputBackend: String,
    outputRoute: String, outputRouteName: String,
    decodedSampleRateHz: Int, decodedPcmFormat: String, outputPcmFormat: String,
    outputResamplingRequired: Boolean, outputBitDepthConversionRequired: Boolean,
    outputSampleFormatConversionRequired: Boolean, outputBitPerfectCandidate: Boolean,
    usbPlaybackStatusJson: String,
    volume: Float, usbVolumeDetected: Boolean, usbVolumeWritable: Boolean,
    usbVolumeVerified: Boolean, usbVolumeDb: Float,
    usbVolumeMinDb: Float, usbVolumeMaxDb: Float, usbVolumeResolutionDb: Float,
    status: String,
    libraryScanActive: Boolean, libraryScanStatus: String,
    onAddFolder: () -> Unit,
    onRemoveFolder: (LibraryFolder) -> Unit, onToggleFolder: (LibraryFolder, Boolean) -> Unit,
    onScan: () -> Unit, onRefreshFolder: (LibraryFolder) -> Unit,
    onPlay: (AudioTrackItem, List<AudioTrackItem>) -> Unit,
    onInspect: (AudioTrackItem) -> Unit, onEdit: () -> Unit, onTogglePlayback: () -> Unit,
    onVolume: (Float) -> Unit, onPrevious: () -> Unit, onNext: () -> Unit,
    onShuffle: () -> Unit, onRepeat: () -> Unit, onSeek: (Long) -> Unit,
    onBatterySettings: () -> Unit, onCheckUpdate: () -> Unit,
    audioSourceLabel: String,
    onRequestNotificationPermission: () -> Unit,
    onRequestBatteryOptimization: () -> Unit
) {
    val configuration = LocalConfiguration.current
    val resourceContext = remember(context, configuration) { context.createConfigurationContext(configuration) }
    var destination by rememberSaveable {
        mutableStateOf(if (context.getSharedPreferences("flowery_preferences", Context.MODE_PRIVATE)
            .getBoolean("welcome_complete", false) || folders.isNotEmpty()) Destination.PLAYER else Destination.WELCOME)
    }
    var settingsPage by rememberSaveable { mutableStateOf(SettingsPage.ROOT) }
    var permissionRefresh by remember { mutableIntStateOf(0) }
    DisposableEffect(context) {
        val owner = context as? LifecycleOwner
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) permissionRefresh++
        }
        owner?.lifecycle?.addObserver(observer)
        onDispose { owner?.lifecycle?.removeObserver(observer) }
    }
    val permissionRevision = permissionRefresh
    val notificationsGranted = Build.VERSION.SDK_INT < 33 ||
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
    val batteryOptimizationGranted = Build.VERSION.SDK_INT < Build.VERSION_CODES.M ||
        (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
            .isIgnoringBatteryOptimizations(context.packageName)
    val prefs = remember(context) { context.getSharedPreferences("flowery_preferences", Context.MODE_PRIVATE) }
    var selectedLanguage by rememberSaveable(prefs) {
        mutableStateOf(prefs.getString("app_language", "en") ?: "en")
    }
    var selectedFolder by remember { mutableStateOf<LibraryFolder?>(null) }
    var virtualCueFolder by remember { mutableStateOf(false) }
    val navigateBack = {
        when (destination) {
            Destination.PLAYER -> Unit
            Destination.FOLDERS -> {
                if (virtualCueFolder) virtualCueFolder = false
                else if (selectedFolder != null) selectedFolder = null
                else destination = Destination.PLAYER
            }
            Destination.SETTINGS -> {
                if (settingsPage != SettingsPage.ROOT) settingsPage = SettingsPage.ROOT
                else destination = Destination.PLAYER
            }
            Destination.WELCOME -> Unit
        }
    }
    var lyricsVisible by remember { mutableStateOf(false) }
    var showLyricsSearch by remember { mutableStateOf(false) }
    BackHandler(enabled = destination != Destination.WELCOME) {
        when {
            showLyricsSearch -> showLyricsSearch = false
            lyricsVisible -> lyricsVisible = false
            destination == Destination.PLAYER -> {
                // Keep the foreground media service alive while the activity task is backgrounded.
                (context as? Activity)?.moveTaskToBack(true)
            }
            else -> navigateBack()
        }
    }
    val lyricSaveScope = rememberCoroutineScope()
    var downloadedLyrics by remember { mutableStateOf<List<LyricLine>?>(null) }
    LaunchedEffect(selectedTrack?.uri) {
        downloadedLyrics = null
        val track = selectedTrack
        downloadedLyrics = withContext(Dispatchers.IO) {
            LyricsRepository.load(context, track)
        }
    }
    val displayLyrics = downloadedLyrics ?: lyrics
    val lyricListState = rememberLazyListState()
    var lyricPositionMs by remember(selectedTrack?.uri) {
        mutableLongStateOf(positionMs.coerceAtLeast(0L))
    }
    var lyricAnchorPositionMs by remember(selectedTrack?.uri) {
        mutableLongStateOf(positionMs.coerceAtLeast(0L))
    }
    var lyricAnchorElapsedMs by remember(selectedTrack?.uri) {
        mutableLongStateOf(SystemClock.elapsedRealtime())
    }
    LaunchedEffect(positionMs, isPlaying, selectedTrack?.uri) {
        lyricAnchorPositionMs = positionMs.coerceAtLeast(0L)
        lyricAnchorElapsedMs = SystemClock.elapsedRealtime()
        lyricPositionMs = lyricAnchorPositionMs
    }
    LaunchedEffect(isPlaying, lyricsVisible, selectedTrack?.uri) {
        if (isPlaying && lyricsVisible) {
            while (true) {
                withFrameNanos { }
                val elapsedMs = (SystemClock.elapsedRealtime() - lyricAnchorElapsedMs).coerceAtLeast(0L)
                lyricPositionMs = lyricAnchorPositionMs + elapsedMs
            }
        }
    }
    val hasSynchronizedLyrics = displayLyrics.any { it.synchronized }
    val activeLyricIndex = remember(displayLyrics, lyricPositionMs) {
        if (hasSynchronizedLyrics) LrcParser.activeLineIndex(displayLyrics, lyricPositionMs) else -1
    }
    LaunchedEffect(lyricsVisible, activeLyricIndex, displayLyrics.size, hasSynchronizedLyrics) {
        if (lyricsVisible && hasSynchronizedLyrics && displayLyrics.isNotEmpty()) {
            // Wait for a real, non-zero LazyColumn viewport. A single frame is
            // not sufficient on first entry or after the panel is resized.
            withFrameNanos { }
            snapshotFlow { lyricListState.layoutInfo.viewportSize.height }
                .first { it > 0 }
            val targetIndex = activeLyricIndex.coerceIn(0, displayLyrics.lastIndex)
            // First make the active line visible, then center its measured bounds
            // against the actual list viewport. This avoids relying on a fixed
            // text-row height when lyrics wrap or the device font scale changes.
            lyricListState.animateScrollToItem(targetIndex)
            withFrameNanos { }
            val layout = lyricListState.layoutInfo
            val activeItem = layout.visibleItemsInfo.firstOrNull { it.index == targetIndex }
            if (activeItem != null) {
                val viewportCenter = (layout.viewportStartOffset + layout.viewportEndOffset) / 2f
                val itemCenter = activeItem.offset + activeItem.size / 2f
                lyricListState.animateScrollBy(itemCenter - viewportCenter)
            }
        }
    }
        val refreshTransition = rememberInfiniteTransition(label = "folder-refresh")
    val refreshRotation by refreshTransition.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(tween(900, easing = LinearEasing)),
        label = "folder-refresh-rotation"
    )
    var theme by remember {
        mutableStateOf(when (prefs.getString("theme", "System")) {
            "Light" -> "Light"
            "Black", "Dark" -> "Dark"
            else -> "System"
        })
    }
    val availableEncodings = remember { LibraryTextEncoding.available().map { it.name() } }
    var libraryEncoding by remember { mutableStateOf(prefs.getString("library_text_encoding", "UTF-8") ?: "UTF-8") }
    val systemDark = isSystemInDarkTheme()
    val lightTheme = theme == "Light" || (theme == "System" && !systemDark)
    val foreground = if (lightTheme) Color(0xFF152536) else Color(0xFFE6F4F7)
    val muted = if (lightTheme) Color(0xFF52697C) else Color(0xFFB0C8D0)
    val background = if (lightTheme) Color(0xFFF4F9FE) else Color(0xFF101B24)

    FloweryTheme(darkTheme = !lightTheme) {
    Scaffold(containerColor = background, bottomBar = {
        if (destination != Destination.WELCOME) Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            NavIcon(Icons.AutoMirrored.Filled.QueueMusic, resourceContext.getString(R.string.library), destination == Destination.FOLDERS, foreground) {
                destination = Destination.FOLDERS; selectedFolder = null; virtualCueFolder = false
            }
            NavIcon(Icons.Default.Lyrics, resourceContext.getString(R.string.lyrics), lyricsVisible, foreground) {
                if (destination != Destination.PLAYER) destination = Destination.PLAYER
                lyricsVisible = !lyricsVisible
            }
            NavIcon(Icons.Default.Settings, resourceContext.getString(R.string.settings), destination == Destination.SETTINGS, foreground) {
                destination = Destination.SETTINGS; settingsPage = SettingsPage.ROOT
            }
        }
    }) { inset ->
        Column(
            Modifier.fillMaxSize().background(background).padding(inset)
                .pointerInput(destination, selectedFolder, virtualCueFolder, settingsPage) {
                    var horizontalDistance = 0f
                    detectHorizontalDragGestures(
                        onHorizontalDrag = { change, dragAmount ->
                            horizontalDistance += dragAmount
                            change.consume()
                        },
                        onDragEnd = {
                            val threshold = 72.dp.toPx()
                            when {
                                horizontalDistance >= threshold -> {
                                    when (destination) {
                                        Destination.PLAYER -> {
                                            destination = Destination.FOLDERS
                                            selectedFolder = null
                                            virtualCueFolder = false
                                        }
                                        Destination.SETTINGS -> {
                                            if (settingsPage != SettingsPage.ROOT) settingsPage = SettingsPage.ROOT
                                            else destination = Destination.PLAYER
                                        }
                                        Destination.FOLDERS -> {
                                            if (virtualCueFolder) virtualCueFolder = false
                                            else if (selectedFolder != null) selectedFolder = null
                                            else destination = Destination.PLAYER
                                        }
                                        Destination.WELCOME -> Unit
                                    }
                                }
                                horizontalDistance <= -threshold -> {
                                    when (destination) {
                                        Destination.PLAYER -> {
                                            destination = Destination.SETTINGS
                                            settingsPage = SettingsPage.ROOT
                                        }
                                        Destination.FOLDERS -> {
                                            if (selectedFolder == null && !virtualCueFolder) destination = Destination.PLAYER
                                        }
                                        Destination.SETTINGS, Destination.WELCOME -> Unit
                                    }
                                }
                            }
                            horizontalDistance = 0f
                        },
                        onDragCancel = { horizontalDistance = 0f }
                    )
                }
                .then(if (destination == Destination.FOLDERS) Modifier else Modifier.verticalScroll(rememberScrollState()))
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            when (destination) {
                Destination.WELCOME -> WelcomeDestination(
                    foreground = foreground,
                    muted = muted,
                    notificationsGranted = notificationsGranted,
                    batteryOptimizationGranted = batteryOptimizationGranted,
                    onRequestNotificationPermission = onRequestNotificationPermission,
                    onRequestBatteryOptimization = onRequestBatteryOptimization,
                    onContinue = {
                        prefs.edit().putBoolean("welcome_complete", true).apply()
                        destination = Destination.PLAYER
                    }
                )
                Destination.PLAYER -> NowPlayingDestination(
                    foreground = foreground,
                    muted = muted,
                    lyricsVisible = lyricsVisible,
                    lyricListState = lyricListState,
                    lyrics = displayLyrics,
                    activeLyricIndex = activeLyricIndex,
                    lyricsPositionMs = lyricPositionMs,
                    currentTag = currentTag,
                    albumArtBytes = albumArtBytes,
                    displayTitle = displayTitle,
                    displayArtist = displayArtist,
                    selectedTrack = selectedTrack,
                    shuffleEnabled = shuffleEnabled,
                    isPlaying = isPlaying,
                    repeatMode = repeatMode,
                    positionMs = positionMs,
                    durationMs = durationMs,
                    status = status,
                    outputRoute = outputRoute,
                    outputRouteName = outputRouteName,
                    onShuffle = onShuffle,
                    onPrevious = onPrevious,
                    onTogglePlayback = onTogglePlayback,
                    onNext = onNext,
                    onRepeat = onRepeat,
                    onSeek = onSeek,
                    onInspect = onInspect,
                    onEdit = onEdit,
                    onSearchLyrics = { showLyricsSearch = true }
                )
                Destination.FOLDERS -> FoldersDestination(
                    context = context,
                    folders = folders,
                    tracks = tracks,
                    selectedFolder = selectedFolder,
                    virtualCueFolder = virtualCueFolder,
                    selectedTrack = selectedTrack,
                    foreground = foreground,
                    muted = muted,
                    libraryScanActive = libraryScanActive,
                    refreshRotation = refreshRotation,
                    onBackToPlayer = { navigateBack(); lyricsVisible = false },
                    onScan = onScan,
                    onRefreshFolder = onRefreshFolder,
                    onSelectedFolder = { selectedFolder = it },
                    onVirtualCueFolder = { virtualCueFolder = it },
                    onPlay = onPlay
                )
                Destination.SETTINGS -> SettingsContent(settingsPage, foreground, muted, theme,
                    language = selectedLanguage,
                    changeLanguage = { selected ->
                        if (selected != selectedLanguage) {
                            val previous = selectedLanguage
                            selectedLanguage = selected
                            prefs.edit().putString("app_language", selected).apply()
                            val persisted = prefs.getString("app_language", null)
                            Log.i(
                                "FloweryLocale",
                                "LANGUAGE_SELECTION previous=$previous selected=$selected persisted=$persisted destination=$destination settingsPage=$settingsPage"
                            )
                            (context as? Activity)?.recreate()
                        }
                    },
                    audioSourceLabel = audioSourceLabel,
                    currentTag = currentTag,
                    isPlaying = isPlaying,
                    outputSampleRateHz = outputSampleRateHz,
                    outputBitDepth = outputBitDepth,
                    outputBackend = outputBackend,
                    decodedSampleRateHz = decodedSampleRateHz,
                    decodedPcmFormat = decodedPcmFormat,
                    outputPcmFormat = outputPcmFormat,
                    outputResamplingRequired = outputResamplingRequired,
                    outputBitDepthConversionRequired = outputBitDepthConversionRequired,
                    outputSampleFormatConversionRequired = outputSampleFormatConversionRequired,
                    outputBitPerfectCandidate = outputBitPerfectCandidate,
                    usbPlaybackStatusJson = usbPlaybackStatusJson,
                    volume = volume,
                    onVolume = onVolume,
                    usbVolumeDetected = usbVolumeDetected,
                    usbVolumeWritable = usbVolumeWritable,
                    usbVolumeVerified = usbVolumeVerified,
                    usbVolumeDb = usbVolumeDb,
                    usbVolumeMinDb = usbVolumeMinDb,
                    usbVolumeMaxDb = usbVolumeMaxDb,
                    usbVolumeResolutionDb = usbVolumeResolutionDb,
                    status = status,
                    libraryScanActive = libraryScanActive,
                    libraryScanStatus = libraryScanStatus,
                    onBack = { settingsPage = when (settingsPage) {
                        SettingsPage.AUDIO, SettingsPage.LIBRARY, SettingsPage.APPEARANCE, SettingsPage.OTHER, SettingsPage.ABOUT -> SettingsPage.ROOT
                        SettingsPage.INFO_AUDIO -> SettingsPage.AUDIO
                        SettingsPage.OPEN_SOURCE, SettingsPage.TRANSLATOR, SettingsPage.CONTRIBUTORS -> SettingsPage.ABOUT
                        SettingsPage.ROOT -> SettingsPage.ROOT
                    } },
                    navigate = { settingsPage = it },
                    changeTheme = { selected ->
                        theme = selected
                        val storedTheme = when (selected) { "Dark" -> "Black"; "Light" -> "Light"; else -> "Auto" }
                        prefs.edit().putString("theme", storedTheme).apply()
                        onThemeChanged(selected)
                    },
                    libraryEncoding = libraryEncoding,
                    availableEncodings = availableEncodings,
                    changeEncoding = { libraryEncoding = it; prefs.edit().putString("library_text_encoding", it).apply() },
                    battery = onBatterySettings, update = onCheckUpdate,
                    openFolders = { destination = Destination.FOLDERS; selectedFolder = null; virtualCueFolder = false },
                    addFolder = onAddFolder, removeFolder = onRemoveFolder,
                    folders = folders, tracks = tracks, scan = onScan,
                    playTrack = onPlay)
            }
            if (destination != Destination.FOLDERS) Spacer(Modifier.height(8.dp))
        }
    }
    }
    FloweryTheme(darkTheme = !lightTheme) {
    if (showLyricsSearch && selectedTrack != null) {
        LyricsSearchDialog(
            initialQuery = listOf(displayTitle, displayArtist).filter { it.isNotBlank() }.joinToString(" "),
            onDismiss = { showLyricsSearch = false },
            onDownload = { content, extension ->
                lyricSaveScope.launch {
                    runCatching {
                        withContext(Dispatchers.IO) {
                            LyricsRepository.save(context, selectedTrack, extension, content)
                        }
                    }.onSuccess { parsed ->
                        downloadedLyrics = parsed
                        showLyricsSearch = false
                        Toast.makeText(context, resourceContext.getString(R.string.lyrics_saved), Toast.LENGTH_SHORT).show()
                    }.onFailure { error ->
                        Toast.makeText(
                            context,
                            error.message ?: "Unable to save downloaded lyrics.",
                            Toast.LENGTH_LONG
                        ).show()
                    }
                }
            }
        )
    }
    }
}

@Composable
private fun NavIcon(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    selected: Boolean,
    foreground: Color,
    onClick: () -> Unit
) {
    val accent = MaterialTheme.colorScheme.primary
    Column(
        modifier = Modifier
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp)
    ) {
        Icon(
            imageVector = icon,
            contentDescription = label,
            tint = if (selected) accent else foreground,
            modifier = Modifier.size(24.dp)
        )
        Text(
            text = label,
            color = if (selected) accent else foreground.copy(alpha = 0.78f),
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1
        )
    }
}
