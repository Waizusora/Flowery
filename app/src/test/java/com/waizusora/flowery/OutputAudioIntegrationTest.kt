package com.waizusora.flowery

import android.media.AudioDeviceInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Regression coverage for the route-detection -> codec-awareness contract.
 * Route metadata is a detected connected output, not proof of per-track routing.
 */
class OutputAudioIntegrationTest {
    private fun candidate(id: Int, type: Int, name: String) =
        OutputDeviceCandidate(id, type, name)

    @Test
    fun bluetoothDetectionEnablesCodecStatusWithoutGuessingCodec() {
        val route = AndroidOutputRouteSelection.detectCurrent(
            listOf(candidate(4, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, "TWS"))
        )

        assertEquals(AndroidOutputTarget.BLUETOOTH, route)
        val codec = BluetoothCodecAwareness.statusFor(route.preferenceValue)
        assertTrue(codec.applicable)
        assertEquals("Unavailable", codec.codecName)
    }

    @Test
    fun usbDetectionDoesNotExposeBluetoothCodecStatus() {
        val route = AndroidOutputRouteSelection.detectCurrent(
            listOf(candidate(8, AudioDeviceInfo.TYPE_USB_DEVICE, "USB DAC"))
        )

        assertEquals(AndroidOutputTarget.USB, route)
        val codec = BluetoothCodecAwareness.statusFor(route.preferenceValue)
        assertFalse(codec.applicable)
        assertEquals("Not applicable", codec.codecName)
    }

    @Test
    fun wiredAndSpeakerRoutesDoNotExposeBluetoothCodecStatus() {
        val wired = AndroidOutputRouteSelection.detectCurrent(
            listOf(candidate(2, AudioDeviceInfo.TYPE_WIRED_HEADPHONES, "Wired"))
        )
        val speaker = AndroidOutputRouteSelection.detectCurrent(
            listOf(candidate(1, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, "Speaker"))
        )

        assertEquals(AndroidOutputTarget.AUX, wired)
        assertEquals(AndroidOutputTarget.SPEAKER, speaker)
        assertFalse(BluetoothCodecAwareness.statusFor(wired.preferenceValue).applicable)
        assertFalse(BluetoothCodecAwareness.statusFor(speaker.preferenceValue).applicable)
    }

    @Test
    fun noExternalDeviceFallsBackToSpeakerAndCodecNotApplicable() {
        val route = AndroidOutputRouteSelection.detectCurrent(emptyList())

        assertEquals(AndroidOutputTarget.SPEAKER, route)
        assertFalse(BluetoothCodecAwareness.statusFor(route.preferenceValue).applicable)
    }
}
