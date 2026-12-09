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

internal object DsdUsbPreferences {
    private const val FILE = "flowery_dsd_usb"
    private const val MODE = "output_mode"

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
}
