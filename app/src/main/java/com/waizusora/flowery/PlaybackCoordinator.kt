package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import kotlin.concurrent.thread
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Android service adapter for the native playback lifecycle controller.
 * The controller state is stored in Rust; this class retains Android command forwarding.
 */
internal class PlaybackCoordinator(
    context: Context,
    private val onState: (String) -> Unit
) {
    enum class State { IDLE, PREPARING, PLAYING, PAUSED, STOPPING, FAILED }

    private companion object {
        const val EVENT_PREPARE = 0
        const val EVENT_START = 1
        const val EVENT_PAUSE = 2
        const val EVENT_RESUME = 3
        const val EVENT_STOP = 4
        const val EVENT_FINISH = 5
        const val EVENT_FAIL = 6
    }

    private val closed = AtomicBoolean(false)
    private val nativeController = NativeAudio.nativeCreatePlaybackController().also {
        check(it != 0L) { "Unable to create the native playback controller." }
    }
    private val engine = FloweryPlayer(context) { message ->
        if (!closed.get()) when {
            message.startsWith("Playing") -> transition(EVENT_START)
            message.startsWith("Paused") -> {
                if (state() == State.PREPARING) transition(EVENT_START)
                transition(EVENT_PAUSE)
            }
            message.startsWith("Unable") || message.startsWith("Error") || message.startsWith("Playback error") ->
                transition(EVENT_FAIL)
            message == "Playback finished" -> transition(EVENT_FINISH)
        }
        if (!closed.get()) onState(message)
    }

    private fun transition(event: Int) {
        check(NativeAudio.nativeTransitionPlaybackController(nativeController, event) >= 0) {
            "Rust rejected the playback lifecycle event."
        }
    }

    fun state(): State = State.values().getOrElse(
        NativeAudio.nativeGetPlaybackControllerState(nativeController)
    ) { State.FAILED }

    @Synchronized
    fun play(
        uri: Uri,
        segmentStartMs: Long = 0L,
        segmentEndMs: Long? = null,
        initialPositionMs: Long = 0L,
        preparedResources: PreparedPlaybackResources? = null,
        retainOutputForNextTrack: Boolean = false,
        correctionUri: Uri? = null,
    ) {
        transition(EVENT_PREPARE)
        engine.play(
            uri, segmentStartMs, segmentEndMs, initialPositionMs = initialPositionMs,
            preparedResources = preparedResources,
            retainOutputForNextTrack = retainOutputForNextTrack,
            correctionUri = correctionUri,
        )
    }

    @Synchronized
    fun pause(): Boolean {
        val current = state()
        if (current == State.PREPARING) return engine.pause()
        if (current != State.PLAYING || !engine.pause()) return false
        transition(EVENT_PAUSE)
        return true
    }

    @Synchronized
    fun resume(): Boolean {
        if (state() != State.PAUSED || !engine.resume()) return false
        transition(EVENT_RESUME)
        return true
    }

    @Synchronized fun seekTo(positionMs: Long) = engine.seekTo(positionMs)

    @Synchronized
    fun reopenOutputRoute(
        uri: Uri,
        segmentStartMs: Long,
        segmentEndMs: Long?,
        positionMs: Long,
        startPaused: Boolean,
    ) {
        transition(EVENT_PREPARE)
        engine.play(uri, segmentStartMs, segmentEndMs, startPaused, initialPositionMs = positionMs)
    }
    fun currentVolumeFraction(): Float = engine.currentVolumeFraction()

    fun positionMs(): Long = engine.positionMs()
    fun durationMs(): Long = engine.durationMs()
    fun outputSampleRateHz(): Int = engine.outputSampleRateHz()
    fun outputBitDepth(): Int = engine.outputBitDepth()
    fun decodedSampleRateHz(): Int = engine.decodedSampleRateHz()
    fun decodedPcmFormatLabel(): String = engine.decodedPcmFormatLabel()
    fun outputPcmFormatLabel(): String = engine.outputPcmFormatLabel()
    fun outputResamplingRequired(): Boolean = engine.outputResamplingRequired()
    fun outputBitDepthConversionRequired(): Boolean = engine.outputBitDepthConversionRequired()
    fun outputSampleFormatConversionRequired(): Boolean = engine.outputSampleFormatConversionRequired()
    fun outputBitPerfectCandidate(): Boolean = engine.outputBitPerfectCandidate()
    fun usbPlaybackStatusJson(): String = engine.usbPlaybackStatusJson()
    fun outputBackendLabel(): String = engine.outputBackendLabel()
    fun usbVolumeControlDetected(): Boolean = engine.usbVolumeControlDetected()
    fun usbVolumeControlWritable(): Boolean = engine.usbVolumeControlWritable()
    fun usbVolumeWriteVerified(): Boolean = engine.usbVolumeWriteVerified()
    fun usbVolumeCurrentDb(): Float = engine.usbVolumeCurrentDb()
    fun audioPipelineDiagnostics(): String = engine.audioPipelineDiagnostics()
    fun usbVolumeMinimumDb(): Float = engine.usbVolumeMinimumDb()
    fun usbVolumeMaximumDb(): Float = engine.usbVolumeMaximumDb()
    fun usbVolumeResolutionDb(): Float = engine.usbVolumeResolutionDb()
    fun refreshStandaloneUsbVolumeDetection() = engine.refreshStandaloneUsbVolumeDetection()
    @Synchronized fun setVolume(value: Float) = engine.setVolume(value)
    @Synchronized fun setDucked(ducked: Boolean) = engine.setDucked(ducked)

    @Synchronized
    fun stop() {
        transition(EVENT_STOP)
        engine.stop()
        transition(EVENT_FINISH)
    }



    private fun awaitEngineTeardown() {
        var interrupted = false
        while (!engine.stopAndJoin(Long.MAX_VALUE)) {
            // stopAndJoin restores the interrupt flag when join is interrupted.
            // Clear it here so cleanup can continue waiting for callback drain;
            // restore it only after the engine worker has actually terminated.
            if (Thread.interrupted()) interrupted = true
            try {
                Thread.sleep(250L)
            } catch (_: InterruptedException) {
                interrupted = true
            }
        }
        if (interrupted) Thread.currentThread().interrupt()
    }


    fun close(onClosed: () -> Unit = {}) {
        if (!closed.compareAndSet(false, true)) return
        transition(EVENT_STOP)
        // Keep the service lifecycle thread non-blocking while the worker releases native handles.
        thread(name = "FloweryPlaybackControllerCleanup") {
            runPlaybackControllerCleanup(
                awaitEngineTeardown = ::awaitEngineTeardown,
                destroyController = {
                    transition(EVENT_FINISH)
                    NativeAudio.nativeDestroyPlaybackController(nativeController)
                },
                onClosed = onClosed,
            )
        }
    }
}

internal fun runPlaybackControllerCleanup(
    awaitEngineTeardown: () -> Unit,
    destroyController: () -> Unit,
    onClosed: () -> Unit,
) {
    awaitEngineTeardown()
    try {
        destroyController()
    } finally {
        onClosed()
    }
}

