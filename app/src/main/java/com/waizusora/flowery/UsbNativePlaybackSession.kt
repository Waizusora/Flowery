package com.waizusora.flowery

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat
import org.json.JSONObject
import org.json.JSONArray
import java.io.Closeable
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Owns one class-compliant USB Audio playback stream.
 *
 * UAC1 endpoint frequency is programmed only when its class-specific endpoint
 * descriptor advertises sampling-frequency control. UAC2 Clock Source frequency
 * is negotiated through its descriptor-resolved clock topology.
 */
internal data class UsbDeviceIdentity(
    val deviceName: String,
    val deviceId: Int,
    val vendorId: Int,
    val productId: Int
)

internal fun isAutoDopEligible(dsdRateHz: Int?): Boolean =
    dsdRateHz == 2_822_400 || dsdRateHz == 5_644_800

internal fun selectAutoDsdOutputMode(
    nativeSupported: Boolean,
    dopSupported: Boolean
): DsdUsbTransportMode = when {
    nativeSupported -> DsdUsbTransportMode.NativeDsd
    dopSupported -> DsdUsbTransportMode.Dop
    else -> DsdUsbTransportMode.Pcm
}

internal fun shouldFallbackFromAutoDopToPcm(
    requestedMode: DsdUsbTransportMode,
    selectedMode: DsdUsbTransportMode,
    confirmedRateHz: Int?,
    expectedCarrierRateHz: Int
): Boolean =
    requestedMode == DsdUsbTransportMode.Auto &&
        selectedMode == DsdUsbTransportMode.Dop &&
        confirmedRateHz != expectedCarrierRateHz

internal fun isHardwareVolumeAvailableForTransport(dataFormat: Int): Boolean =
    dataFormat !in 4..6

internal fun allowsFeatureUnitVolumeTransfers(dataFormat: Int): Boolean =
    isHardwareVolumeAvailableForTransport(dataFormat)

internal fun isSameUsbDeviceAfterReenumeration(
    expected: UsbDeviceIdentity,
    current: UsbDeviceIdentity
): Boolean =
    expected.deviceName == current.deviceName &&
        expected.deviceId == current.deviceId &&
        expected.vendorId == current.vendorId &&
        expected.productId == current.productId

private fun usbDeviceIdentity(device: UsbDevice) = UsbDeviceIdentity(
    deviceName = device.deviceName,
    deviceId = device.deviceId,
    vendorId = device.vendorId,
    productId = device.productId
)

private fun currentConnectedUsbDevice(
    manager: UsbManager,
    expected: UsbDevice
): UsbDevice? {
    val expectedIdentity = usbDeviceIdentity(expected)
    return manager.deviceList.values.firstOrNull { candidate ->
        isSameUsbDeviceAfterReenumeration(expectedIdentity, usbDeviceIdentity(candidate))
    }
}

internal fun startUsbPlaybackTransaction(
    negotiateClock: () -> Result<Unit>,
    startNativePlayback: () -> Result<Unit>,
    rollbackClock: () -> Result<Unit>,
    commitClock: () -> Unit,
    rollbackOnStartFailure: Boolean
): Result<Unit> {
    fun invoke(operation: () -> Result<Unit>): Result<Unit> =
        try {
            operation()
        } catch (error: Throwable) {
            Result.failure(error)
        }

    val negotiation = invoke(negotiateClock)
    if (negotiation.isFailure) return negotiation

    val started = invoke(startNativePlayback)
    if (started.isSuccess) {
        if (rollbackOnStartFailure) {
            try {
                commitClock()
            } catch (error: Throwable) {
                return Result.failure(IllegalStateException(
                    "Native USB playback started but clock transaction commit failed",
                    error
                ))
            }
        }
        return started
    }

    if (!rollbackOnStartFailure) return started

    val rollback = invoke(rollbackClock)
    if (rollback.isFailure) {
        return Result.failure(IllegalStateException(
            (started.exceptionOrNull()?.message ?: "Native USB playback failed to start") +
                "; " + (rollback.exceptionOrNull()?.message ?: "UAC2 clock rollback failed"),
            rollback.exceptionOrNull()
        ))
    }
    return started
}

internal fun uac2MetadataMatchesClockNegotiationPath(
    metadata: JSONObject,
    paths: List<Uac2ClockPath>
): Boolean {
    if (metadata.optInt("schema_version", -1) != Uac2NativeDsdMetadata.SCHEMA_VERSION) return false
    val entitiesJson = metadata.optJSONArray("clock_path_entities") ?: return false
    val entities = (0 until entitiesJson.length()).map { entitiesJson.optInt(it, -1) }
    val selectorsJson = metadata.optJSONArray("clock_selector_steps") ?: return false
    val multipliersJson = metadata.optJSONArray("clock_multiplier_steps") ?: return false
    return paths.any { path ->
        val selectorsMatch = path.selectors.size == selectorsJson.length() &&
            path.selectors.indices.all { index ->
                val item = selectorsJson.optJSONObject(index) ?: return@all false
                val inputs = item.optJSONArray("input_sources") ?: return@all false
                path.selectors[index].let { selector ->
                    selector.entityId == item.optInt("entity_id", -1) &&
                        selector.controls == item.optInt("controls", -1) &&
                        selector.selectedPin == item.optInt("selected_pin", -1) &&
                        selector.inputSources == (0 until inputs.length()).map { inputs.optInt(it, -1) }
                }
            }
        val multipliersMatch = path.multipliers.size == multipliersJson.length() &&
            path.multipliers.indices.all { index ->
                val item = multipliersJson.optJSONObject(index) ?: return@all false
                path.multipliers[index].let { multiplier ->
                    multiplier.entityId == item.optInt("entity_id", -1) &&
                        multiplier.controls == item.optInt("controls", -1) &&
                        multiplier.inputClockId == item.optInt("input_clock_id", -1)
                }
            }
        path.clockEntities == entities &&
            path.sourceEntityId == metadata.optInt("clock_source_entity_id", -1) &&
            path.sourceControls == metadata.optInt("clock_source_controls", -1) &&
            selectorsMatch && multipliersMatch
    }
}

internal fun isSafeToFallbackToPcm(
    autoDsdFallbackAllowed: Boolean,
    dataFormat: Int,
    startFailure: Throwable?
): Boolean =
    autoDsdFallbackAllowed && dataFormat in setOf(4, 6) &&
        startFailure?.message?.contains("FATAL", ignoreCase = true) != true

/**
 * The compatibility planner chooses the output tuple; the transport planner
 * must realize that exact alternate and endpoint, not merely an equivalent
 * rate/bit-depth format on a different interface alternate.
 *
 * DoP is represented as a 24-bit carrier by the compatibility planner while
 * the USB AudioStreaming transport descriptor remains ordinary PCM.
 */
internal fun usbTransportPlanMatchesCompatibility(
    compatibility: JSONObject,
    transport: JSONObject,
    expectedTransportDataFormat: String
): Boolean {
    val outputFormat = compatibility.optString("output_data_format", "")
    val outputRate = compatibility.optInt("output_sample_rate", -1)
    val outputChannels = compatibility.optInt("output_channels", -1)
    val outputBits = compatibility.optInt("output_valid_bits", -1)
    val outputSubslot = compatibility.optInt("output_subslot_bytes", -1)
    // PCM compatibility plans expose the selected tuple at the root. The
    // descriptor-backed DoP planner wraps its selected USB transport tuple in
    // "plan" because the outer object also carries DoP authorization metadata.
    // Keep the PCM contract unchanged and unwrap only the explicit DoP shape.
    val selectedTuple = when (outputFormat) {
        "pcm", "pcm8", "ieee_float" -> compatibility
        "dop" -> compatibility.optJSONObject("plan") ?: return false
        else -> return false
    }
    val interfaceNumber = selectedTuple.optInt("interface_number", -1)
    val alternateSetting = selectedTuple.optInt("alternate_setting", -1)
    val endpointAddress = selectedTuple.optInt("endpoint_address", -1)

    val formatCompatible = when (outputFormat) {
        "pcm", "pcm8", "ieee_float" -> outputFormat == expectedTransportDataFormat
        "dop" -> expectedTransportDataFormat == "pcm" &&
            outputBits == 24 && outputSubslot in 3..4 &&
            selectedTuple.optString("data_format", "") == "pcm"
        else -> false
    }
    if (!formatCompatible || outputRate <= 0 || outputChannels !in 1..8 ||
        outputBits !in 8..32 || outputSubslot !in 1..4 ||
        interfaceNumber !in 0..255 || alternateSetting !in 1..255 ||
        endpointAddress !in 1..127
    ) return false

    return transport.optInt("interface_number", -1) == interfaceNumber &&
        transport.optInt("alternate_setting", -1) == alternateSetting &&
        transport.optInt("endpoint_address", -1) == endpointAddress &&
        transport.optInt("sample_rate", -1) == outputRate &&
        transport.optInt("channels", -1) == outputChannels &&
        transport.optInt("bit_resolution", -1) == outputBits &&
        transport.optInt("subslot_bytes", -1) == outputSubslot &&
        transport.optString("data_format", "") == expectedTransportDataFormat
}

internal fun usbFramesToMilliseconds(frames: Long, sampleRate: Int): Long {
    if (frames <= 0L || sampleRate <= 0) return 0L
    val rate = sampleRate.toLong()
    val wholeSeconds = frames / rate
    val remainderFrames = frames % rate
    val wholeMilliseconds = if (wholeSeconds > Long.MAX_VALUE / 1_000L) {
        return Long.MAX_VALUE
    } else {
        wholeSeconds * 1_000L
    }
    val fractionalMilliseconds = remainderFrames * 1_000L / rate
    return if (wholeMilliseconds > Long.MAX_VALUE - fractionalMilliseconds) {
        Long.MAX_VALUE
    } else {
        wholeMilliseconds + fractionalMilliseconds
    }
}

internal class UsbNativePlaybackSession private constructor(
    private val usb: UsbLibusbSession,
    private val usbManager: UsbManager,
    private val expectedUsbDevice: UsbDevice,
    private val rawDescriptorSnapshot: ByteArray,
    private val actualVendorId: Int,
    private val actualProductId: Int,
    private val uac2NativeDsdMetadataJson: String?,
    private val decoderHandle: Long,
    private val sampleRate: Int,
    private val endpoint: Int,
    private val maxPacketSize: Int,
    private val interval: Int,
    private val channels: Int,
    private val validBits: Int,
    private val subslotBytes: Int,
    private val dataFormat: Int,
    private val feedbackEndpoint: Int,
    private val feedbackMaxPacketSize: Int,
    private val feedbackInterval: Int,
    private val feedbackIntervalMode: Int,
    private val synchronizationType: Int,
    private val usesImplicitFeedback: Boolean,
    private val uac1SampleRateControlAdvertised: Boolean,
    private val uacProtocol: Int,
    private val uac2ControlInterface: Int?,
    private val uac2ClockSourceEntity: Int?,
    private val uac2ClockControls: Int?,
    private val uac2ClockSelectorEntity: Int?,
    private val uac2ClockSelectorControls: Int?,
    private val uac2SelectorClockSources: IntArray,
    private val uac2SelectorSourceControls: IntArray,
    private val uac2ClockMultiplierEntity: Int?,
    private val uac2ClockMultiplierControls: Int?,
    private val uac2ClockPaths: List<Uac2ClockPath>,
    private val uacVolumeControl: UacVolumeControl?,
    private val interfaceNumber: Int,
    private val alternateSetting: Int,
    private val requiresResampling: Boolean,
    private val requiresBitDepthConversion: Boolean,
    private val requiresSampleFormatConversion: Boolean,
    private val bitPerfectCandidate: Boolean,
    private val rateAuthority: String,
    private val autoDsdFallbackAllowed: Boolean
) : Closeable {
    internal fun canFallbackToPcmOnStartFailure(failure: Throwable?): Boolean =
        isSafeToFallbackToPcm(autoDsdFallbackAllowed, dataFormat, failure)
    internal val outputSampleRateHz: Int get() = sampleRate
    internal val outputBitDepth: Int get() = validBits
    internal val outputFormatLabel: String
        get() = when (dataFormat) {
            1 -> "Signed PCM $validBits-bit"
            2 -> "Unsigned PCM8"
            3 -> "IEEE Float32"
            4 -> "Native DSD · UAC3 64-bit"
            5 -> "DoP 1.1 · 24-bit carrier"
            6 -> "Native DSD · UAC2 profile"
            else -> "Unknown USB format"
        }
    internal val resamplingRequired: Boolean get() = requiresResampling
    internal val bitDepthConversionRequired: Boolean get() = requiresBitDepthConversion
    internal val sampleFormatConversionRequired: Boolean get() = requiresSampleFormatConversion
    internal val isBitPerfectCandidate: Boolean get() = bitPerfectCandidate
    internal val clockNegotiationMode: String
        get() = when {
            dataFormat == 4 && uac2ClockSourceEntity != null -> "UAC3_GET_CUR_SET_CUR_VERIFIED"
            dataFormat == 6 && uac2ClockSourceEntity != null -> "UAC2_NATIVE_DSD_GET_CUR_SET_CUR_VERIFIED"
            uac2ClockSourceEntity != null -> "UAC2/UAC3_GET_CUR_SET_CUR_VERIFIED"
            uac1SampleRateControlAdvertised -> "UAC1_SET_CUR"
            else -> "UAC1_FIXED_RATE_DESCRIPTOR"
        }
    internal val feedbackEndpointConfigured: Boolean get() = feedbackEndpoint != 0

    private var clockNegotiationCompleted = false
    @Volatile private var clockSnapshot: UacClockNegotiationSnapshot? = null
    private var closed = false
    @Volatile private var cachedVolumeSnapshot: UacVolumeSnapshot? = null
    @Volatile private var volumeWriteVerified = false

    private fun revalidateUac2SessionBeforeTransfer(): Result<Unit> {
        if (dataFormat !in 5..6) return Result.success(Unit)
        val metadata = uac2NativeDsdMetadataJson
            ?: return Result.failure(IllegalStateException("Direct USB DSD session is missing its descriptor-backed transport plan"))
        val current = currentConnectedUsbDevice(usbManager, expectedUsbDevice)
            ?: return Result.failure(IllegalStateException("UAC2 device detached or identity changed before transfer"))
        if (!usbManager.hasPermission(current) ||
            current.vendorId != actualVendorId || current.productId != actualProductId
        ) {
            return Result.failure(SecurityException("UAC2 USB permission or VID/PID identity changed before transfer"))
        }
        val currentDescriptors = try {
            val probe = usbManager.openDevice(current)
                ?: return Result.failure(IllegalStateException("Unable to reopen UAC2 device for pre-transfer descriptor validation"))
            try {
                probe.rawDescriptors.copyOf()
            } finally {
                probe.close()
            }
        } catch (error: Throwable) {
            return Result.failure(error)
        }
        if (!rawDescriptorSnapshot.contentEquals(currentDescriptors)) {
            return Result.failure(IllegalStateException("UAC2 descriptor snapshot changed before transfer; refusing stale metadata"))
        }
        return try {
            if (dataFormat == 5) {
                val planned = JSONObject(metadata)
                val plan = planned.optJSONObject("plan")
                    ?: return Result.failure(IllegalStateException("DoP plan metadata is incomplete"))
                val refreshed = JSONObject(
                    NativeAudio.nativePlanUsbDop(
                        currentDescriptors,
                        current.vendorId,
                        current.productId,
                        plan.optInt("dsd_rate", -1),
                        plan.optInt("channels", -1),
                        planned.optBoolean("dop_authorized")
                    )
                )
                val refreshedPlan = refreshed.optJSONObject("plan")
                val matches = refreshed.optBoolean("ok") &&
                    planned.optBoolean("dop_authorized") &&
                    refreshedPlan != null &&
                    listOf(
                        "interface_number", "alternate_setting", "endpoint_address",
                        "max_packet_size", "interval", "sample_rate", "dsd_rate",
                        "channels", "subslot_bytes", "bit_resolution",
                        "feedback_endpoint_address", "feedback_max_packet_size", "feedback_interval"
                    ).all { key -> refreshedPlan.optInt(key, Int.MIN_VALUE) == plan.optInt(key, Int.MIN_VALUE) }
                if (matches) Result.success(Unit)
                else Result.failure(IllegalStateException(
                    refreshed.optString("error", "DoP descriptor/VID/PID pre-transfer validation failed")
                ))
            } else {
                val validation = JSONObject(
                    NativeAudio.nativeValidateUac2NativeDsdMetadata(
                        metadata, currentDescriptors, current.vendorId, current.productId
                    )
                )
                if (validation.optBoolean("ok") &&
                    validation.optBoolean("descriptor_validated") &&
                    validation.optInt("schema_version", -1) == Uac2NativeDsdMetadata.SCHEMA_VERSION
                ) Result.success(Unit)
                else Result.failure(IllegalStateException(
                    validation.optString("error", "UAC2 schema v2 pre-transfer validation failed")
                ))
            }
        } catch (error: Throwable) {
            Result.failure(error)
        }
    }

    @Synchronized
    fun start(initialPositionMs: Long = 0L, applySafeStartupVolume: Boolean = true): Result<Unit> {
        if (closed) return Result.failure(IllegalStateException("USB playback session is closed"))
        val metadataValidation = revalidateUac2SessionBeforeTransfer()
        if (metadataValidation.isFailure) return metadataValidation
        Log.i("FloweryUsbNative", "PLAYBACK_START_BEGIN sampleRate=$sampleRate channels=$channels validBits=$validBits subslotBytes=$subslotBytes dataFormat=$dataFormat endpoint=0x${endpoint.toString(16)} maxPacketSize=$maxPacketSize interval=$interval uac2=${uac2ClockSourceEntity != null} feedbackEndpoint=0x${feedbackEndpoint.toString(16)} feedbackPacketBytes=$feedbackMaxPacketSize")
        val negotiateClock: () -> Result<Unit> = if (uac2ClockSourceEntity != null) {
            val controlInterface = uac2ControlInterface
                ?: return Result.failure(IllegalStateException("UAC2 control interface is missing"))
            val operation: () -> Result<Unit> = {
                usb.negotiateUac2Clock(
                    controlInterface,
                    uac2ClockSourceEntity,
                    uac2ClockControls ?: 0,
                    sampleRate,
                    uac2ClockSelectorEntity ?: 0,
                    uac2ClockSelectorControls ?: 0,
                    uac2SelectorClockSources,
                    uac2SelectorSourceControls,
                    uac2ClockMultiplierEntity ?: 0,
                    uac2ClockMultiplierControls ?: 0,
                    uac2ClockPaths,
                    uacProtocol
                )
            }
            operation
        } else if (uac1SampleRateControlAdvertised) {
            val operation: () -> Result<Unit> = {
                usb.setUac1SampleRate(endpoint, sampleRate)
            }
            operation
        } else {
            // The selected UAC1 alternate advertises a fixed discrete rate;
            // do not send an unsupported endpoint SET_CUR request.
            { Result.success(Unit) }
        }
        val result = startUsbPlaybackTransaction(
            negotiateClock = negotiateClock,
            startNativePlayback = {
                if (isHardwareVolumeAvailableForTransport(dataFormat)) prepareFeatureUnitVolume(applySafeStartupVolume)
                else Log.i("FloweryUsbNative", "USB_VOLUME_TRANSPORT_STATE detected=${uacVolumeControl?.supportsRead == true} writable=${uacVolumeControl?.supportsWrite == true} available=false dataFormat=$dataFormat reason=bit-preserving-dsd")
                usb.startPlayback(
                    decoderHandle, endpoint, maxPacketSize, interval,
                    sampleRate, channels, validBits, subslotBytes, dataFormat, feedbackEndpoint,
                    feedbackMaxPacketSize, feedbackInterval, feedbackIntervalMode, initialPositionMs,
                    uac2NativeDsdMetadataJson?.takeIf { dataFormat in 5..6 },
                    rawDescriptorSnapshot.takeIf { dataFormat in 5..6 }?.copyOf(),
                    if (dataFormat in 5..6) actualVendorId else 0,
                    if (dataFormat in 5..6) actualProductId else 0
                )
            },
            rollbackClock = { usb.rollbackClockNegotiation() },
            commitClock = { usb.commitClockNegotiation() },
            rollbackOnStartFailure = uac2ClockSourceEntity != null
        )
        if (result.isSuccess) {
            clockNegotiationCompleted = true
            clockSnapshot = usb.lastClockNegotiationSnapshot() ?: when {
                uac2ClockSourceEntity != null -> null
                uac1SampleRateControlAdvertised -> null
                else -> UacClockNegotiationSnapshot(
                    requiredOutputHz = sampleRate,
                    requiredSourceHz = sampleRate,
                    activeSourceHz = sampleRate,
                    previousSourceHz = null,
                    sourceWritable = false,
                    confidence = "descriptor_fixed",
                    sourceEntityId = null,
                    pathEntityCount = 0,
                    protocol = 0x00
                )
            }
            Log.i(
                "FloweryUsbNative",
                "PLAYBACK_START_SUCCESS sampleRate=$sampleRate clockVerification=$clockNegotiationMode " +
                    "clockConfidence=${clockSnapshot?.confidence ?: "incomplete"} " +
                    "requiredSourceHz=${clockSnapshot?.requiredSourceHz} " +
                    "activeSourceHz=${clockSnapshot?.activeSourceHz} " +
                    "busSpeed=${usb.busSpeed()} status=${usb.playbackStatus()}"
            )
            Log.i(
                "FloweryUsbNative",
                "USB_VOLUME_CAPABILITY detected=${uacVolumeControl?.supportsRead == true} " +
                    "writable=${uacVolumeControl?.supportsWrite == true} " +
                    "unit=${uacVolumeControl?.unitId ?: -1}"
            )

        } else {
            Log.e("FloweryUsbNative", "PLAYBACK_START_FAILED sampleRate=$sampleRate endpoint=0x${endpoint.toString(16)}", result.exceptionOrNull())
        }
        return result
    }

    /** Read and, when possible, attenuate the DAC before isochronous playback starts. */
    private fun prepareFeatureUnitVolume(applySafeStartupVolume: Boolean) {
        val control = uacVolumeControl ?: return
        val read = usb.readUacVolume(control)
        if (read.isFailure) {
            Log.w("FloweryUsbNative", "USB_VOLUME_READ_UNAVAILABLE unit=${control.unitId} reason=${read.exceptionOrNull()?.message}")
            return
        }
        val snapshot = read.getOrThrow()
        cachedVolumeSnapshot = snapshot
        Log.i(
            "FloweryUsbNative",
            "USB_VOLUME_READY unit=${control.unitId} protocol=${control.protocol} channel=${snapshot.channel} " +
                "currentDb256=${snapshot.currentDb256} minDb256=${snapshot.minimumDb256} " +
                "maxDb256=${snapshot.maximumDb256} resolutionDb256=${snapshot.resolutionDb256} " +
                "readableChannels=${control.readableChannels.joinToString(separator = ",")} " +
                "writableChannels=${control.writableChannels.joinToString(separator = ",")}"
        )
        if (!applySafeStartupVolume || !control.supportsWrite) return
        val target = UacVolumeMath.safeStartupTarget(snapshot) ?: run {
            Log.i("FloweryUsbNative", "USB_VOLUME_SAFE_STARTUP_ALREADY_SAFE currentDb256=${snapshot.currentDb256}")
            return
        }
        Log.i(
            "FloweryUsbNative",
            "USB_VOLUME_SAFE_STARTUP requestedDb256=$target currentDb256=${snapshot.currentDb256} " +
                "minimumDb256=${snapshot.minimumDb256} maximumDb256=${snapshot.maximumDb256} " +
                "resolutionDb256=${snapshot.resolutionDb256} beforeStream=true"
        )
        val result = usb.setUacVolume(control, UacVolumeMath.fractionForDb256(target))
        result.onSuccess { updated ->
            cachedVolumeSnapshot = updated
            volumeWriteVerified = true
            Log.i("FloweryUsbNative", "USB_VOLUME_SAFE_STARTUP_COMPLETE currentDb256=${updated.currentDb256} applied=true beforeStream=true")
        }.onFailure { error ->
            Log.e("FloweryUsbNative", "USB_VOLUME_SAFE_STARTUP_FAILED beforeStream=true reason=${error.message}")
        }
    }
    /** True only when descriptors expose a readable Feature Unit volume control. */
    fun hasHardwareVolumeControl(): Boolean = uacVolumeControl?.supportsRead == true

    /** True only when at least one Feature Unit channel advertises host-writable volume. */
    fun hasWritableHardwareVolumeControl(): Boolean = uacVolumeControl?.supportsWrite == true

    fun isHardwareVolumeAvailable(): Boolean = isHardwareVolumeAvailableForTransport(dataFormat)

    @Synchronized
    fun volumeSnapshot(): Result<UacVolumeSnapshot> {
        if (!allowsFeatureUnitVolumeTransfers(dataFormat)) {
            return Result.failure(IllegalStateException("Hardware volume control is disabled for bit-preserving DSD transport"))
        }
        val control = uacVolumeControl
            ?: return Result.failure(IllegalStateException("USB DAC does not advertise a Feature Unit volume control"))
        return usb.readUacVolume(control).onSuccess { cachedVolumeSnapshot = it }
    }

    @Synchronized
    fun setVolumeFraction(fraction: Float): Result<UacVolumeSnapshot> {
        volumeWriteVerified = false
        if (!allowsFeatureUnitVolumeTransfers(dataFormat)) {
            return Result.failure(IllegalStateException("Volume changes are disabled for bit-preserving DSD transport"))
        }
        val control = uacVolumeControl
            ?: return Result.failure(IllegalStateException("USB DAC does not advertise a Feature Unit volume control"))
        return usb.setUacVolume(control, fraction)
            .onSuccess {
                cachedVolumeSnapshot = it
                volumeWriteVerified = true
                Log.i(
                    "FloweryUsbNative",
                    "USB_VOLUME_SET_VERIFIED unit=${control.unitId} channel=${it.channel} " +
                        "currentDb256=${it.currentDb256} requestedFraction=$fraction"
                )
            }
            .onFailure {
                Log.w("FloweryUsbNative", "USB_VOLUME_SET_FAILED unit=${control.unitId} reason=${it.message}")
            }
    }

    /** Applies the conservative startup attenuation after the Feature Unit has been read. */
    @Synchronized
    fun applySafeStartupVolume(): Result<UacVolumeSnapshot> {
        val snapshot = cachedVolumeSnapshot ?: volumeSnapshot().getOrElse {
            return Result.failure(it)
        }
        val target = UacVolumeMath.safeStartupTarget(snapshot)
            ?: return Result.success(snapshot)
        val fraction = UacVolumeMath.fractionForDb256(target)
        Log.i(
            "FloweryUsbNative",
            "USB_VOLUME_SAFE_STARTUP requestedDb256=$target currentDb256=${snapshot.currentDb256} " +
                "minimumDb256=${snapshot.minimumDb256} maximumDb256=${snapshot.maximumDb256} " +
                "resolutionDb256=${snapshot.resolutionDb256}"
        )
        return setVolumeFraction(fraction)
    }
    fun hasVerifiedVolumeWrite(): Boolean = volumeWriteVerified

    fun cachedVolumeSnapshot(): UacVolumeSnapshot? = cachedVolumeSnapshot

    @Synchronized
    fun currentVolumeFraction(): Float =
        (cachedVolumeSnapshot ?: volumeSnapshot().getOrNull())?.asLinearFraction() ?: 1f

    @Synchronized
    fun pause(): Result<Unit> = usb.pausePlayback()
    @Synchronized
    fun resume(): Result<Unit> = usb.resumePlayback()
    @Synchronized
    fun seek(positionMs: Long): Result<Long> = usb.seekPlayback(decoderHandle, positionMs)

    @Synchronized
    fun positionMs(): Long {
        if (closed || sampleRate <= 0) return 0L
        return runCatching {
            val status = JSONObject(usb.playbackStatus())
            usbFramesToMilliseconds(status.optLong("positionFrames", 0L), sampleRate)
        }.getOrDefault(0L)
    }

    @Synchronized
    fun status(): JSONObject = JSONObject(usb.playbackStatus()).apply {
        val snapshot = clockSnapshot
        val feedbackConfigured = feedbackEndpointConfigured
        val feedbackEstimate = optDouble("feedbackEstimatedRateHz", Double.NaN).takeIf { it.isFinite() }
        val feedbackObserved = optDouble("feedbackLastObservedRateHz", Double.NaN).takeIf { it.isFinite() }
        val feedbackAge = optLong("feedbackAgeMs", -1L).takeIf { it >= 0L }
        val feedbackCount = optLong("feedbackSampleCount", 0L)
        val feedbackRejected = optLong("feedbackRejectedSamples", 0L)
        val feedbackStale = optBoolean("feedbackStale", true)
        val feedbackConfidence = when {
            usesImplicitFeedback -> "implicit_nominal"
            !feedbackConfigured -> "not_configured"
            feedbackCount == 0L -> "acquiring"
            feedbackStale -> "stale"
            feedbackEstimate != null -> "locked"
            else -> "acquiring"
        }
        val clockConfidence = when {
            !clockNegotiationCompleted -> "incomplete"
            snapshot != null -> snapshot.confidence
            uac2ClockSourceEntity != null -> "incomplete"
            uac1SampleRateControlAdvertised -> "set_without_readback"
            else -> "descriptor_fixed"
        }
        val rateConfirmed = clockNegotiationCompleted && when (clockConfidence) {
            "verified", "read_only_matched", "descriptor_fixed" -> true
            else -> false
        }
        // Bit-perfect remains a candidate only when the planner said so and the
        // negotiated (or fixed) clock still matches the selected output rate.
        val clockMatchesOutput = snapshot?.activeSourceHz?.let { it == sampleRate }
            ?: snapshot?.requiredSourceHz?.let { it == sampleRate }
            ?: (clockConfidence == "descriptor_fixed" || clockConfidence == "set_without_readback")
        val effectiveBitPerfectCandidate = bitPerfectCandidate && rateConfirmed && clockMatchesOutput

        put("outputSampleRateHz", sampleRate)
        put("outputValidBits", validBits)
        put("outputDataFormat", dataFormat)
        put("interfaceNumber", interfaceNumber)
        put("alternateSetting", alternateSetting)
        put("uacVersion", when (uacProtocol) {
            0x30 -> "UAC3"
            0x20 -> "UAC2"
            else -> "UAC1"
        })
        put("uacProtocol", uacProtocol)
        put("rateAuthority", rateAuthority)
        put("rateConfirmation", when {
            !clockNegotiationCompleted -> "pending"
            rateConfirmed -> "confirmed"
            clockConfidence == "set_without_readback" -> "set_without_readback"
            else -> "unconfirmed"
        })
        put("clockNegotiationMode", clockNegotiationMode)
        put("clockNegotiationCompleted", clockNegotiationCompleted)
        put("clockRateVerified", clockConfidence == "verified")
        put("clockConfidence", clockConfidence)
        put("requiredClockRateHz", snapshot?.requiredSourceHz ?: sampleRate)
        put("negotiatedClockRateHz", snapshot?.activeSourceHz ?: JSONObject.NULL)
        put("previousClockRateHz", snapshot?.previousSourceHz ?: JSONObject.NULL)
        put("clockSourceWritable", snapshot?.sourceWritable ?: JSONObject.NULL)
        put("clockSourceEntityId", snapshot?.sourceEntityId ?: JSONObject.NULL)
        put("clockPathEntityCount", snapshot?.pathEntityCount ?: 0)
        put("uac1RateReadbackAvailable", snapshot?.protocol == 0x00 && snapshot.activeSourceHz != null)
        put("feedbackEndpointConfigured", feedbackConfigured)
        put("usesImplicitFeedback", usesImplicitFeedback)
        put("synchronizationType", if (synchronizationType >= 0) synchronizationType else JSONObject.NULL)
        put("feedbackConfidence", feedbackConfidence)
        put("feedbackRateTelemetryAvailable", feedbackEstimate != null)
        put("feedbackEstimatedRateHz", feedbackEstimate ?: JSONObject.NULL)
        put("feedbackLastObservedRateHz", feedbackObserved ?: JSONObject.NULL)
        put("feedbackAgeMs", feedbackAge ?: JSONObject.NULL)
        put("feedbackSampleCount", feedbackCount)
        put("feedbackRejectedSamples", feedbackRejected)
        put("feedbackStale", feedbackStale)
        put("feedbackRateIsClockObservation", true)
        put("bitPerfectCandidate", effectiveBitPerfectCandidate)
        put("bitPerfectPlannerCandidate", bitPerfectCandidate)
        put("requiresResampling", requiresResampling)
        put("requiresBitDepthConversion", requiresBitDepthConversion)
        put("requiresSampleFormatConversion", requiresSampleFormatConversion)
        put(
            "transportConfidence",
            when {
                !clockNegotiationCompleted -> "incomplete"
                clockConfidence == "verified" && feedbackConfidence == "locked" -> "high"
                clockConfidence == "verified" && feedbackConfidence in setOf("not_configured", "implicit_nominal") -> "high"
                clockConfidence in setOf("verified", "read_only_matched", "descriptor_fixed", "set_without_readback") &&
                    feedbackConfidence in setOf("locked", "not_configured", "acquiring", "implicit_nominal") -> "medium"
                clockConfidence == "set_without_readback" -> "medium"
                feedbackConfidence == "stale" -> "low"
                else -> "low"
            }
        )
    }

    @Synchronized
    fun stopPlayback(): Result<Unit> {
        if (closed) return Result.success(Unit)
        return usb.stopPlayback()
    }

    @Synchronized
    override fun close() {
        if (closed) return
        closed = true
        // Native close owns the complete stop, transfer-drain, and session-removal
        // sequence. Do not call stop separately: close must still run if stop
        // reports an asynchronous teardown failure.
        usb.close()
    }

    companion object {
        private fun requestUsbPermission(
            context: Context,
            manager: UsbManager,
            device: UsbDevice
        ): Boolean {
            val action = "${context.packageName}.USB_PERMISSION.${UUID.randomUUID()}"
            val latch = CountDownLatch(1)
            var granted = false
            val receiver = object : BroadcastReceiver() {
                override fun onReceive(context: Context?, intent: Intent?) {
                    if (intent?.action != action) return
                    val returnedDevice = androidx.core.content.IntentCompat.getParcelableExtra(intent, UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
                    val sameDevice = returnedDevice == null ||
                        isSameUsbDeviceAfterReenumeration(
                            usbDeviceIdentity(device), usbDeviceIdentity(returnedDevice)
                        )
                    val permissionExtra = intent.getBooleanExtra(
                        UsbManager.EXTRA_PERMISSION_GRANTED, false
                    )
                    // The action is unique to this request, so always release the waiter.
                    // Some Android USB stacks omit or re-parcel the device extra differently.
                    val currentDevice = currentConnectedUsbDevice(manager, device)
                    granted = sameDevice && permissionExtra && currentDevice != null &&
                        manager.hasPermission(currentDevice)
                    Log.i(
                        "FloweryUsbPermission",
                        "callback device=${device.deviceName} returnedDevice=${returnedDevice?.deviceName} " +
                            "permissionExtra=$permissionExtra hasPermission=${currentDevice?.let(manager::hasPermission) == true}"
                    )
                    latch.countDown()
                }
            }
            val filter = IntentFilter(action)
            ContextCompat.registerReceiver(
                context, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED
            )
            try {
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                val permissionIntent = PendingIntent.getBroadcast(
                    context, device.deviceId, Intent(action).setPackage(context.packageName), flags
                )
                Log.i(
                    "FloweryUsbPermission",
                    "request device=${device.deviceName} id=${device.deviceId} " +
                        "alreadyGranted=${manager.hasPermission(device)}"
                )
                manager.requestPermission(device, permissionIntent)
                val callbackReceived = latch.await(30, TimeUnit.SECONDS)
                val currentDevice = currentConnectedUsbDevice(manager, device)
                val hasPermission = currentDevice?.let(manager::hasPermission) == true
                Log.i(
                    "FloweryUsbPermission",
                    "result device=${device.deviceName} callbackReceived=$callbackReceived " +
                        "callbackGranted=$granted hasPermission=$hasPermission"
                )
                return callbackReceived && granted && hasPermission
            } finally {
                try {
                    context.unregisterReceiver(receiver)
                } catch (_: Throwable) {
                    // Permission receiver cleanup is best-effort after the result is determined.
                }
            }
        }

        fun open(
            context: Context,
            decoderHandle: Long,
            sampleRate: Int,
            channels: Int,
            sourceBits: Int,
            sourceDataFormat: Int,
            dsdTransportMode: DsdUsbTransportMode = DsdUsbTransportMode.Auto,
            forcedUac2OutputRateHz: Int? = null
        ): Result<UsbNativePlaybackSession> {
            if (decoderHandle <= 0L || sampleRate <= 0 || channels !in 1..8 ||
                sourceBits !in 1..32 || sourceDataFormat !in 1..3 ||
                forcedUac2OutputRateHz?.let { it <= 0 } == true) {
                return Result.failure(IllegalArgumentException("Invalid USB playback source format"))
            }
            val dsdSourceInfo = NativeAudio.nativeGetDsdSourceInfo(decoderHandle)
            if (dsdSourceInfo == null) {
                Log.i(
                    "FloweryUsbNative",
                    "DSD_SOURCE_METADATA available=false preparedPlaybackRateHz=$sampleRate " +
                        "preparedChannels=$channels preparedBits=$sourceBits preparedFormat=$sourceDataFormat"
                )
            } else {
                Log.i(
                    "FloweryUsbNative",
                    "DSD_SOURCE_METADATA available=true originalDsdRateHz=${dsdSourceInfo.getOrNull(0) ?: -1} " +
                        "originalDsdChannels=${dsdSourceInfo.getOrNull(1) ?: -1} " +
                        "durationMs=${dsdSourceInfo.getOrNull(2) ?: -1} " +
                        "preparedPlaybackRateHz=$sampleRate preparedChannels=$channels " +
                        "preparedBits=$sourceBits preparedFormat=$sourceDataFormat"
                )
            }
            val requestedDsdMode = if (dsdSourceInfo == null) {
                DsdUsbTransportMode.Pcm
            } else {
                dsdTransportMode
            }
            val manager = context.applicationContext.getSystemService(Context.USB_SERVICE) as UsbManager
            val candidates = manager.deviceList.values.filter { device ->
                (0 until device.interfaceCount).any { index ->
                    val iface = device.getInterface(index)
                    iface.interfaceClass == 1 && iface.interfaceSubclass == 2 &&
                        (0 until iface.endpointCount).any { ep ->
                            val endpoint = iface.getEndpoint(ep)
                            endpoint.type == 1 && endpoint.direction == 0
                        }
                }
            }
            Log.i("FloweryUsbNative", "DEVICE_SCAN candidates=${candidates.size} sourceRate=$sampleRate channels=$channels sourceBits=$sourceBits sourceFormat=$sourceDataFormat")
            if (candidates.isEmpty()) {
                return Result.failure(IllegalStateException("No USB Audio playback device with an isochronous OUT endpoint is connected"))
            }

            var lastError: Throwable? = null
            for (candidate in candidates) {
                var device = candidate
                if (!manager.hasPermission(device)) {
                    val granted = requestUsbPermission(context, manager, device)
                    if (!granted) {
                        lastError = SecurityException("USB permission was not granted for ${device.productName ?: device.deviceName}")
                        continue
                    }
                }
                val connectedDevice = currentConnectedUsbDevice(manager, device)
                if (connectedDevice == null) {
                    lastError = IllegalStateException("USB device detached or re-enumerated before descriptor discovery")
                    Log.w("FloweryUsbNative", "USB_DEVICE_STALE original=${candidate.deviceName}")
                    continue
                }
                device = connectedDevice
                if (!manager.hasPermission(device)) {
                    lastError = SecurityException("USB permission is no longer valid for ${device.deviceName}")
                    continue
                }
                val probe = manager.openDevice(device)
                if (probe == null) {
                    lastError = IllegalStateException("Unable to open USB device ${device.deviceName}")
                    continue
                }
                Log.i("FloweryUsbNative", "USB_PROBE_OPEN device=${device.deviceName} vendorId=${device.vendorId} productId=${device.productId}")
                val rawDescriptors = probe.rawDescriptors.copyOf()
                // Preserve the exact AudioControl entity topology in diagnostics. This
                // distinguishes a DAC with no Feature Unit from a parser/topology mismatch.
                var descriptorOffset = 0
                var descriptorInterfaceClass = -1
                var descriptorInterfaceSubclass = -1
                var audioControlDescriptorsLogged = 0
                var audioStreamingDescriptorsLogged = 0
                var audioEndpointDescriptorsLogged = 0
                var audioInterfaceDescriptorsLogged = 0
                while (descriptorOffset + 2 <= rawDescriptors.size) {
                    val descriptorLength = rawDescriptors[descriptorOffset].toInt() and 0xff
                    val descriptorType = rawDescriptors[descriptorOffset + 1].toInt() and 0xff
                    if (descriptorLength < 2 || descriptorOffset + descriptorLength > rawDescriptors.size) {
                        Log.w("FloweryUsbNative", "USB_DESCRIPTOR_MALFORMED offset=$descriptorOffset length=$descriptorLength total=${rawDescriptors.size}")
                        break
                    }
                    if (descriptorType == 0x04 && descriptorLength >= 9) {
                        descriptorInterfaceClass = rawDescriptors[descriptorOffset + 5].toInt() and 0xff
                        descriptorInterfaceSubclass = rawDescriptors[descriptorOffset + 6].toInt() and 0xff
                        val descriptorProtocol = rawDescriptors[descriptorOffset + 7].toInt() and 0xff
                        if (descriptorInterfaceClass == 0x01 && audioInterfaceDescriptorsLogged < 32) {
                            val descriptorHex = rawDescriptors.copyOfRange(
                                descriptorOffset, descriptorOffset + descriptorLength
                            ).joinToString("") { "%02X".format(it.toInt() and 0xff) }
                            Log.i(
                                "FloweryUsbNative",
                                "USB_AUDIO_INTERFACE offset=$descriptorOffset " +
                                    "iface=${rawDescriptors[descriptorOffset + 2].toInt() and 0xff} " +
                                    "alt=${rawDescriptors[descriptorOffset + 3].toInt() and 0xff} " +
                                    "endpoints=${rawDescriptors[descriptorOffset + 4].toInt() and 0xff} " +
                                    "subclass=$descriptorInterfaceSubclass protocol=$descriptorProtocol bytes=$descriptorHex"
                            )
                            audioInterfaceDescriptorsLogged++
                        }
                    } else if (descriptorType == 0x24 &&
                        descriptorInterfaceClass == 0x01 && descriptorInterfaceSubclass == 0x01 &&
                        audioControlDescriptorsLogged < 64
                    ) {
                        val descriptorHex = rawDescriptors.copyOfRange(
                            descriptorOffset, descriptorOffset + descriptorLength
                        ).joinToString("") { "%02X".format(it.toInt() and 0xff) }
                        Log.i("FloweryUsbNative", "USB_AC_DESCRIPTOR offset=$descriptorOffset bytes=$descriptorHex")
                        audioControlDescriptorsLogged++
                    } else if (descriptorType == 0x24 &&
                        descriptorInterfaceClass == 0x01 && descriptorInterfaceSubclass == 0x02 &&
                        audioStreamingDescriptorsLogged < 64
                    ) {
                        val descriptorHex = rawDescriptors.copyOfRange(
                            descriptorOffset, descriptorOffset + descriptorLength
                        ).joinToString("") { "%02X".format(it.toInt() and 0xff) }
                        Log.i("FloweryUsbNative", "USB_AS_DESCRIPTOR offset=$descriptorOffset bytes=$descriptorHex")
                        audioStreamingDescriptorsLogged++
                    } else if (descriptorType == 0x05 &&
                        descriptorInterfaceClass == 0x01 &&
                        audioEndpointDescriptorsLogged < 64
                    ) {
                        val descriptorHex = rawDescriptors.copyOfRange(
                            descriptorOffset, descriptorOffset + descriptorLength
                        ).joinToString("") { "%02X".format(it.toInt() and 0xff) }
                        Log.i("FloweryUsbNative", "USB_AUDIO_ENDPOINT offset=$descriptorOffset bytes=$descriptorHex")
                        audioEndpointDescriptorsLogged++
                    }
                    descriptorOffset += descriptorLength
                }
                Log.i(
                    "FloweryUsbNative",
                    "USB_DESCRIPTOR_SUMMARY rawBytes=${rawDescriptors.size} " +
                        "audioInterfaces=$audioInterfaceDescriptorsLogged " +
                        "ac=$audioControlDescriptorsLogged " +
                        "as=$audioStreamingDescriptorsLogged " +
                        "endpoints=$audioEndpointDescriptorsLogged"
                )
                // Bounded config dump for offline reconstruction when the parser accepts no alternates.
                if (rawDescriptors.size in 1..2048) {
                    val configHex = rawDescriptors.joinToString("") { "%02X".format(it.toInt() and 0xff) }
                    Log.i("FloweryUsbNative", "USB_CONFIG_DESCRIPTOR_HEX bytes=${rawDescriptors.size} hex=$configHex")
                }
                val volumeControl = UsbAudioVolumeDescriptorParser.parse(rawDescriptors)
                Log.i(
                    "FloweryUsbNative",
                    "USB_VOLUME_CAPABILITY device=${device.deviceName} featureUnit=${volumeControl?.unitId ?: 0} " +
                        "readable=${volumeControl?.readableChannels?.joinToString(separator = ",") ?: "none"} " +
                        "writable=${volumeControl?.writableChannels?.joinToString(separator = ",") ?: "none"}"
                )
                var selectedDsdMode = DsdUsbTransportMode.Pcm
                var uac2NativeDsdMetadataJson: String? = null
                val compatibilityJson = try {
                    fun pcmPlan(
                        rate: Int = sampleRate,
                        bits: Int = sourceBits,
                        format: Int = sourceDataFormat,
                        validateDsdPcm: Boolean = true
                    ): JSONObject {
                        val plan = JSONObject(
                            if (forcedUac2OutputRateHz != null) {
                                NativeAudio.nativePlanUsbOutputCompatibilityAtRate(
                                    rawDescriptors, rate, channels, bits, format,
                                    forcedUac2OutputRateHz
                                )
                            } else {
                                NativeAudio.nativePlanUsbOutputCompatibility(
                                    rawDescriptors, rate, channels, bits, format
                                )
                            }
                        )
                        if (validateDsdPcm && dsdSourceInfo != null && plan.optBoolean("ok")) {
                            val outputRate = plan.optInt("output_sample_rate", -1)
                            val outputBits = plan.optInt("output_valid_bits", -1)
                            val integerPcm = plan.optString("output_data_format") == "pcm" &&
                                outputBits in setOf(16, 20, 24, 32) &&
                                plan.optInt("output_subslot_bytes", -1) in 2..4 &&
                                plan.optInt("output_channels", -1) == channels &&
                                !plan.optBoolean("requires_channel_mapping")
                            val decimatorRate = if (integerPcm && outputRate > 0) {
                                NativeAudio.nativeGetDsdPcmOutputRate(decoderHandle, outputRate, outputBits)
                            } else -1
                            if (!integerPcm || decimatorRate <= 0 || decimatorRate > outputRate) {
                                plan.put("ok", false)
                                plan.put(
                                    "error",
                                    "No valid DSD decimator rate can feed the negotiated USB PCM alternate"
                                )
                            } else {
                                val requiresPcmResampling = decimatorRate != outputRate
                                plan.put("requires_resampling", requiresPcmResampling)
                                plan.put("dsd_decimator_rate_hz", decimatorRate)
                                plan.put("pcm_resampler_input_rate_hz", if (requiresPcmResampling) decimatorRate else JSONObject.NULL)
                                plan.put("pcm_resampler_output_rate_hz", if (requiresPcmResampling) outputRate else JSONObject.NULL)
                                plan.put("requires_bit_depth_conversion", false)
                                plan.put("requires_sample_format_conversion", false)
                                plan.put("bit_perfect_candidate", false)
                                plan.put("bit_perfect", "not_bit_perfect")
                                plan.put(
                                    "bit_perfect_reason",
                                    if (requiresPcmResampling) "DSD decimation followed by PCM sample-rate conversion"
                                    else "DSD-to-PCM decimation"
                                )
                                plan.put(
                                    "rate_authority",
                                    if (requiresPcmResampling) "dsd_pcm_decimator_plus_pcm_src" else "dsd_pcm_decimator"
                                )
                                Log.i(
                                    "FloweryUsbNative",
                                    "USB_DSD_PCM_PLAN sourceDsdRateHz=${dsdSourceInfo.getOrNull(0)} " +
                                        "plannedOutputRateHz=$outputRate actualDecimatorRateHz=$decimatorRate " +
                                        "pcmResampler=${if (requiresPcmResampling) "$decimatorRate->$outputRate" else "none"}"
                                )
                            }
                        }
                        return plan
                    }
                    // DSD→PCM rate preference from DAC capability:
                    // 88.2 kHz when advertised, else 44.1 kHz, else 48 kHz.
                    fun planBestDsdPcm(): JSONObject {
                        if (dsdSourceInfo == null) {
                            return pcmPlan()
                        }
                        val preferredRates = listOf(88_200, 44_100, 48_000)
                        var firstOk: JSONObject? = null
                        for (preferred in preferredRates) {
                            val plan = pcmPlan(rate = preferred)
                            if (!plan.optBoolean("ok")) {
                                continue
                            }
                            if (firstOk == null) {
                                firstOk = plan
                            }
                            val outputRate = plan.optInt("output_sample_rate", -1)
                            if (outputRate == preferred) {
                                Log.i(
                                    "FloweryUsbNative",
                                    "USB_DSD_PCM_RATE_PREFERENCE preferredHz=$preferred selectedHz=$outputRate"
                                )
                                return plan
                            }
                        }
                        val fallback = firstOk ?: pcmPlan(rate = 44_100)
                        Log.i(
                            "FloweryUsbNative",
                            "USB_DSD_PCM_RATE_PREFERENCE preferredHz=none " +
                                "selectedHz=${fallback.optInt("output_sample_rate", -1)} " +
                                "ok=${fallback.optBoolean("ok")}"
                        )
                        return fallback
                    }
                    val dsdRate = dsdSourceInfo?.getOrNull(0)?.toInt()
                    fun validateUac2NativeDsdCandidate(plan: JSONObject): Boolean {
                        val metadata = plan.optJSONObject("uac2_native_dsd_metadata") ?: return true
                        val validation = JSONObject(
                            NativeAudio.nativeValidateUac2NativeDsdMetadata(
                                metadata.toString(), rawDescriptors.copyOf(),
                                device.vendorId, device.productId
                            )
                        )
                        plan.put("uac2_metadata_validation", validation)
                        val valid = validation.optBoolean("ok") &&
                            validation.optBoolean("descriptor_validated") &&
                            validation.optInt("schema_version", -1) == Uac2NativeDsdMetadata.SCHEMA_VERSION
                        plan.put("uac2_metadata_descriptor_validated", valid)
                        if (valid) {
                            uac2NativeDsdMetadataJson = metadata.toString()
                        } else {
                            plan.put("ok", false)
                            plan.put(
                                "error",
                                "UAC2 candidate metadata failed native descriptor/VID/PID validation: " +
                                    validation.optString("error", "unknown validation failure")
                            )
                        }
                        return valid
                    }
                    fun dopPlan(rate: Int): JSONObject {
                        val plan = JSONObject(
                            NativeAudio.nativePlanUsbDop(rawDescriptors, device.vendorId, device.productId, rate, channels, true)
                        )
                        if (plan.optBoolean("ok")) {
                            val outputRate = plan.optInt("output_sample_rate", -1)
                            val outputChannels = plan.optInt("output_channels", -1)
                            val outputBits = plan.optInt("output_valid_bits", -1)
                            val outputSubslot = plan.optInt("output_subslot_bytes", -1)
                            val transport = plan.optJSONObject("plan")
                            val exactDoPTuple = rate % 16 == 0 && outputRate == rate / 16 &&
                                outputChannels == channels && outputBits == 24 && outputSubslot in 3..4 &&
                                transport != null && transport.optString("data_format") == "pcm" &&
                                transport.optBoolean("requires_uac2_clock_negotiation") &&
                                transport.optInt("sample_rate", -1) == outputRate
                            if (exactDoPTuple) {
                                plan.put("rate_authority", "uac2_clock_source_get_range_pending")
                                plan.put("requires_resampling", false)
                                plan.put("requires_bit_depth_conversion", false)
                                plan.put("requires_sample_format_conversion", false)
                                plan.put("bit_perfect_candidate", true)
                                plan.put("bit_perfect", "candidate")
                                plan.put("bit_perfect_reason", "DSD payload framed as DoP without PCM conversion")
                                uac2NativeDsdMetadataJson = plan.toString()
                            } else {
                                plan.put("ok", false)
                                plan.put("error", "Descriptor-backed DoP planner returned an inconsistent DSD/16 PCM24 transport tuple")
                            }
                        }
                        return plan
                    }
                    when (requestedDsdMode) {
                        DsdUsbTransportMode.Pcm -> if (dsdSourceInfo != null) planBestDsdPcm() else pcmPlan()
                        DsdUsbTransportMode.NativeDsd -> {
                            selectedDsdMode = DsdUsbTransportMode.NativeDsd
                            val nativePlan = JSONObject(
                                NativeAudio.nativePlanUsbNativeDsd(
                                    rawDescriptors,
                                    device.vendorId,
                                    device.productId,
                                    dsdRate ?: throw IllegalStateException("DSD source rate is unavailable"),
                                    channels
                                )
                            )
                            validateUac2NativeDsdCandidate(nativePlan)
                            nativePlan
                        }
                        DsdUsbTransportMode.Dop -> {
                            selectedDsdMode = DsdUsbTransportMode.Dop
                            val rate = dsdRate ?: throw IllegalStateException("DSD source rate is unavailable")
                            dopPlan(rate)
                        }
                        DsdUsbTransportMode.Auto -> {
                            val nativePlan = if (dsdRate != null && dsdRate % 64 == 0) {
                                JSONObject(
                                    NativeAudio.nativePlanUsbNativeDsd(
                                        rawDescriptors, device.vendorId, device.productId, dsdRate, channels
                                    )
                                ).also { candidate ->
                                    if (candidate.optBoolean("ok")) {
                                        validateUac2NativeDsdCandidate(candidate)
                                    }
                                }
                            } else null
                            val nativeSupported = nativePlan?.optBoolean("ok") == true
                            val automaticDopPlan = if (!nativeSupported && isAutoDopEligible(dsdRate)) {
                                runCatching { dopPlan(dsdRate!!) }.getOrNull()
                            } else null
                            val dopSupported = automaticDopPlan?.optBoolean("ok") == true
                            selectedDsdMode = selectAutoDsdOutputMode(nativeSupported, dopSupported)
                            Log.i(
                                "FloweryUsbNative",
                                "USB_DSD_AUTO_SELECTION mode=${selectedDsdMode.name.lowercase()} " +
                                    "originalDsdRateHz=${dsdRate ?: -1} nativeAvailable=$nativeSupported " +
                                    "dopEligible=${isAutoDopEligible(dsdRate)} dopAvailable=$dopSupported"
                            )
                            when (selectedDsdMode) {
                                DsdUsbTransportMode.NativeDsd -> nativePlan!!
                                DsdUsbTransportMode.Dop -> automaticDopPlan!!
                                DsdUsbTransportMode.Pcm -> planBestDsdPcm()
                                DsdUsbTransportMode.Auto -> error("Auto DSD mode must resolve to a concrete output")
                            }
                        }
                    }
                } catch (error: Throwable) {
                    Log.e("FloweryUsbNative", "USB_COMPATIBILITY_PLAN_EXCEPTION device=${device.deviceName}", error)
                    probe.close()
                    Log.i("FloweryUsbNative", "USB_PROBE_CONNECTION_CLOSED device=${device.deviceName} reason=compatibility-planner-exception")
                    lastError = error
                    continue
                }
                if (!compatibilityJson.optBoolean("ok")) {
                    val rejectError = compatibilityJson.optString("error", "No compatible DAC output tuple")
                    val parsedFormatCount = compatibilityJson.optInt("parsed_format_count", -1)
                    val warningArray = compatibilityJson.optJSONArray("warnings")
                    val warningCount = warningArray?.length() ?: 0
                    Log.w(
                        "FloweryUsbNative",
                        "USB_COMPATIBILITY_REJECTED device=${device.deviceName} error=$rejectError " +
                            "parsedFormatCount=$parsedFormatCount warningCount=$warningCount " +
                            "sourceRate=$sampleRate channels=$channels sourceBits=$sourceBits sourceFormat=$sourceDataFormat"
                    )
                    if (warningArray != null) {
                        for (warningIndex in 0 until warningArray.length()) {
                            Log.w(
                                "FloweryUsbNative",
                                "USB_PARSE_WARNING device=${device.deviceName} index=$warningIndex " +
                                    "message=${warningArray.optString(warningIndex)}"
                            )
                        }
                    }
                    try {
                        val parseJson = JSONObject(NativeAudio.nativeParseUsbAudioDescriptors(rawDescriptors))
                        val formats = parseJson.optJSONArray("formats")
                        val formatCount = formats?.length() ?: 0
                        Log.w(
                            "FloweryUsbNative",
                            "USB_PARSE_SUMMARY device=${device.deviceName} uacVersion=${parseJson.optString("uac_version", "none")} " +
                                "formatCount=$formatCount"
                        )
                        if (formats != null) {
                            for (formatIndex in 0 until formats.length()) {
                                val format = formats.optJSONObject(formatIndex) ?: continue
                                Log.w(
                                    "FloweryUsbNative",
                                    "USB_PARSE_FORMAT index=$formatIndex " +
                                        "iface=${format.optInt("interface_number")} " +
                                        "alt=${format.optInt("alternate_setting")} " +
                                        "protocol=${format.optInt("protocol")} " +
                                        "channels=${format.opt("channels")} " +
                                        "bits=${format.opt("bit_resolution")} " +
                                        "subslot=${format.opt("subslot_bytes")} " +
                                        "sync=${format.opt("synchronization_type")} " +
                                        "endpoint=${format.opt("endpoint_address")} " +
                                        "feedback=${format.opt("feedback_endpoint_address")} " +
                                        "rates=${format.optJSONArray("sample_rates")}"
                                )
                            }
                        }
                        val parseWarnings = parseJson.optJSONArray("warnings")
                        if (parseWarnings != null) {
                            for (warningIndex in 0 until parseWarnings.length()) {
                                Log.w(
                                    "FloweryUsbNative",
                                    "USB_PARSE_WARNING device=${device.deviceName} source=parse index=$warningIndex " +
                                        "message=${parseWarnings.optString(warningIndex)}"
                                )
                            }
                        }
                    } catch (parseError: Throwable) {
                        Log.w(
                            "FloweryUsbNative",
                            "USB_PARSE_SUMMARY_FAILED device=${device.deviceName} error=${parseError.message}"
                        )
                    }
                    probe.close()
                    lastError = IllegalStateException(rejectError)
                    continue
                }
                val outputRate = compatibilityJson.optInt("output_sample_rate", -1)
                if (forcedUac2OutputRateHz != null && outputRate != forcedUac2OutputRateHz) {
                    probe.close()
                    lastError = IllegalStateException(
                        "Compatibility planner did not preserve the confirmed UAC2 output rate"
                    )
                    continue
                }
                val outputBits = compatibilityJson.optInt("output_valid_bits", -1)
                val outputSubslot = compatibilityJson.optInt("output_subslot_bytes", -1)
                val outputFormatName = compatibilityJson.optString("output_data_format", "")
                val wireDataFormat = when (outputFormatName) {
                    "pcm", "dop" -> 1
                    "pcm8" -> 2
                    "ieee_float" -> 3
                    "native_dsd" -> 0
                    else -> 0
                }
                val outputDataFormat = when (selectedDsdMode) {
                    DsdUsbTransportMode.NativeDsd -> if (uac2NativeDsdMetadataJson != null) 6 else 4
                    DsdUsbTransportMode.Dop -> 5
                    else -> wireDataFormat
                }
                val outputTupleValid = when (selectedDsdMode) {
                    DsdUsbTransportMode.NativeDsd ->
                        outputRate in 1_000..3_072_000 && outputFormatName == "native_dsd" &&
                            if (uac2NativeDsdMetadataJson != null) {
                                outputBits in 1..64 && outputSubslot in 1..8
                            } else {
                                outputBits == 64 && outputSubslot == 8
                            }
                    DsdUsbTransportMode.Dop ->
                        outputRate in 1_000..3_072_000 && outputBits == 24 &&
                            outputSubslot in 3..4 && outputFormatName == "dop"
                    else ->
                        outputRate > 0 && outputBits in 8..32 && outputSubslot in 1..4 &&
                            wireDataFormat in 1..3
                }
                if (!outputTupleValid) {
                    probe.close()
                    lastError = IllegalStateException("Native compatibility planner returned an invalid output tuple")
                    continue
                }
                Log.i(
                    "FloweryUsbNative",
                    "DAC_COMPATIBILITY sourceRate=$sampleRate sourceBits=$sourceBits sourceFormat=$sourceDataFormat " +
                        "outputRate=$outputRate outputBits=$outputBits outputSubslot=$outputSubslot " +
                        "outputFormat=$outputFormatName resampling=${compatibilityJson.optBoolean("requires_resampling")} " +
                        "bitDepthConversion=${compatibilityJson.optBoolean("requires_bit_depth_conversion")} " +
                        "bitPerfect=${compatibilityJson.optString("bit_perfect")}"
                )
                val planJson = if (selectedDsdMode == DsdUsbTransportMode.NativeDsd ||
                    selectedDsdMode == DsdUsbTransportMode.Dop
                ) {
                    compatibilityJson
                } else try {
                    JSONObject(
                        NativeAudio.nativePlanUsbAudioPlayback(
                            rawDescriptors, outputRate, channels, outputBits, wireDataFormat
                        )
                    )
                } catch (error: Throwable) {
                    Log.e("FloweryUsbNative", "USB_TRANSPORT_PLAN_EXCEPTION device=${device.deviceName}", error)
                    probe.close()
                    Log.i("FloweryUsbNative", "USB_PROBE_CONNECTION_CLOSED device=${device.deviceName} reason=transport-planner-exception")
                    lastError = error
                    continue
                }
                probe.close()
                Log.i("FloweryUsbNative", "USB_PROBE_CONNECTION_CLOSED device=${device.deviceName} reason=adaptive-descriptor-planning-complete")

                if (!planJson.optBoolean("ok")) {
                    Log.w("FloweryUsbNative", "USB_PLAN_REJECTED device=${device.deviceName} error=${planJson.optString("error", "unknown")}")
                    lastError = IllegalStateException(planJson.optString("error", "USB DAC does not advertise the source PCM format"))
                    continue
                }
                val plan = planJson.optJSONObject("plan")
                if (plan == null) {
                    lastError = IllegalStateException("Native USB planner returned an incomplete playback plan")
                    continue
                }
                val expectedDataFormat = when (wireDataFormat) {
                    1 -> "pcm"
                    2 -> "pcm8"
                    3 -> "ieee_float"
                    else -> ""
                }
                if (selectedDsdMode != DsdUsbTransportMode.NativeDsd &&
                    !usbTransportPlanMatchesCompatibility(compatibilityJson, plan, expectedDataFormat)
                ) {
                    val compatibilityTuple = if (
                        compatibilityJson.optString("output_data_format") == "dop"
                    ) compatibilityJson.optJSONObject("plan") else compatibilityJson
                    lastError = IllegalStateException(
                        "USB transport plan does not match the selected compatibility tuple"
                    )
                    Log.e(
                        "FloweryUsbNative",
                        "USB_PLAN_TUPLE_MISMATCH compatibilityRate=${compatibilityJson.optInt("output_sample_rate", -1)} " +
                            "transportRate=${plan.optInt("sample_rate", -1)} " +
                            "compatibilityInterface=${compatibilityTuple?.optInt("interface_number", -1) ?: -1} " +
                            "transportInterface=${plan.optInt("interface_number", -1)} " +
                            "compatibilityAlternate=${compatibilityTuple?.optInt("alternate_setting", -1) ?: -1} " +
                            "transportAlternate=${plan.optInt("alternate_setting", -1)} " +
                            "compatibilityEndpoint=${compatibilityTuple?.optInt("endpoint_address", -1) ?: -1} " +
                            "transportEndpoint=${plan.optInt("endpoint_address", -1)}"
                    )
                    continue
                }
                val interfaceNumber = plan.optInt("interface_number", -1)
                val alternate = plan.optInt("alternate_setting", -1)
                val endpoint = plan.optInt("endpoint_address", -1)
                val packet = plan.optInt("max_packet_size", -1)
                val interval = plan.optInt("interval", -1)
                val subslot = plan.optInt("subslot_bytes", -1)
                val bits = plan.optInt("bit_resolution", -1)
                val planDataFormat = plan.optString("data_format", "")
                val feedbackEndpoint = plan.optInt("feedback_endpoint_address", 0)
                val feedbackPacket = plan.optInt("feedback_max_packet_size", 0)
                val feedbackInterval = plan.optInt("feedback_interval", 0)
                val synchronizationType = plan.optInt("synchronization_type", -1)
                val usesImplicitFeedback = plan.optBoolean("uses_implicit_feedback")
                    || (synchronizationType == 1 && feedbackEndpoint == 0)
                val synchronizationName = when (synchronizationType) {
                    1 -> "asynchronous"
                    2 -> "adaptive"
                    3 -> "synchronous"
                    else -> "unknown"
                }
                val isUac2 = plan.optBoolean("requires_uac2_clock_negotiation")
                val uacProtocol = plan.optInt("protocol", if (isUac2) 0x20 else 0x00)
                val validUacProtocol = uacProtocol == 0x00 || uacProtocol == 0x20 || uacProtocol == 0x30
                val uac1SampleRateControlAdvertised =
                    plan.optBoolean("requires_uac1_sample_rate_control")
                val clockControlInterface = if (isUac2) plan.optInt("uac2_control_interface_number", -1) else -1
                val clockSourceEntity = if (isUac2) plan.optInt("uac2_clock_source_entity_id", -1) else -1
                val clockControls = if (isUac2) plan.optInt("uac2_clock_controls", -1) else -1
                val clockSelectorEntity = if (isUac2) plan.optInt("uac2_clock_selector_entity_id", 0) else 0
                val clockSelectorControls = if (isUac2) plan.optInt("uac2_clock_selector_controls", 0) else 0
                val selectorSourcesJson = if (isUac2) plan.optJSONArray("uac2_selector_clock_sources") else null
                val selectorControlsJson = if (isUac2) plan.optJSONArray("uac2_selector_source_controls") else null
                val clockMultiplierEntity = if (isUac2) plan.optInt("uac2_clock_multiplier_entity_id", 0) else 0
                val clockMultiplierControls = if (isUac2) plan.optInt("uac2_clock_multiplier_controls", 0) else 0
                val clockPathsJson = if (isUac2) plan.optJSONArray("uac2_clock_paths") else null
                val clockPaths = mutableListOf<Uac2ClockPath>()
                if (clockPathsJson != null) for (pathIndex in 0 until clockPathsJson.length()) {
                    val pathObject = clockPathsJson.optJSONObject(pathIndex) ?: continue
                    val selectorsJson = pathObject.optJSONArray("selectors") ?: JSONArray()
                    val multipliersJson = pathObject.optJSONArray("multipliers") ?: JSONArray()
                    val selectors = (0 until selectorsJson.length()).mapNotNull { index ->
                        selectorsJson.optJSONObject(index)?.let { item ->
                            Uac2ClockSelectorStep(
                                item.optInt("entity_id", -1),
                                item.optInt("controls", -1),
                                item.optInt("selected_pin", -1),
                                (0 until (item.optJSONArray("input_sources")?.length() ?: 0)).map { sourceIndex ->
                                    item.optJSONArray("input_sources")!!.optInt(sourceIndex, -1)
                                }
                            )
                        }
                    }
                    val multipliers = (0 until multipliersJson.length()).mapNotNull { index ->
                        multipliersJson.optJSONObject(index)?.let { item ->
                            Uac2ClockMultiplierStep(
                                item.optInt("entity_id", -1),
                                item.optInt("controls", -1),
                                item.optInt("input_clock_id", -1)
                            )
                        }
                    }
                    clockPaths += Uac2ClockPath(
                        pathObject.optInt("source_entity_id", -1),
                        pathObject.optInt("source_controls", -1),
                        selectors,
                        multipliers,
                        (0 until (pathObject.optJSONArray("clock_entities")?.length() ?: 0)).map { entityIndex ->
                            pathObject.optJSONArray("clock_entities")!!.optInt(entityIndex, -1)
                        }
                    )
                }
                val selectorSources = IntArray(selectorSourcesJson?.length() ?: 0) { selectorSourcesJson!!.optInt(it, -1) }
                val selectorSourceControls = IntArray(selectorControlsJson?.length() ?: 0) { selectorControlsJson!!.optInt(it, -1) }
                val invalidClockPaths = isUac2 && (clockPaths.isEmpty() || clockPaths.any { path ->
                    path.sourceEntityId !in 1..255 || path.sourceControls !in 0..255 ||
                        !path.hasConsistentTopology() ||
                        path.selectors.any {
                            it.entityId !in 1..255 ||
                                it.inputSources.isEmpty() ||
                                it.inputSources.any { sourceId -> sourceId !in 1..255 } ||
                                it.selectedPin !in 1..it.inputSources.size ||
                                !isValidUac2ClockSelectorControls(it.controls)
                        } ||
                        path.multipliers.any {
                            it.entityId !in 1..255 || it.inputClockId !in 1..255 ||
                                !isValidUac2ClockMultiplierControls(it.controls)
                        }
                })
                val uac2MetadataPlan = plan.optJSONObject("uac2_native_dsd_metadata")
                val invalidUac2MetadataClockPath = selectedDsdMode == DsdUsbTransportMode.NativeDsd &&
                    uac2NativeDsdMetadataJson != null &&
                    (uac2MetadataPlan == null ||
                        !uac2MetadataMatchesClockNegotiationPath(uac2MetadataPlan, clockPaths))
                val invalidUac2ClockPlan = isUac2 && (
                    clockControlInterface !in 0..255 ||
                        clockPaths.isEmpty() ||
                        invalidClockPaths ||
                        invalidUac2MetadataClockPath
                    )
                Log.i("FloweryUsbNative", "USB_PLAN device=${device.deviceName} interface=$interfaceNumber alternate=$alternate endpoint=0x${endpoint.toString(16)} rawMaxPacketSize=$packet interval=$interval synchronizationType=$synchronizationType synchronization=$synchronizationName preparedRateHz=$sampleRate outputRateHz=$outputRate channels=$channels validBits=$bits subslotBytes=$subslot dataFormat=$planDataFormat uac2=$isUac2 feedbackEndpoint=0x${feedbackEndpoint.toString(16)} feedbackPacketBytes=$feedbackPacket feedbackInterval=$feedbackInterval clockControlInterface=$clockControlInterface clockSourceEntity=$clockSourceEntity clockControls=$clockControls")
                val transportTupleMatches = when (selectedDsdMode) {
                    DsdUsbTransportMode.NativeDsd ->
                        planDataFormat == "native_dsd" && if (uac2NativeDsdMetadataJson != null) {
                            val metadata = plan.optJSONObject("uac2_native_dsd_metadata")
                            metadata != null && outputRate == metadata.optInt("transport_rate", -1) &&
                                channels == metadata.optInt("channels", -1) &&
                                subslot == metadata.optInt("subslot_bytes", -1) &&
                                bits == metadata.optInt("bit_resolution", -1) &&
                                endpoint == metadata.optInt("endpoint_address", -1) &&
                                packet == metadata.optInt("max_packet_size", -1) &&
                                interval == metadata.optInt("interval", -1)
                        } else {
                            subslot == 8 && bits == 64
                        }
                    DsdUsbTransportMode.Dop ->
                        subslot in 3..4 && bits == 24 && planDataFormat == "pcm"
                    else ->
                        subslot in 1..4 && bits == outputBits && subslot == outputSubslot &&
                            planDataFormat == expectedDataFormat
                }
                if (interfaceNumber !in 0..255 || alternate !in 1..255 ||
                    endpoint !in 1..127 || packet <= 0 || interval !in 1..16 ||
                    !transportTupleMatches ||
                    (feedbackEndpoint != 0 && (feedbackEndpoint !in 0x81..0x8F || feedbackPacket !in 3..4 || (if (isUac2) feedbackInterval !in 1..16 else feedbackInterval !in 1..9))) ||
                    (feedbackEndpoint == 0 && (feedbackPacket != 0 || feedbackInterval != 0)) ||
                    !validUacProtocol ||
                    (isUac2 && uacProtocol !in 0x20..0x30) ||
                    (!isUac2 && uacProtocol != 0x00) ||
                    invalidUac2ClockPlan
                ) {
                    lastError = IllegalStateException("Native USB planner returned invalid endpoint parameters")
                    continue
                }

                val currentDevice = currentConnectedUsbDevice(manager, device)
                if (currentDevice == null || !manager.hasPermission(currentDevice)) {
                    lastError = IllegalStateException("USB device detached or permission expired before native session open")
                    Log.w("FloweryUsbNative", "USB_SESSION_OPEN_ABORTED reason=device-stale original=${device.deviceName}")
                    continue
                }
                val descriptorProbe = manager.openDevice(currentDevice)
                if (descriptorProbe == null) {
                    lastError = IllegalStateException("Unable to re-open USB device for descriptor revalidation")
                    continue
                }
                val currentDescriptors = try {
                    descriptorProbe.rawDescriptors.copyOf()
                } finally {
                    descriptorProbe.close()
                }
                if (!rawDescriptors.contentEquals(currentDescriptors)) {
                    lastError = IllegalStateException("USB descriptors changed after planning; refusing to open a session with a stale playback plan")
                    Log.w("FloweryUsbNative", "USB_SESSION_OPEN_ABORTED reason=descriptor-snapshot-changed device=${currentDevice.deviceName}")
                    continue
                }
                Log.i("FloweryUsbNative", "USB_DESCRIPTOR_REVALIDATED device=${currentDevice.deviceName} bytes=${currentDescriptors.size}")
                val opened = UsbLibusbSession.open(
                    manager, currentDevice, interfaceNumber, alternate
                )
                val native = opened.getOrNull()
                if (native == null) {
                    Log.e("FloweryUsbNative", "USB_NATIVE_SESSION_OPEN_FAILED device=${device.deviceName}", opened.exceptionOrNull())
                    lastError = opened.exceptionOrNull()
                    continue
                }
                val busSpeed = native.busSpeed()
                if ((busSpeed == "super" || busSpeed == "super-plus") &&
                    (plan.isNull("ss_max_burst") || plan.isNull("ss_mult") ||
                        !UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(
                            packet,
                            plan.optInt("ss_max_burst", -1),
                            plan.optInt("ss_mult", -1)
                        ))
                ) {
                    native.close()
                    lastError = IllegalStateException(
                        "SuperSpeed USB Audio requires a valid Endpoint Companion descriptor"
                    )
                    Log.w("FloweryUsbNative", "USB_SUPERSPEED_COMPANION_REJECTED device=${device.deviceName} bytesPerInterval=$packet maxBurst=${plan.optInt("ss_max_burst", -1)} mult=${plan.optInt("ss_mult", -1)}")
                    continue
                }
                Log.i("FloweryUsbNative", "USB_NATIVE_SESSION_READY device=${device.deviceName} busSpeed=$busSpeed interface=$interfaceNumber alternate=$alternate endpoint=0x${endpoint.toString(16)} requestedRate=$outputRate")
                if (isUac2 && selectedDsdMode != DsdUsbTransportMode.NativeDsd) {
                    val probedRate = native.probeNearestUac2ClockOutputRate(
                        clockControlInterface,
                        clockPaths,
                        outputRate
                    )
                    if (probedRate.isFailure) {
                        native.close()
                        lastError = probedRate.exceptionOrNull()
                            ?: IllegalStateException("Unable to probe the active UAC2 clock path")
                        if (shouldFallbackFromAutoDopToPcm(
                                dsdTransportMode, selectedDsdMode, null, outputRate
                            )
                        ) {
                            Log.w(
                                "FloweryUsbNative",
                                "USB_DSD_AUTO_SELECTION mode=pcm reason=dop-clock-probe-failed " +
                                    "requiredCarrierRateHz=$outputRate",
                                lastError
                            )
                            return open(
                                context, decoderHandle, sampleRate, channels, sourceBits,
                                sourceDataFormat, DsdUsbTransportMode.Pcm
                            )
                        }
                        Log.w(
                            "FloweryUsbNative",
                            "UAC2_CLOCK_PROBE_REJECTED device=${device.deviceName} requestedOutputRate=$outputRate",
                            lastError
                        )
                        continue
                    }
                    val confirmedRate = probedRate.getOrThrow()
                    if (shouldFallbackFromAutoDopToPcm(
                            dsdTransportMode, selectedDsdMode, confirmedRate, outputRate
                        )
                    ) {
                        native.close()
                        Log.w(
                            "FloweryUsbNative",
                            "USB_DSD_AUTO_SELECTION mode=pcm reason=dop-carrier-clock-unavailable " +
                                "requiredCarrierRateHz=$outputRate confirmedClockRateHz=$confirmedRate"
                        )
                        return open(
                            context, decoderHandle, sampleRate, channels, sourceBits,
                            sourceDataFormat, DsdUsbTransportMode.Pcm
                        )
                    }
                    if (forcedUac2OutputRateHz == null) {
                        // This first transport plan resolves the active clock topology.
                        // Re-enter planning so the final PCM and transport plans are
                        // rebuilt from the clock-confirmed output rate.
                        native.close()
                        Log.i(
                            "FloweryUsbNative",
                            "UAC2_TRANSPORT_REPLAN sourceRate=$sampleRate provisionalRate=$outputRate confirmedRate=$confirmedRate"
                        )
                        val rebuilt = open(
                            context,
                            decoderHandle,
                            sampleRate,
                            channels,
                            sourceBits,
                            sourceDataFormat,
                            dsdTransportMode,
                            confirmedRate
                        )
                        if (rebuilt.isSuccess) return rebuilt
                        lastError = rebuilt.exceptionOrNull()
                            ?: IllegalStateException("Unable to rebuild USB transport at the confirmed UAC2 clock rate")
                        continue
                    }
                    if (confirmedRate != forcedUac2OutputRateHz || outputRate != forcedUac2OutputRateHz) {
                        native.close()
                        lastError = IllegalStateException(
                            "Active UAC2 clock rate changed during final transport planning"
                        )
                        Log.w(
                            "FloweryUsbNative",
                            "UAC2_FINAL_RATE_MISMATCH plannedRate=$outputRate expectedRate=$forcedUac2OutputRateHz activeRate=$confirmedRate"
                        )
                        continue
                    }
                    Log.i(
                        "FloweryUsbNative",
                        "UAC2_FINAL_TRANSPORT_CONFIRMED outputRate=$outputRate interface=$interfaceNumber alternate=$alternate endpoint=0x${endpoint.toString(16)}"
                    )
                } else if (forcedUac2OutputRateHz != null) {
                    native.close()
                    lastError = IllegalStateException(
                        "Confirmed UAC2 rate was supplied but the rebuilt plan no longer resolves to a UAC2 PCM transport"
                    )
                    continue
                }
                val rateAuthority = compatibilityJson.optString("rate_authority").ifBlank {
                    when {
                        isUac2 -> "provisional_uac2_clock"
                        plan.optJSONArray("sample_rates")?.length()?.let { it > 0 } == true -> "descriptor_discrete"
                        else -> "descriptor_fixed"
                    }
                }
                return Result.success(
                    UsbNativePlaybackSession(
                        native, manager, currentDevice, rawDescriptors.copyOf(),
                        device.vendorId, device.productId, uac2NativeDsdMetadataJson,
                        decoderHandle, outputRate, endpoint, packet,
                        interval, channels, bits, subslot, outputDataFormat, feedbackEndpoint, feedbackPacket, feedbackInterval,
                        if (feedbackEndpoint == 0) 0 else if (isUac2) 2 else 1,
                        synchronizationType,
                        usesImplicitFeedback,
                        uac1SampleRateControlAdvertised,
                        uacProtocol,
                        if (isUac2) clockControlInterface else null,
                        if (isUac2) clockSourceEntity else null,
                        if (isUac2) clockControls else null,
                        if (isUac2 && clockSelectorEntity != 0) clockSelectorEntity else null,
                        if (isUac2) clockSelectorControls else null,
                        selectorSources,
                        selectorSourceControls,
                        if (isUac2 && clockMultiplierEntity != 0) clockMultiplierEntity else null,
                        if (isUac2) clockMultiplierControls else null,
                        clockPaths,
                        volumeControl,
                        interfaceNumber,
                        alternate,
                        compatibilityJson.optBoolean("requires_resampling"),
                        compatibilityJson.optBoolean("requires_bit_depth_conversion"),
                        compatibilityJson.optBoolean("requires_sample_format_conversion"),
                        compatibilityJson.optString("bit_perfect") == "candidate",
                        rateAuthority,
                        dsdTransportMode == DsdUsbTransportMode.Auto
                    )
                )
            }
            Log.e("FloweryUsbNative", "USB_OPEN_FAILED candidates=${candidates.size}", lastError)
            return Result.failure(lastError ?: IllegalStateException("No compatible USB DAC could be opened"))
        }
    }
}
