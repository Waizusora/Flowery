package com.waizusora.flowery

internal data class UsbAudioEndpointDescriptor(
    val type: Int,
    val direction: Int
)

internal data class UsbAudioInterfaceDescriptor(
    val interfaceClass: Int,
    val interfaceSubclass: Int,
    val endpoints: List<UsbAudioEndpointDescriptor>
)

internal object UsbAudioDevicePolicy {
    private const val USB_CLASS_AUDIO = 1
    private const val USB_SUBCLASS_AUDIO_STREAMING = 2
    private const val USB_ENDPOINT_XFER_ISOC = 1
    private const val USB_DIR_OUT = 0

    fun hasPlaybackStreamingInterface(
        interfaces: Iterable<UsbAudioInterfaceDescriptor>
    ): Boolean = interfaces.any { candidate ->
        candidate.interfaceClass == USB_CLASS_AUDIO &&
            candidate.interfaceSubclass == USB_SUBCLASS_AUDIO_STREAMING &&
            candidate.endpoints.any { endpoint ->
                endpoint.type == USB_ENDPOINT_XFER_ISOC &&
                    endpoint.direction == USB_DIR_OUT
            }
    }

    fun hasValidSuperSpeedIsochronousCompanion(
        bytesPerInterval: Int,
        maxBurst: Int,
        mult: Int
    ): Boolean {
        if (bytesPerInterval !in 1..48_000 || maxBurst !in 0..15 || mult !in 0..2) return false
        if (maxBurst == 0 && mult != 0) return false
        val maximum = 1_024L * (maxBurst + 1) * (mult + 1)
        return bytesPerInterval.toLong() <= maximum
    }
}
