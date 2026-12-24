package com.waizusora.flowery

import android.content.Context

internal enum class DsdUsbOutputMode {
    Auto,
    Dop,
    Pcm
}

/** Runtime transport selected by the USB playback planner. */
internal enum class DsdUsbTransportMode {
    Auto,
    NativeDsd,
    Dop,
    Pcm
}

internal fun isDopAuthorizedForSession(mode: DsdUsbOutputMode, allowDopInAuto: Boolean): Boolean =
    when (mode) {
        DsdUsbOutputMode.Auto -> allowDopInAuto
        DsdUsbOutputMode.Dop -> true
        DsdUsbOutputMode.Pcm -> false
    }

internal object DsdUsbPreferences {
    private const val FILE = "flowery_dsd_usb"
    private const val MODE = "output_mode"
    private const val ALLOW_DOP_IN_AUTO = "allow_dop_in_auto"

    fun read(context: Context): DsdUsbOutputMode {
        val value = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
            .getString(MODE, DsdUsbOutputMode.Auto.name)
        return runCatching { DsdUsbOutputMode.valueOf(value ?: DsdUsbOutputMode.Auto.name) }
            .getOrDefault(DsdUsbOutputMode.Auto)
    }

    fun save(context: Context, mode: DsdUsbOutputMode) {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putString(MODE, mode.name)
            .apply()
    }

    fun readAllowDopInAuto(context: Context): Boolean =
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
            .getBoolean(ALLOW_DOP_IN_AUTO, false)

    fun saveAllowDopInAuto(context: Context, allowed: Boolean) {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putBoolean(ALLOW_DOP_IN_AUTO, allowed)
            .apply()
    }
}
