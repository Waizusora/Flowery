package com.waizusora.flowery
object NativeAudio {
    init {
        // libusb is packaged as a separate shared object for LGPL relinking.
        System.loadLibrary("usb-1.0")
        System.loadLibrary("flowery_audio")
    }
    external fun nativeParseUsbAudioDescriptors(descriptors: ByteArray): String
    external fun nativePlanUsbAudioPlayback(descriptors: ByteArray, sampleRate: Int, channels: Int, bitResolution: Int, dataFormat: Int): String
    external fun nativePlanUsbOutputCompatibility(descriptors: ByteArray, sampleRate: Int, channels: Int, validBits: Int, sourceDataFormat: Int): String
    external fun nativePlanUsbOutputCompatibilityAtRate(descriptors: ByteArray, sampleRate: Int, channels: Int, validBits: Int, sourceDataFormat: Int, forcedOutputRate: Int): String
    external fun nativeValidateUac2NativeDsdMetadata(metadataJson: String, descriptorSnapshot: ByteArray, actualVendorId: Int, actualProductId: Int): String
    external fun nativePlanUsbNativeDsd(descriptors: ByteArray, vendorId: Int, productId: Int, dsdRate: Int, channels: Int): String
    external fun nativePlanUsbDop(descriptors: ByteArray, vendorId: Int, productId: Int, dsdRate: Int, channels: Int, dopAuthorized: Boolean): String
    external fun nativeGetDsdSourceInfo(decoder: Long): LongArray?
    external fun nativeGetDsdPcmOutputRate(decoder: Long, maxOutputRate: Int, outputBits: Int): Int
    external fun nativeOpenUsbAudioSession(fileDescriptor: Int, interfaceNumber: Int, alternateSetting: Int): Long
    external fun nativeCloseUsbAudioSession(handle: Long): Int
    external fun nativeGetUsbBusSpeed(handle: Long): Int
    external fun nativeStartUsbIsochronousPlayback(session: Long, decoder: Long, endpoint: Int, rawMaxPacketSize: Int, interval: Int, sampleRate: Int, channels: Int, validBits: Int, subslotBytes: Int, dataFormat: Int, feedbackEndpointAddress: Int, feedbackMaxPacketSize: Int, feedbackInterval: Int, feedbackIntervalMode: Int, initialPositionMs: Long, uac2MetadataJson: String?, descriptorSnapshot: ByteArray?, vendorId: Int, productId: Int): Int
    external fun nativeSeekUsbPlayback(session: Long, decoder: Long, positionMs: Long): Long
    external fun nativePauseUsbPlayback(session: Long): Int
    external fun nativeResumeUsbPlayback(session: Long): Int
    external fun nativeStopUsbPlayback(session: Long): Int
    external fun nativeGetUsbPlaybackStatus(session: Long): String
    external fun nativeParseLrc(content: String): String
    external fun nativeParsePlainLyrics(content: String): String
    external fun nativeParseLyricsFile(content: String): String
    external fun nativeSearchLyrics(query: String): String
    external fun nativeGetLyrics(id: Long): String
    external fun nativeFindCurrentLyricIndex(timestamps: LongArray, positionMs: Long): Int
    external fun nativeFindCurrentLyricWordIndex(timestamps: LongArray, positionMs: Long): Int
    external fun nativeParseCue(content: String): String
    external fun nativeParseM3u(content: String): String
    external fun nativeParsePls(content: String): String
    external fun nativeBuildLibraryCatalog(snapshot: String): String
    external fun nativeCreatePlaybackQueueState(): Long
    external fun nativeDestroyPlaybackQueueState(handle: Long)
    external fun nativePlaybackQueueSelect(handle: Long, index: Int, size: Int): Int
    external fun nativePlaybackQueueSetRepeatMode(handle: Long, mode: Int): Int
    external fun nativePlaybackQueueCycleRepeatMode(handle: Long): Int
    external fun nativePlaybackQueueSetShuffle(handle: Long, enabled: Boolean): Boolean
    external fun nativePlaybackQueueToggleShuffle(handle: Long): Boolean
    external fun nativePlaybackQueueTransition(handle: Long, size: Int, action: Int): Int
    external fun nativePlaybackQueuePeekNext(handle: Long, size: Int): Int
    external fun nativeGetPlaybackQueueSnapshot(handle: Long): LongArray
    external fun nativeCreatePlaybackController(): Long
    external fun nativeTransitionPlaybackController(handle: Long, event: Int): Int
    external fun nativeGetPlaybackControllerState(handle: Long): Int
    external fun nativeDestroyPlaybackController(handle: Long)
    external fun nativeRingCapacityFrames(sampleRate: Int): Int
    external fun nativePlaybackLowWatermarkFrames(sampleRate: Int, capacityFrames: Int): Int
    external fun nativeCreateStreamDecoder(fileDescriptor: Int, correctionFileDescriptor: Int, extension: String): Long
    external fun nativeDecodeStreamForBenchmark(fileDescriptor: Int, extension: String): LongArray
    external fun nativeSetReplayGainSettings(mode: Int, trackPreampDb: Float, albumPreampDb: Float, nonReplayGainPreampDb: Float, preventClipping: Boolean): Int
    external fun nativePreparePlaybackSession(decoder: Long): LongArray
    external fun nativePlaybackSessionCommand(session: Long, command: Int): Long
    external fun nativeRequestPlaybackSessionSeek(session: Long, positionMs: Long, maxFrames: Int, segmentStartMs: Long, segmentEndMs: Long): Long
    external fun nativeGetPlaybackSessionSeekPosition(session: Long): Long
    external fun nativePlaybackSessionIsCancelled(session: Long): Boolean
    external fun nativeGetPlaybackSessionError(session: Long): Int
    external fun nativeGetPlaybackSessionSeekError(session: Long): String
    external fun nativeClosePlaybackSession(session: Long)
    external fun nativeGetStreamDurationMs(handle: Long): Long
    external fun nativeStartSegmentedStreamPump(handle: Long, session: Long, maxFrames: Int, segmentStartMs: Long, segmentEndMs: Long): Int
    external fun nativeWaitForStreamPrebuffer(handle: Long, minimumFrames: Int, timeoutMs: Int): Int
    external fun nativeGetStreamPumpStatus(handle: Long): Int
    external fun nativeGetStreamPumpError(handle: Long): String
    external fun nativeSeekStreamDecoder(handle: Long, positionMs: Long): Long
    external fun nativeCloseStreamDecoder(handle: Long)
    external fun nativeStartStreamOutput(sampleRate: Int, channels: Int, volume: Float, deviceId: Int, requireExclusive: Boolean, failOnShared: Boolean, outputFormat: Int, capacityFrames: Int): Int
    external fun nativeSetOutputPersistence(enabled: Boolean)
    external fun nativeAttachStreamProducerForNextTrack(sampleRate: Int, channels: Int, outputFormat: Int, expectedDeviceId: Int, expectedSharingMode: Int): Int
    external fun nativeStartOutputScheduler(session: Long, lowWatermarkFrames: Int): Int
    external fun nativeGetOutputSchedulerStatus(session: Long): Int
    external fun nativeGetOutputDiagnostics(): LongArray
    external fun nativeGetLastOutputOpenDiagnostics(): LongArray
    external fun nativeReadTagsFromFd(fileDescriptor: Int, extension: String, tempDirectory: String): String
    external fun nativeReadEmbeddedLyricsFromFd(fileDescriptor: Int, extension: String, tempDirectory: String): String
    external fun nativeWriteTagsFromFd(fileDescriptor: Int, extension: String, tempDirectory: String, title: String, artist: String, album: String, albumArtist: String, genre: String, year: String, track: String, disc: String, comment: String, composer: String, lyrics: String, artwork: ByteArray): String
    external fun nativeSetOutputVolume(volume: Float)
    external fun nativeStopOutput()
    external fun nativeGetOutputPositionFrames(): Long
}
