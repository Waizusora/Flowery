package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import android.util.Log

private const val WAVPACK_RESOURCE_LOG_TAG = "FloweryWavPack"

// Android Log is unavailable in plain JVM unit tests. Diagnostics must never
// interrupt resource teardown when the Android logging runtime is absent.
private fun logResourceInfo(message: String) {
    try {
        Log.i(WAVPACK_RESOURCE_LOG_TAG, message)
    } catch (_: Throwable) {
        // Logging must never interrupt resource teardown.
    }
}
private fun logResourceWarn(message: String) {
    try {
        Log.w(WAVPACK_RESOURCE_LOG_TAG, message)
    } catch (_: Throwable) {
        // Logging must never interrupt resource teardown.
    }
}
private fun logResourceError(message: String, error: Throwable) {
    try {
        Log.e(WAVPACK_RESOURCE_LOG_TAG, message, error)
    } catch (_: Throwable) {
        // Logging must never interrupt resource teardown.
    }
}

/**
 * Owns every resource created while preparing one track for playback.
 *
 * Close order is significant: release the native playback session first,
 * release its decoder handle second, and close the SAF descriptor last.
 * The descriptor must outlive the decoder because native decoding may retain
 * file access for the entire decoder lifetime.
 *
 * This wrapper does not start output and does not transfer ownership of a
 * running AAudio or USB output stream.
 */
internal class PreparedPlaybackResources(
    val decoderHandle: Long,
    val sessionHandle: Long,
    val route: Int,
    val sourceFileDescriptor: Int,
    val correctionFileDescriptor: Int,
    val sourceSampleRateHz: Int,
    val channels: Int,
    val sourceValidBits: Int,
    val sourceDataFormat: Int,
    private val closeSource: AutoCloseable,
    private val releaseSession: (Long) -> Unit,
    private val releaseDecoder: (Long) -> Unit,
) : AutoCloseable {
    private var sessionReleased = false
    private var decoderReleased = false
    private var sourceReleased = false

    init {
        require(decoderHandle != 0L) { "Prepared decoder handle must be valid." }
        require(sessionHandle != 0L) { "Prepared playback session handle must be valid." }
        require(route in 0..3) { "Prepared playback route is unsupported." }
        require(sourceFileDescriptor >= 0) { "Prepared source file descriptor is invalid." }
        require(correctionFileDescriptor >= -1) { "Prepared correction file descriptor is invalid." }
        require(sourceSampleRateHz > 0) { "Prepared source sample rate must be positive." }
        require(channels in 1..8) { "Prepared source channel count must be between 1 and 8." }
        require(sourceValidBits in 1..32) { "Prepared source bit depth must be between 1 and 32." }
        require(sourceDataFormat in 1..3) { "Prepared source data format is unsupported." }
    }

    @Synchronized
    override fun close() {
        if (sourceReleased) return
        var failure: Throwable? = null

        if (!sessionReleased) {
            try {
                logResourceInfo("NATIVE_SESSION_CLOSE stage=prepared result=begin handle=$sessionHandle")
                releaseSession(sessionHandle)
                sessionReleased = true
                logResourceInfo("NATIVE_SESSION_CLOSE stage=prepared result=success handle=$sessionHandle")
            } catch (error: Throwable) {
                logResourceError("NATIVE_SESSION_CLOSE stage=prepared result=failed handle=$sessionHandle", error)
                failure = error
            }
        }

        if (!decoderReleased) {
            try {
                logResourceInfo("NATIVE_DECODER_CLOSE stage=prepared result=begin handle=$decoderHandle correctionFdPresent=${correctionFileDescriptor >= 0}"
                )
                releaseDecoder(decoderHandle)
                decoderReleased = true
                logResourceInfo("NATIVE_DECODER_CLOSE stage=prepared result=success handle=$decoderHandle")
            } catch (error: Throwable) {
                logResourceError("NATIVE_DECODER_CLOSE stage=prepared result=failed handle=$decoderHandle", error)
                if (failure == null) failure = error else failure.addSuppressed(error)
            }
        }

        // The SAF descriptors must remain open while either native owner may
        // still reference the decoder. A failed native close is retryable:
        // successful stages are remembered and are not released twice.
        if (sessionReleased && decoderReleased && !sourceReleased) {
            try {
                closeSource.close()
                sourceReleased = true
                logResourceInfo("PREPARED_SOURCE_CLOSE result=success correctionFdPresent=${correctionFileDescriptor >= 0}"
                )
            } catch (error: Throwable) {
                logResourceError("PREPARED_SOURCE_CLOSE result=failed", error)
                if (failure == null) failure = error else failure.addSuppressed(error)
            }
        } else if (!sessionReleased || !decoderReleased) {
            logResourceWarn("PREPARED_SOURCE_CLOSE result=deferred sessionReleased=$sessionReleased decoderReleased=$decoderReleased"
            )
        }

        failure?.let { throw it }
    }

    companion object {
        /**
         * Opens and primes a decoder without starting any output worker.
         * The returned native session is in Prepared phase and can be handed
         * to the playback owner when its queue boundary is reached.
         */
        fun prepare(
            context: Context,
            uri: Uri,
            resolveExtension: (Uri) -> String,
            correctionUri: Uri? = null,
        ): PreparedPlaybackResources {
            check(ReplayGainPreferences.apply(context)) { "ReplayGain preferences could not be applied to the native audio engine." }
            val source = PlaybackSourceDescriptor.open(context, uri, resolveExtension, correctionUri)
            var decoderHandle = 0L
            var sessionHandle = 0L
            try {
                decoderHandle = NativeAudio.nativeCreateStreamDecoder(source.fileDescriptor, source.correctionFileDescriptor, source.extension)
                check(decoderHandle != 0L) { "The prefetched native decoder could not be created." }

                val session = NativeAudio.nativePreparePlaybackSession(decoderHandle)
                check(session.size == 6) { "Rust returned an invalid prepared playback session." }
                sessionHandle = session[0]
                check(sessionHandle != 0L) { "The prefetched native playback session could not be created." }

                val route = session[1].toInt()
                val sampleRate = session[2].toInt()
                val channels = session[3].toInt()
                val validBits = session[4].toInt()
                val dataFormat = session[5].toInt()
                check(route in 0..3) { "The native planner returned an unsupported output route." }
                check(sampleRate > 0 && channels in 1..8) {
                    "The prefetched decoder returned an unsupported PCM format."
                }
                check(validBits in 1..32 && dataFormat in 1..3) {
                    "The prefetched decoder returned an unsupported sample representation."
                }
                check(NativeAudio.nativePlaybackSessionCommand(sessionHandle, 1).toInt() == 0) {
                    "The prefetched native session could not enter the prepared state."
                }

                return PreparedPlaybackResources(
                    decoderHandle = decoderHandle,
                    sessionHandle = sessionHandle,
                    route = route,
                    sourceFileDescriptor = source.fileDescriptor,
                    correctionFileDescriptor = source.correctionFileDescriptor,
                    sourceSampleRateHz = sampleRate,
                    channels = channels,
                    sourceValidBits = validBits,
                    sourceDataFormat = dataFormat,
                    closeSource = source,
                    releaseSession = NativeAudio::nativeClosePlaybackSession,
                    releaseDecoder = NativeAudio::nativeCloseStreamDecoder,
                )
            } catch (error: Throwable) {
                var sessionReleased = sessionHandle == 0L
                var decoderReleased = decoderHandle == 0L
                if (!sessionReleased) {
                    try {
                        NativeAudio.nativeClosePlaybackSession(sessionHandle)
                        sessionReleased = true
                        logResourceInfo("NATIVE_SESSION_CLOSE stage=prepare_failure result=success handle=$sessionHandle")
                    } catch (cleanupError: Throwable) {
                        logResourceError("NATIVE_SESSION_CLOSE stage=prepare_failure result=failed handle=$sessionHandle", cleanupError)
                        error.addSuppressed(cleanupError)
                    }
                }
                if (!decoderReleased) {
                    try {
                        NativeAudio.nativeCloseStreamDecoder(decoderHandle)
                        decoderReleased = true
                        logResourceInfo("NATIVE_DECODER_CLOSE stage=prepare_failure result=success handle=$decoderHandle")
                    } catch (cleanupError: Throwable) {
                        logResourceError("NATIVE_DECODER_CLOSE stage=prepare_failure result=failed handle=$decoderHandle", cleanupError)
                        error.addSuppressed(cleanupError)
                    }
                }
                if (sessionReleased && decoderReleased) {
                    try {
                        source.close()
                    } catch (cleanupError: Throwable) {
                        error.addSuppressed(cleanupError)
                    }
                } else {
                    logResourceWarn("PREPARED_SOURCE_CLOSE result=deferred stage=prepare_failure " +
                            "sessionReleased=$sessionReleased decoderReleased=$decoderReleased"
            )
                }
                throw error
            }
        }
    }
}
