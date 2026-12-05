package com.waizusora.flowery

/**
 * Prevents duplicate USB permission prompts and suppresses repeated prompts
 * after denial until the corresponding device is detached.
 */
internal class UsbPermissionRequestTracker {
    private val pending = mutableSetOf<String>()
    private val denied = mutableSetOf<String>()

    @Synchronized
    fun beginRequest(deviceName: String): Boolean {
        if (deviceName.isBlank() || deviceName in denied) return false
        return pending.add(deviceName)
    }

    @Synchronized
    fun onResult(deviceName: String, granted: Boolean) {
        pending.remove(deviceName)
        if (granted) denied.remove(deviceName) else denied.add(deviceName)
    }

    @Synchronized
    fun onRequestFailed(deviceName: String) {
        pending.remove(deviceName)
    }

    @Synchronized
    fun onDetached(deviceName: String) {
        pending.remove(deviceName)
        denied.remove(deviceName)
    }

    @Synchronized
    fun isDenied(deviceName: String): Boolean = deviceName in denied

    @Synchronized
    fun clearPending() {
        pending.clear()
    }
}
