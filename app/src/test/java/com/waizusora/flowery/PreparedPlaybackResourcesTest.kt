package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Test

class PreparedPlaybackResourcesTest {
    private fun create(
        events: MutableList<String>,
        closeSource: () -> Unit = { events += "source+correction" },
        releaseSession: (Long) -> Unit = { events += "session:$it" },
        releaseDecoder: (Long) -> Unit = { events += "decoder:$it" },
    ) = PreparedPlaybackResources(
        decoderHandle = 11L,
        sessionHandle = 22L,
        route = 0,
        sourceFileDescriptor = 7,
        correctionFileDescriptor = 8,
        sourceSampleRateHz = 96_000,
        channels = 2,
        sourceValidBits = 24,
        sourceDataFormat = 1,
        closeSource = AutoCloseable(closeSource),
        releaseSession = releaseSession,
        releaseDecoder = releaseDecoder,
    )

    @Test
    fun closesSessionDecoderAndSourceInDependencyOrder() {
        val events = mutableListOf<String>()

        create(events).close()

        assertEquals(listOf("session:22", "decoder:11", "source+correction"), events)
    }

    @Test
    fun closeIsIdempotent() {
        val events = mutableListOf<String>()
        val resources = create(events)

        resources.close()
        resources.close()

        assertEquals(listOf("session:22", "decoder:11", "source+correction"), events)
    }

    @Test
    fun failedNativeReleaseDefersSourceCloseAndSuccessfulStagesAreNotRepeated() {
        val events = mutableListOf<String>()
        var sessionAttempts = 0
        val resources = create(
            events,
            releaseSession = {
                events += "session:$it"
                sessionAttempts += 1
                if (sessionAttempts == 1) error("transient session close failure")
            },
        )

        try {
            resources.close()
        } catch (_: IllegalStateException) {
            // The descriptor must remain open while the session may still own the decoder.
        }

        assertEquals(listOf("session:22", "decoder:11"), events)

        resources.close()
        resources.close()

        assertEquals(
            listOf("session:22", "decoder:11", "session:22", "source+correction"),
            events,
        )
    }

    @Test
    fun sourceCloseFailureCanBeRetriedWithoutReleasingNativeHandlesAgain() {
        val events = mutableListOf<String>()
        var sourceAttempts = 0
        val resources = create(
            events,
            closeSource = {
                sourceAttempts += 1
                events += "source+correction"
                if (sourceAttempts == 1) error("transient descriptor close failure")
            },
        )

        try {
            resources.close()
        } catch (_: IllegalStateException) {
            // Native owners are already released; retry only the source close.
        }

        resources.close()

        assertEquals(
            listOf("session:22", "decoder:11", "source+correction", "source+correction"),
            events,
        )
    }
}
