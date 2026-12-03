package com.waizusora.flowery

import android.content.Context

/**
 * User preference for Android audio output selection.
 *
 * AUTO follows the newest attached external route (USB, AUX, Bluetooth) and
 * falls back to the speaker. Explicit targets force that route when available.
 */
internal enum class OutputRoutePreference(val preferenceValue: String, val displayName: String) {
    AUTO("auto", "Auto"),
    USB("usb", "USB DAC"),
    AUX("aux", "AUX"),
    SPEAKER("speaker", "Speaker"),
    BLUETOOTH("bluetooth", "Bluetooth");

    companion object {
        fun fromPreference(value: String?): OutputRoutePreference =
            entries.firstOrNull { it.preferenceValue == value } ?: AUTO
    }
}

internal object OutputRoutePreferences {
    private const val FILE = "flowery_output_route"
    private const val KEY = "preference"

    fun read(context: Context): OutputRoutePreference {
        val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
        return OutputRoutePreference.fromPreference(
            prefs.getString(KEY, OutputRoutePreference.AUTO.preferenceValue),
        )
    }

    fun save(context: Context, preference: OutputRoutePreference) {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putString(KEY, preference.preferenceValue)
            .apply()
    }
}
