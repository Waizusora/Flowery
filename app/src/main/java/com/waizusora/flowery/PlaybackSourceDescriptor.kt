package com.waizusora.flowery

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.util.Log

/** Owns both SAF descriptors until the native decoder has been closed. */
internal class PlaybackSourceDescriptor private constructor(
    private val descriptor: ParcelFileDescriptor,
    private val correctionDescriptor: ParcelFileDescriptor?,
    private val sourceUri: Uri,
    private val correctionUri: Uri?,
    val extension: String,
) : AutoCloseable {
    val fileDescriptor: Int get() = descriptor.fd
    val correctionFileDescriptor: Int get() = correctionDescriptor?.fd ?: -1

    private var sourceClosed = false
    private var correctionClosed = correctionDescriptor == null

    @Synchronized
    override fun close() {
        var failure: Throwable? = null

        if (!correctionClosed) {
            try {
                correctionDescriptor?.close()
                correctionClosed = true
                Log.i(
                    "FloweryWavPack",
                    "DESCRIPTOR_CLOSE type=correction result=success uri=${correctionUri?.lastPathSegment}"
                )
            } catch (error: Throwable) {
                Log.e(
                    "FloweryWavPack",
                    "DESCRIPTOR_CLOSE type=correction result=failed uri=${correctionUri?.lastPathSegment}",
                    error
                )
                failure = error
            }
        } else if (correctionDescriptor == null) {
            Log.i("FloweryWavPack", "DESCRIPTOR_CLOSE type=correction result=not_opened")
        }

        if (!sourceClosed) {
            try {
                descriptor.close()
                sourceClosed = true
                Log.i(
                    "FloweryWavPack",
                    "DESCRIPTOR_CLOSE type=source result=success uri=${sourceUri.lastPathSegment}"
                )
            } catch (error: Throwable) {
                Log.e(
                    "FloweryWavPack",
                    "DESCRIPTOR_CLOSE type=source result=failed uri=${sourceUri.lastPathSegment}",
                    error
                )
                if (failure == null) failure = error else failure.addSuppressed(error)
            }
        }

        failure?.let { throw it }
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
                Log.i(
                    "FloweryWavPack",
                    "DESCRIPTOR_OPEN audio=${uri.lastPathSegment} correctionRequested=${correctionUri != null} " +
                        "correctionOpened=${correction != null}"
                )
                PlaybackSourceDescriptor(descriptor, correction, uri, correctionUri, resolveExtension(uri))
            } catch (error: Throwable) {
                try { correction?.close() } catch (_: Throwable) { }
                try { descriptor.close() } catch (_: Throwable) { }
                throw error
            }
        }
    }
}
