package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BluetoothCodecAwarenessTest {
    @Test
    fun bluetoothRouteDoesNotGuessNegotiatedCodec() {
        val status = BluetoothCodecAwareness.statusFor("bluetooth")

        assertTrue(status.applicable)
        assertEquals("Unavailable", status.codecName)
        assertTrue(status.detail.contains("public APIs"))
    }

    @Test
    fun nonBluetoothRouteMarksCodecNotApplicable() {
        val status = BluetoothCodecAwareness.statusFor("usb")

        assertFalse(status.applicable)
        assertEquals("Not applicable", status.codecName)
    }

    @Test
    fun routeMatchingIsCaseInsensitive() {
        assertTrue(BluetoothCodecAwareness.statusFor("Bluetooth").applicable)
    }
}
