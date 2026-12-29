package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReplayGainPreferencesTest {
    @Test
    fun appliesCurrentSettingsToNativeEngineWithSafeBounds() {
        var applied: List<Any>? = null
        val state = ReplayGainPreferenceState(
            mode = 8,
            trackPreampDb = 30f,
            albumPreampDb = Float.NaN,
            nonReplayGainPreampDb = 4f,
            preventClipping = false,
        )

        val result = ReplayGainPreferences.apply(state) { mode, track, album, nonReplayGain, preventClipping ->
            applied = listOf(mode, track, album, nonReplayGain, preventClipping)
            0
        }

        assertTrue(result)
        assertEquals(listOf(2, 12f, 0f, 4f, false), applied)
    }

    @Test
    fun reportsNativeReplayGainApplicationFailure() {
        val result = ReplayGainPreferences.apply(ReplayGainPreferenceState(mode = 1)) {
                _, _, _, _, _ -> -1
        }

        assertFalse(result)
    }

    @Test
    fun preservesDisabledReplayGainAsUnityConfiguration() {
        var appliedMode = -1
        val result = ReplayGainPreferences.apply(ReplayGainPreferenceState(mode = 0)) {
                mode, _, _, _, _ ->
            appliedMode = mode
            0
        }

        assertTrue(result)
        assertEquals(0, appliedMode)
    }
}
