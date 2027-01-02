package com.waizusora.flowery

import android.app.ActivityManager
import android.app.PendingIntent
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.content.Intent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.IntentFilter
import android.graphics.BitmapFactory
import android.net.Uri
import android.media.MediaMetadataRetriever
import android.os.Bundle
import android.os.Build
import android.os.SystemClock
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.Canvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.material3.Surface
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.rememberSliderState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.documentfile.provider.DocumentFile
import org.json.JSONObject
import org.json.JSONArray
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.Executors

class MainActivity : ComponentActivity() {
    override fun attachBaseContext(newBase: Context) {
        val language = newBase.getSharedPreferences("flowery_preferences", MODE_PRIVATE)
            .getString("app_language", "en") ?: "en"
        val localizedBase = FloweryLocale.wrap(newBase, language)
        Log.i(
            "FloweryLocale",
            "ACTIVITY_BASE_CONTEXT requested=$language applied=${localizedBase.resources.configuration.locales[0]}"
        )
        super.attachBaseContext(localizedBase)
    }

    private val usbPermissionAction = "com.waizusora.flowery.USB_PERMISSION"
    private val usbPermissionTracker = UsbPermissionRequestTracker()
    private val usbPermissionReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            intent ?: return
            when (intent.action) {
                UsbManager.ACTION_USB_DEVICE_ATTACHED -> {
                    Log.i("FloweryUsbPermission", "USB_DEVICE_ATTACHED")
                    requestUsbPermissionForConnectedAudioDevice()
                }
                UsbManager.ACTION_USB_DEVICE_DETACHED -> {
                    val detached = androidx.core.content.IntentCompat.getParcelableExtra(intent, UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
                    detached?.deviceName?.let(usbPermissionTracker::onDetached)
                    Log.i("FloweryUsbPermission", "USB_DEVICE_DETACHED device=${detached?.deviceName}")
                    status = "USB DAC disconnected"
                }
                usbPermissionAction -> {
                    val device = androidx.core.content.IntentCompat.getParcelableExtra(intent, UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
                    val granted = intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false)
                    val manager = getSystemService(Context.USB_SERVICE) as UsbManager
                    val actualGrant = device != null && manager.hasPermission(device)
                    device?.deviceName?.let { deviceName ->
                        usbPermissionTracker.onResult(deviceName, actualGrant)
                    }
                    Log.i(
                        "FloweryUsbPermission",
                        "USB_PERMISSION_RESULT device=${device?.deviceName} grantedExtra=$granted hasPermission=$actualGrant"
                    )
                    status = when {
                        actualGrant -> "USB DAC permission granted · ready for USB playback"
                        device != null -> "USB DAC permission denied · approve the Android permission dialog to use USB audio"
                        else -> "USB permission response did not include a device"
                    }
                }
            }
        }
    }
    private fun requestUsbPermissionForConnectedAudioDevice() {
        val manager = getSystemService(Context.USB_SERVICE) as UsbManager
        val device = manager.deviceList.values.firstOrNull { candidate ->
            UsbAudioDevicePolicy.hasPlaybackStreamingInterface(
                (0 until candidate.interfaceCount).map { index ->
                    val audioInterface = candidate.getInterface(index)
                    UsbAudioInterfaceDescriptor(
                        interfaceClass = audioInterface.interfaceClass,
                        interfaceSubclass = audioInterface.interfaceSubclass,
                        endpoints = (0 until audioInterface.endpointCount).map { endpointIndex ->
                            val endpoint = audioInterface.getEndpoint(endpointIndex)
                            UsbAudioEndpointDescriptor(endpoint.type, endpoint.direction)
                        }
                    )
                }
            )
        } ?: run {
            Log.d("FloweryUsbPermission", "USB_AUDIO_DEVICE_NOT_FOUND")
            return
        }
        if (usbPermissionTracker.isDenied(device.deviceName)) {
            Log.i("FloweryUsbPermission", "USB_PERMISSION_DENIAL_SUPPRESSED_UNTIL_DETACH device=${device.deviceName}")
            return
        }
        if (manager.hasPermission(device)) {
            Log.i("FloweryUsbPermission", "USB_PERMISSION_ALREADY_GRANTED device=${device.deviceName}")
            status = "USB DAC permission granted · ready for USB playback"
            return
        }
        if (!usbPermissionTracker.beginRequest(device.deviceName)) return

        val permissionIntent = PendingIntent.getBroadcast(
            this,
            device.deviceId,
            Intent(usbPermissionAction).setPackage(packageName),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
        )
        Log.i(
            "FloweryUsbPermission",
            "USB_PERMISSION_REQUEST device=${device.deviceName} vendorId=${device.vendorId} productId=${device.productId}"
        )
        runCatching { manager.requestPermission(device, permissionIntent) }
            .onFailure { error ->
                usbPermissionTracker.onRequestFailed(device.deviceName)
                Log.e("FloweryUsbPermission", "USB_PERMISSION_REQUEST_FAILED device=${device.deviceName}", error)
                status = "Unable to request USB DAC permission: ${error.message}"
            }
    }
    private fun logPreviousProcessExitReasons() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            Log.i("FloweryDiagnostics", "PROCESS_START api=${Build.VERSION.SDK_INT}; historical exit reasons require API 30+")
            return
        }
        val activityManager = getSystemService(ACTIVITY_SERVICE) as ActivityManager
        val memory = ActivityManager.MemoryInfo().also(activityManager::getMemoryInfo)
        Log.i("FloweryDiagnostics", "PROCESS_START pid=${android.os.Process.myPid()} availableMemoryBytes=${memory.availMem} lowMemory=${memory.lowMemory} memoryThresholdBytes=${memory.threshold}")
        runCatching { activityManager.getHistoricalProcessExitReasons(packageName, 0, 5) }
            .onSuccess { exits ->
                exits.forEach { exit ->
                    Log.w("FloweryDiagnostics", "PREVIOUS_PROCESS_EXIT timestamp=${exit.timestamp} reason=${exit.reason} status=${exit.status} importance=${exit.importance} pssKb=${exit.pss} rssKb=${exit.rss} description=${exit.description.orEmpty()}")
                }
                if (exits.isEmpty()) Log.i("FloweryDiagnostics", "PREVIOUS_PROCESS_EXIT none reported by Android")
            }
            .onFailure { error -> Log.e("FloweryDiagnostics", "Unable to read historical process exit reasons", error) }
    }
    private val folderPicker = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) addFolder(uri)
    }
    private val notificationPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        getSharedPreferences("flowery_preferences", MODE_PRIVATE).edit()
            .putBoolean("notification_permission_requested", true).apply()
        status = if (granted) "Notifications enabled" else "Notifications are disabled; playback still works while Flowery is open"
    }
    private val folders = mutableStateListOf<LibraryFolder>()
    private val tracks = mutableStateListOf<AudioTrackItem>()
    private val libraryIndexStoreDelegate = lazy { LibraryIndexStore(this) }
    private val libraryIndexStore by libraryIndexStoreDelegate
    private var status by mutableStateOf("Choose a music folder to begin")
    private var libraryScanActive by mutableStateOf(false)
    private var libraryScanStatus by mutableStateOf("No library scan has been run")
    private var libraryScanGeneration = 0L
    private var isPlaying by mutableStateOf(false)
    private var hasPlaybackSession by mutableStateOf(false)
    private var shuffleEnabled by mutableStateOf(false)
    private var repeatMode by mutableStateOf(0)
    private var selectedTrack by mutableStateOf<AudioTrackItem?>(null)
    private var lyrics by mutableStateOf<List<LyricLine>>(emptyList())
    private var currentTag by mutableStateOf<AudioTag?>(null)
    private var albumArtBytes by mutableStateOf<ByteArray?>(null)
    private var nowPlayingTitle by mutableStateOf("Nothing playing")
    private var nowPlayingArtist by mutableStateOf("Unknown artist")
    private var infoTag by mutableStateOf<AudioTag?>(null)
    private var editingTag by mutableStateOf<AudioTag?>(null)
    private var tagSaveInProgress by mutableStateOf(false)
    private var volume by mutableStateOf(1f)
    private var nextVolumeCommandId = 0L
    private var pendingVolumeCommandId: Long? = null
    private var playbackPositionMs by mutableStateOf(0L)
    private var playbackDurationMs by mutableStateOf(0L)
    private var playbackOutputSampleRateHz by mutableStateOf(0)
    private var playbackOutputBitDepth by mutableStateOf(0)
    private var playbackOutputBackend by mutableStateOf("—")
    private var playbackOutputRoute by mutableStateOf("unknown")
    private var playbackOutputRouteName by mutableStateOf("Unknown")
    private var playbackDecodedSampleRateHz by mutableStateOf(0)
    private var playbackDecodedPcmFormat by mutableStateOf("—")
    private var playbackOutputPcmFormat by mutableStateOf("—")
    private var playbackOutputResampling by mutableStateOf(false)
    private var playbackOutputBitDepthConversion by mutableStateOf(false)
    private var playbackOutputSampleFormatConversion by mutableStateOf(false)
    private var playbackOutputBitPerfectCandidate by mutableStateOf(false)
    private var playbackUsbStatusJson by mutableStateOf("")
    private var usbVolumeDetected by mutableStateOf(false)
    private var usbVolumeWritable by mutableStateOf(false)
    private var usbVolumeVerified by mutableStateOf(false)
    private var usbVolumeDb by mutableStateOf(Float.NaN)
    private var usbVolumeMinDb by mutableStateOf(Float.NaN)
    private var usbVolumeMaxDb by mutableStateOf(Float.NaN)
    private var usbVolumeResolutionDb by mutableStateOf(Float.NaN)
    private val io = Executors.newSingleThreadExecutor()
    private val metadataIo = Executors.newFixedThreadPool(2)
    private val lyricsIo = Executors.newSingleThreadExecutor()
    private var playbackMetadataGeneration = 0L
    private var inspectionGeneration = 0L
    private var tagEditorGeneration = 0L
    private var tagEditorLoadingKey: String? = null
    private val playbackReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            intent ?: return
            intent.getStringExtra(PlaybackService.EXTRA_STATUS)?.let { status = it }
            if (intent.hasExtra(PlaybackService.EXTRA_IS_PLAYING)) {
                isPlaying = intent.getBooleanExtra(PlaybackService.EXTRA_IS_PLAYING, false)
            }
            val reportedStatus = intent.getStringExtra(PlaybackService.EXTRA_STATUS)
            intent.getStringExtra(PlaybackService.EXTRA_CURRENT_TITLE)
                ?.takeIf { it.isNotBlank() }?.let { nowPlayingTitle = it }
            intent.getStringExtra(PlaybackService.EXTRA_CURRENT_ARTIST)
                ?.takeIf { it.isNotBlank() }?.let { nowPlayingArtist = it }
            if (intent.hasExtra(PlaybackService.EXTRA_CURRENT_ARTWORK)) {
                albumArtBytes = intent.getByteArrayExtra(PlaybackService.EXTRA_CURRENT_ARTWORK)
            }
            if (reportedStatus == "Stopped" || reportedStatus == "Playback finished") hasPlaybackSession = false
            if (intent.hasExtra(PlaybackService.EXTRA_SHUFFLE_ENABLED)) {
                shuffleEnabled = intent.getBooleanExtra(PlaybackService.EXTRA_SHUFFLE_ENABLED, false)
            }
            if (intent.hasExtra(PlaybackService.EXTRA_REPEAT_MODE)) {
                repeatMode = intent.getIntExtra(PlaybackService.EXTRA_REPEAT_MODE, 0).coerceIn(0, 2)
            }
            if (intent.hasExtra(PlaybackService.EXTRA_VOLUME)) {
                val reportedVolume = intent.getFloatExtra(PlaybackService.EXTRA_VOLUME, volume).coerceIn(0f, 1f)
                val isVolumeAck = intent.getBooleanExtra(PlaybackService.EXTRA_VOLUME_COMMAND_COMPLETE, false)
                val acknowledgedId = intent.getLongExtra(PlaybackService.EXTRA_VOLUME_COMMAND_ID, -1L)
                if (isVolumeAck) {
                    if (pendingVolumeCommandId == acknowledgedId) {
                        pendingVolumeCommandId = null
                        volume = reportedVolume
                        Log.i("FloweryDiagnostics", "VOLUME_UI_SOURCE source=command_ack id=$acknowledgedId actual=$reportedVolume")
                    } else {
                        Log.i("FloweryDiagnostics", "VOLUME_UI_SOURCE source=stale_command_ack id=$acknowledgedId pending=$pendingVolumeCommandId")
                    }
                } else if (pendingVolumeCommandId == null) {
                    volume = reportedVolume
                } else {
                    Log.d("FloweryDiagnostics", "VOLUME_UI_SOURCE source=periodic_broadcast_ignored pending=$pendingVolumeCommandId reported=$reportedVolume")
                }
            }
            playbackPositionMs = intent.getLongExtra(PlaybackService.EXTRA_POSITION, playbackPositionMs)
            val reportedDuration = intent.getLongExtra(PlaybackService.EXTRA_DURATION, 0L)
            if (reportedDuration > 0L) playbackDurationMs = reportedDuration
            playbackOutputSampleRateHz = intent.getIntExtra(PlaybackService.EXTRA_OUTPUT_SAMPLE_RATE, playbackOutputSampleRateHz)
            playbackOutputBitDepth = intent.getIntExtra(PlaybackService.EXTRA_OUTPUT_BIT_DEPTH, playbackOutputBitDepth)
            playbackOutputBackend = intent.getStringExtra(PlaybackService.EXTRA_OUTPUT_BACKEND) ?: playbackOutputBackend
            playbackOutputRoute = intent.getStringExtra(PlaybackService.EXTRA_OUTPUT_ROUTE) ?: playbackOutputRoute
            playbackOutputRouteName = intent.getStringExtra(PlaybackService.EXTRA_OUTPUT_ROUTE_NAME) ?: playbackOutputRouteName
            playbackDecodedSampleRateHz = intent.getIntExtra(PlaybackService.EXTRA_DECODED_SAMPLE_RATE, playbackDecodedSampleRateHz)
            playbackDecodedPcmFormat = intent.getStringExtra(PlaybackService.EXTRA_DECODED_PCM_FORMAT) ?: playbackDecodedPcmFormat
            playbackOutputPcmFormat = intent.getStringExtra(PlaybackService.EXTRA_OUTPUT_PCM_FORMAT) ?: playbackOutputPcmFormat
            playbackOutputResampling = intent.getBooleanExtra(PlaybackService.EXTRA_OUTPUT_RESAMPLING, playbackOutputResampling)
            playbackOutputBitDepthConversion = intent.getBooleanExtra(PlaybackService.EXTRA_OUTPUT_BIT_DEPTH_CONVERSION, playbackOutputBitDepthConversion)
            playbackOutputSampleFormatConversion = intent.getBooleanExtra(PlaybackService.EXTRA_OUTPUT_SAMPLE_FORMAT_CONVERSION, playbackOutputSampleFormatConversion)
            playbackOutputBitPerfectCandidate = intent.getBooleanExtra(PlaybackService.EXTRA_OUTPUT_BIT_PERFECT_CANDIDATE, playbackOutputBitPerfectCandidate)
            playbackUsbStatusJson = intent.getStringExtra(PlaybackService.EXTRA_USB_PLAYBACK_STATUS) ?: playbackUsbStatusJson
            if (intent.hasExtra(PlaybackService.EXTRA_USB_VOLUME_DETECTED)) {
                usbVolumeDetected = intent.getBooleanExtra(PlaybackService.EXTRA_USB_VOLUME_DETECTED, false)
                usbVolumeWritable = intent.getBooleanExtra(PlaybackService.EXTRA_USB_VOLUME_WRITABLE, false)
                usbVolumeVerified = intent.getBooleanExtra(PlaybackService.EXTRA_USB_VOLUME_VERIFIED, false)
                usbVolumeDb = intent.getFloatExtra(PlaybackService.EXTRA_USB_VOLUME_DB, Float.NaN)
                usbVolumeMinDb = intent.getFloatExtra(PlaybackService.EXTRA_USB_VOLUME_MIN_DB, Float.NaN)
                usbVolumeMaxDb = intent.getFloatExtra(PlaybackService.EXTRA_USB_VOLUME_MAX_DB, Float.NaN)
                usbVolumeResolutionDb = intent.getFloatExtra(PlaybackService.EXTRA_USB_VOLUME_RESOLUTION_DB, Float.NaN)
            }
            val currentUri = intent.getStringExtra(PlaybackService.EXTRA_CURRENT_URI)
            val currentCueStart = intent.getLongExtra(PlaybackService.EXTRA_CURRENT_CUE_START, 0L)
            val currentCuePlaylist = intent.getStringExtra(PlaybackService.EXTRA_CURRENT_CUE_PLAYLIST).orEmpty().ifBlank { null }
            val currentPlaylistName = intent.getStringExtra(PlaybackService.EXTRA_CURRENT_PLAYLIST_NAME).orEmpty().ifBlank { null }
            val currentPlaylistOrder = intent.getIntExtra(PlaybackService.EXTRA_CURRENT_PLAYLIST_ORDER, -1).takeIf { it >= 0 }
            val nextTrack = tracks.firstOrNull {
                it.uri.toString() == currentUri && (it.cueStartMs ?: 0L) == currentCueStart &&
                    it.cuePlaylist == currentCuePlaylist && it.playlistName == currentPlaylistName &&
                    it.playlistOrder == currentPlaylistOrder
            } ?: tracks.firstOrNull {
                it.uri.toString() == currentUri && (it.cueStartMs ?: 0L) == currentCueStart
            }
            if (nextTrack != null) {
                hasPlaybackSession = true
                persistLastPlayedTrack(nextTrack)
            }
            if (reportedStatus == "Stopped" || reportedStatus == "Playback finished") hasPlaybackSession = false
            if (nextTrack != null && !sameTrackSelection(selectedTrack, nextTrack)) {
                selectedTrack = nextTrack
                // A new identity invalidates the previous track's artwork immediately.
                albumArtBytes = null
                playbackPositionMs = 0L
                val generation = ++playbackMetadataGeneration
                inspectionGeneration++
                invalidateTagEditorLoad()
                infoTag = null
                editingTag = null
                playbackDurationMs = 0L
                currentTag = null
                lyrics = emptyList()
                metadataIo.execute {
                    val startedAt = System.nanoTime()
                    val tag = runCatching { readTag(nextTrack) }.getOrNull()
                    val durationMs = resolveTrackDurationMs(nextTrack, tag)
                    Log.i("FloweryDiagnostics", "TRACK_METADATA_READY source=service_track generation=$generation elapsedMs=${(System.nanoTime() - startedAt) / 1_000_000L} tagAvailable=${tag != null}")
                    runOnUiThread {
                        if (generation != playbackMetadataGeneration || !sameTrackSelection(selectedTrack, nextTrack)) return@runOnUiThread
                        currentTag = tag
                        if (playbackDurationMs <= 0L) playbackDurationMs = durationMs
                        sendPlaybackCommand(PlaybackService.ACTION_UPDATE_METADATA) {
                            val virtualTitle = nextTrack.cuePlaylist != null || nextTrack.playlistName != null
                            putExtra(PlaybackService.EXTRA_TITLE,
                                if (virtualTitle) nextTrack.title else tag?.title?.ifBlank { nextTrack.title } ?: nextTrack.title)
                            putExtra(PlaybackService.EXTRA_ARTIST, tag?.artist?.ifBlank { "Unknown artist" } ?: "Unknown artist")
                            putExtra(PlaybackService.EXTRA_CURRENT_URI, nextTrack.uri.toString())
                            putExtra(PlaybackService.EXTRA_CURRENT_CUE_START, nextTrack.cueStartMs ?: 0L)
                            putExtra(PlaybackService.EXTRA_CURRENT_CUE_PLAYLIST, nextTrack.cuePlaylist.orEmpty())
                            putExtra(PlaybackService.EXTRA_CURRENT_PLAYLIST_NAME, nextTrack.playlistName.orEmpty())
                            putExtra(PlaybackService.EXTRA_CURRENT_PLAYLIST_ORDER, nextTrack.playlistOrder ?: -1)
                            putExtra(PlaybackService.EXTRA_DURATION, durationMs)
                        }
                    }
                    lyricsIo.execute {
                        val lyricStartedAt = System.nanoTime()
                        val parsed = runCatching { readTrackLyrics(nextTrack, tag) }.getOrDefault(emptyList())
                        Log.i("FloweryDiagnostics", "TRACK_LYRICS_READY source=service_track generation=$generation elapsedMs=${(System.nanoTime() - lyricStartedAt) / 1_000_000L} lines=${parsed.size}")
                        runOnUiThread {
                            if (generation == playbackMetadataGeneration && sameTrackSelection(selectedTrack, nextTrack)) {
                                lyrics = parsed
                            } else {
                                Log.i("FloweryDiagnostics", "TRACK_LYRICS_DISCARDED source=service_track generation=$generation currentGeneration=$playbackMetadataGeneration")
                            }
                        }
                    }
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        logPreviousProcessExitReasons()
        // Restore the persisted ReplayGain mode before any playback can start.
        if (!ReplayGainPreferences.apply(this)) {
            Log.w("FloweryReplayGain", "Unable to apply persisted ReplayGain settings to the native engine")
        }
        val audioPreferences = getSharedPreferences("flowery_preferences", MODE_PRIVATE)
        restoreFolders()
        restoreScannedTracks()
        refreshOutputVolume()
        setContent {
            var savedTheme by remember {
                mutableStateOf(getSharedPreferences("flowery_preferences", MODE_PRIVATE)
                    .getString("theme", "Auto") ?: "Auto")
            }
            val darkTheme = when (savedTheme) {
                "Light" -> false
                "Black", "Dark" -> true
                else -> androidx.compose.foundation.isSystemInDarkTheme()
            }
            FloweryTheme(darkTheme = darkTheme) {
            FloweryNavigation(
                context = this,
                onThemeChanged = { selected ->
                    savedTheme = when (selected) { "Dark" -> "Black"; "Light" -> "Light"; else -> "Auto" }
                },
                folders = folders,
                tracks = tracks,
                status = status,
                libraryScanActive = libraryScanActive,
                libraryScanStatus = libraryScanStatus,
                audioSourceLabel = currentTag?.fileName ?: selectedTrack?.title ?: "No file selected",
                isPlaying = isPlaying,
                shuffleEnabled = shuffleEnabled,
                repeatMode = repeatMode,
                selectedTrack = selectedTrack,
                currentTag = currentTag,
                albumArtBytes = albumArtBytes,
                displayTitle = nowPlayingTitle,
                displayArtist = nowPlayingArtist,
                lyrics = lyrics,
                positionMs = playbackPositionMs,
                durationMs = playbackDurationMs,
                outputSampleRateHz = playbackOutputSampleRateHz,
                outputBitDepth = playbackOutputBitDepth,
                outputBackend = playbackOutputBackend,
                outputRoute = playbackOutputRoute,
                outputRouteName = playbackOutputRouteName,
                decodedSampleRateHz = playbackDecodedSampleRateHz,
                decodedPcmFormat = playbackDecodedPcmFormat,
                outputPcmFormat = playbackOutputPcmFormat,
                outputResamplingRequired = playbackOutputResampling,
                outputBitDepthConversionRequired = playbackOutputBitDepthConversion,
                outputSampleFormatConversionRequired = playbackOutputSampleFormatConversion,
                outputBitPerfectCandidate = playbackOutputBitPerfectCandidate,
                usbPlaybackStatusJson = playbackUsbStatusJson,
                volume = volume,
                usbVolumeDetected = usbVolumeDetected,
                usbVolumeWritable = usbVolumeWritable,
                usbVolumeVerified = usbVolumeVerified,
                usbVolumeDb = usbVolumeDb,
                usbVolumeMinDb = usbVolumeMinDb,
                usbVolumeMaxDb = usbVolumeMaxDb,
                usbVolumeResolutionDb = usbVolumeResolutionDb,
                onAddFolder = { if (!libraryScanActive) folderPicker.launch(null) },
                onRequestNotificationPermission = {
                    if (android.os.Build.VERSION.SDK_INT >= 33) notificationPermission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
                },
                onRequestBatteryOptimization = {
                    if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.M) {
                        startActivity(Intent(android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            Uri.parse("package:$packageName")))
                    }
                },
                onRemoveFolder = ::removeFolder,
                onToggleFolder = ::toggleFolder,
                onScan = ::scanLibrary,
                onRefreshFolder = ::refreshFolder,
                onPlay = { track, folderTracks -> playTrack(track, folderTracks) },
                onInspect = ::inspectTrack,
                onEdit = ::openTagEditor,
                onTogglePlayback = {
                    if (isPlaying) {
                        sendPlaybackCommand(PlaybackService.ACTION_PAUSE)
                    } else if (!hasPlaybackSession) {
                        val lastTrack = selectedTrack ?: findLastPlayedTrack()
                        if (lastTrack != null) playTrack(lastTrack, tracks.toList())
                        else sendPlaybackCommand(PlaybackService.ACTION_RESUME)
                    } else {
                        sendPlaybackCommand(PlaybackService.ACTION_RESUME)
                    }
                },
                onVolume = {
                    val requested = it.coerceIn(0f, 1f)
                    val commandId = ++nextVolumeCommandId
                    pendingVolumeCommandId = commandId
                    Log.i(
                        "FloweryDiagnostics",
                        "VOLUME_UI_SOURCE source=slider_commit id=$commandId requested=$requested"
                    )
                    volume = requested
                    sendPlaybackCommand(PlaybackService.ACTION_VOLUME) {
                        putExtra(PlaybackService.EXTRA_VALUE, requested)
                        putExtra(PlaybackService.EXTRA_VOLUME_COMMAND_ID, commandId)
                    }
                },
                onPrevious = { sendPlaybackCommand(PlaybackService.ACTION_PREVIOUS) },
                onNext = { sendPlaybackCommand(PlaybackService.ACTION_NEXT) },
                onShuffle = { sendPlaybackCommand(PlaybackService.ACTION_SHUFFLE) },
                onRepeat = { sendPlaybackCommand(PlaybackService.ACTION_REPEAT) },
                onSeek = { position -> sendPlaybackCommand(PlaybackService.ACTION_SEEK) { putExtra(PlaybackService.EXTRA_POSITION, position) } },
                onBatterySettings = {
                    startActivity(Intent(android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                        Uri.parse("package:$packageName")))
                },
                onCheckUpdate = {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/Waizusora/Flowery/releases")))
                }
            )

            infoTag?.let { tag -> TagInfoDialog(tag, ReplayGainPreferences.read(this@MainActivity), onDismiss = { infoTag = null }) }
            editingTag?.let { tag ->
                TagEditorDialog(
                    tag = tag,
                    isSaving = tagSaveInProgress,
                    onDismiss = { if (!tagSaveInProgress) editingTag = null },
                    onSave = ::saveTags,
                    onAddArtwork = { uri, complete -> loadArtwork(uri, complete) },
                    onSearchArtwork = { artworkTag, complete -> searchAlbumArtwork(artworkTag, complete) }
                )
            }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        androidx.core.content.ContextCompat.registerReceiver(this, playbackReceiver, IntentFilter(PlaybackService.BROADCAST_STATE), androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED)
        val usbFilter = IntentFilter(usbPermissionAction).apply {
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
        }
        androidx.core.content.ContextCompat.registerReceiver(
            this, usbPermissionReceiver, usbFilter,
            androidx.core.content.ContextCompat.RECEIVER_EXPORTED
        )
        if (PlaybackRecoverySnapshot.hasStoredSnapshot(
                getSharedPreferences("playback_recovery", MODE_PRIVATE)
            )) {
            Log.i("FloweryDiagnostics", "RECOVERY_ACTIVITY_REQUEST")
            sendPlaybackCommand(PlaybackService.ACTION_RESTORE)
        }
    }

    override fun onResume() {
        super.onResume()
        requestUsbPermissionForConnectedAudioDevice()
    }

    override fun onStop() {
        unregisterReceiver(playbackReceiver)
        unregisterReceiver(usbPermissionReceiver)
        usbPermissionTracker.clearPending()
        super.onStop()
    }

    override fun onDestroy() {
        playbackMetadataGeneration++
        inspectionGeneration++
        invalidateTagEditorLoad()
        metadataIo.shutdownNow()
        lyricsIo.shutdownNow()
        io.shutdownNow()
        if (libraryIndexStoreDelegate.isInitialized()) {
            runCatching { libraryIndexStore.close() }
                .onFailure { Log.w("FloweryDiagnostics", "Failed to close library index store", it) }
        }
        super.onDestroy()
    }

    private fun refreshOutputVolume() {
        val restoredVolume = OutputVolumeController(this).systemVolumeFraction()
        Log.i("FloweryDiagnostics", "VOLUME_UI_SOURCE source=initial_system_restore value=$restoredVolume")
        volume = restoredVolume
    }









    private fun sendPlaybackCommand(action: String, configure: Intent.() -> Unit = {}) {
        val command = Intent(this, PlaybackService::class.java).setAction(action).apply(configure)
        startService(command)
    }

    private fun addFolder(uri: Uri) {
        runCatching {
            contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION
            )
            runCatching {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                )
            }.onFailure { error ->
                Log.i("FloweryDiagnostics", "SAF_FOLDER_WRITE_GRANT_UNAVAILABLE uri=$uri", error)
            }
        }.onFailure { error ->
            Log.w("FloweryDiagnostics", "SAF_PERSIST_READ_GRANT_FAILURE uri=$uri", error)
        }
        val persistedGrants = contentResolver.persistedUriPermissions.map {
            SafReadGrant(it.uri.toString(), it.isReadPermission)
        }
        if (!SafPermissionPolicy.hasReadGrant(uri.toString(), persistedGrants)) {
            Log.e("FloweryDiagnostics", "SAF_FOLDER_REJECTED_NO_PERSISTED_READ_GRANT uri=$uri")
            status = "Folder access could not be retained · select the folder again"
            return
        }
        if (folders.none { it.uri == uri.toString() }) {
            getSharedPreferences("flowery_preferences", MODE_PRIVATE).edit()
                .putBoolean("welcome_complete", true).apply()
            val name = DocumentFile.fromTreeUri(this, uri)?.name ?: uri.lastPathSegment ?: "Folder"
            folders += LibraryFolder(uri.toString(), name, true)
            persistFolders()
            status = "Folder added: $name"
        }
    }

    private fun removeFolder(folder: LibraryFolder) {
        if (libraryScanActive) {
            Log.i("FloweryDiagnostics", "LIBRARY_FOLDER_REMOVE_IGNORED reason=scan_in_progress")
            return
        }
        folders.remove(folder)
        try {
            val uri = Uri.parse(folder.uri)
            val grant = contentResolver.persistedUriPermissions.firstOrNull { it.uri == uri }
            var flags = 0
            if (grant?.isReadPermission == true) flags = flags or Intent.FLAG_GRANT_READ_URI_PERMISSION
            if (grant?.isWritePermission == true) flags = flags or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            if (flags != 0) contentResolver.releasePersistableUriPermission(uri, flags)
        } catch (error: Throwable) {
            Log.w("FloweryLibrary", "Unable to release persisted folder permission", error)
        }
        persistFolders()
        tracks.removeAll { it.folder == folder.name || it.folder.startsWith("${folder.name}/") }
        persistScannedTracks()
        status = "Folder removed"
    }

    private fun toggleFolder(folder: LibraryFolder, enabled: Boolean) {
        if (libraryScanActive) {
            Log.i("FloweryDiagnostics", "LIBRARY_FOLDER_TOGGLE_IGNORED reason=scan_in_progress")
            return
        }
        val index = folders.indexOf(folder)
        if (index >= 0) folders[index] = folder.copy(enabled = enabled)
        persistFolders()
    }

    private fun beginLibraryScan(operation: String, rootCount: Int): Pair<Long, Long>? {
        if (libraryScanActive) {
            Log.i("FloweryDiagnostics", "LIBRARY_SCAN_REQUEST_IGNORED operation=$operation reason=already_running generation=$libraryScanGeneration")
            return null
        }
        val generation = ++libraryScanGeneration
        val startedAt = SystemClock.elapsedRealtime()
        libraryScanActive = true
        libraryScanStatus = if (operation == "refresh") "Refreshing library folder…" else "Scanning selected folders…"
        Log.i("FloweryDiagnostics", "LIBRARY_SCAN_START generation=$generation operation=$operation rootCount=$rootCount")
        return generation to startedAt
    }

    private fun finishLibraryScan(
        generation: Long,
        startedAt: Long,
        operation: String,
        resultCount: Int?,
        error: Throwable? = null
    ) {
        val elapsedMs = (SystemClock.elapsedRealtime() - startedAt).coerceAtLeast(0L)
        if (error == null) {
            libraryScanStatus = if (operation == "refresh") {
                "Folder refresh complete · $resultCount audio entries · ${elapsedMs} ms"
            } else {
                "Scan complete · $resultCount audio entries · ${elapsedMs} ms"
            }
            Log.i("FloweryDiagnostics", "LIBRARY_SCAN_COMPLETE generation=$generation operation=$operation elapsedMs=$elapsedMs audioEntries=$resultCount")
        } else {
            libraryScanStatus = if (operation == "refresh") {
                "Folder refresh failed · ${error.message ?: error.javaClass.simpleName}"
            } else {
                "Scan failed · ${error.message ?: error.javaClass.simpleName}"
            }
            Log.e("FloweryDiagnostics", "LIBRARY_SCAN_FAILED generation=$generation operation=$operation elapsedMs=$elapsedMs errorType=${error.javaClass.simpleName} message=${error.message}", error)
        }
        libraryScanActive = false
        Log.i("FloweryDiagnostics", "LIBRARY_SCAN_STATE_COMMITTED generation=$generation active=$libraryScanActive status=${libraryScanStatus}")
    }

    private fun scanLibrary() {
        val roots = folders.toList().filter { it.enabled }
        val run = beginLibraryScan("full", roots.size) ?: return
        val (generation, startedAt) = run
        io.execute {
            try {
                require(roots.isNotEmpty()) { "No enabled library folders" }
                val previousLyrics = libraryIndexStore.loadAllLyricsMetadata()
                val scan = LibraryScanner(this).scan(
                    roots, previousIndex = tracks.toList(), previousLyrics = previousLyrics,
                )
                libraryIndexStore.save(scan.tracks, scan.lyricsUpdates, scan.wavpackCorrections)
                runOnUiThread {
                    tracks.clear()
                    tracks.addAll(scan.tracks)
                    finishLibraryScan(generation, startedAt, "full", scan.tracks.size)
                }
            } catch (error: Throwable) {
                runOnUiThread { finishLibraryScan(generation, startedAt, "full", null, error) }
            }
        }
    }

    private fun refreshFolder(folder: LibraryFolder) {
        val run = beginLibraryScan("refresh", 1) ?: return
        val (generation, startedAt) = run
        io.execute {
            try {
                val previousTracks = tracks.toList()
                val previousLyrics = libraryIndexStore.loadAllLyricsMetadata()
                val refreshed = LibraryScanner(this).scan(
                    listOf(folder), previousIndex = previousTracks, previousLyrics = previousLyrics,
                )
                val mergedTracks = previousTracks.filterNot {
                    it.folder == folder.name || it.folder.startsWith("${folder.name}/")
                } + refreshed.tracks
                libraryIndexStore.save(
                    mergedTracks, refreshed.lyricsUpdates, refreshed.wavpackCorrections,
                    correctionFolderScopes = setOf(folder.name),
                )
                runOnUiThread {
                    tracks.clear()
                    tracks.addAll(mergedTracks)
                    finishLibraryScan(generation, startedAt, "refresh", refreshed.tracks.size)
                }
            } catch (error: Throwable) {
                runOnUiThread { finishLibraryScan(generation, startedAt, "refresh", null, error) }
            }
        }
    }

    private fun persistScannedTracks() {
        val snapshot = tracks.toList()
        io.execute {
            runCatching { libraryIndexStore.save(snapshot) }
                .onFailure { error ->
                    Log.e("FloweryDiagnostics", "LIBRARY_CATALOG_PERSIST_FAILED tracks=${snapshot.size}", error)
                }
        }
    }

    private fun restoreScannedTracks() {
        io.execute {
            val restored = runCatching { libraryIndexStore.load() }
            runOnUiThread {
                restored.onSuccess { indexed ->
                    tracks.clear()
                    tracks.addAll(indexed)
                    status = if (tracks.isEmpty()) "Choose a music folder to begin"
                        else "Library restored · ${tracks.size} indexed audio files"
                    restoreLastPlayedTrack()
                }.onFailure { error ->
                    tracks.clear()
                    status = "Saved library index could not be restored"
                    Log.e("FloweryDiagnostics", "LIBRARY_CATALOG_RESTORE_FAILED", error)
                }
            }
        }
    }

    private fun displayTitleFor(track: AudioTrackItem, tag: AudioTag? = null): String =
        tag?.title?.takeIf { it.isNotBlank() }
            ?: track.title.takeIf { it.isNotBlank() }
            ?: "Unknown track"

    private fun displayArtistFor(track: AudioTrackItem, tag: AudioTag? = null): String =
        tag?.artist?.takeIf { it.isNotBlank() }
            ?: track.artist.takeIf { it.isNotBlank() }
            ?: "Unknown artist"

    private fun applyNowPlayingIdentity(track: AudioTrackItem, tag: AudioTag? = null) {
        nowPlayingTitle = displayTitleFor(track, tag)
        nowPlayingArtist = displayArtistFor(track, tag)
    }

    private fun persistLastPlayedTrack(track: AudioTrackItem) {
        getSharedPreferences("library", MODE_PRIVATE).edit()
            .putString("last_played_uri", track.uri.toString())
            .putLong("last_played_cue_start_ms", track.cueStartMs ?: 0L)
            .putString("last_played_cue_playlist", track.cuePlaylist.orEmpty())
            .putString("last_played_playlist_name", track.playlistName.orEmpty())
            .putInt("last_played_playlist_order", track.playlistOrder ?: -1)
            .putString("last_played_title", track.title)
            .putString("last_played_artist", track.artist)
            .apply()
    }

    private fun findLastPlayedTrack(): AudioTrackItem? {
        val preferences = getSharedPreferences("library", MODE_PRIVATE)
        val uri = preferences.getString("last_played_uri", null) ?: return null
        val cueStart = preferences.getLong("last_played_cue_start_ms", 0L)
        val cuePlaylist = preferences.getString("last_played_cue_playlist", "").orEmpty().ifBlank { null }
        val playlistName = preferences.getString("last_played_playlist_name", "").orEmpty().ifBlank { null }
        val playlistOrder = preferences.getInt("last_played_playlist_order", -1).takeIf { it >= 0 }
        return tracks.firstOrNull { track ->
            track.uri.toString() == uri &&
                (track.cueStartMs ?: 0L) == cueStart &&
                track.cuePlaylist == cuePlaylist &&
                track.playlistName == playlistName &&
                track.playlistOrder == playlistOrder
        } ?: tracks.firstOrNull { it.uri.toString() == uri && (it.cueStartMs ?: 0L) == cueStart }
    }

    private fun restoreLastPlayedTrack() {
        val track = findLastPlayedTrack() ?: return
        selectedTrack = track
        // Show indexed identity immediately so Now Playing does not flash defaults
        // while embedded tags load from SAF in the background.
        val preferences = getSharedPreferences("library", MODE_PRIVATE)
        val fallbackTitle = preferences.getString("last_played_title", null).orEmpty()
        val fallbackArtist = preferences.getString("last_played_artist", null).orEmpty()
        val seeded = track.copy(
            title = track.title.ifBlank { fallbackTitle },
            artist = track.artist.ifBlank { fallbackArtist },
        )
        applyNowPlayingIdentity(seeded)
        playbackDurationMs = track.durationMs?.takeIf { it > 0L } ?: 0L
        if (!hasPlaybackSession) status = "Ready to resume · $nowPlayingTitle"
        val generation = ++playbackMetadataGeneration
        metadataIo.execute {
            val tag = runCatching { readTag(track) }.getOrNull()
            val durationMs = resolveTrackDurationMs(track, tag)
            runOnUiThread {
                if (generation == playbackMetadataGeneration && sameTrackSelection(selectedTrack, track)) {
                    currentTag = tag
                    playbackDurationMs = durationMs
                    applyNowPlayingIdentity(seeded, tag)
                    if (!hasPlaybackSession) status = "Ready to resume · $nowPlayingTitle"
                }
            }
            lyricsIo.execute {
                val parsedLyrics = runCatching { readTrackLyrics(track, tag) }.getOrDefault(emptyList())
                runOnUiThread {
                    if (generation == playbackMetadataGeneration && sameTrackSelection(selectedTrack, track)) {
                        lyrics = parsedLyrics
                    }
                }
            }
        }
    }
    private fun readTrackLyrics(track: AudioTrackItem, tag: AudioTag?): List<LyricLine> {
        val indexed = runCatching { libraryIndexStore.loadLyrics(track) }.getOrDefault(emptyList())
        val indexedEmbedded = indexed.firstOrNull { it.source == TrackLyricsRecord.SOURCE_EMBEDDED }
            ?.let { record ->
                runCatching {
                    val timed = LrcParser.parse(record.content)
                    if (timed.isNotEmpty()) timed else LrcParser.parsePlain(record.content)
                }.getOrNull()
            }.orEmpty()
        if (indexedEmbedded.isNotEmpty()) return indexedEmbedded
        val indexedSidecar = indexed.firstOrNull { it.source == TrackLyricsRecord.SOURCE_SIDECAR }
            ?.let { record -> runCatching { LrcParser.parseDownloaded(record.content, record.format) }.getOrNull() }
            .orEmpty()
        if (indexedSidecar.isNotEmpty()) return indexedSidecar

        val embedded = tag?.lyrics?.takeIf {
            it.isNotBlank() && it.toByteArray(Charsets.UTF_8).size <= LyricsInputLimits.MAX_LYRICS_BYTES
        }?.let { content ->
            runCatching {
                val timed = LrcParser.parse(content)
                if (timed.isNotEmpty()) timed else LrcParser.parsePlain(content)
            }.getOrNull()
        }.orEmpty()
        if (embedded.isNotEmpty()) return embedded

        return LyricsRepository.load(this, track).orEmpty().ifEmpty {
            track.sidecarLyricsUri?.let { lyricUri ->
                runCatching {
                    val extension = Uri.decode(lyricUri.lastPathSegment.orEmpty())
                        .substringAfterLast('.', "lrc").lowercase()
                    contentResolver.openInputStream(lyricUri)?.bufferedReader(Charsets.UTF_8)?.use {
                        LrcParser.parseDownloaded(it.readText(), extension)
                    }
                }.getOrNull()
            }.orEmpty()
        }
    }

    private fun extensionOf(track: AudioTrackItem): String =
        Uri.decode(track.uri.lastPathSegment.orEmpty()).substringAfterLast('.', "")

    private fun isDsdTrack(track: AudioTrackItem): Boolean {
        val extension = extensionOf(track).lowercase()
        return extension == "dsf" || extension == "dff" || extension == "dsd"
    }

    private fun dsdPlaceholderTag(track: AudioTrackItem): AudioTag {
        val fileName = Uri.decode(track.uri.lastPathSegment.orEmpty()).ifBlank { track.title }
        return AudioTag(
            uri = track.uri,
            fileName = fileName,
            title = track.title,
            artist = track.artist,
            album = track.album,
            albumArtist = "",
            genre = "",
            year = "",
            track = "",
            disc = "",
            comment = "",
            composer = "",
            lyrics = "",
            pictureMime = "",
            pictureBase64 = "",
            tagType = "DSD",
            fileType = "DSD",
            writable = false,
            sampleRate = 0,
            bitDepth = 0,
            channels = 0,
            bitrateKbps = 0,
            durationMs = track.durationMs ?: 0L,
            replayGainTrackGain = "",
            replayGainTrackPeak = "",
            replayGainAlbumGain = "",
            replayGainAlbumPeak = ""
        )
    }

    private fun readTag(track: AudioTrackItem): AudioTag {
        val jsonText = contentResolver.openFileDescriptor(track.uri, "r")?.use { descriptor ->
            NativeAudio.nativeReadTagsFromFd(descriptor.fd, extensionOf(track), cacheDir.absolutePath)
        } ?: throw IllegalStateException("Unable to open selected audio file")
        val json = JSONObject(jsonText)
        return AudioTag(
            uri = track.uri,
            fileName = Uri.decode(track.uri.lastPathSegment.orEmpty()),
            title = json.optString("title"),
            artist = json.optString("artist"),
            album = json.optString("album"),
            albumArtist = json.optString("albumArtist"),
            genre = json.optString("genre"),
            year = json.optString("year"),
            track = json.optString("track"),
            disc = json.optString("disc"),
            comment = json.optString("comment"),
            composer = json.optString("composer"),
            lyrics = json.optString("lyrics"),
            pictureMime = json.optString("pictureMime"),
            pictureBase64 = json.optString("pictureBase64"),
            tagType = json.optString("tagType"),
            fileType = json.optString("fileType"),
            writable = json.optBoolean("writable", true),
            sampleRate = json.optInt("sampleRate"),
            bitDepth = json.optInt("bitDepth"),
            channels = json.optInt("channels"),
            bitrateKbps = json.optInt("bitrateKbps"),
            durationMs = json.optLong("durationMs"),
            replayGainTrackGain = json.optString("replayGainTrackGain"),
            replayGainTrackPeak = json.optString("replayGainTrackPeak"),
            replayGainAlbumGain = json.optString("replayGainAlbumGain"),
            replayGainAlbumPeak = json.optString("replayGainAlbumPeak")
        )
    }


    private fun sameTrackSelection(left: AudioTrackItem?, right: AudioTrackItem?): Boolean =
        left != null && right != null &&
            left.uri == right.uri &&
            (left.cueStartMs ?: 0L) == (right.cueStartMs ?: 0L) &&
            left.cuePlaylist == right.cuePlaylist &&
            left.playlistName == right.playlistName &&
            left.playlistOrder == right.playlistOrder

    private fun resolveTrackDurationMs(track: AudioTrackItem, tag: AudioTag?): Long {
        track.durationMs?.takeIf { it > 0L }?.let { return it }
        val sourceDuration = tag?.durationMs?.takeIf { it > 0L } ?: runCatching {
            val retriever = MediaMetadataRetriever()
            try {
                retriever.setDataSource(this, track.uri)
                retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L
            } finally {
                retriever.release()
            }
        }.getOrDefault(0L)
        val start = (track.cueStartMs ?: 0L).coerceAtLeast(0L)
        val end = (track.cueEndMs ?: sourceDuration).takeIf { it > 0L } ?: sourceDuration
        return (end - start).coerceAtLeast(0L)
    }

    private fun playTrack(track: AudioTrackItem, folderTracks: List<AudioTrackItem> = tracks.toList()) {
        val playbackTracks = when {
            track.cuePlaylist != null -> folderTracks.filter { it.cuePlaylist == track.cuePlaylist }.sortedBy { it.cueStartMs ?: 0L }
            track.playlistName != null -> folderTracks.filter { it.playlistName == track.playlistName }.sortedBy { it.playlistOrder ?: Int.MAX_VALUE }
            folderTracks.size == libraryIndexStore.countFolder(track.folder) ->
                libraryIndexStore.loadFolderTreeTracks(track.folder.substringBefore('/'))
            else -> folderTracks.filter { it.cuePlaylist == null && it.playlistName == null }
        }
        val queueIndex = playbackTracks.indexOfFirst { sameTrackSelection(it, track) }.coerceAtLeast(0)
        val queueUris = ArrayList(playbackTracks.map { it.uri.toString() })
        val queueTitles = ArrayList(playbackTracks.map { it.title })
        val queueArtists = ArrayList(playbackTracks.map { displayArtistFor(it) })
        val queueCueStarts = playbackTracks.map { it.cueStartMs ?: 0L }.toLongArray()
        val queueCueEnds = playbackTracks.map { it.cueEndMs ?: 0L }.toLongArray()

        val generation = ++playbackMetadataGeneration
        inspectionGeneration++
        invalidateTagEditorLoad()
        selectedTrack = track
        // Never keep the previous track's cover visible while the new one loads.
        albumArtBytes = null
        persistLastPlayedTrack(track)
        applyNowPlayingIdentity(track)
        hasPlaybackSession = false
        currentTag = null
        infoTag = null
        editingTag = null
        lyrics = emptyList()
        playbackPositionMs = 0L
        playbackDurationMs = track.durationMs?.takeIf { it > 0L } ?: 0L
        status = "Starting playback · loading metadata in background…"

        Log.i("FloweryDiagnostics", "TRACK_SELECTION generation=$generation uri=${track.uri} queueSize=${playbackTracks.size} index=$queueIndex")
        val command = Intent(this, PlaybackService::class.java)
            .setAction(PlaybackService.ACTION_PLAY)
            .putStringArrayListExtra(PlaybackService.EXTRA_QUEUE, queueUris)
            .putStringArrayListExtra(PlaybackService.EXTRA_TITLES, queueTitles)
            .putStringArrayListExtra(PlaybackService.EXTRA_ARTISTS, queueArtists)
            .putExtra(PlaybackService.EXTRA_CUE_STARTS, queueCueStarts)
            .putExtra(PlaybackService.EXTRA_CUE_ENDS, queueCueEnds)
            .putStringArrayListExtra(PlaybackService.EXTRA_CUE_PLAYLISTS, ArrayList(playbackTracks.map { it.cuePlaylist.orEmpty() }))
            .putStringArrayListExtra(PlaybackService.EXTRA_PLAYLIST_NAMES, ArrayList(playbackTracks.map { it.playlistName.orEmpty() }))
            .putIntegerArrayListExtra(PlaybackService.EXTRA_PLAYLIST_ORDERS, ArrayList(playbackTracks.map { it.playlistOrder ?: -1 }))
            .putExtra(PlaybackService.EXTRA_INDEX, queueIndex)
        try {
            androidx.core.content.ContextCompat.startForegroundService(this, command)
            Log.i("FloweryDiagnostics", "PLAY_COMMAND_SENT generation=$generation queueSize=${playbackTracks.size}")
        } catch (error: Throwable) {
            status = "Unable to start playback: ${error.message}"
            Log.e("FloweryDiagnostics", "PLAY_COMMAND_FAILED generation=$generation", error)
            return
        }

        metadataIo.execute {
            val startedAt = System.nanoTime()
            val tagStartedAt = System.nanoTime()
            val tag = runCatching { readTag(track) }.getOrNull()
            val tagElapsedMs = (System.nanoTime() - tagStartedAt) / 1_000_000L
            Log.i("FloweryDiagnostics", "TRACK_METADATA_STAGE source=selection generation=$generation stage=read_tag elapsedMs=$tagElapsedMs available=${tag != null}")
            val durationStartedAt = System.nanoTime()
            val durationMs = resolveTrackDurationMs(track, tag)
            val durationElapsedMs = (System.nanoTime() - durationStartedAt) / 1_000_000L
            Log.i("FloweryDiagnostics", "TRACK_METADATA_STAGE source=selection generation=$generation stage=resolve_duration elapsedMs=$durationElapsedMs durationMs=$durationMs")
            Log.i("FloweryDiagnostics", "TRACK_METADATA_READY source=selection generation=$generation elapsedMs=${(System.nanoTime() - startedAt) / 1_000_000L} tagAvailable=${tag != null}")
            runOnUiThread {
                if (generation != playbackMetadataGeneration || !sameTrackSelection(selectedTrack, track)) {
                    Log.i("FloweryDiagnostics", "TRACK_METADATA_DISCARDED generation=$generation currentGeneration=$playbackMetadataGeneration")
                    return@runOnUiThread
                }
                currentTag = tag
                playbackDurationMs = durationMs
                status = if (tag == null) "Tags unavailable · playback continues" else "Playing · metadata loaded"
                sendPlaybackCommand(PlaybackService.ACTION_UPDATE_METADATA) {
                    putExtra(PlaybackService.EXTRA_TITLE, displayTitleFor(track, tag))
                    putExtra(PlaybackService.EXTRA_ARTIST, displayArtistFor(track, tag))
                    putExtra(PlaybackService.EXTRA_CURRENT_URI, track.uri.toString())
                    putExtra(PlaybackService.EXTRA_CURRENT_CUE_START, track.cueStartMs ?: 0L)
                    putExtra(PlaybackService.EXTRA_CURRENT_CUE_PLAYLIST, track.cuePlaylist.orEmpty())
                    putExtra(PlaybackService.EXTRA_CURRENT_PLAYLIST_NAME, track.playlistName.orEmpty())
                    putExtra(PlaybackService.EXTRA_CURRENT_PLAYLIST_ORDER, track.playlistOrder ?: -1)
                    putExtra(PlaybackService.EXTRA_DURATION, durationMs)
                }
                applyNowPlayingIdentity(track, tag)
            }
            lyricsIo.execute {
                val lyricsStartedAt = System.nanoTime()
                val parsedLyrics = runCatching { readTrackLyrics(track, tag) }.getOrDefault(emptyList())
                val lyricsElapsedMs = (System.nanoTime() - lyricsStartedAt) / 1_000_000L
                Log.i("FloweryDiagnostics", "TRACK_METADATA_STAGE source=selection generation=$generation stage=read_lyrics elapsedMs=$lyricsElapsedMs lines=${parsedLyrics.size}")
                runOnUiThread {
                    if (generation == playbackMetadataGeneration && sameTrackSelection(selectedTrack, track)) {
                        lyrics = parsedLyrics
                    } else {
                        Log.i("FloweryDiagnostics", "TRACK_LYRICS_DISCARDED source=selection generation=$generation currentGeneration=$playbackMetadataGeneration")
                    }
                }
            }
        }
    }

    private fun inspectTrack(track: AudioTrackItem) {
        val generation = ++inspectionGeneration
        infoTag = null
        status = "Reading audio metadata…"
        metadataIo.execute {
            try {
                val startedAt = System.nanoTime()
                val tag = runCatching { readTag(track) }.getOrElse { error ->
                    if (isDsdTrack(track)) {
                        Log.i(
                            "FloweryDiagnostics",
                            "TRACK_INSPECTION_DSD_PLACEHOLDER generation=$generation uri=${track.uri} reason=${error.message}"
                        )
                        dsdPlaceholderTag(track)
                    } else {
                        throw error
                    }
                }
                Log.i("FloweryDiagnostics", "TRACK_INSPECTION_READY generation=$generation elapsedMs=${(System.nanoTime() - startedAt) / 1_000_000L} uri=${track.uri} fileType=${tag.fileType} writable=${tag.writable}")
                runOnUiThread {
                    if (generation != inspectionGeneration) return@runOnUiThread
                    infoTag = tag
                    if (sameTrackSelection(selectedTrack, track)) {
                        currentTag = tag
                        Log.i("FloweryDiagnostics", "TRACK_METADATA_SHARED_WITH_PLAYBACK uri=${track.uri} writable=${tag.writable}")
                    }
                    status = when {
                        isDsdTrack(track) && !tag.writable ->
                            "DSD metadata is limited until the DSD tag reader is fully integrated"
                        else -> "Metadata loaded with Lofty"
                    }
                }
            } catch (error: Throwable) {
                runOnUiThread {
                    if (generation != inspectionGeneration) return@runOnUiThread
                    status = "Metadata error: ${error.message}"
                }
            }
        }
    }

    private fun tagEditorSelectionKey(track: AudioTrackItem): String =
        listOf(
            track.uri.toString(),
            track.cueStartMs ?: 0L,
            track.cuePlaylist.orEmpty(),
            track.playlistName.orEmpty(),
            track.playlistOrder ?: -1
        ).joinToString("\u0000")

    private fun invalidateTagEditorLoad() {
        tagEditorGeneration++
        tagEditorLoadingKey = null
    }

    private fun openTagEditor() {
        val track = selectedTrack ?: run {
            status = "Select a track before editing tags"
            return
        }
        // DSF and DFF expose writable ID3v2 tags through Lofty. Do not
        // reject them solely because their audio payload is DSD; the native
        // tag reader reports whether the actual metadata tag is writable.
        val cachedTag = currentTag?.takeIf { it.uri == track.uri }
            ?: infoTag?.takeIf { it.uri == track.uri }
        if (cachedTag != null) {
            if (cachedTag.writable) editingTag = cachedTag else infoTag = cachedTag
            Log.i("FloweryDiagnostics", "TAG_EDITOR_OPEN source=cache uri=${track.uri} writable=${cachedTag.writable}")
            return
        }

        val selectionKey = tagEditorSelectionKey(track)
        if (tagEditorLoadingKey == selectionKey) {
            Log.i("FloweryDiagnostics", "TAG_EDITOR_LOAD_DEDUPLICATED uri=${track.uri}")
            return
        }
        val generation = ++tagEditorGeneration
        tagEditorLoadingKey = selectionKey
        status = "Loading metadata for Tag Editor…"
        Log.i("FloweryDiagnostics", "TAG_EDITOR_LOAD_START generation=$generation uri=${track.uri}")
        metadataIo.execute {
            val startedAt = System.nanoTime()
            val result = runCatching { readTag(track) }
            Log.i("FloweryDiagnostics", "TAG_EDITOR_LOAD_FINISH generation=$generation elapsedMs=${(System.nanoTime() - startedAt) / 1_000_000L} success=${result.isSuccess}")
            runOnUiThread {
                if (generation != tagEditorGeneration || !sameTrackSelection(selectedTrack, track)) {
                    Log.i("FloweryDiagnostics", "TAG_EDITOR_LOAD_DISCARDED generation=$generation")
                    return@runOnUiThread
                }
                tagEditorLoadingKey = null
                result.onSuccess { tag ->
                    currentTag = tag
                    if (tag.writable) editingTag = tag else infoTag = tag
                    status = if (tag.writable) "Tag Editor ready" else "This audio format is read-only"
                }.onFailure { error ->
                    status = "Unable to open Tag Editor: ${error.message}"
                    Log.e("FloweryDiagnostics", "TAG_EDITOR_LOAD_FAILED generation=$generation", error)
                }
            }
        }
    }

    private fun loadArtwork(uri: Uri, complete: (ByteArray?, String?, String?) -> Unit) {
        io.execute {
            try {
                val mime = contentResolver.getType(uri).orEmpty()
                require(mime.startsWith("image/")) { "Selected document is not an image" }
                val bytes = contentResolver.openInputStream(uri)?.use { input ->
                    val output = ByteArrayOutputStream()
                    val buffer = ByteArray(16 * 1024)
                    var total = 0
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        total += count
                        require(total <= 25 * 1024 * 1024) { "Album artwork exceeds the 25 MiB limit" }
                        output.write(buffer, 0, count)
                    }
                    output.toByteArray()
                } ?: throw IllegalStateException("Unable to read selected image")
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                require(bounds.outWidth > 0 && bounds.outHeight > 0) { "Selected file is not a supported image" }
                runOnUiThread { complete(bytes, mime, null) }
            } catch (error: Throwable) {
                runOnUiThread { complete(null, null, error.message ?: "Unable to load artwork") }
            }
        }
    }

    private fun searchAlbumArtwork(
        tag: AudioTag,
        complete: (ByteArray?, String?, String?) -> Unit
    ) {
        io.execute {
            try {
                val artist = tag.albumArtist.ifBlank { tag.artist }.trim()
                val album = tag.album.trim()
                require(album.isNotBlank() && artist.isNotBlank()) {
                    "Album and artist are required for artwork search"
                }
                val query = "release:\"$album\" AND artist:\"$artist\""
                val encoded = URLEncoder.encode(query, Charsets.UTF_8.name())
                val searchJson = JSONObject(httpGetText(
                    "https://musicbrainz.org/ws/2/release/?query=$encoded&fmt=json&limit=5"
                ))
                val releases = searchJson.optJSONArray("releases")
                    ?: throw IllegalStateException("MusicBrainz returned no release results")
                var downloaded: Pair<ByteArray, String>? = null
                for (index in 0 until minOf(releases.length(), 5)) {
                    val releaseId = releases.optJSONObject(index)?.optString("id").orEmpty()
                    if (releaseId.isBlank()) continue
                    val archive = runCatching {
                        JSONObject(httpGetText("https://coverartarchive.org/release/$releaseId"))
                    }.getOrNull() ?: continue
                    val images = archive.optJSONArray("images") ?: continue
                    for (imageIndex in 0 until images.length()) {
                        val image = images.optJSONObject(imageIndex) ?: continue
                        if (!image.optBoolean("front", false)) continue
                        val thumbnails = image.optJSONObject("thumbnails")
                        val imageUrl = image.optString("image").takeIf { it.startsWith("https://") }
                            ?: thumbnails?.optString("1200")?.takeIf { it.startsWith("https://") }
                            ?: thumbnails?.optString("large")?.takeIf { it.startsWith("https://") }
                            ?: thumbnails?.optString("500")?.takeIf { it.startsWith("https://") }
                            ?: continue
                        downloaded = httpGetImage(imageUrl)
                        if (downloaded != null) break
                    }
                    if (downloaded != null) break
                }
                val result = downloaded ?: throw IllegalStateException(
                    "No front-cover artwork was found for this album"
                )
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(result.first, 0, result.first.size, bounds)
                require(bounds.outWidth > 0 && bounds.outHeight > 0) {
                    "Cover Art Archive returned an unsupported image"
                }
                runOnUiThread { complete(result.first, result.second, null) }
            } catch (error: Throwable) {
                runOnUiThread {
                    complete(null, null, error.message ?: "Album artwork search failed")
                }
            }
        }
    }

    private fun httpGetText(address: String): String {
        val connection = (URL(address).openConnection() as HttpURLConnection).apply {
            connectTimeout = 12_000
            readTimeout = 18_000
            requestMethod = "GET"
            setRequestProperty("User-Agent", "Flowery/0.1.0 (https://github.com/Waizusora/Flowery)")
            setRequestProperty("Accept", "application/json")
        }
        try {
            if (connection.responseCode !in 200..299) {
                throw IllegalStateException("Artwork search service returned HTTP ${connection.responseCode}")
            }
            return connection.inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() }
        } finally {
            connection.disconnect()
        }
    }

    private fun httpGetImage(address: String): Pair<ByteArray, String>? {
        val connection = (URL(address).openConnection() as HttpURLConnection).apply {
            connectTimeout = 12_000
            readTimeout = 25_000
            requestMethod = "GET"
            setRequestProperty("User-Agent", "Flowery/0.1.0 (https://github.com/Waizusora/Flowery)")
            instanceFollowRedirects = true
        }
        try {
            if (connection.responseCode !in 200..299) return null
            val output = ByteArrayOutputStream()
            connection.inputStream.use { input ->
                val buffer = ByteArray(16 * 1024)
                var total = 0
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    total += count
                    require(total <= 25 * 1024 * 1024) { "Downloaded album artwork exceeds the 25 MiB limit" }
                    output.write(buffer, 0, count)
                }
            }
            val mime = connection.contentType?.substringBefore(';')
                ?.takeIf { it.startsWith("image/") } ?: "image/jpeg"
            return output.toByteArray() to mime
        } finally {
            connection.disconnect()
        }
    }

    private fun saveTags(tag: AudioTag) {
        if (tagSaveInProgress) return
        tagSaveInProgress = true
        status = "Writing metadata with Lofty…"
        val targetTrack = tracks.firstOrNull { it.uri == tag.uri }
            ?: AudioTrackItem(tag.uri, tag.fileName, "", null)
        val extension = extensionOf(targetTrack)
        Log.i(
            "FloweryDiagnostics",
            "TAG_SAVE_START uri=${tag.uri} extension=$extension writable=${tag.writable} titleLength=${tag.title.length} artistLength=${tag.artist.length} albumLength=${tag.album.length}"
        )
        io.execute {
            try {
                val stagedPath = contentResolver.openFileDescriptor(tag.uri, "r")?.use { descriptor ->
                    NativeAudio.nativeWriteTagsFromFd(
                        descriptor.fd, extension, cacheDir.absolutePath, tag.title, tag.artist, tag.album,
                        tag.albumArtist, tag.genre, tag.year, tag.track, tag.disc, tag.comment, tag.composer,
                        tag.lyrics, if (tag.pictureBase64.isBlank()) byteArrayOf()
                        else decodeArtworkBase64(tag.pictureBase64)
                    )
                } ?: throw IllegalStateException("Unable to open original audio file")
                val stagedFile = java.io.File(stagedPath)
                try {
                    if (!stagedFile.isFile || stagedFile.length() <= 0L) {
                        throw IllegalStateException("Lofty returned an empty or missing staged audio file")
                    }
                    val stagedBytes = stagedFile.length()
                    val copiedBytes = contentResolver.openOutputStream(tag.uri, "wt")?.use { output ->
                        stagedFile.inputStream().use { input -> input.copyTo(output) }.also { output.flush() }
                    } ?: throw IllegalStateException("The selected document provider does not allow writing this file")
                    Log.i(
                        "FloweryDiagnostics",
                        "TAG_SAVE_DOCUMENT_WRITE uri=${tag.uri} extension=$extension stagedBytes=$stagedBytes copiedBytes=$copiedBytes"
                    )
                    if (copiedBytes != stagedBytes) {
                        throw IllegalStateException("Incomplete document write: copied $copiedBytes of $stagedBytes bytes")
                    }
                } finally {
                    stagedFile.delete()
                }

                val updated = readTag(targetTrack)
                val mismatches = tagReadbackMismatches(
                    expected = tag.toTagReadbackFields(),
                    actual = updated.toTagReadbackFields(),
                )
                if (mismatches.isNotEmpty()) {
                    throw IllegalStateException(
                        "The document provider accepted the write, but read-back verification failed for: ${mismatches.joinToString()}"
                    )
                }
                Log.i(
                    "FloweryDiagnostics",
                    "TAG_SAVE_VERIFIED uri=${tag.uri} extension=$extension title=true artist=true album=true tagType=${updated.tagType}"
                )
                runOnUiThread {
                    tagSaveInProgress = false
                    if (selectedTrack?.uri == updated.uri) currentTag = updated
                    if (infoTag?.uri == updated.uri) infoTag = updated
                    // Keep the virtual library index aligned with tag writes so
                    // folder lists show the new title/artist/album without SAF.
                    val index = tracks.indexOfFirst { it.uri == updated.uri && it.cueStartMs == null && it.playlistName == null }
                    if (index >= 0) {
                        val previous = tracks[index]
                        tracks[index] = previous.copy(
                            title = updated.title.ifBlank { previous.title },
                            artist = updated.artist,
                            album = updated.album,
                            albumArtist = updated.albumArtist,
                            genre = updated.genre,
                            metadataVersion = LibraryScanner.METADATA_VERSION,
                            durationMs = updated.durationMs.takeIf { it > 0L } ?: previous.durationMs,
                        )
                        if (selectedTrack?.let { it.uri == previous.uri && it.cueStartMs == null && it.playlistName == null } == true) {
                            selectedTrack = tracks[index]
                        }
                        persistScannedTracks()
                    }
                    editingTag = null
                    albumArtBytes = null
                    status = "Tags saved and verified in original audio file"
                }
            } catch (error: Throwable) {
                Log.e("FloweryDiagnostics", "TAG_SAVE_FAILED uri=${tag.uri} extension=$extension", error)
                runOnUiThread {
                    tagSaveInProgress = false
                    status = "Tag write failed: ${error.message}"
                }
            }
        }
    }

    private fun restoreFolders() {
        val stored = getSharedPreferences("library", MODE_PRIVATE)
            .getStringSet("folders", emptySet()).orEmpty()
        stored.forEach { entry ->
            val parts = entry.split("|", limit = 3)
            if (parts.size == 3) folders += LibraryFolder(parts[0], parts[1], parts[2].toBoolean())
        }
    }

    private fun persistFolders() {
        getSharedPreferences("library", MODE_PRIVATE).edit()
            .putStringSet("folders", folders.map { "${it.uri}|${it.name}|${it.enabled}" }.toSet())
            .apply()
    }


}

private val Gold = Color(0xFFE0E0E0)
private val DeepGold = Color(0xFF777B82)
private val Ink = Color(0xFF29251B)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@androidx.compose.runtime.Composable
private fun FloweryApp(
    folders: List<LibraryFolder>,
    tracks: List<AudioTrackItem>,
    status: String,
    isPlaying: Boolean,
    shuffleEnabled: Boolean,
    repeatMode: Int,
    selectedTrack: AudioTrackItem?,
    currentTag: AudioTag?,
    lyrics: List<LyricLine>,
    volume: Float,
    playbackPositionMs: Long,
    playbackDurationMs: Long,
    onAddFolder: () -> Unit,
    onRemoveFolder: (LibraryFolder) -> Unit,
    onToggleFolder: (LibraryFolder, Boolean) -> Unit,
    onScan: () -> Unit,
    onPlay: (AudioTrackItem) -> Unit,
    onInspect: (AudioTrackItem) -> Unit,
    onEdit: () -> Unit,
    onTogglePlayback: () -> Unit,
    onVolume: (Float) -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onShuffle: () -> Unit,
    onRepeat: () -> Unit,
    onSeek: (Long) -> Unit,
) {
    MaterialTheme {
        Scaffold(containerColor = Color.Transparent) { padding ->
            Column(
                modifier = Modifier.fillMaxSize()
                    .background(Brush.verticalGradient(listOf(Color(0xFF42454B), Color(0xFF777B82), Color(0xFFB0B2B6))))
                    .verticalScroll(rememberScrollState())
                    .padding(padding).padding(horizontal = 16.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(26.dp),
                    colors = CardDefaults.cardColors(containerColor = Color.Transparent)
                ) {
                    Column {
                        Box(
                            modifier = Modifier.fillMaxWidth().aspectRatio(1f)
                                .combinedClickable(onClick = {}, onLongClick = { selectedTrack?.let(onInspect) }),
                            contentAlignment = Alignment.Center
                        ) {
                            val art = remember(currentTag?.pictureBase64) {
                                runCatching {
                                    val raw = currentTag?.pictureBase64?.takeIf { it.isNotBlank() }?.let { decodeArtworkBase64(it) }
                                    raw?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
                                }.getOrNull()
                            }
                            if (art != null) {
                                androidx.compose.foundation.Image(bitmap = art, contentDescription = stringResource(R.string.embedded_album_artwork), modifier = Modifier.fillMaxSize(), contentScale = androidx.compose.ui.layout.ContentScale.Fit)
                            } else {
                                Box(Modifier.fillMaxSize().background(Color(0xFF686C73)), contentAlignment = Alignment.Center) {
                                    Icon(Icons.Default.MusicNote, contentDescription = stringResource(R.string.no_artwork), tint = Color.White.copy(alpha = 0.65f), modifier = Modifier.size(72.dp))
                                }
                            }
                        }
                    }
                }
                Column(
                    modifier = Modifier.fillMaxWidth().combinedClickable(onClick = {}, onLongClick = onEdit).padding(horizontal = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    Text(
                        currentTag?.title?.ifBlank { selectedTrack?.title ?: "Nothing playing" } ?: selectedTrack?.title ?: "Nothing playing",
                        modifier = Modifier.fillMaxWidth().basicMarquee(iterations = Int.MAX_VALUE),
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = Color.White,
                        textAlign = TextAlign.Center,
                        maxLines = 1
                    )
                    Text(
                        currentTag?.artist?.ifBlank { "Unknown artist" } ?: "Unknown artist",
                        modifier = Modifier.fillMaxWidth().basicMarquee(iterations = Int.MAX_VALUE),
                        style = MaterialTheme.typography.titleMedium,
                        color = Color.White.copy(alpha = 0.92f),
                        textAlign = TextAlign.Center,
                        maxLines = 1
                    )
                }
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    IconButton(onClick = onShuffle) {
                        Icon(
                            Icons.Default.Shuffle,
                            contentDescription = stringResource(if (shuffleEnabled) R.string.shuffle_on else R.string.shuffle_off),
                            tint = if (shuffleEnabled) MaterialTheme.colorScheme.primary else Color.White,
                            modifier = Modifier.size(25.dp)
                        )
                    }
                    IconButton(onClick = onPrevious) {
                        Icon(Icons.Default.SkipPrevious, contentDescription = stringResource(R.string.previous), tint = Color.White, modifier = Modifier.size(30.dp))
                    }
                    IconButton(
                        onClick = onTogglePlayback,
                        modifier = Modifier.size(76.dp).background(DeepGold, RoundedCornerShape(40.dp))
                    ) {
                        Icon(
                            if (isPlaying) Icons.Default.Pause else Icons.Default.PlayArrow,
                            contentDescription = stringResource(if (isPlaying) R.string.pause else R.string.play),
                            tint = Color.White,
                            modifier = Modifier.size(46.dp)
                        )
                    }
                    IconButton(onClick = onNext) {
                        Icon(Icons.Default.SkipNext, contentDescription = stringResource(R.string.next), tint = Color.White, modifier = Modifier.size(30.dp))
                    }
                    IconButton(onClick = onRepeat) {
                        Icon(
                            if (repeatMode == 2) Icons.Default.RepeatOne else Icons.Default.Repeat,
                            contentDescription = stringResource(when (repeatMode) { 1 -> R.string.repeat_all; 2 -> R.string.repeat_one; else -> R.string.repeat_off }),
                            tint = if (repeatMode == 0) Color.White else Color(0xFF1E90FF),
                            modifier = Modifier.size(25.dp)
                        )
                    }
                }
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(5.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    if (playbackDurationMs > 0L) {
                        val safeDuration = playbackDurationMs.coerceAtLeast(1L)
                        val seekSliderState = rememberSliderState(
                            value = playbackPositionMs.coerceIn(0L, safeDuration).toFloat(),
                            trackRange = 0f..safeDuration.toFloat()
                        )
                        seekSliderState.value = playbackPositionMs.coerceIn(0L, safeDuration).toFloat()
                        Slider(
                            state = seekSliderState,
                            onValueChange = { onSeek(it.toLong()) },
                            modifier = Modifier.fillMaxWidth()
                        )
                        Text(
                            "${formatPlaybackTime(playbackPositionMs)} / ${formatPlaybackTime(playbackDurationMs)}",
                            color = Color.White,
                            style = MaterialTheme.typography.labelSmall,
                            modifier = Modifier.fillMaxWidth(),
                            textAlign = TextAlign.Center
                        )
                    }
                    currentTag?.let { tag ->
                        val playbackDetails = listOfNotNull(
                            tag.bitDepth.takeIf { it > 0 }?.let { "Bit depth: $it-bit" },
                            tag.sampleRate.takeIf { it > 0 }?.let { "Sample rate: ${"%.1f".format(java.util.Locale.ROOT, it / 1000.0)} kHz" },
                            tag.bitrateKbps.takeIf { it > 0 }?.let { "Bit rate: $it kbps" },
                            tag.channels.takeIf { it > 0 }?.let { "Channel: $it ch" }
                        )
                        if (playbackDetails.isNotEmpty()) {
                            Text(
                                playbackDetails.joinToString("  ·  "),
                                color = Color.White.copy(alpha = 0.82f),
                                style = MaterialTheme.typography.labelSmall,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.fillMaxWidth()
                            )
                        }
                    }
                }
                if (lyrics.isNotEmpty()) {
                    val currentLyric = LrcParser.currentLine(lyrics, playbackPositionMs)
                    Card(colors = CardDefaults.cardColors(containerColor = Color(0x44FFFFFF))) {
                        Column(Modifier.padding(12.dp)) {
                            Text(stringResource(R.string.lyrics_lrc_title), color = Color.White, fontWeight = FontWeight.Bold)
                            Text(
                                currentLyric?.text ?: "Waiting for the first lyric timestamp…",
                                color = Color.White,
                                style = MaterialTheme.typography.bodyLarge
                            )
                        }
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    Button(onClick = onAddFolder, modifier = Modifier.weight(1f)) { Icon(Icons.Default.Add, null); Text(" " + stringResource(R.string.folder)) }
                    Button(onClick = onScan, modifier = Modifier.weight(1f)) { Icon(Icons.Default.Refresh, null); Text(" " + stringResource(R.string.scan)) }
                }
                Text(stringResource(R.string.music_folders), color = Color.White, fontWeight = FontWeight.Bold)
                folders.forEach { folder ->
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Default.Folder, null, tint = Color.White)
                        Text(folder.name, color = Color.White, modifier = Modifier.weight(1f).padding(start = 8.dp))
                        Checkbox(checked = folder.enabled, onCheckedChange = { onToggleFolder(folder, it) })
                        IconButton(onClick = { onRemoveFolder(folder) }) { Icon(Icons.Default.Delete, stringResource(R.string.remove_folder), tint = Color.White) }
                    }
                }
                val cueTracks = tracks.filter { it.cuePlaylist != null }
                if (cueTracks.isNotEmpty()) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Default.Folder, null, tint = Color.White)
                        Text(stringResource(R.string.cue_playlists_count, cueTracks.mapNotNull { it.cuePlaylist }.distinct().size), color = Color.White, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 8.dp))
                    }
                    cueTracks.groupBy { it.cuePlaylist }.forEach { (playlistName, entries) ->
                        Text(playlistName ?: stringResource(R.string.cue_playlist), color = Gold, fontWeight = FontWeight.SemiBold)
                        entries.sortedBy { it.cueStartMs ?: 0L }.forEach { track ->
                            Row(
                                Modifier.fillMaxWidth().combinedClickable(onClick = { onPlay(track) }, onLongClick = { onInspect(track) }).padding(vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Icon(Icons.Default.MusicNote, null, tint = Color.White)
                                Text(track.title, color = Color.White, modifier = Modifier.weight(1f).padding(start = 10.dp))
                                if (selectedTrack?.let { it.uri == track.uri && it.cueStartMs == track.cueStartMs } == true) Icon(Icons.Default.PlayArrow, "Selected", tint = Gold)
                            }
                        }
                    }
                }
                val regularTracks = tracks.filter { it.cuePlaylist == null }
                Text(stringResource(R.string.library_tracks_count, regularTracks.size), color = Color.White, fontWeight = FontWeight.Bold)
                regularTracks.forEach { track ->
                    Row(
                        Modifier.fillMaxWidth().combinedClickable(onClick = { onPlay(track) }, onLongClick = { onInspect(track) }).padding(vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Default.MusicNote, null, tint = Color.White)
                        Column(Modifier.weight(1f).padding(start = 10.dp)) {
                            Text(track.title, color = Color.White, fontWeight = FontWeight.Medium)
                            Text(track.folder, color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.labelSmall)
                        }
                        if (selectedTrack?.uri == track.uri) Icon(Icons.Default.PlayArrow, "Selected", tint = Gold)
                    }
                }
                Text(stringResource(R.string.output_volume), color = Color.White)
                val volumeSliderState = rememberSliderState(value = volume, trackRange = 0f..1f)
                volumeSliderState.value = volume
                Slider(state = volumeSliderState, onValueChange = onVolume)
            }
        }
    }
}

internal fun formatPlaybackTime(valueMs: Long): String {
    val seconds = valueMs.coerceAtLeast(0L) / 1000L
    return "%d:%02d".format(seconds / 60L, seconds % 60L)
}
