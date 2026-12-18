package com.waizusora.flowery

import android.os.Debug
import android.os.ParcelFileDescriptor
import android.os.Process
import android.os.SystemClock
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream

/** Diagnostic codec-start benchmark: container probing plus the first decoded PCM packet. */
@RunWith(AndroidJUnit4::class)
class AudioDecodePerformanceBenchmarkTest {
    @Test
    fun benchmarkPcmWavDecoderStartupAndVerifyDecodedFormat() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val sampleRate = 48_000
        val channels = 2
        val bitsPerSample = 16

        for (durationSeconds in listOf(1, 10, 30)) {
            val audioFile = File(context.cacheDir, "mp7-decode-\${durationSeconds}s.wav")
            writePcm16Wav(audioFile, durationSeconds, sampleRate, channels)
            repeat(3) { repetition ->
                val before = processSnapshot()
                val started = SystemClock.elapsedRealtimeNanos()
                val descriptor = ParcelFileDescriptor.open(audioFile, ParcelFileDescriptor.MODE_READ_ONLY)
                var decoder = 0L
                var session = 0L
                try {
                    decoder = NativeAudio.nativeCreateStreamDecoder(descriptor.fileDescriptor, "wav")
                    assertTrue("WAV decoder creation failed", decoder > 0)
                    val metadata = NativeAudio.nativePreparePlaybackSession(decoder)
                    assertTrue("Decoder did not produce a priming PCM packet", metadata != null && metadata.size == 6)
                    session = metadata!![0]
                    assertTrue("Playback session was not created", session > 0)
                    assertEquals("Sample rate changed during decode", sampleRate.toLong(), metadata[2])
                    assertEquals("Channel count changed during decode", channels.toLong(), metadata[3])
                    assertEquals("PCM bit depth changed during decode", bitsPerSample.toLong(), metadata[4])
                    assertEquals("PCM sample representation changed during decode", 1L, metadata[5])
                    assertTrue("Decoded WAV duration was not discovered",
                        NativeAudio.nativeGetStreamDurationMs(decoder) >= durationSeconds * 1_000L - 1L)
                } finally {
                    if (session > 0) NativeAudio.nativeClosePlaybackSession(session)
                    if (decoder > 0) NativeAudio.nativeCloseStreamDecoder(decoder)
                    descriptor.close()
                }
                val elapsedMs = (SystemClock.elapsedRealtimeNanos() - started) / 1_000_000L
                val after = processSnapshot()
                Log.i(TAG,
                    "MP7_AUDIO_BENCHMARK,\$durationSeconds,\$repetition,\${audioFile.length()},\$elapsedMs," +
                        "\${after.cpuMs - before.cpuMs},\${before.pssKb},\${after.pssKb}," +
                        "\${after.pssKb - before.pssKb},\${delta(after, before, "rchar")}," +
                        "\${delta(after, before, "read_bytes")}")
                assertTrue("Decoder startup timing must be non-negative", elapsedMs >= 0)
            }
            check(audioFile.delete()) { "Unable to remove generated WAV benchmark file" }
        }
    }

    private fun writePcm16Wav(file: File, durationSeconds: Int, sampleRate: Int, channels: Int) {
        val frameCount = durationSeconds * sampleRate
        val dataBytes = frameCount * channels * 2
        BufferedOutputStream(FileOutputStream(file)).use { output ->
            output.write("RIFF".toByteArray(Charsets.US_ASCII))
            writeIntLe(output, 36 + dataBytes)
            output.write("WAVEfmt ".toByteArray(Charsets.US_ASCII))
            writeIntLe(output, 16)
            writeShortLe(output, 1)
            writeShortLe(output, channels)
            writeIntLe(output, sampleRate)
            writeIntLe(output, sampleRate * channels * 2)
            writeShortLe(output, channels * 2)
            writeShortLe(output, 16)
            output.write("data".toByteArray(Charsets.US_ASCII))
            writeIntLe(output, dataBytes)
            val chunk = ByteArray(16_384)
            var frame = 0
            while (frame < frameCount) {
                var offset = 0
                while (offset + channels * 2 <= chunk.size && frame < frameCount) {
                    val sample = (((frame.toLong() * 97L) % 60_001L) - 30_000L).toInt()
                    repeat(channels) {
                        chunk[offset++] = sample.toByte()
                        chunk[offset++] = (sample shr 8).toByte()
                    }
                    frame++
                }
                output.write(chunk, 0, offset)
            }
        }
    }

    private fun writeIntLe(output: java.io.OutputStream, value: Int) {
        output.write(value and 0xff)
        output.write((value ushr 8) and 0xff)
        output.write((value ushr 16) and 0xff)
        output.write((value ushr 24) and 0xff)
    }

    private fun writeShortLe(output: java.io.OutputStream, value: Int) {
        output.write(value and 0xff)
        output.write((value ushr 8) and 0xff)
    }

    private data class ProcessSnapshot(val cpuMs: Long, val pssKb: Long, val io: Map<String, Long>)

    private fun processSnapshot(): ProcessSnapshot {
        val io = runCatching {
            File("/proc/self/io").readLines().mapNotNull { line ->
                val parts = line.split(':', limit = 2)
                if (parts.size != 2) null else parts[0].trim() to parts[1].trim().toLong()
            }.toMap()
        }.getOrDefault(emptyMap())
        return ProcessSnapshot(Process.getElapsedCpuTime(), Debug.getPss().toLong(), io)
    }

    private fun delta(after: ProcessSnapshot, before: ProcessSnapshot, key: String): Long =
        (after.io[key] ?: 0L) - (before.io[key] ?: 0L)

    private companion object { const val TAG = "FloweryAudioBench" }
}
