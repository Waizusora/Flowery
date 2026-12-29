package com.waizusora.flowery

import android.content.Context

internal data class ReplayGainPreferenceState(
    val mode: Int = 0,
    val trackPreampDb: Float = 0f,
    val albumPreampDb: Float = 0f,
    val nonReplayGainPreampDb: Float = 0f,
    val preventClipping: Boolean = true,
)

internal object ReplayGainPreferences {
    private const val FILE = "flowery_replay_gain"
    private const val MODE = "mode"
    private const val TRACK_PREAMP = "track_preamp_db"
    private const val ALBUM_PREAMP = "album_preamp_db"
    private const val NON_REPLAYGAIN_PREAMP = "non_replaygain_preamp_db"
    private const val PREVENT_CLIPPING = "prevent_clipping"

    fun read(context: Context): ReplayGainPreferenceState {
        val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
        return ReplayGainPreferenceState(
            mode = prefs.getInt(MODE, 0).coerceIn(0, 2),
            trackPreampDb = prefs.getFloat(TRACK_PREAMP, 0f).takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            albumPreampDb = prefs.getFloat(ALBUM_PREAMP, 0f).takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            nonReplayGainPreampDb = prefs.getFloat(NON_REPLAYGAIN_PREAMP, 0f).takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            preventClipping = prefs.getBoolean(PREVENT_CLIPPING, true),
        )
    }

    fun saveAndApply(context: Context, state: ReplayGainPreferenceState): Boolean {
        val safe = state.copy(
            mode = state.mode.coerceIn(0, 2),
            trackPreampDb = state.trackPreampDb.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            albumPreampDb = state.albumPreampDb.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            nonReplayGainPreampDb = state.nonReplayGainPreampDb.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
        )
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putInt(MODE, safe.mode)
            .putFloat(TRACK_PREAMP, safe.trackPreampDb)
            .putFloat(ALBUM_PREAMP, safe.albumPreampDb)
            .putFloat(NON_REPLAYGAIN_PREAMP, safe.nonReplayGainPreampDb)
            .putBoolean(PREVENT_CLIPPING, safe.preventClipping)
            .apply()
        return apply(safe, NativeAudio::nativeSetReplayGainSettings)
    }

    /**
     * Reapply the persisted settings without rewriting SharedPreferences.
     * Playback calls this for every new decoder/session, including route restarts.
     */
    fun apply(context: Context): Boolean =
        apply(read(context), NativeAudio::nativeSetReplayGainSettings)

    internal fun apply(
        state: ReplayGainPreferenceState,
        nativeSetter: (Int, Float, Float, Float, Boolean) -> Int,
    ): Boolean {
        val safe = state.copy(
            mode = state.mode.coerceIn(0, 2),
            trackPreampDb = state.trackPreampDb.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            albumPreampDb = state.albumPreampDb.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
            nonReplayGainPreampDb = state.nonReplayGainPreampDb.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f,
        )
        return nativeSetter(
            safe.mode, safe.trackPreampDb, safe.albumPreampDb, safe.nonReplayGainPreampDb, safe.preventClipping
        ) == 0
    }
}

internal data class ReplayGainDisplayPlan(
    val modeLabel: String,
    val effectiveGainDb: Float,
    val peakLimitApplied: Boolean,
    val peakMetadataAvailable: Boolean,
    val clippingPreventionEnabled: Boolean
)

internal fun calculateReplayGainDisplay(
    tag: AudioTag,
    state: ReplayGainPreferenceState
): ReplayGainDisplayPlan {
    fun parseDb(value: String): Float? {
        val parsed = value.trim().removeSuffix("dB").trim().toFloatOrNull() ?: return null
        return parsed.takeIf { it.isFinite() && it in -60f..24f }
    }
    fun parsePeak(value: String): Float? {
        val parsed = value.trim().toFloatOrNull() ?: return null
        return parsed.takeIf { it.isFinite() && it > 0f && it <= 16f }
    }

    val mode = state.mode.coerceIn(0, 2)
    if (mode == 0) {
        return ReplayGainDisplayPlan("Off", 0f, false, false, state.preventClipping)
    }

    val selected = when (mode) {
        1 -> Triple(
            parseDb(tag.replayGainTrackGain),
            parsePeak(tag.replayGainTrackPeak),
            state.trackPreampDb
        )
        else -> Triple(
            parseDb(tag.replayGainAlbumGain) ?: parseDb(tag.replayGainTrackGain),
            parsePeak(tag.replayGainAlbumPeak) ?: parsePeak(tag.replayGainTrackPeak),
            state.albumPreampDb
        )
    }
    val (tagGain, peak, replayGainPreamp) = selected
    val preamp = if (tagGain != null) replayGainPreamp else state.nonReplayGainPreampDb
    val safePreamp = preamp.takeIf { it.isFinite() }?.coerceIn(-12f, 12f) ?: 0f
    var effectiveGain = (tagGain ?: 0f) + safePreamp
    var peakLimitApplied = false
    if (state.preventClipping && peak != null) {
        val maximumGain = -20f * kotlin.math.log10(peak)
        if (effectiveGain > maximumGain) {
            effectiveGain = maximumGain
            peakLimitApplied = true
        }
    }
    return ReplayGainDisplayPlan(
        if (mode == 1) "Track" else "Album",
        effectiveGain,
        peakLimitApplied,
        peak != null,
        state.preventClipping
    )
}
