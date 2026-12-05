package com.waizusora.flowery

/**
 * Android's public application APIs expose Bluetooth audio device capabilities,
 * but do not expose the negotiated A2DP codec selected by the system stack.
 * Never infer LDAC/AAC/SBC/etc. from sample rate, device name, or route type.
 */
data class BluetoothCodecStatus(
    val applicable: Boolean,
    val codecName: String,
    val detail: String
)

object BluetoothCodecAwareness {
    fun statusFor(outputRoute: String): BluetoothCodecStatus =
        if (outputRoute.equals("bluetooth", ignoreCase = true)) {
            BluetoothCodecStatus(
                applicable = true,
                codecName = "Unavailable",
                detail = "Android does not expose the negotiated Bluetooth codec to ordinary apps through public APIs."
            )
        } else {
            BluetoothCodecStatus(
                applicable = false,
                codecName = "Not applicable",
                detail = "The detected output is not Bluetooth."
            )
        }
}
