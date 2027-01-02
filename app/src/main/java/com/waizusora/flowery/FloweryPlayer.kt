package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import android.util.Log
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread
import kotlin.math.abs

class FloweryPlayer(private val context: Context, private val onState: (String) -> Unit) {
    companion object {
        private const val DECODE_CHUNK_FRAMES = 8_192
        private const val DUCK_GAIN = 0.25f
        private const val PREVIOUS_WORKER_JOIN_TIMEOUT_MS = 15_000L
    }

    private var worker: Thread? = null
    private val volumeController = OutputVolumeController(context)
    private val dacHardwareVolume = UsbDacHardwareVolume(context)
    private val sourceResolver = AudioSourceResolver(context)
    private val aaudioQueueOutputOwner = AAudioQueueOutputOwner(JniAAudioQueueOutputNative())

    private fun pcmFormatLabel(bits: Int, dataFormat: Int): String = when (dataFormat) {
        1 -> "Signed PCM $bits-bit"
        2 -> "Unsigned PCM8"
        3 -> "IEEE Float32"
        else -> if (bits > 0) "$bits-bit PCM" else "—"
    }

    private val stopped = AtomicBoolean(false)
    private val pauseRequested = AtomicBoolean(false)
    private val outputLifecycleLock = Any()
    @Volatile private var outputReady = false
    private val playbackGeneration = AtomicInteger(0)
    @Volatile private var lastAaudioBoundaryGeneration = -1
    @Volatile private var lastAaudioBoundaryAtNanos = 0L
    @Volatile private var lastAaudioBoundaryQueuedDurationMs: Long? = null
    @Volatile private var lastAaudioBoundaryCounters: AAudioHandoffCounterSnapshot? = null
    @Volatile private var softwareVolume = 1f
    @Volatile private var outputDucked = false
    @Volatile private var outputSampleRate = 0
    @Volatile private var outputBitDepth = 0
    @Volatile private var decodedSampleRate = 0
    @Volatile private var decodedPcmFormat = "—"
    @Volatile private var outputPcmFormat = "—"
    @Volatile private var outputResamplingRequired = false
    @Volatile private var outputBitDepthConversionRequired = false
    @Volatile private var outputSampleFormatConversionRequired = false
    @Volatile private var outputBitPerfectCandidate = false
    @Volatile private var outputDurationMs = 0L
    @Volatile private var decoderHandle = 0L
    @Volatile private var nativeSessionHandle = 0L
    @Volatile private var usbPlaybackSession: UsbNativePlaybackSession? = null
    @Volatile private var usbRouteActive = false
    @Volatile private var paused = false
    private val pendingSeekMs = AtomicLong(-1L)
    @Volatile private var activeSegmentStartMs = 0L
    @Volatile private var activeSegmentEndMs = -1L
    /** Last successful standalone DAC volume detection (null when none). */
    @Volatile private var standaloneDacVolume: UsbDacHardwareVolume.Detection? = null
    @Volatile private var standaloneVolumeVerified = false
    @Volatile private var safeUsbVolumeInitialized = false

    /**
     * Applies volume according to the active output path.
     *
     * - USB Direct (libusb): Feature Unit via the open session.
     * - Otherwise, if a permitted USB DAC advertises a writable Feature Unit:
     *   short-lived control transfers via [UsbDacHardwareVolume].
     * - Fallback: Android STREAM_MUSIC system volume.
     */
    fun setVolume(value: Float) {
        val requested = value.coerceIn(0f, 1f)
        if (usbRouteActive) {
            val session = usbPlaybackSession ?: return
            val result = session.setVolumeFraction(requested)
            if (result.isFailure) {
                Log.w(
                    "FloweryUsbNative",
                    "USB_VOLUME_UNAVAILABLE requestedFraction=$requested reason=${result.exceptionOrNull()?.message}"
                )
            }
            return
        }
        val detection = standaloneDacVolume ?: dacHardwareVolume.detect()?.also { standaloneDacVolume = it }
        if (detection != null && !safeUsbVolumeInitialized) applyStandaloneSafeStartupVolume(detection)
        if (detection != null && detection.writable) {
            val result = dacHardwareVolume.setVolumeFraction(detection.deviceName, requested)
            result.onSuccess {
                standaloneDacVolume = it
                standaloneVolumeVerified = true
            }.onFailure { error ->
                Log.w(
                    "FloweryUsbVolume",
                    "USB_DAC_VOLUME_SET_FAILED requestedFraction=$requested reason=${error.message}"
                )
            }
            return
        }
        volumeController.setSystemVolume(requested)
        softwareVolume = 1f
    }



    fun setDucked(ducked: Boolean) {
        outputDucked = ducked
        applyOutputVolume()
    }

    private fun applyOutputVolume() {
        // Software gain/ducking is intentionally unavailable on USB Direct. Bit-perfect eligibility is reported separately.
        val gain = OutputVolumePolicy.nativeGain(usbRouteActive, outputDucked, DUCK_GAIN)
        if (usbRouteActive) return
        NativeAudio.nativeSetOutputVolume(softwareVolume * gain)
    }

    internal fun play(uri: Uri, segmentStartMs: Long = 0L, segmentEndMs: Long? = null, startPaused: Boolean = false, initialPositionMs: Long = 0L, preparedResources: PreparedPlaybackResources? = null, retainOutputForNextTrack: Boolean = false, correctionUri: Uri? = null) {
        val previousWorker = worker
        stop(preserveRetainedOutput = true)
        stopped.set(false)
        pauseRequested.set(startPaused)
        outputReady = false
        pendingSeekMs.set(initialPositionMs.coerceAtLeast(0L).takeIf { it > 0L } ?: -1L)
        activeSegmentStartMs = segmentStartMs.coerceAtLeast(0L)
        activeSegmentEndMs = segmentEndMs ?: -1L
        val generation = playbackGeneration.incrementAndGet()
        worker = thread(name = "FloweryStreamPlayer") {
            try {
                // Keep decoding below the real-time AAudio callback thread to reduce scheduler contention.
                android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_DEFAULT)
            } catch (error: Throwable) {
                Log.w("FloweryPlayer", "Unable to set decoder worker thread priority", error)
            }
            var sourceDescriptor: PlaybackSourceDescriptor? = null
            var handle = 0L
            var sessionHandle = 0L
            var sessionFailed = false
            var completedNormally = false
            var outputRetainedForQueue = false
            try {
                previousWorker?.let { previous ->
                    if (previous !== Thread.currentThread()) {
                        val waitStartedMs = android.os.SystemClock.elapsedRealtime()
                        Log.i(
                            "FloweryDiagnostics",
                            "PLAYBACK_REPLACEMENT_WAIT_BEGIN generation=$generation previousThread=${previous.name}"
                        )
                        previous.join(PREVIOUS_WORKER_JOIN_TIMEOUT_MS)
                        val waitedMs = android.os.SystemClock.elapsedRealtime() - waitStartedMs
                        Log.i(
                            "FloweryDiagnostics",
                            "PLAYBACK_REPLACEMENT_WAIT_END generation=$generation previousThread=${previous.name} waitedMs=$waitedMs alive=${previous.isAlive}"
                        )
                        check(!previous.isAlive) {
                            "The previous playback session did not release its output device within ${PREVIOUS_WORKER_JOIN_TIMEOUT_MS} ms."
                        }
                    }
                }
                onState(if (preparedResources == null) "Opening audio stream…" else "Starting prefetched audio…")
                // Apply the current persisted ReplayGain configuration for every
                // playback session, including a decoder prepared before a route change.
                // USB Direct bypasses ReplayGain. Bit-perfect eligibility is assessed separately.
                check(ReplayGainPreferences.apply(context)) {
                    "ReplayGain preferences could not be applied to the native audio engine."
                }
                val sourceRate: Int
                val channels: Int
                val sourceBits: Int
                val sourceDataFormat: Int
                if (preparedResources != null) {
                    // The prefetch slot transferred exclusive ownership to this worker.
                    // Its decoder/session and SAF descriptor remain alive until finally.
                    handle = preparedResources.decoderHandle
                    sessionHandle = preparedResources.sessionHandle
                    sourceRate = preparedResources.sourceSampleRateHz
                    channels = preparedResources.channels
                    sourceBits = preparedResources.sourceValidBits
                    sourceDataFormat = preparedResources.sourceDataFormat
                    check(handle != 0L && sessionHandle != 0L) {
                        "The prefetched decoder or playback session is no longer valid."
                    }
                } else {
                    val openedSourceDescriptor = PlaybackSourceDescriptor.open(
                        context, uri, sourceResolver::resolveExtension, correctionUri,
                    )
                    sourceDescriptor = openedSourceDescriptor
                    handle = NativeAudio.nativeCreateStreamDecoder(
                        openedSourceDescriptor.fileDescriptor, openedSourceDescriptor.correctionFileDescriptor,
                        openedSourceDescriptor.extension,
                    )
                    check(handle != 0L) { "The native decoder could not be created" }
                    val preparedSession = NativeAudio.nativePreparePlaybackSession(handle)
                    check(preparedSession.size == 6) { "Rust returned an invalid prepared playback session" }
                    sessionHandle = preparedSession[0]
                    sourceRate = preparedSession[2].toInt()
                    channels = preparedSession[3].toInt()
                    sourceBits = preparedSession[4].toInt()
                    sourceDataFormat = preparedSession[5].toInt()
                    check(sessionHandle != 0L) { "The native playback session could not be created" }
                    check(NativeAudio.nativePlaybackSessionCommand(sessionHandle, 1).toInt() == 0) {
                        "The native playback session could not enter the prepared state"
                    }
                }
                decoderHandle = handle
                nativeSessionHandle = sessionHandle
                if (stopped.get() || playbackGeneration.get() != generation) return@thread
                usbRouteActive = AndroidOutputRouteResolver(context).detectCurrent() == AndroidOutputTarget.USB
                decodedSampleRate = sourceRate
                decodedPcmFormat = pcmFormatLabel(sourceBits, sourceDataFormat)
                check(sourceRate > 0 && channels in 1..8) {
                    "The decoder returned an unsupported audio format; Flowery accepts 1-8 channels."
                }
                check(NativeAudio.nativePlaybackSessionCommand(sessionHandle, 2).toInt() == 0) {
                    "The native playback session could not enter the running state"
                }
                if (stopped.get() || playbackGeneration.get() != generation) return@thread
                val routeResolver = AndroidOutputRouteResolver(context)
                // Android's connected output-device inventory is the sole routing authority.
                val selectedTarget = routeResolver.detectCurrent()
                val openedUsbDeviceId = routeResolver.resolve(selectedTarget).deviceId
                usbRouteActive = selectedTarget == AndroidOutputTarget.USB
                if (selectedTarget == AndroidOutputTarget.USB && aaudioQueueOutputOwner.phase() != AAudioQueueOutputOwner.Phase.CLOSED) {
                    // A retained Android-managed stream must not remain open during USB Direct playback.
                    aaudioQueueOutputOwner.close()
                }
                if (selectedTarget == AndroidOutputTarget.USB) {
                    check(segmentEndMs == null) {
                        "Native USB playback currently does not support bounded CUE segments; refusing to play past the selected segment."
                    }
                    usbRouteActive = true
                    val queuedSeek = pendingSeekMs.getAndSet(-1L)
                    val relativeStartMs = if (queuedSeek >= 0L) queuedSeek else initialPositionMs
                    val targetPositionMs = segmentStartMs + relativeStartMs.coerceAtLeast(0L)
                    var actualStartPositionMs = targetPositionMs
                    if (targetPositionMs > 0L) {
                        actualStartPositionMs = NativeAudio.nativeSeekStreamDecoder(handle, targetPositionMs)
                        check(actualStartPositionMs >= 0L) {
                            "Unable to seek the decoder to the requested USB playback start position"
                        }
                    }
                    val dsdUsbMode = DsdUsbPreferences.read(context)
                    val transportMode = dsdUsbMode.toTransportMode()
                    var directUsb = UsbNativePlaybackSession.open(
                        context, handle, sourceRate, channels, sourceBits, sourceDataFormat,
                        dsdTransportMode = transportMode
                    ).getOrThrow()
                    usbPlaybackSession = directUsb
                    val applySafeStartupVolume = !safeUsbVolumeInitialized
                    val initialUsbStart = directUsb.start(
                        actualStartPositionMs,
                        applySafeStartupVolume = applySafeStartupVolume
                    )
                    if (initialUsbStart.isFailure && directUsb.canFallbackToPcmOnStartFailure(initialUsbStart.exceptionOrNull())) {
                        val nativeDsdFailure = initialUsbStart.exceptionOrNull()
                        try {
                            directUsb.close()
                        } catch (error: Throwable) {
                            Log.w("FloweryUsbNative", "Failed to close DSD transport before PCM fallback", error)
                        }
                        val resetPositionMs = NativeAudio.nativeSeekStreamDecoder(handle, actualStartPositionMs)
                        check(resetPositionMs >= 0L) {
                            "Unable to restore the DSD source position before PCM fallback"
                        }
                        actualStartPositionMs = resetPositionMs
                        directUsb = UsbNativePlaybackSession.open(
                            context, handle, sourceRate, channels, sourceBits, sourceDataFormat,
                            dsdTransportMode = DsdUsbTransportMode.Pcm
                        ).getOrThrow()
                        usbPlaybackSession = directUsb
                        directUsb.start(
                            actualStartPositionMs,
                            applySafeStartupVolume = applySafeStartupVolume
                        ).getOrElse { fallbackError ->
                            throw IllegalStateException(
                                "Native DSD clock negotiation failed and DSD-to-PCM USB fallback also failed",
                                fallbackError
                            )
                        }
                        if (nativeDsdFailure != null) {
                            Log.w("FloweryPlayer", "Native DSD negotiation failed; using DSD-to-PCM USB output", nativeDsdFailure)
                        }
                    } else {
                        initialUsbStart.getOrThrow()
                    }
                    if (applySafeStartupVolume && directUsb.isHardwareVolumeAvailable() && directUsb.hasHardwareVolumeControl()) {
                        safeUsbVolumeInitialized = true
                    }
                    pendingSeekMs.getAndSet(-1L).takeIf { it >= 0L }?.let { queued ->
                        check(directUsb.seek(segmentStartMs + queued.coerceAtLeast(0L)).getOrThrow() >= 0L) {
                            "USB playback seek returned an invalid position"
                        }
                    }
                    outputSampleRate = directUsb.outputSampleRateHz
                    outputBitDepth = directUsb.outputBitDepth
                    outputPcmFormat = directUsb.outputFormatLabel
                    outputResamplingRequired = directUsb.resamplingRequired
                    outputBitDepthConversionRequired = directUsb.bitDepthConversionRequired
                    outputSampleFormatConversionRequired = directUsb.sampleFormatConversionRequired
                    outputBitPerfectCandidate = directUsb.isBitPerfectCandidate
                    val sourceDurationMs = NativeAudio.nativeGetStreamDurationMs(handle)
                    val segmentLengthMs = segmentEndMs?.let { (it - segmentStartMs).coerceAtLeast(0L) }
                    outputDurationMs = segmentLengthMs ?: (sourceDurationMs - segmentStartMs).coerceAtLeast(0L)
                    val shouldStartPaused = synchronized(outputLifecycleLock) {
                        outputReady = true
                        pauseRequested.getAndSet(false)
                    }
                    if (startPaused || shouldStartPaused) {
                        directUsb.pause().getOrThrow()
                        paused = true
                        onState("Paused · ${directUsb.outputFormatLabel}")
                    } else {
                        paused = false
                        onState("Playing · ${directUsb.outputFormatLabel} · ${directUsb.outputSampleRateHz} Hz · ${channels} ch")
                    }
                    val openedUsbTarget = selectedTarget
                    var routeWatchTicks = 0
                    while (!stopped.get() && playbackGeneration.get() == generation) {
                        pendingSeekMs.getAndSet(-1L).takeIf { it >= 0L }?.let { requested ->
                            val actual = directUsb.seek(segmentStartMs + requested.coerceAtLeast(0L)).getOrThrow()
                            onState("Seeking · ${actual / 1000}s")
                        }
                        routeWatchTicks += 1
                        if (routeWatchTicks % 25 == 0 && !paused) {
                            val latestTarget = routeResolver.detectCurrent()
                            val latestRoute = routeResolver.resolve(latestTarget)
                            if (latestTarget != openedUsbTarget || latestRoute.deviceId != openedUsbDeviceId) {
                                if (directUsb.pause().isSuccess) {
                                    paused = true
                                    onState("Paused · output route changed")
                                }
                            }
                        }
                        val usbStatus = directUsb.status()
                        when (usbStatus.optInt("status", -1)) {
                            0 -> Thread.sleep(8)
                            1 -> break
                            2 -> if (stopped.get()) break else Thread.sleep(8)
                            else -> throw IllegalStateException(
                                usbStatus.optString("error").ifBlank { "Native USB isochronous playback failed" }
                            )
                        }
                    }
                    // Defer completion until the USB session and decoder are closed in finally.
                    completedNormally = !stopped.get() && playbackGeneration.get() == generation
                    return@thread
                }
                val outputRoute = routeResolver.resolve(selectedTarget)
                check(selectedTarget == AndroidOutputTarget.SPEAKER || outputRoute.deviceId > 0) {
                    "The selected ${selectedTarget.displayName} output is not currently available."
                }
                // AUX, speaker, and Bluetooth use Android-managed AAudio routing; USB returned above to libusb.
                softwareVolume = 1f
                val deviceId = outputRoute.deviceId
                val openedRouteTarget = selectedTarget
                val openedRouteDeviceId = deviceId
                // AAudio receives the source integer PCM width unchanged. Never downgrade
                // 24/32-bit material to fit a device: fail if this source format is unsupported.
                val outputFormat = when {
                    sourceDataFormat == 3 && sourceBits == 32 -> 2 // AAUDIO_FORMAT_PCM_FLOAT
                    sourceDataFormat == 1 && sourceBits == 16 -> 1 // AAUDIO_FORMAT_PCM_I16
                    sourceDataFormat == 1 && sourceBits == 24 -> 3 // AAUDIO_FORMAT_PCM_I24_PACKED
                    sourceDataFormat == 1 && sourceBits == 32 -> 4 // AAUDIO_FORMAT_PCM_I32
                    else -> throw IllegalStateException(
                        "Android output requires integer PCM 16/24/32-bit or IEEE float PCM32; source is $sourceBits-bit data format $sourceDataFormat"
                    )
                }
                if (stopped.get() || playbackGeneration.get() != generation) return@thread
                if (stopped.get() || playbackGeneration.get() != generation) return@thread
                val outputRingCapacityFrames = NativeAudio.nativeRingCapacityFrames(sourceRate)
                val requestedOutputSignature = AAudioOutputSignature(
                    sourceRate, channels, outputFormat, deviceId, aaudioQueueOutputOwner.sharingModeForNextTrack(),
                )
                var reusedQueueOutput = false
                if (aaudioQueueOutputOwner.phase() == AAudioQueueOutputOwner.Phase.RETAINED) {
                    val compatibilityFailure = aaudioQueueOutputOwner.reuseRejectionReason(requestedOutputSignature)
                    reusedQueueOutput = compatibilityFailure == null &&
                        aaudioQueueOutputOwner.prepareNextTrack(requestedOutputSignature)
                    if (!reusedQueueOutput) {
                        val rejectionReason = compatibilityFailure
                            ?: aaudioQueueOutputOwner.lastPrepareFailureReason()
                            ?: "NATIVE_PRODUCER_ATTACH_FAILED"
                        Log.i(
                            "FloweryDiagnostics",
                            "AAUDIO_QUEUE_OUTPUT_REUSE_REJECTED reason=$rejectionReason " +
                                "retainedSignature=${aaudioQueueOutputOwner.currentSignature()} " +
                                "requestedSignature=$requestedOutputSignature"
                        )
                        aaudioQueueOutputOwner.close()
                    }
                } else if (aaudioQueueOutputOwner.phase() != AAudioQueueOutputOwner.Phase.CLOSED) {
                    aaudioQueueOutputOwner.close()
                }
                if (!reusedQueueOutput) {
                    // Do not associate a fresh output session with a stale queue-boundary snapshot.
                    lastAaudioBoundaryGeneration = -1
                    lastAaudioBoundaryAtNanos = 0L
                    lastAaudioBoundaryQueuedDurationMs = null
                    lastAaudioBoundaryCounters = null
                    val opened = NativeAudio.nativeStartStreamOutput(
                        sourceRate, channels, softwareVolume, deviceId,
                        requireExclusive = true,
                        failOnShared = selectedTarget == AndroidOutputTarget.USB,
                        outputFormat = outputFormat,
                        capacityFrames = outputRingCapacityFrames,
                    )
                    if (opened != 0) {
                    val attempt = NativeAudio.nativeGetLastOutputOpenDiagnostics()
                    val modeName: (Long) -> String = { mode ->
                        when (mode) { 0L -> "EXCLUSIVE"; 1L -> "SHARED"; else -> "UNKNOWN($mode)" }
                    }
                    val failureStage = when (attempt.getOrNull(10)?.toInt()) {
                        0 -> "none"
                        1 -> "create_stream_builder"
                        2 -> "open_stream"
                        3 -> "sharing_mode_mismatch"
                        4 -> "pcm_format_mismatch"
                        5 -> "device_selection_api_unavailable"
                        6 -> "requested_device_not_opened"
                        7 -> "exclusive_required_shared_fallback_blocked"
                        else -> "unknown"
                    }
                    val details = if (attempt.size >= 11) {
                        "requestedDeviceId=${attempt[0]}, requestedMode=${modeName(attempt[1])}, " +
                            "requestedRate=${attempt[2]}, requestedChannels=${attempt[3]}, " +
                            "openResult=${attempt[4]}, actualDeviceId=${attempt[5]}, " +
                            "actualMode=${modeName(attempt[6])}, actualRate=${attempt[7]}, " +
                            "actualChannels=${attempt[8]}, actualFormat=${attempt[9]}, " +
                            "failureStage=$failureStage"
                    } else "native open diagnostics unavailable"
                    val device = "target=${outputRoute.target}, product=${outputRoute.deviceName ?: "system default"}, id=${outputRoute.deviceId}, type=${outputRoute.deviceType}"
                    val reason = if (selectedTarget == AndroidOutputTarget.USB) {
                        "USB DAC output requires AAudio EXCLUSIVE mode; shared fallback is disabled."
                    } else if (opened == -10001) {
                        "AAudio could not open the requested Android output in EXCLUSIVE mode."
                    } else {
                        "Unable to open the selected Android AAudio output (error $opened)."
                    }
                        throw IllegalStateException("$reason $device; $details")
                    }
                } else {
                    Log.i(
                        "FloweryDiagnostics",
                        "AAUDIO_NEXT_PRODUCER_ATTACH_COMPLETE rate=$sourceRate channels=$channels format=$outputFormat deviceId=$deviceId ${handoffLatencyDiagnostics(generation)} ${audioPipelineDiagnostics()}"
                    )
                }
                outputSampleRate = sourceRate
                outputBitDepth = sourceBits
                outputPcmFormat = decodedPcmFormat
                outputResamplingRequired = false
                outputBitDepthConversionRequired = false
                outputSampleFormatConversionRequired = false
                outputBitPerfectCandidate = false
                val sourceDurationMs = NativeAudio.nativeGetStreamDurationMs(handle)
                val segmentLengthMs = segmentEndMs?.let { (it - segmentStartMs).coerceAtLeast(0L) }
                outputDurationMs = segmentLengthMs ?: (sourceDurationMs - segmentStartMs).coerceAtLeast(0L)

                val routeName = outputRoute.target.name
                val outputInfo = NativeAudio.nativeGetOutputDiagnostics()
                outputSampleRate = outputInfo.getOrNull(7)?.toInt()?.takeIf { it > 0 } ?: sourceRate
                val actualFormat = outputInfo.getOrNull(10)?.toInt()?.takeIf { it in 1..4 } ?: outputFormat
                outputBitDepth = when (actualFormat) {
                    1 -> 16
                    2 -> 32
                    3 -> 24
                    4 -> 32
                    else -> sourceBits
                }
                outputPcmFormat = when (actualFormat) {
                    1 -> "Signed PCM16"
                    2 -> "IEEE Float32"
                    3 -> "Packed signed PCM24"
                    4 -> "Signed PCM32"
                    else -> decodedPcmFormat
                }
                val actualSharingMode = outputInfo.getOrNull(9)?.toInt()?.takeIf { it in 0..1 } ?: AAudioOutputSignature.SHARING_EXCLUSIVE
                val sharingName = when (actualSharingMode) {
                    0 -> "EXCLUSIVE"
                    1 -> "SHARED"
                    else -> "unknown sharing mode"
                }
                val actualDeviceId = outputInfo.getOrNull(8)?.toInt()?.takeIf { it >= 0 } ?: deviceId
                val actualOutputSignature = AAudioOutputSignature(
                    outputSampleRate, channels, actualFormat, actualDeviceId, actualSharingMode,
                )
                if (reusedQueueOutput) {
                    check(aaudioQueueOutputOwner.currentSignature() == actualOutputSignature) {
                        "The retained AAudio output identity changed before the next producer attached."
                    }
                } else {
                    check(aaudioQueueOutputOwner.adoptOpenedOutput(actualOutputSignature)) {
                        "Unable to transfer ownership of the newly opened AAudio output."
                    }
                }

                Log.i(
                    "FloweryDiagnostics",
                    "AAUDIO_OUTPUT_SIGNATURE_READY generation=$generation reused=$reusedQueueOutput sourceRate=$sourceRate actualRate=$outputSampleRate channels=$channels sourceFormat=$outputFormat actualFormat=$actualFormat deviceId=$actualDeviceId sharingMode=$actualSharingMode"
                )

                // Start after a short prebuffer; the native producer caps queued PCM to limit control latency.
                val lowWatermarkFrames = NativeAudio.nativePlaybackLowWatermarkFrames(
                    sourceRate, outputRingCapacityFrames
                )
                var lastReportedSeekPositionMs = -1L
                check(NativeAudio.nativeStartSegmentedStreamPump(
                    handle, sessionHandle, DECODE_CHUNK_FRAMES, segmentStartMs, segmentEndMs ?: -1L
                ) == 0) {
                    "Unable to start the Rust-owned segmented AAudio decode scheduler"
                }
                if (reusedQueueOutput) {
                    val prebufferedFrames = NativeAudio.nativeWaitForStreamPrebuffer(
                        handle, lowWatermarkFrames, 350
                    )
                    check(prebufferedFrames >= -1) {
                        "The next AAudio producer stopped before prebuffer became ready."
                    }
                    if (prebufferedFrames >= 0) {
                        Log.i(
                            "FloweryDiagnostics",
                            "AAUDIO_NEXT_PRODUCER_PREBUFFER_READY generation=$generation queuedFrames=$prebufferedFrames requiredFrames=$lowWatermarkFrames ${handoffLatencyDiagnostics(generation)} ${audioPipelineDiagnostics()}"
                        )
                    } else {
                        Log.w(
                            "FloweryDiagnostics",
                            "AAUDIO_NEXT_PRODUCER_PREBUFFER_TIMEOUT generation=$generation requiredFrames=$lowWatermarkFrames ${handoffLatencyDiagnostics(generation)} ${audioPipelineDiagnostics()}"
                        )
                    }
                    check(aaudioQueueOutputOwner.confirmProducerAttached()) {
                        "The persistent AAudio output did not accept the next producer."
                    }
                    Log.i(
                        "FloweryDiagnostics",
                        "AAUDIO_NEXT_PRODUCER_PUMP_STARTED generation=$generation ${handoffLatencyDiagnostics(generation)} ${audioPipelineDiagnostics()}"
                    )
                }
                // Forward a seek requested while the decoder/session was still opening.
                pendingSeekMs.getAndSet(-1L).takeIf { it >= 0L }?.let { requested ->
                    val epoch = NativeAudio.nativeRequestPlaybackSessionSeek(
                        sessionHandle,
                        segmentStartMs + requested.coerceAtLeast(0L),
                        DECODE_CHUNK_FRAMES,
                        segmentStartMs,
                        segmentEndMs ?: -1L,
                    )
                    check(epoch >= 0L) { "The native AAudio session rejected the queued startup seek request" }
                }
                check(NativeAudio.nativeStartOutputScheduler(sessionHandle, lowWatermarkFrames) == 0) {
                    "Unable to start the Rust-owned AAudio output scheduler"
                }
                if (reusedQueueOutput) {
                    Log.i(
                        "FloweryDiagnostics",
                        "AAUDIO_NEXT_PRODUCER_SCHEDULER_STARTED generation=$generation ${handoffLatencyDiagnostics(generation)} ${audioPipelineDiagnostics()}"
                    )
                }
                val shouldStartPaused = synchronized(outputLifecycleLock) {
                    outputReady = true
                    pauseRequested.getAndSet(false)
                }
                if (startPaused || shouldStartPaused) {
                    check(NativeAudio.nativePlaybackSessionCommand(sessionHandle, 3).toInt() == 0) {
                        "The native playback session could not enter the paused state after output routing"
                    }
                    paused = true
                    onState("Paused · audio output changed")
                } else {
                    onState("Playing · Rust AAudio $sharingName · ${sourceRate} Hz · ${channels} ch · $routeName (device $actualDeviceId)")
                }
                var routeWatchTicksAaudio = 0
                while (!stopped.get() && playbackGeneration.get() == generation) {
                    routeWatchTicksAaudio += 1
                    if (routeWatchTicksAaudio % 25 == 0 && !paused) {
                        val latestTarget = routeResolver.detectCurrent()
                        val latestRoute = routeResolver.resolve(latestTarget)
                        val deviceChanged = latestRoute.deviceId != openedRouteDeviceId
                        if (latestTarget != openedRouteTarget || deviceChanged) {
                            if (NativeAudio.nativePlaybackSessionCommand(sessionHandle, 3).toInt() == 0) {
                                paused = true
                                onState("Paused · output route changed")
                            }
                        }
                    }

                    val completedSeekPosition = NativeAudio.nativeGetPlaybackSessionSeekPosition(sessionHandle)
                    if (completedSeekPosition >= 0L && completedSeekPosition != lastReportedSeekPositionMs) {
                        lastReportedSeekPositionMs = completedSeekPosition
                        onState("Seeking · ${completedSeekPosition / 1000}s")
                    }
                    // The native AAudio output scheduler owns decode-worker lifecycle monitoring.
                    // Do not poll the worker registry here: a seek temporarily removes and
                    // replaces its entry, so a concurrent Kotlin poll can report a false
                    // "worker unavailable" failure during that valid transition.
                    when (NativeAudio.nativeGetOutputSchedulerStatus(sessionHandle)) {
                        0 -> Thread.sleep(8)
                        1 -> break
                        3 -> {
                            if (shouldAdvanceAaudioQueue(3, retainOutputForNextTrack)) {
                                lastAaudioBoundaryGeneration = generation
                                lastAaudioBoundaryAtNanos = android.os.SystemClock.elapsedRealtimeNanos()
                                lastAaudioBoundaryCounters = currentAaudioCounterSnapshot()
                                lastAaudioBoundaryQueuedDurationMs = lastAaudioBoundaryCounters?.let {
                                    queuedPcmDurationMs(it.queuedFrames, it.sampleRateHz)
                                }
                                Log.i(
                                    "FloweryDiagnostics",
                                    "AAUDIO_EARLY_TRACK_BOUNDARY generation=$generation boundaryElapsedRealtimeNanos=$lastAaudioBoundaryAtNanos ${audioPipelineDiagnostics()}"
                                )
                                break
                            }
                            Thread.sleep(8)
                        }
                        4 -> {
                            if (shouldAdvanceAaudioQueue(4, retainOutputForNextTrack)) {
                                Log.i(
                                    "FloweryDiagnostics",
                                    "AAUDIO_TRACK_BOUNDARY_DRAINED generation=$generation ${audioPipelineDiagnostics()}"
                                )
                                break
                            }
                            Thread.sleep(8)
                        }
                        2 -> {
                            if (stopped.get() || NativeAudio.nativePlaybackSessionIsCancelled(sessionHandle)) break
                            val errorCode = NativeAudio.nativeGetPlaybackSessionError(sessionHandle)
                            val seekDetail = NativeAudio.nativeGetPlaybackSessionSeekError(sessionHandle)
                            throw IllegalStateException(
                                if (seekDetail.isBlank()) {
                                    "Rust AAudio playback session failed (error $errorCode)"
                                } else {
                                    "Rust AAudio seek failed (error $errorCode): $seekDetail"
                                }
                            )
                        }
                        else -> {
                            val schedulerStatus = NativeAudio.nativeGetOutputSchedulerStatus(sessionHandle)
                            val errorCode = NativeAudio.nativeGetPlaybackSessionError(sessionHandle)
                            val seekDetail = NativeAudio.nativeGetPlaybackSessionSeekError(sessionHandle)
                            throw IllegalStateException(
                                if (schedulerStatus == -903 || seekDetail.isNotBlank()) {
                                    "Rust AAudio seek failed (error $errorCode): ${seekDetail.ifBlank { "No native seek detail was provided." }}"
                                } else {
                                    "Rust AAudio output scheduler failed (status $schedulerStatus, error $errorCode)"
                                }
                            )
                        }
                    }
                }

                completedNormally = !stopped.get() && playbackGeneration.get() == generation
            } catch (error: InterruptedException) {
                sessionFailed = !stopped.get()
                Thread.currentThread().interrupt()
            } catch (error: Throwable) {
                sessionFailed = true
                // USB Direct owns its own libusb isochronous workers; it never registers
                // an AAudio Rust stream-pump worker. Querying that registry for a USB
                // failure always returns the misleading "worker unavailable" sentinel.
                val streamPumpDiagnosticsApplicable = handle != 0L && !usbRouteActive
                val streamPumpStatus = if (streamPumpDiagnosticsApplicable) {
                    runCatching { NativeAudio.nativeGetStreamPumpStatus(handle) }
                        .getOrDefault(Int.MIN_VALUE)
                } else {
                    Int.MIN_VALUE
                }
                val streamPumpError = when {
                    handle == 0L -> "No active decoder handle"
                    usbRouteActive -> "not_applicable_for_usb_direct"
                    else -> runCatching { NativeAudio.nativeGetStreamPumpError(handle) }
                        .getOrElse { "Unable to read stream-pump error: ${it.message}" }
                }
                val failureBackend = if (usbRouteActive) "USB_DIRECT" else "AAUDIO"
                Log.e(
                    "FloweryDiagnostics",
                    "PLAYBACK_ENGINE_FAILURE generation=$generation backend=$failureBackend " +
                        "decoderHandle=$handle sessionHandle=$sessionHandle " +
                        "streamPumpStatus=$streamPumpStatus streamPumpError=${streamPumpError.replace('\n', ' ')}",
                    error
                )
                if (!stopped.get()) onState("Playback error: ${error.message ?: error.javaClass.simpleName}")
            } finally {
                // Closing the native session stops and joins its AAudio decode/output workers.
                usbPlaybackSession?.let { usb ->
                    try {
                        usb.close()
                    } catch (error: Throwable) {
                        Log.w("FloweryUsbNative", "Failed to close USB playback session", error)
                    }
                    if (usbPlaybackSession === usb) usbPlaybackSession = null
                }
                usbRouteActive = false
                if (completedNormally && retainOutputForNextTrack && aaudioQueueOutputOwner.phase() == AAudioQueueOutputOwner.Phase.OPEN) {
                    outputRetainedForQueue = aaudioQueueOutputOwner.retainForNextTrack()
                    if (outputRetainedForQueue) {
                        Log.i("FloweryDiagnostics", "AAUDIO_QUEUE_OUTPUT_RETAINED generation=$generation")
                    }
                }
                val stopResult = synchronized(outputLifecycleLock) {
                    if (sessionHandle == 0L || stopped.get()) 0
                    else NativeAudio.nativePlaybackSessionCommand(
                        sessionHandle, if (sessionFailed) 7 else 5
                    ).toInt()
                }
                if (stopResult != 0) {
                    Log.w("FloweryPlayer", "Native playback session stop command failed result=$stopResult")
                }
                if (preparedResources != null) {
                    // PreparedPlaybackResources owns session, decoder and both SAF descriptors.
                    // It remembers successful stages and keeps the descriptors open if a
                    // native release fails, so a subsequent close attempt remains safe.
                    try {
                        preparedResources.close()
                        if (nativeSessionHandle == sessionHandle) nativeSessionHandle = 0L
                        if (decoderHandle == handle) decoderHandle = 0L
                    } catch (error: Throwable) {
                        Log.e("FloweryWavPack", "PREPARED_RESOURCE_CLOSE result=failed generation=$generation", error)
                        try {
                            preparedResources.close()
                            if (nativeSessionHandle == sessionHandle) nativeSessionHandle = 0L
                            if (decoderHandle == handle) decoderHandle = 0L
                            Log.i("FloweryWavPack", "PREPARED_RESOURCE_CLOSE result=recovered generation=$generation")
                        } catch (retryError: Throwable) {
                            Log.e("FloweryWavPack", "PREPARED_RESOURCE_CLOSE result=retry_failed generation=$generation", retryError)
                            error.addSuppressed(retryError)
                        }
                    }
                } else {
                    var sessionReleased = sessionHandle == 0L
                    var decoderReleased = handle == 0L
                    if (!sessionReleased) {
                        try {
                            Log.i("FloweryWavPack", "NATIVE_SESSION_CLOSE stage=playback result=begin handle=$sessionHandle")
                            NativeAudio.nativeClosePlaybackSession(sessionHandle)
                            sessionReleased = true
                            if (nativeSessionHandle == sessionHandle) nativeSessionHandle = 0L
                            Log.i("FloweryWavPack", "NATIVE_SESSION_CLOSE stage=playback result=success handle=$sessionHandle")
                        } catch (error: Throwable) {
                            Log.e("FloweryWavPack", "NATIVE_SESSION_CLOSE stage=playback result=failed handle=$sessionHandle", error)
                        }
                    }
                    if (!decoderReleased) {
                        try {
                            Log.i("FloweryWavPack", "NATIVE_DECODER_CLOSE stage=playback result=begin handle=$handle")
                            NativeAudio.nativeCloseStreamDecoder(handle)
                            decoderReleased = true
                            if (decoderHandle == handle) decoderHandle = 0L
                            Log.i("FloweryWavPack", "NATIVE_DECODER_CLOSE stage=playback result=success handle=$handle")
                        } catch (error: Throwable) {
                            Log.e("FloweryWavPack", "NATIVE_DECODER_CLOSE stage=playback result=failed handle=$handle", error)
                        }
                    }
                    if (sessionReleased && decoderReleased) {
                        try {
                            sourceDescriptor?.close()
                        } catch (error: Throwable) {
                            Log.e("FloweryWavPack", "SOURCE_DESCRIPTOR_CLOSE result=failed generation=$generation", error)
                        }
                    } else {
                        Log.w(
                            "FloweryWavPack",
                            "SOURCE_DESCRIPTOR_CLOSE result=deferred generation=$generation " +
                                "sessionReleased=$sessionReleased decoderReleased=$decoderReleased"
                        )
                    }
                }
                if (playbackGeneration.get() == generation && !outputRetainedForQueue) {
                    if (aaudioQueueOutputOwner.phase() != AAudioQueueOutputOwner.Phase.CLOSED) {
                        try {
                            aaudioQueueOutputOwner.close()
                        } catch (error: Throwable) {
                            Log.w("FloweryPlayer", "Failed to close retained AAudio output", error)
                        }
                    } else {
                        NativeAudio.nativeStopOutput()
                    }
                }
                // Notify the service only after native workers and per-track resources
                // have been released. Queue advancement must not race session teardown.
                if (completedNormally && playbackGeneration.get() == generation && !stopped.get()) {
                    onState("Playback finished")
                }
            }
        }
    }

    fun currentVolumeFraction(): Float =
        when {
            usbRouteActive -> usbPlaybackSession?.currentVolumeFraction() ?: 1f
            standaloneDacVolume != null -> standaloneDacVolume?.currentFraction ?: 1f
            else -> volumeController.systemVolumeFraction()
        }

    /**
     * Refreshes standalone Feature Unit detection when USB Direct is inactive.
     * Safe to call from the service IO thread; does not block the UI.
     */
    fun refreshStandaloneUsbVolumeDetection() {
        if (usbRouteActive) return
        standaloneDacVolume = dacHardwareVolume.detect()
        val detection = standaloneDacVolume
        if (detection == null) {
            standaloneVolumeVerified = false
            safeUsbVolumeInitialized = false
        } else if (!safeUsbVolumeInitialized) {
            applyStandaloneSafeStartupVolume(detection)
        }
    }

    private fun applyStandaloneSafeStartupVolume(detection: UsbDacHardwareVolume.Detection) {
        val snapshot = detection.snapshot
        if (snapshot == null || !detection.writable) {
            safeUsbVolumeInitialized = true
            Log.i("FloweryUsbVolume", "USB_VOLUME_SAFE_STARTUP_SKIPPED readable=${snapshot != null} writable=${detection.writable}")
            return
        }
        val target = UacVolumeMath.safeStartupTarget(snapshot)
        if (target == null) {
            safeUsbVolumeInitialized = true
            Log.i("FloweryUsbVolume", "USB_VOLUME_SAFE_STARTUP_ALREADY_SAFE currentDb256=${snapshot.currentDb256}")
            return
        }
        val result = dacHardwareVolume.setVolumeFraction(
            detection.deviceName,
            UacVolumeMath.fractionForDb256(target)
        )
        result.onSuccess { updated ->
            standaloneDacVolume = updated
            standaloneVolumeVerified = true
            safeUsbVolumeInitialized = true
            Log.i("FloweryUsbVolume", "USB_VOLUME_SAFE_STARTUP_COMPLETE requestedDb256=$target currentDb256=${updated.snapshot?.currentDb256} applied=true")
        }.onFailure { error ->
            safeUsbVolumeInitialized = true
            Log.w("FloweryUsbVolume", "USB_VOLUME_SAFE_STARTUP_FAILED requestedDb256=$target reason=${error.message}")
        }
    }

    fun usbVolumeControlDetected(): Boolean =
        if (usbRouteActive) usbPlaybackSession?.hasHardwareVolumeControl() == true
        else standaloneDacVolume != null

    fun usbVolumeControlWritable(): Boolean =
        if (usbRouteActive) usbPlaybackSession?.hasWritableHardwareVolumeControl() == true
        else standaloneDacVolume?.writable == true

    fun usbVolumeWriteVerified(): Boolean =
        if (usbRouteActive) usbPlaybackSession?.hasVerifiedVolumeWrite() == true
        else standaloneVolumeVerified

    fun usbVolumeCurrentDb(): Float =
        if (usbRouteActive) {
            usbPlaybackSession?.cachedVolumeSnapshot()?.currentDb256?.div(256f) ?: Float.NaN
        } else {
            standaloneDacVolume?.currentDb ?: Float.NaN
        }

    fun usbVolumeMinimumDb(): Float = usbVolumeSnapshot()?.minimumDb256?.div(256f) ?: Float.NaN
    fun usbVolumeMaximumDb(): Float = usbVolumeSnapshot()?.maximumDb256?.div(256f) ?: Float.NaN
    fun usbVolumeResolutionDb(): Float = usbVolumeSnapshot()?.resolutionDb256?.div(256f) ?: Float.NaN

    private fun usbVolumeSnapshot(): UacVolumeSnapshot? = if (usbRouteActive) {
        usbPlaybackSession?.cachedVolumeSnapshot()
    } else {
        standaloneDacVolume?.snapshot
    }
    /** Monotonic elapsed time from the previous track's early boundary to this handoff stage. */
    private fun handoffLatencyDiagnostics(generation: Int): String {
        val boundaryGeneration = lastAaudioBoundaryGeneration
        val boundaryAtNanos = lastAaudioBoundaryAtNanos
        if (boundaryAtNanos <= 0L || boundaryGeneration < 0 || boundaryGeneration >= generation) {
            return "handoffFromGeneration=none"
        }
        val elapsedMs = elapsedHandoffMs(
            boundaryAtNanos, android.os.SystemClock.elapsedRealtimeNanos()
        ) ?: return "handoffFromGeneration=unknown"
        val tailBudgetMs = lastAaudioBoundaryQueuedDurationMs
        val budgetStatus = classifyHandoffTailBudget(tailBudgetMs, elapsedMs)
        val counterDelta = compareAaudioHandoffCounters(
            lastAaudioBoundaryCounters, currentAaudioCounterSnapshot(),
        )
        val counterSummary = counterDelta?.let {
            "callbackUnderrunDelta=${it.callbackUnderruns} xrunDelta=${it.xrunCount} handoffQueuedFrames=${it.queuedFrames} handoffQueuedDurationMs=${it.queuedDurationMs ?: "unknown"} handoffCounterStatus=${it.status}"
        } ?: "callbackUnderrunDelta=unknown xrunDelta=unknown handoffQueuedFrames=unknown handoffQueuedDurationMs=unknown handoffCounterStatus=UNKNOWN"
        return "handoffFromGeneration=$boundaryGeneration handoffElapsedMs=$elapsedMs boundaryTailBudgetMs=${tailBudgetMs ?: "unknown"} tailBudgetStatus=$budgetStatus $counterSummary"
    }

    private fun currentAaudioCounterSnapshot(): AAudioHandoffCounterSnapshot? {
        val diagnostics = runCatching { NativeAudio.nativeGetOutputDiagnostics() }.getOrNull() ?: return null
        if (diagnostics.size <= 7) return null
        return AAudioHandoffCounterSnapshot(
            callbackUnderruns = diagnostics[0],
            xrunCount = diagnostics[1],
            queuedFrames = diagnostics[2],
            sampleRateHz = diagnostics[7].toInt(),
        )
    }

    /** Compact playback telemetry for correlating audible dropouts with buffer/xrun counters. */
    fun audioPipelineDiagnostics(): String {
        if (usbRouteActive) {
            val status = runCatching { usbPlaybackSession?.status()?.toString() ?: "unavailable" }
                .getOrElse { "error=${it.message}" }
            return "backend=USB_DIRECT decodedRateHz=$decodedSampleRate decodedPcm=$decodedPcmFormat outputRateHz=$outputSampleRate outputPcm=$outputPcmFormat resampling=$outputResamplingRequired bitDepthConversion=$outputBitDepthConversionRequired sampleFormatConversion=$outputSampleFormatConversionRequired bitPerfectCandidate=$outputBitPerfectCandidate status=$status"
        }
        val d = runCatching { NativeAudio.nativeGetOutputDiagnostics() }.getOrNull()
            ?: return "backend=AAudio diagnostics=unavailable"
        if (d.size <= 26) return "backend=AAudio diagnosticsSize=${d.size}"
        return "backend=AAudio decodedRateHz=$decodedSampleRate decodedPcm=$decodedPcmFormat outputRateHz=$outputSampleRate outputPcm=$outputPcmFormat " +
            "callbackUnderruns=${d[0]} xrunCount=${d[1]} queuedFrames=${d[2]} queuedDurationMs=${queuedPcmDurationMs(d[2], d[7].toInt()) ?: "unknown"} ringCapacityFrames=${d[3]} " +
            "bufferSizeFrames=${d[4]} framesPerBurst=${d[5]} streamState=${d[6]} " +
            "actualRateHz=${d[7]} deviceId=${d[8]} sharingMode=${d[9]} format=${d[10]} " +
            "channels=${d[11]} performanceMode=${d[12]} bufferCapacityFrames=${d[26]} " +
            "typedBufferGrowthEvents=${d[34]} typedBufferPeakSamples=${d[35]} byteBufferGrowthEvents=${d[36]} " +
            "byteBufferPeakBytes=${d[37]} decodedChunks=${d[38]}"
    }
    fun positionMs(): Long {
        usbPlaybackSession?.let { usb ->
            return (usb.positionMs() - activeSegmentStartMs).coerceAtLeast(0L)
        }
        val sampleRate = outputSampleRate
        if (sampleRate <= 0) return 0L
        return NativeAudio.nativeGetOutputPositionFrames() * 1000L / sampleRate
    }

    fun durationMs(): Long = outputDurationMs

    fun outputSampleRateHz(): Int = outputSampleRate
    fun outputBitDepth(): Int = outputBitDepth
    fun decodedSampleRateHz(): Int = decodedSampleRate
    fun decodedPcmFormatLabel(): String = decodedPcmFormat
    fun outputPcmFormatLabel(): String = outputPcmFormat
    fun outputResamplingRequired(): Boolean = outputResamplingRequired
    fun outputBitDepthConversionRequired(): Boolean = outputBitDepthConversionRequired
    fun outputSampleFormatConversionRequired(): Boolean = outputSampleFormatConversionRequired
    fun outputBitPerfectCandidate(): Boolean = outputBitPerfectCandidate
    fun usbPlaybackStatusJson(): String = if (usbRouteActive) {
        runCatching { usbPlaybackSession?.status()?.toString().orEmpty() }.getOrDefault("")
    } else ""
    fun outputBackendLabel(): String = when {
        !outputReady -> "—"
        usbRouteActive -> "USB Direct"
        else -> "AAudio"
    }

    fun seekTo(positionMs: Long) {
        val boundedPosition = positionMs.coerceAtLeast(0L)
        if (decoderHandle == 0L || (usbRouteActive && !outputReady)) {
            pendingSeekMs.set(boundedPosition)
            return
        }
        usbPlaybackSession?.let {
            pendingSeekMs.set(boundedPosition)
            onState("Seeking…")
            return
        }
        val session = nativeSessionHandle
        if (session != 0L) {
            val epoch = NativeAudio.nativeRequestPlaybackSessionSeek(
                session, activeSegmentStartMs + boundedPosition, DECODE_CHUNK_FRAMES,
                activeSegmentStartMs, activeSegmentEndMs,
            )
            check(epoch >= 0L) { "The native AAudio session rejected the seek request" }
            onState("Seeking…")
        } else {
            pendingSeekMs.set(boundedPosition)
            onState("Seeking…")
        }
    }

    fun pause(): Boolean {
        val accepted = synchronized(outputLifecycleLock) {
            if (!outputReady) {
                if (stopped.get() || worker?.isAlive != true) return false
                pauseRequested.set(true)
                return@synchronized true
            }
            usbPlaybackSession?.let { usb ->
                if (usb.pause().isFailure) return@synchronized false
                paused = true
                return@synchronized true
            }
            val session = nativeSessionHandle
            if (session == 0L || NativeAudio.nativePlaybackSessionCommand(session, 3).toInt() != 0) {
                return@synchronized false
            }
            paused = true
            true
        }
        if (accepted && outputReady) onState("Paused")
        return accepted
    }

    fun resume(): Boolean {
        if (usbRouteActive && !outputReady) {
            pauseRequested.set(false)
            paused = false
            onState("Playing · native USB audio")
            return true
        }
        usbPlaybackSession?.let { usb ->
            if (usb.resume().isFailure) return false
            paused = false
            onState("Playing · native USB audio")
            return true
        }
        val session = nativeSessionHandle
        if (session == 0L || NativeAudio.nativePlaybackSessionCommand(session, 2).toInt() != 0) return false
        paused = false
        onState("Playing · AAudio streaming")
        return true
    }

    fun stopAndJoin(timeoutMs: Long = 4_000L): Boolean {
        val activeWorker = worker
        stop()
        if (activeWorker != null && activeWorker !== Thread.currentThread()) {
            return try {
                activeWorker.join(timeoutMs.coerceAtLeast(0L))
                !activeWorker.isAlive
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
                false
            }
        }
        return activeWorker !== Thread.currentThread()
    }

    fun stop(preserveRetainedOutput: Boolean = false) {
        playbackGeneration.incrementAndGet()
        synchronized(outputLifecycleLock) {
            stopped.set(true)
            pauseRequested.set(false)
            outputReady = false
            // Serialize cancellation with the worker's terminal transition. This prevents
            // EOF completion and teardown from issuing conflicting native phase commands.
            if (nativeSessionHandle != 0L) {
                runCatching { NativeAudio.nativePlaybackSessionCommand(nativeSessionHandle, 6) }
                    .onFailure { error ->
                        Log.w("FloweryPlayer", "Native playback session cancellation was already terminal", error)
                    }
            }
        }
        // Do not synchronously stop USB transfers here. The playback worker owns the
        // session and its finally block calls native close, which performs the complete
        // stop, transfer drain, and session removal sequence.
        if (preserveRetainedOutput && aaudioQueueOutputOwner.phase() == AAudioQueueOutputOwner.Phase.RETAINED) {
            Log.i("FloweryDiagnostics", "AAUDIO_QUEUE_OUTPUT_PRESERVED_FOR_NEXT_TRACK")
        } else if (aaudioQueueOutputOwner.phase() != AAudioQueueOutputOwner.Phase.CLOSED) {
            aaudioQueueOutputOwner.close()
        } else {
            NativeAudio.nativeStopOutput()
        }
        worker?.interrupt()
        outputDurationMs = 0L
        outputSampleRate = 0
        outputBitDepth = 0
        decodedSampleRate = 0
        decodedPcmFormat = "—"
        outputPcmFormat = "—"
        outputResamplingRequired = false
        outputBitDepthConversionRequired = false
        outputSampleFormatConversionRequired = false
        outputBitPerfectCandidate = false
        pendingSeekMs.set(-1L)
        usbRouteActive = false
        activeSegmentStartMs = 0L
        activeSegmentEndMs = -1L
        paused = false
    }
}