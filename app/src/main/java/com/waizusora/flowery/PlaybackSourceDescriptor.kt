package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.util.Log

/** Owns both SAF descriptors until the native decoder has been closed. */
internal class PlaybackSourceDescriptor private constructor(
    private val descriptor: ParcelFileDescriptor,
    private val correctionDescriptor: ParcelFileDescriptor?,
    val extension: String,
) : AutoCloseable {
    val fileDescriptor: Int get() = descriptor.fd
    val correctionFileDescriptor: Int get() = correctionDescriptor?.fd ?: -1

    override fun close() {
        try { correctionDescriptor?.close() } finally { descriptor.close() }
    }

    companion object {
        fun open(
            context: Context,
            uri: Uri,
            resolveExtension: (Uri) -> String,
            correctionUri: Uri? = null,
        ): PlaybackSourceDescriptor {
            val descriptor = context.contentResolver.openFileDescriptor(uri, "r")
                ?: throw IllegalStateException("Unable to open the selected audio document")
            var correction: ParcelFileDescriptor? = null
            return try {
                // A stale or inaccessible sidecar falls back to hybrid lossy playback.
                correction = correctionUri?.let {
                    runCatching { context.contentResolver.openFileDescriptor(it, "r") }
                        .onFailure { error -> Log.w("FloweryWavPack", "CORRECTION_OPEN_FAILED uri=$it", error) }
                        .getOrNull()
                }
                Log.i("FloweryWavPack", "DESCRIPTOR_OPEN audio=${uri.lastPathSegment} correctionRequested=${correctionUri != null} correctionOpened=${correction != null}")
                PlaybackSourceDescriptor(descriptor, correction, resolveExtension(uri))
            } catch (error: Throwable) {
                try { correction?.close() } catch (_: Throwable) { }
                try { descriptor.close() } catch (_: Throwable) { }
                throw error
            }
        }
    }
}
