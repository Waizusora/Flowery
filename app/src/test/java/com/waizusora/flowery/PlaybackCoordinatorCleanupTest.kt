package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackCoordinatorCleanupTest {
    @Test
    fun serviceCleanupCallbackRunsOnlyAfterEngineTeardownAndControllerDestroy() {
        val events = mutableListOf<String>()

        runPlaybackControllerCleanup(
            awaitEngineTeardown = { events += "engine-joined" },
            destroyController = { events += "controller-destroyed" },
            onClosed = { events += "service-cleanup" },
        )

        assertEquals(
            listOf("engine-joined", "controller-destroyed", "service-cleanup"),
            events,
        )
    }

    @Test
    fun serviceCleanupCallbackStillRunsAfterControllerDestroyThrows() {
        val events = mutableListOf<String>()
        val failure = IllegalStateException("controller destroy failed")

        val observed = runCatching {
            runPlaybackControllerCleanup(
                awaitEngineTeardown = { events += "engine-joined" },
                destroyController = {
                    events += "controller-destroy-attempted"
                    throw failure
                },
                onClosed = { events += "service-cleanup" },
            )
        }.exceptionOrNull()

        assertSame(failure, observed)
        assertEquals(
            listOf("engine-joined", "controller-destroy-attempted", "service-cleanup"),
            events,
        )
        assertTrue(events.indexOf("service-cleanup") > events.indexOf("engine-joined"))
    }
}
