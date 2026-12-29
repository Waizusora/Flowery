package com.waizusora.flowery

import android.media.AudioDeviceCallback
import android.media.AudioManager
import android.hardware.usb.UsbManager
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.res.stringArrayResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilterChip
import androidx.compose.material3.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

@Composable
internal fun SettingsContent(page: SettingsPage, color: Color, muted: Color, theme: String,
    language: String, changeLanguage: (String) -> Unit,
    onBack: () -> Unit, navigate: (SettingsPage) -> Unit, changeTheme: (String) -> Unit,
    libraryEncoding: String, availableEncodings: List<String>, changeEncoding: (String) -> Unit,
    battery: () -> Unit, update: () -> Unit, openFolders: () -> Unit,
    addFolder: () -> Unit, removeFolder: (LibraryFolder) -> Unit, status: String,
    libraryScanActive: Boolean, libraryScanStatus: String,
    folders: List<LibraryFolder>, tracks: List<AudioTrackItem>, scan: () -> Unit,
    playTrack: (AudioTrackItem, List<AudioTrackItem>) -> Unit,
    audioSourceLabel: String,
    currentTag: AudioTag?,
    isPlaying: Boolean,
    outputSampleRateHz: Int,
    outputBitDepth: Int,
    outputBackend: String,
    decodedSampleRateHz: Int,
    decodedPcmFormat: String,
    outputPcmFormat: String,
    outputResamplingRequired: Boolean,
    outputBitDepthConversionRequired: Boolean,
    outputSampleFormatConversionRequired: Boolean,
    outputBitPerfectCandidate: Boolean,
    usbPlaybackStatusJson: String,
    volume: Float,
    onVolume: (Float) -> Unit,
    usbVolumeDetected: Boolean,
    usbVolumeWritable: Boolean,
    usbVolumeVerified: Boolean,
    usbVolumeDb: Float,
    usbVolumeMinDb: Float,
    usbVolumeMaxDb: Float,
    usbVolumeResolutionDb: Float) {
    LaunchedEffect(libraryScanActive, libraryScanStatus) {
        Log.i("FloweryDiagnostics", "LIBRARY_SCAN_UI_STATE active=$libraryScanActive status=$libraryScanStatus")
    }

    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    val resourceContext = remember(context, configuration) { context.createConfigurationContext(configuration) }
    val replayGainInitial = remember(context) { ReplayGainPreferences.read(context) }
    var replayGainMode by remember(context) { mutableStateOf(replayGainInitial.mode) }
    var replayGainTrackPreamp by remember(context) { mutableStateOf(replayGainInitial.trackPreampDb) }
    var replayGainAlbumPreamp by remember(context) { mutableStateOf(replayGainInitial.albumPreampDb) }
    var replayGainNonReplayGainPreamp by remember(context) { mutableStateOf(replayGainInitial.nonReplayGainPreampDb) }
    var replayGainPreventClipping by remember(context) { mutableStateOf(replayGainInitial.preventClipping) }
    val dsdUsbInitial = remember(context) { DsdUsbPreferences.read(context) }
    var dsdUsbMode by remember(context) { mutableStateOf(dsdUsbInitial) }
    LaunchedEffect(page, dsdUsbMode) {
        if (page == SettingsPage.AUDIO) DsdUsbPreferences.save(context, dsdUsbMode)
    }
    LaunchedEffect(page, replayGainMode, replayGainTrackPreamp, replayGainAlbumPreamp, replayGainNonReplayGainPreamp, replayGainPreventClipping) {
        if (page == SettingsPage.AUDIO) {
            ReplayGainPreferences.saveAndApply(
                context,
                ReplayGainPreferenceState(
                    replayGainMode, replayGainTrackPreamp, replayGainAlbumPreamp, replayGainNonReplayGainPreamp, replayGainPreventClipping
                )
            )
        }
    }
    val routeResolver = remember(context) { AndroidOutputRouteResolver(context) }
    val usbAudioScanner = remember(context) { UsbAudioDeviceScanner(context) }
    var detectedOutput by remember(routeResolver) { mutableStateOf(routeResolver.detectCurrent()) }
    var usbAudioScan by remember(usbAudioScanner) { mutableStateOf(usbAudioScanner.scan()) }
    DisposableEffect(routeResolver, usbAudioScanner) {
        val refreshAudioState = {
            detectedOutput = routeResolver.detectCurrent()
            usbAudioScan = usbAudioScanner.scan()
        }
        val callback = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(addedDevices: Array<out android.media.AudioDeviceInfo>) {
                refreshAudioState()
            }
            override fun onAudioDevicesRemoved(removedDevices: Array<out android.media.AudioDeviceInfo>) {
                refreshAudioState()
            }
        }
        val manager = context.getSystemService(android.content.Context.AUDIO_SERVICE) as AudioManager
        manager.registerAudioDeviceCallback(callback, Handler(Looper.getMainLooper()))

        val usbReceiver = object : android.content.BroadcastReceiver() {
            override fun onReceive(receiverContext: android.content.Context, intent: android.content.Intent) {
                if (intent.action == UsbManager.ACTION_USB_DEVICE_ATTACHED ||
                    intent.action == UsbManager.ACTION_USB_DEVICE_DETACHED
                ) refreshAudioState()
            }
        }
        val usbFilter = android.content.IntentFilter().apply {
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
        }
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(usbReceiver, usbFilter, android.content.Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("DEPRECATION")
            context.registerReceiver(usbReceiver, usbFilter)
        }

        refreshAudioState()
        onDispose {
            manager.unregisterAudioDeviceCallback(callback)
            runCatching { context.unregisterReceiver(usbReceiver) }.fold(onSuccess = {}, onFailure = {})
        }
    }
    var encodingExpanded by remember(page) { mutableStateOf(false) }
    var selectedVolumeStepDb256 by remember(page) { mutableStateOf(UacVolumeMath.DEFAULT_STEP_DB256) }
    if (page != SettingsPage.ROOT) Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back), tint = color) }
        Heading(when(page) {
            SettingsPage.AUDIO -> "Audio"; SettingsPage.INFO_AUDIO -> "Info Audio"; SettingsPage.LIBRARY -> resourceContext.getString(R.string.library)
            SettingsPage.APPEARANCE -> resourceContext.getString(R.string.appearance); SettingsPage.OTHER -> resourceContext.getString(R.string.other); SettingsPage.ABOUT -> resourceContext.getString(R.string.about); SettingsPage.OPEN_SOURCE -> "Open Source"
            SettingsPage.TRANSLATOR -> resourceContext.getString(R.string.translator); SettingsPage.CONTRIBUTORS -> resourceContext.getString(R.string.contributor); SettingsPage.ROOT -> resourceContext.getString(R.string.settings)
        }, color)
    } else Heading(resourceContext.getString(R.string.settings), color)
    when(page) {
        SettingsPage.ROOT -> {
            SettingCard("Audio", "Output route", color, muted, Icons.Default.GraphicEq) { navigate(SettingsPage.AUDIO) }
            SettingCard(stringResource(R.string.appearance), stringResource(R.string.theme_and_language), color, muted, Icons.Default.Palette) { navigate(SettingsPage.APPEARANCE) }
            SettingCard(stringResource(R.string.library), stringResource(R.string.folder_management_scanning), color, muted, Icons.Default.Folder) { navigate(SettingsPage.LIBRARY) }
            SettingCard(stringResource(R.string.other), stringResource(R.string.battery_optimization), color, muted, Icons.Default.Tune) { navigate(SettingsPage.OTHER) }
            SettingCard(stringResource(R.string.about), stringResource(R.string.open_source_credits_updates), color, muted, Icons.Default.Info) { navigate(SettingsPage.ABOUT) }
        }
        SettingsPage.AUDIO -> {
            SettingCard("Info Audio", "Source, decoder, PCM and active output details", color, muted, Icons.Default.Info) {
                navigate(SettingsPage.INFO_AUDIO)
            }
            Text("Output Device", color = color, fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.titleSmall)
            Text(detectedOutput.displayName, color = color,
                style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Medium)
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)
            ) {
                Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("DSD USB OUTPUT", color = color,
                        fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
                    Text(
                        when (dsdUsbMode) {
                            DsdUsbOutputMode.Auto ->
                                stringResource(R.string.automatically_prefer_verified_native_dsd)
                            DsdUsbOutputMode.NativeDsd ->
                                "Require a verified Native DSD transport. Playback fails rather than silently switching to DoP or PCM when Native DSD is unsupported."
                            DsdUsbOutputMode.Dop ->
                                "Use DoP 1.1 over an exact 24-bit PCM alternate at DSD/16. This is an explicit opt-in and requires a compatible DAC."
                            DsdUsbOutputMode.Pcm ->
                                "Convert DSD to integer PCM and send it through the normal USB PCM output path."
                        },
                        color = muted, style = MaterialTheme.typography.bodySmall
                    )
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        FilterChip(
                            selected = dsdUsbMode == DsdUsbOutputMode.Auto,
                            onClick = { dsdUsbMode = DsdUsbOutputMode.Auto },
                            label = { Text("Auto") }
                        )
                        FilterChip(
                            selected = dsdUsbMode == DsdUsbOutputMode.NativeDsd,
                            onClick = { dsdUsbMode = DsdUsbOutputMode.NativeDsd },
                            label = { Text("Native") }
                        )
                        FilterChip(
                            selected = dsdUsbMode == DsdUsbOutputMode.Dop,
                            onClick = { dsdUsbMode = DsdUsbOutputMode.Dop },
                            label = { Text("DoP") }
                        )
                        FilterChip(
                            selected = dsdUsbMode == DsdUsbOutputMode.Pcm,
                            onClick = { dsdUsbMode = DsdUsbOutputMode.Pcm },
                            label = { Text("PCM") }
                        )
                    }
                    Text(stringResource(R.string.applies_next_usb_session), color = muted,
                        style = MaterialTheme.typography.labelSmall)
                }
            }
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)
            ) {
                Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("USB DAC HARDWARE VOLUME", color = color,
                        fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
                    val usbDirectActive = outputBackend == "USB Direct"
                    val dsdTransportActive = outputPcmFormat.contains("DoP", ignoreCase = true) ||
                        outputPcmFormat.contains("Native DSD", ignoreCase = true)
                    val usbVolumeAvailable = !dsdTransportActive
                    val volumeStatus = when {
                        !usbVolumeDetected ->
                            "No readable Feature Unit volume control · grant USB permission if a DAC is connected"
                        dsdTransportActive ->
                            if (usbVolumeWritable) "Detected and writable · temporarily unavailable during bit-preserving DSD transport"
                            else "Detected · read-only and unavailable during bit-preserving DSD transport"
                        !usbVolumeWritable -> "Detected · hardware volume is read-only"
                        usbVolumeVerified ->
                            if (usbDirectActive) "Verified (USB Direct) · SET_CUR confirmed with GET_CUR"
                            else "Verified · SET_CUR confirmed with GET_CUR"
                        else ->
                            if (usbDirectActive) "Writable (USB Direct) · use − / + to adjust"
                            else "Writable · use − / + to set Feature Unit volume"
                    }
                    Text(volumeStatus, color = if (usbVolumeVerified) MaterialTheme.colorScheme.primary else muted,
                        style = MaterialTheme.typography.bodySmall)
                    if (usbVolumeDetected && usbVolumeDb.isFinite()) {
                        Text("Hardware level: %.2f dB".format(java.util.Locale.ROOT, usbVolumeDb),
                            color = color, style = MaterialTheme.typography.labelMedium)
                    }
                    val volumeSnapshot = if (usbVolumeDb.isFinite() && usbVolumeMinDb.isFinite() &&
                        usbVolumeMaxDb.isFinite() && usbVolumeResolutionDb.isFinite()) {
                        UacVolumeSnapshot(
                            currentDb256 = (usbVolumeDb * 256f).toInt(),
                            minimumDb256 = (usbVolumeMinDb * 256f).toInt(),
                            maximumDb256 = (usbVolumeMaxDb * 256f).toInt(),
                            resolutionDb256 = (usbVolumeResolutionDb * 256f).toInt(),
                            writable = usbVolumeWritable,
                            channel = 1
                        )
                    } else null
                    val minusTarget = volumeSnapshot?.let { UacVolumeMath.stepTarget(it, -1, selectedVolumeStepDb256) }
                    val plusTarget = volumeSnapshot?.let { UacVolumeMath.stepTarget(it, 1, selectedVolumeStepDb256) }
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween) {
                        FilledTonalIconButton(
                            onClick = { minusTarget?.let { onVolume(UacVolumeMath.fractionForDb256(it)) } },
                            enabled = usbVolumeAvailable && usbVolumeWritable && minusTarget != null && minusTarget < volumeSnapshot.currentDb256
                        ) { Icon(Icons.Default.Remove, contentDescription = "Decrease DAC volume") }
                        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(
                                if (usbVolumeDb.isFinite()) "%.2f dB".format(java.util.Locale.ROOT, usbVolumeDb) else "— dB",
                                color = color, fontWeight = FontWeight.Bold, style = MaterialTheme.typography.headlineMedium
                            )
                            Text("DAC hardware level", color = muted, style = MaterialTheme.typography.labelSmall)
                        }
                        FilledTonalIconButton(
                            onClick = { plusTarget?.let { onVolume(UacVolumeMath.fractionForDb256(it)) } },
                            enabled = usbVolumeAvailable && usbVolumeWritable && plusTarget != null && plusTarget > volumeSnapshot.currentDb256
                        ) { Icon(Icons.Default.Add, contentDescription = "Increase DAC volume") }
                    }
                    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("STEP", color = muted, style = MaterialTheme.typography.labelSmall)
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            listOf(128 to "0.5 dB", 256 to "1 dB", 512 to "2 dB", 768 to "3 dB").forEach { (step, label) ->
                                FilterChip(
                                    selected = selectedVolumeStepDb256 == step,
                                    onClick = { selectedVolumeStepDb256 = step },
                                    enabled = usbVolumeAvailable && usbVolumeWritable,
                                    modifier = Modifier.weight(1f),
                                    label = {
                                        Text(
                                            label,
                                            maxLines = 1,
                                            softWrap = false,
                                            style = MaterialTheme.typography.labelMedium
                                        )
                                    }
                                )
                            }
                        }
                    }
                    if (volumeSnapshot != null) {
                        Text(
                            "Range: %.2f to %.2f dB · DAC resolution: %.2f dB".format(
                                java.util.Locale.ROOT, usbVolumeMinDb, usbVolumeMaxDb, usbVolumeResolutionDb
                            ),
                            color = muted, style = MaterialTheme.typography.bodySmall
                        )
                    }
                    Text(
                        when {
                            dsdTransportActive ->
                                "Feature Unit capability remains detected, but GET_CUR/SET_CUR volume operations are intentionally blocked during DoP and Native DSD to preserve the DSD payload. Controls become available again when PCM playback resumes."
                            usbVolumeWritable && usbDirectActive ->
                                "This control changes the DAC Feature Unit on the open USB Direct session. It does not alter PCM samples or Android system volume."
                            usbVolumeWritable ->
                                "This control changes the DAC Feature Unit via USB Audio Control transfers. Physical DAC keys, if present, typically share the same Feature Unit."
                            else ->
                                "Connect a USB DAC that advertises a host-writable Feature Unit volume control and grant USB permission when prompted."
                        },
                        color = muted, style = MaterialTheme.typography.bodySmall
                    )
                }
            }
            HorizontalDivider(color = muted.copy(alpha = .25f))
            Text("USB AUDIO DEVICES", color = color,
                fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
            if (usbAudioScan.usbDevices.isEmpty()) {
                Text("No USB Audio Class devices detected.", color = muted,
                    style = MaterialTheme.typography.bodySmall)
            } else {
                usbAudioScan.usbDevices.forEach { device ->
                    Column(Modifier.fillMaxWidth().padding(vertical = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(3.dp)) {
                        Text(device.productName, color = color, fontWeight = FontWeight.Medium,
                            style = MaterialTheme.typography.titleMedium)
                        Text("VID: %04X · PID: %04X".format(device.vendorId, device.productId),
                            color = muted, style = MaterialTheme.typography.bodySmall)
                        Text("Audio Control: ${if (device.hasAudioControl) "Yes" else "No"} · " +
                            "Audio Streaming: ${if (device.hasAudioStreaming) "Yes" else "No"}",
                            color = muted, style = MaterialTheme.typography.bodySmall)
                        Text("Isochronous OUT: ${if (device.hasIsochronousOutput) "Yes" else "No"} · " +
                            "Isochronous IN: ${if (device.hasIsochronousInput) "Yes" else "No"}",
                            color = muted, style = MaterialTheme.typography.bodySmall)
                    }
                    HorizontalDivider(color = muted.copy(alpha = .16f))
                }
            }
            Text("Android USB audio outputs: ${usbAudioScan.androidOutputs.size}",
                color = color, style = MaterialTheme.typography.labelMedium)
            usbAudioScan.androidOutputs.forEach { output ->
                Text("${output.productName} · type ${output.type} · rates " +
                    output.sampleRates.joinToString().ifBlank { "unspecified" },
                    color = muted, style = MaterialTheme.typography.bodySmall)
            }
            HorizontalDivider(color = muted.copy(alpha = .25f))
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("REPLAYGAIN", color = color, fontWeight = FontWeight.SemiBold,
                    style = MaterialTheme.typography.titleSmall)
                Text("Loudness normalization for Android-managed playback.", color = muted,
                    style = MaterialTheme.typography.bodySmall)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(0 to "Off", 1 to "Track", 2 to "Album").forEach { (mode, label) ->
                        FilterChip(
                            selected = replayGainMode == mode,
                            onClick = { replayGainMode = mode },
                            label = { Text(label) }
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text("Track preamp", color = color, style = MaterialTheme.typography.bodyMedium)
                        Text("%.1f dB".format(java.util.Locale.ROOT, replayGainTrackPreamp),
                            color = muted, style = MaterialTheme.typography.labelMedium)
                    }
                    val trackPreampSliderState = rememberSliderState(
                        value = replayGainTrackPreamp,
                        trackRange = -12f..12f
                    )
                    trackPreampSliderState.value = replayGainTrackPreamp
                    Slider(
                        state = trackPreampSliderState,
                        onValueChange = { replayGainTrackPreamp = it },
                        enabled = replayGainMode == 1
                    )
                }
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text("Album preamp", color = color, style = MaterialTheme.typography.bodyMedium)
                        Text("%.1f dB".format(java.util.Locale.ROOT, replayGainAlbumPreamp),
                            color = muted, style = MaterialTheme.typography.labelMedium)
                    }
                    val albumPreampSliderState = rememberSliderState(
                        value = replayGainAlbumPreamp,
                        trackRange = -12f..12f
                    )
                    albumPreampSliderState.value = replayGainAlbumPreamp
                    Slider(
                        state = albumPreampSliderState,
                        onValueChange = { replayGainAlbumPreamp = it },
                        enabled = replayGainMode == 2
                    )
                }
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text("Non-ReplayGain preamp", color = color, style = MaterialTheme.typography.bodyMedium)
                        Text("%.1f dB".format(java.util.Locale.ROOT, replayGainNonReplayGainPreamp),
                            color = muted, style = MaterialTheme.typography.labelMedium)
                    }
                    val nonReplayGainPreampSliderState = rememberSliderState(
                        value = replayGainNonReplayGainPreamp,
                        trackRange = -12f..12f
                    )
                    nonReplayGainPreampSliderState.value = replayGainNonReplayGainPreamp
                    Slider(
                        state = nonReplayGainPreampSliderState,
                        onValueChange = { replayGainNonReplayGainPreamp = it },
                        enabled = replayGainMode != 0
                    )
                    Text("Used only when the selected ReplayGain mode has no usable gain tag. Default: 0 dB.",
                        color = muted, style = MaterialTheme.typography.bodySmall)
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween) {
                    Column(Modifier.weight(1f)) {
                        Text("Prevent clipping", color = color, style = MaterialTheme.typography.bodyMedium)
                        Text("Limit positive gain using ReplayGain peak metadata.",
                            color = muted, style = MaterialTheme.typography.bodySmall)
                    }
                    Switch(
                        checked = replayGainPreventClipping,
                        onCheckedChange = { replayGainPreventClipping = it }
                    )
                }
                Text(
                    "ReplayGain affects Android AAudio playback only.\nUSB Direct bypasses ReplayGain.\nDAC compatibility may still require sample-rate, bit-depth, or sample-format conversion.",
                    color = muted, style = MaterialTheme.typography.bodySmall
                )
            }
        }


        SettingsPage.INFO_AUDIO -> {
            val active = isPlaying ||
                status.startsWith("Paused", ignoreCase = true) ||
                status.startsWith("Seeking", ignoreCase = true) ||
                status.startsWith("Switching", ignoreCase = true)
            val usbDirect = active && outputBackend == "USB Direct"
            val route = if (active) outputBackend else "—"
            val sampleRate = currentTag?.sampleRate?.takeIf { it > 0 }?.let { "$it Hz" } ?: "—"
            val bitDepth = currentTag?.bitDepth?.takeIf { it > 0 }?.let { "$it-bit" } ?: "—"
            val channels = currentTag?.channels?.takeIf { it > 0 }?.let {
                when (it) { 1 -> "Mono"; 2 -> "Stereo"; else -> "$it channels" }
            } ?: "—"
            val pcmFormat = decodedPcmFormat.takeIf { active && it.isNotBlank() } ?: "—"
            val resamplingLabel = when {
                !active -> "—"
                usbDirect -> if (outputResamplingRequired) "Yes · Flowery SRC" else "No"
                else -> "Android-managed"
            }
            val bitDepthConversionLabel = when {
                !active -> "—"
                usbDirect -> if (outputBitDepthConversionRequired) "Yes" else "No"
                else -> "Android-managed"
            }
            val sampleFormatConversionLabel = when {
                !active -> "—"
                usbDirect -> if (outputSampleFormatConversionRequired) "Yes" else "No"
                else -> "Android-managed"
            }
            val usbStatus = remember(usbPlaybackStatusJson) {
                runCatching { org.json.JSONObject(usbPlaybackStatusJson) }.getOrNull()
            }
            fun usbBoolean(key: String): Boolean? = usbStatus?.takeIf { it.has(key) && !it.isNull(key) }?.optBoolean(key)
            fun usbNumber(key: String): Double? = usbStatus?.takeIf { it.has(key) && !it.isNull(key) }?.optDouble(key)?.takeIf { it.isFinite() }
            val clockMode = usbStatus?.optString("clockNegotiationMode").orEmpty()
            val clockCompleted = usbBoolean("clockNegotiationCompleted") == true
            val clockVerified = usbBoolean("clockRateVerified") == true
            val clockConfidence = usbStatus?.optString("clockConfidence").orEmpty()
            val uacVersion = usbStatus?.optString("uacVersion").orEmpty().ifBlank {
                when {
                    clockMode.startsWith("UAC2") -> "UAC2"
                    clockMode.startsWith("UAC1") -> "UAC1"
                    else -> ""
                }
            }
            val rateConfirmation = usbStatus?.optString("rateConfirmation").orEmpty()
            val rateAuthority = usbStatus?.optString("rateAuthority").orEmpty()
            val requiredClockHz = usbNumber("requiredClockRateHz")?.toLong()
            val negotiatedClockHz = usbNumber("negotiatedClockRateHz")?.toLong()
            val transportConfidence = usbStatus?.optString("transportConfidence").orEmpty()
            val feedbackConfidence = usbStatus?.optString("feedbackConfidence").orEmpty()
            val interfaceNumber = usbNumber("interfaceNumber")?.toInt()
            val alternateSetting = usbNumber("alternateSetting")?.toInt()
            val clockLabel = when (clockConfidence) {
                "verified" -> if (uacVersion == "UAC1") {
                    "UAC1 · SET_CUR / GET_CUR verified"
                } else {
                    "UAC2 · GET_CUR / SET_CUR verified"
                }
                "read_only_matched" -> "UAC2 · read-only source matched GET_RANGE"
                "set_without_readback" -> "UAC1 · SET_CUR, readback unavailable"
                "descriptor_fixed" -> "UAC1 · fixed rate from descriptor"
                "incomplete" -> "Negotiation incomplete"
                else -> when {
                    !clockCompleted -> "Negotiation incomplete"
                    clockVerified -> if (uacVersion == "UAC1") {
                        "UAC1 · SET_CUR / GET_CUR verified"
                    } else {
                        "UAC2 · GET_CUR / SET_CUR verified"
                    }
                    clockMode == "UAC1_SET_CUR_UNVERIFIED" -> "UAC1 · SET_CUR, readback unavailable"
                    else -> "Negotiated · verification unavailable"
                }
            }
            val feedbackConfigured = usbBoolean("feedbackEndpointConfigured") == true
            val feedbackStale = usbBoolean("feedbackStale") != false
            val feedbackEstimate = usbNumber("feedbackEstimatedRateHz")
            val feedbackObserved = usbNumber("feedbackLastObservedRateHz")
            val feedbackAge = usbNumber("feedbackAgeMs")
            val feedbackCount = usbNumber("feedbackSampleCount")?.toLong()
            val feedbackRejected = usbNumber("feedbackRejectedSamples")?.toLong()
            val statusBitPerfect = usbBoolean("bitPerfectCandidate")
            val effectiveBitPerfect = statusBitPerfect ?: outputBitPerfectCandidate
            Text(
                if (active) "PLAYBACK ACTIVE" else "NO ACTIVE PLAYBACK",
                color = if (active) MaterialTheme.colorScheme.primary else muted,
                fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.labelMedium
            )
            Text(
                if (active) currentTag?.title?.ifBlank { audioSourceLabel } ?: audioSourceLabel
                else "Audio information is available while a track is loaded.",
                color = color, style = MaterialTheme.typography.bodyMedium
            )
            HorizontalDivider(color = muted.copy(alpha = .25f))
            AudioInfoSection("SOURCE", color, muted) {
                AudioInfoRow(
                    "File format",
                    currentTag?.fileType?.takeIf { it.isNotBlank() }
                        ?: when {
                            !active -> "—"
                            audioSourceLabel.contains("dsd", ignoreCase = true) -> "DSD (metadata limited)"
                            else -> "Metadata unavailable"
                        },
                    color,
                    muted
                )
                AudioInfoRow("Sample rate", sampleRate, color, muted)
                AudioInfoRow("Bit depth", bitDepth, color, muted)
                AudioInfoRow("Channels", channels, color, muted)
                AudioInfoRow("Bitrate", currentTag?.bitrateKbps?.takeIf { it > 0 }?.let { "$it kbps" } ?: "—", color, muted)
            }
            AudioInfoSection("DECODER / PCM", color, muted) {
                AudioInfoRow("Decoder", if (currentTag != null || (active && decodedSampleRateHz > 0)) "Symphonia" else "—", color, muted)
                AudioInfoRow("Decoded sample rate", decodedSampleRateHz.takeIf { active && it > 0 }?.let { "$it Hz" } ?: "—", color, muted)
                AudioInfoRow("Decoded PCM format", pcmFormat, color, muted)
                AudioInfoRow("Resampling", resamplingLabel, color, muted)
                AudioInfoRow("Bit-depth conversion", bitDepthConversionLabel, color, muted)
                AudioInfoRow("Sample-format conversion", sampleFormatConversionLabel, color, muted)
                AudioInfoRow("Flowery DSP", if (currentTag != null || (active && decodedSampleRateHz > 0)) "Off" else "—", color, muted)
            }
            AudioInfoSection("OUTPUT", color, muted) {
                AudioInfoRow("Backend", route, color, muted)
                AudioInfoRow("Device", if (!active) "—" else if (usbDirect) usbAudioScan.usbDevices.firstOrNull()?.productName ?: detectedOutput.displayName else detectedOutput.displayName, color, muted)
                AudioInfoRow("Selected output sample rate", outputSampleRateHz.takeIf { active && it > 0 }?.let { "$it Hz" } ?: "—", color, muted)
                AudioInfoRow("Output bit depth", outputBitDepth.takeIf { active && it > 0 }?.let { "$it-bit" } ?: "—", color, muted)
                AudioInfoRow("Output format", outputPcmFormat.takeIf { active && it.isNotBlank() } ?: "—", color, muted)
                if (usbDirect) {
                    AudioInfoRow("USB Audio Class", uacVersion.ifBlank { "—" }, color, muted)
                    AudioInfoRow(
                        "Streaming alternate",
                        if (interfaceNumber != null && alternateSetting != null) {
                            "Interface $interfaceNumber · alternate $alternateSetting"
                        } else "—",
                        color, muted
                    )
                    AudioInfoRow("Clock negotiation", clockLabel, color, muted)
                    AudioInfoRow(
                        "Clock confidence",
                        when (clockConfidence) {
                            "verified" -> "Verified"
                            "read_only_matched" -> "Read-only matched"
                            "set_without_readback" -> "Set without readback"
                            "descriptor_fixed" -> "Descriptor fixed"
                            "incomplete" -> "Incomplete"
                            else -> clockConfidence.ifBlank { "—" }
                        },
                        color, muted
                    )
                    AudioInfoRow(
                        "Required clock rate",
                        requiredClockHz?.let { "$it Hz" } ?: "—",
                        color, muted
                    )
                    AudioInfoRow(
                        "Negotiated clock rate",
                        negotiatedClockHz?.let { "$it Hz" } ?: "—",
                        color, muted
                    )
                    AudioInfoRow(
                        "Rate confirmation",
                        when (rateConfirmation) {
                            "confirmed" -> "Confirmed"
                            "set_without_readback" -> "Set without readback"
                            "pending" -> "Pending"
                            "unconfirmed" -> "Unconfirmed"
                            else -> rateConfirmation.ifBlank { "—" }
                        } + if (rateAuthority.isNotBlank()) " · $rateAuthority" else "",
                        color, muted
                    )
                    AudioInfoRow("Feedback endpoint", if (feedbackConfigured) "Configured" else "Not configured", color, muted)
                    AudioInfoRow(
                        "Feedback confidence",
                        when (feedbackConfidence) {
                            "locked" -> "Locked"
                            "acquiring" -> "Acquiring"
                            "stale" -> "Stale"
                            "implicit_nominal" -> "Implicit · nominal rate"
                            "not_configured" -> "Not configured"
                            "failed" -> "Failed"
                            else -> feedbackConfidence.ifBlank {
                                when {
                                    !feedbackConfigured -> "Not configured"
                                    feedbackCount == null || feedbackCount == 0L -> "Acquiring"
                                    feedbackStale -> "Stale"
                                    else -> "Locked"
                                }
                            }
                        },
                        color, muted
                    )
                    AudioInfoRow("Feedback estimate", feedbackEstimate?.let { "%.3f Hz".format(java.util.Locale.ROOT, it) } ?: "No sample", color, muted)
                    AudioInfoRow("Last feedback observation", feedbackObserved?.let { "%.3f Hz".format(java.util.Locale.ROOT, it) } ?: "—", color, muted)
                    AudioInfoRow("Feedback telemetry", when {
                        !feedbackConfigured -> "Unavailable · no endpoint"
                        feedbackCount == null || feedbackCount == 0L -> "Waiting for samples"
                        feedbackStale -> "Stale · " + (feedbackAge?.toLong() ?: 0L) + " ms old"
                        else -> "Fresh · " + (feedbackAge?.toLong() ?: 0L) + " ms old"
                    }, color, muted)
                    AudioInfoRow("Feedback samples", "${feedbackCount ?: 0} accepted · ${feedbackRejected ?: 0} rejected", color, muted)
                    AudioInfoRow(
                        "Transport confidence",
                        when (transportConfidence) {
                            "high" -> "High"
                            "medium" -> "Medium"
                            "low" -> "Low"
                            "incomplete" -> "Incomplete"
                            else -> transportConfidence.ifBlank { "—" }
                        },
                        color, muted
                    )
                    AudioInfoRow("Transfer type", "— · not exposed", color, muted)
                    AudioInfoRow(
                        "Bit-perfect",
                        if (effectiveBitPerfect) "Candidate · not verified" else "Not bit-perfect",
                        color, muted
                    )
                }
            }
            if (usbDirect) {
                Text(
                    "Clock confidence and negotiated rate are separate from the selected output tuple. Feedback observations describe the explicit-feedback endpoint only. UAC2 rates remain provisional until clock negotiation confirms them. Bit-perfect stays a software candidate until end-to-end hardware verification.",
                    color = muted, style = MaterialTheme.typography.bodySmall
                )
            }
        }
        SettingsPage.LIBRARY -> {
            Text(stringResource(R.string.folder_selection), color = color, fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.titleSmall)
            Text(stringResource(R.string.folder_removal_explanation),
                color = muted, style = MaterialTheme.typography.bodySmall)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = addFolder,
                    enabled = !libraryScanActive,
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary),
                    shape = RoundedCornerShape(28.dp)
                ) {
                    Icon(Icons.Default.Add, null)
                    Text(stringResource(R.string.add))
                }
                val scanInProgress = libraryScanActive
                val scanTransition = rememberInfiniteTransition(label = "library-scan")
                val scanRotation by scanTransition.animateFloat(
                    initialValue = 0f,
                    targetValue = 360f,
                    animationSpec = infiniteRepeatable(
                        animation = tween(durationMillis = 900, easing = LinearEasing),
                        repeatMode = RepeatMode.Restart
                    ),
                    label = "scan-rotation"
                )
                Button(
                    onClick = scan,
                    enabled = !scanInProgress,
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary),
                    shape = RoundedCornerShape(28.dp)
                ) {
                    Icon(Icons.Default.Refresh, null,
                        modifier = Modifier.graphicsLayer { rotationZ = if (scanInProgress) scanRotation else 0f })
                    Text(if (scanInProgress) " " + stringResource(R.string.scanning) else " " + stringResource(R.string.scan))
                }
            }
            Text(pluralStringResource(R.plurals.folders_in_library, folders.size, folders.size), color = muted,
                style = MaterialTheme.typography.labelSmall)
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)
            ) {
                Column(
                    Modifier.fillMaxWidth().padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Text(stringResource(R.string.library_scan), color = color, fontWeight = FontWeight.SemiBold,
                        style = MaterialTheme.typography.labelMedium)
                    Text(
                        localizedLibraryScanStatus(resourceContext, libraryScanStatus),
                        color = if (libraryScanActive) MaterialTheme.colorScheme.primary else muted,
                        style = MaterialTheme.typography.bodySmall
                    )
                    Text(
                        if (libraryScanActive) {
                            stringResource(R.string.indexed_entries_configured_folders, tracks.size, folders.count { it.enabled })
                        } else {
                            stringResource(R.string.indexed_tracks_folders, tracks.size, folders.count { it.enabled })
                        },
                        color = muted,
                        style = MaterialTheme.typography.labelSmall
                    )
                    if (libraryScanActive) {
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                }
            }
            folders.forEach { folder ->
                Row(
                    Modifier.fillMaxWidth().padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(Modifier.weight(1f).padding(end = 8.dp)) {
                        Text(
                            folder.name,
                            color = color,
                            fontWeight = FontWeight.Medium,
                            style = MaterialTheme.typography.titleMedium,
                            maxLines = 1
                        )
                        Text(
                            if (folder.enabled) stringResource(R.string.included_in_library) else stringResource(R.string.disabled),
                            color = muted,
                            style = MaterialTheme.typography.bodySmall
                        )
                    }
                    IconButton(onClick = { removeFolder(folder) }, enabled = !libraryScanActive) {
                        Icon(
                            Icons.Default.Close,
                            resourceContext.getString(R.string.remove_folder_from_flowery),
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(25.dp)
                        )
                    }
                }
            }
            if (folders.isEmpty()) Text(stringResource(R.string.no_folders_added_settings),
                color = muted)
        }
        SettingsPage.APPEARANCE -> {
            Text(stringResource(R.string.theme), color = color, fontWeight = FontWeight.SemiBold)
            listOf(
                "Light" to stringResource(R.string.light),
                "Dark" to stringResource(R.string.dark),
                "System" to stringResource(R.string.system)
            ).forEach { (option, label) ->
                Row(Modifier.fillMaxWidth().clickable { changeTheme(option) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(theme == option, { changeTheme(option) }); Text(label, color = color)
                }
            }
            HorizontalDivider(color = muted.copy(alpha = .25f))
            Text(stringResource(R.string.language), color = color, fontWeight = FontWeight.SemiBold)
            Text(stringResource(R.string.select_language), color = muted)
            val languageCodes = stringArrayResource(R.array.app_language_codes)
            val languageLabels = stringArrayResource(R.array.app_language_labels)
            languageCodes.zip(languageLabels).forEach { (code, label) ->
                Row(
                    Modifier.fillMaxWidth().clickable { changeLanguage(code) }.padding(vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    RadioButton(selected = language == code, onClick = { changeLanguage(code) })
                    Text(label, color = color)
                }
            }
        }
        SettingsPage.OTHER -> {
            Text(stringResource(R.string.text_encoding), color = color, fontWeight = FontWeight.SemiBold)
            Text(stringResource(R.string.text_encoding_description), color = muted)
            Box {
                OutlinedButton(onClick = { encodingExpanded = true }) {
                    Text(libraryEncoding, color = color)
                    Icon(Icons.Default.ArrowDropDown, contentDescription = resourceContext.getString(R.string.choose_text_encoding), tint = color)
                }
                DropdownMenu(
                    expanded = encodingExpanded,
                    onDismissRequest = { encodingExpanded = false },
                    modifier = Modifier.heightIn(max = 360.dp),
                    containerColor = MaterialTheme.colorScheme.surface,
                    tonalElevation = 2.dp,
                    shadowElevation = 8.dp
                ) {
                    availableEncodings.forEach { encoding ->
                        DropdownMenuItem(
                            text = { Text(encoding, color = MaterialTheme.colorScheme.onSurface) },
                            onClick = {
                                changeEncoding(encoding)
                                encodingExpanded = false
                            }
                        )
                    }
                }
            }
            Text(stringResource(R.string.rescan_after_encoding_change), color = muted, style = MaterialTheme.typography.bodySmall)
            HorizontalDivider(color = muted.copy(alpha = .25f))
            SettingCard(stringResource(R.string.battery_optimization), stringResource(R.string.open_android_battery_settings), color, muted, Icons.Default.BatteryFull, battery)
        }
        SettingsPage.ABOUT -> {
            SettingCard("Open Source", "Libraries and licenses used by Flowery", color, muted, Icons.Default.Code) { navigate(SettingsPage.OPEN_SOURCE) }
            SettingCard(stringResource(R.string.translator), stringResource(R.string.translation_credits), color, muted, Icons.Default.Translate) { navigate(SettingsPage.TRANSLATOR) }
            SettingCard(stringResource(R.string.contributor), stringResource(R.string.project_contributors), color, muted, Icons.Default.Groups) { navigate(SettingsPage.CONTRIBUTORS) }
            SettingCard(stringResource(R.string.update), stringResource(R.string.open_github_releases), color, muted, Icons.Default.SystemUpdate, update)
        }
        SettingsPage.OPEN_SOURCE -> {
            Text(stringResource(R.string.open_source_dependencies_description), color = muted, style = MaterialTheme.typography.bodySmall)
            Text("RUST / NATIVE RUNTIME", color = color, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
            OpenSourceEntry("WavPack libwavpack", "5.9.0", "Native .wv lossless audio decoding through the official C library", "Copyright (c) 1998–2025 David Bryant and contributors", "BSD-3-Clause", listOf("licenses/license-wavpack.txt"), "https://github.com/dbry/WavPack/tree/5.9.0", color, muted)
            OpenSourceEntry("Symphonia", "0.6.1", "Audio demuxing and decoding", "The Project Symphonia Developers", "MPL-2.0", listOf("licenses/license-symphonia.txt", "licenses/license-MPL-2.0.txt"), null, color, muted)
            OpenSourceEntry("Symphonia Opus", "0.1.1", "Pure-Rust Opus decoding", "The Project Symphonia Developers; embedded RFC excerpts retain IETF Trust and RFC-author attribution", "MPL-2.0", listOf("licenses/license-symphonia-opus.txt", "licenses/license-MPL-2.0.txt"), null, color, muted)
            OpenSourceEntry("dsd-pcm", "=0.1.0", "DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking", "otoya-studio contributors", "MIT OR Apache-2.0", listOf("licenses/license-dsd-pcm.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("dsd-file", "=0.1.0", "Streaming DSF and DSDIFF reader", "otoya-studio contributors", "MIT OR Apache-2.0", listOf("licenses/license-dsd-file.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("dsd-dst", "=0.1.0", "Lossless DST frame decoding", "otoya-studio contributors", "MIT OR Apache-2.0", listOf("licenses/license-dsd-dst.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("Lofty", "0.26.0", "Audio metadata and tag reading/writing", "Serial and Lofty contributors", "MIT OR Apache-2.0", listOf("licenses/license-lofty.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("jni", "0.22.5", "Rust/JVM native interface", "Josh Chase and JNI-RS contributors", "MIT OR Apache-2.0", listOf("licenses/license-jni.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("serde", "1.x", "Data serialization", "Erick Tryzelaar, David Tolnay, and contributors", "MIT OR Apache-2.0", listOf("licenses/license-serde.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("serde_json", "1.x", "JSON serialization", "David Tolnay and contributors", "MIT OR Apache-2.0", listOf("licenses/license-serde-json.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("yaml_serde", "0.10", "Serde-compatible YAML parsing for lyrics", "YAML Organization; original serde_yaml work by David Tolnay", "MIT OR Apache-2.0", listOf("licenses/license-yaml-serde.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("base64", "0.23.1", "Embedded artwork encoding", "Copyright (c) 2015 Alice Maz", "MIT OR Apache-2.0", listOf("licenses/license-base64.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("libc", "0.2.x", "Android native system bindings", "The Rust Project Developers", "MIT OR Apache-2.0", listOf("licenses/license-libc.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("rtrb", "0.4.1", "Bounded single-producer/single-consumer PCM transport", "Matthias Geier and rtrb contributors", "MIT OR Apache-2.0", listOf("licenses/license-rtrb.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("libusb1-sys", "0.7.x", "Rust bindings for USB host transport", "Copyright (c) 2015 David Cuddeback; 2019 Ilya Averyanov", "MIT", listOf("licenses/license-libusb1-sys.txt", "licenses/license-MIT.txt"), null, color, muted)
            OpenSourceEntry("ureq", "3.6.0", "HTTPS client for lyrics lookup", "Sean McArthur and ureq contributors", "MIT OR Apache-2.0", listOf("licenses/license-ureq.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("url", "2.x", "URL parsing and form encoding", "Servo Project Developers and contributors", "MIT OR Apache-2.0", listOf("licenses/license-url.txt", "licenses/license-MIT.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("libusb", "1.0.30", "Shared native USB host library", "libusb project contributors", "LGPL-2.1-or-later", listOf("licenses/license-libusb.txt", "licenses/license-LGPL-2.1.txt"), "https://github.com/libusb/libusb/releases/tag/v1.0.30", color, muted)
            HorizontalDivider(color = muted.copy(alpha = .25f))
            Text("ANDROID APPLICATION RUNTIME", color = color, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
            OpenSourceEntry("Jetpack Compose", "BOM 2026.12.00", "Compose UI, Material 3 and extended icons", "Android Open Source Project contributors", "Apache-2.0", listOf("licenses/license-jetpack-compose.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("Compose UI Tooling Preview", "BOM 2026.12.00", "Compose preview annotations", "Android Open Source Project contributors", "Apache-2.0", listOf("licenses/license-compose-ui-tooling-preview.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("Activity Compose", "1.13.1", "Android activity integration", "Android Open Source Project contributors", "Apache-2.0", listOf("licenses/license-activity-compose.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("AndroidX Core", "1.20.0", "Android platform compatibility utilities", "Android Open Source Project contributors", "Apache-2.0", listOf("licenses/license-androidx-core.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("AndroidX Core KTX", "1.20.0", "Kotlin AndroidX compatibility utilities", "Android Open Source Project contributors", "Apache-2.0", listOf("licenses/license-androidx-core-ktx.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            OpenSourceEntry("DocumentFile", "1.1.0", "Document provider access", "Android Open Source Project contributors", "Apache-2.0", listOf("licenses/license-documentfile.txt", "licenses/license-Apache-2.0.txt"), null, color, muted)
            HorizontalDivider(color = muted.copy(alpha = .25f))
            Text("BUNDLED FONT / PLATFORM API", color = color, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
            OpenSourceEntry("Inter", "Bundled variable font", "Application typography", "2020 The Inter Project Authors", "OFL-1.1", listOf("licenses/license-inter.txt", "licenses/license-OFL-1.1.txt"), null, color, muted)
            Detail("AAudio", "Android NDK platform API · not bundled as a third-party library\nPlatform attribution: Android Open Source Project", color, muted)
            Text("Copyright attributions identify upstream projects and notices; they do not imply sole ownership. Transitive dependencies retain their own upstream notices.", color = muted, style = MaterialTheme.typography.bodySmall)
        }
        SettingsPage.TRANSLATOR -> Text(stringResource(R.string.translator_credits_pending), color = muted)
        SettingsPage.CONTRIBUTORS -> Text(stringResource(R.string.contributor_credits_pending), color = muted)
    }
}
@Composable
private fun AudioInfoSection(title: String, color: Color, muted: Color, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(
            title, color = MaterialTheme.colorScheme.primary,
            fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.labelLarge,
            modifier = Modifier.fillMaxWidth()
                .background(MaterialTheme.colorScheme.primary.copy(alpha = .09f), RoundedCornerShape(12.dp))
                .padding(horizontal = 12.dp, vertical = 10.dp)
        )
        content()
    }
}

@Composable
private fun AudioInfoRow(label: String, value: String, color: Color, muted: Color) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(label, modifier = Modifier.weight(1f), color = muted, style = MaterialTheme.typography.bodyMedium)
        Text(value, color = color, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
    }
    HorizontalDivider(color = muted.copy(alpha = .14f))
}

@Composable
private fun AudioFlowCard(
    title: String, active: Boolean, subtitle: String, stages: List<String>,
    color: Color, muted: Color
) {
    Card(
        Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(
            containerColor = if (active) Color(0xFF2EAD68).copy(alpha = .10f)
                else color.copy(alpha = .06f)
        )
    ) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, modifier = Modifier.weight(1f), color = color,
                    fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleSmall)
                if (active) Text("ACTIVE", color = Color(0xFF2EAD68),
                    fontWeight = FontWeight.Bold, style = MaterialTheme.typography.labelSmall)
            }
            Text(subtitle, color = muted, style = MaterialTheme.typography.bodySmall)
            stages.forEachIndexed { index, stage ->
                Text(stage, modifier = Modifier.fillMaxWidth()
                    .background(color.copy(alpha = .07f), RoundedCornerShape(10.dp))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                    color = color, style = MaterialTheme.typography.bodySmall)
                if (index != stages.lastIndex) {
                    Icon(Icons.Default.ArrowDownward, contentDescription = "Next audio stage",
                        tint = muted, modifier = Modifier.align(Alignment.CenterHorizontally).size(18.dp))
                }
            }
        }
    }
}

@Composable
private fun SettingCard(title: String, subtitle: String, color: Color, muted: Color,
    icon: androidx.compose.ui.graphics.vector.ImageVector = Icons.Default.ChevronRight, action: () -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().clickable(onClick = action)
                .padding(horizontal = 4.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(22.dp))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, color = color, style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Medium)
                Text(subtitle, color = muted, style = MaterialTheme.typography.bodySmall)
            }
            Icon(Icons.Default.ChevronRight, contentDescription = null, tint = muted)
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
    }
}


@Composable
private fun OpenSourceEntry(
    name: String, version: String, purpose: String, copyright: String,
    license: String, assetPaths: List<String>, sourceUrl: String?, color: Color, muted: Color
) {
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    val resourceContext = remember(context, configuration) { context.createConfigurationContext(configuration) }
    var licenseText by remember(assetPaths) { mutableStateOf<String?>(null) }
    var licenseError by remember(assetPaths) { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxWidth().padding(vertical = 9.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(name, color = color, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)
        Text(version, color = muted, style = MaterialTheme.typography.labelMedium)
        Text(purpose, color = muted, style = MaterialTheme.typography.bodySmall)
        Text("Copyright: $copyright", color = muted, style = MaterialTheme.typography.bodySmall)
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = {
                licenseError = null
                licenseText = runCatching {
                    assetPaths.joinToString("\n\n") { path ->
                        context.assets.open(path).bufferedReader(Charsets.UTF_8).use { it.readText() }
                    }
                }.getOrElse { licenseError = "Unable to load the bundled license text."; null }
            }, contentPadding = PaddingValues(horizontal = 0.dp, vertical = 2.dp)) { Text("License · $license") }
            if (sourceUrl != null) TextButton(onClick = {
                try {
                    context.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(sourceUrl)))
                } catch (_: android.content.ActivityNotFoundException) {
                    android.widget.Toast.makeText(context, resourceContext.getString(R.string.no_app_available_source), android.widget.Toast.LENGTH_SHORT).show()
                }
            }, contentPadding = PaddingValues(horizontal = 0.dp, vertical = 2.dp)) { Text("Source") }
        }
    }
    val visibleLicense = licenseText
    if (visibleLicense != null || licenseError != null) AlertDialog(
        onDismissRequest = { licenseText = null; licenseError = null },
        containerColor = MaterialTheme.colorScheme.surface,
        titleContentColor = MaterialTheme.colorScheme.onSurface,
        textContentColor = MaterialTheme.colorScheme.onSurface,
        title = { Text("$name · $license", color = MaterialTheme.colorScheme.onSurface) },
        text = {
            if (visibleLicense != null) Text(visibleLicense, Modifier.fillMaxWidth().heightIn(max = 480.dp).verticalScroll(rememberScrollState()), style = MaterialTheme.typography.bodySmall)
            else Text(licenseError.orEmpty())
        },
        confirmButton = { TextButton(onClick = { licenseText = null; licenseError = null }) { Text(stringResource(R.string.close)) } }
    )
}

@Composable
private fun Detail(title: String, value: String, color: Color, muted: Color) {
    Column(Modifier.fillMaxWidth().padding(vertical = 7.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(title, color = color, fontWeight = FontWeight.SemiBold); Text(value, color = muted)
    }
}


@Composable
internal fun Heading(title: String, color: Color) {
    Text(
        text = title,
        color = color,
        style = MaterialTheme.typography.titleLarge,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1
    )
}

private fun localizedLibraryScanStatus(resourceContext: android.content.Context, source: String): String {
    val replacements = listOf(
        "No library scan has been run" to R.string.library_scan_not_run,
        "Refreshing library folder…" to R.string.refreshing_library_folder,
        "Scanning selected folders…" to R.string.scanning_selected_folders,
        "Folder refresh complete" to R.string.folder_refresh_complete,
        "Scan complete" to R.string.scan_complete,
        "Folder refresh failed" to R.string.folder_refresh_failed,
        "Scan failed" to R.string.scan_failed,
        "audio entries" to R.string.audio_entries
    )
    return replacements.fold(source) { current, (english, resourceId) ->
        current.replace(english, resourceContext.getString(resourceId))
    }
}
