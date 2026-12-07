package com.waizusora.flowery

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UsbAudioDevicePolicyTest {
    private fun endpoint(type: Int, direction: Int) =
        UsbAudioEndpointDescriptor(type, direction)

    @Test
    fun acceptsAudioStreamingInterfaceWithIsochronousOutEndpoint() {
        assertTrue(UsbAudioDevicePolicy.hasPlaybackStreamingInterface(listOf(
            UsbAudioInterfaceDescriptor(
                interfaceClass = 1,
                interfaceSubclass = 2,
                endpoints = listOf(endpoint(type = 1, direction = 0))
            )
        )))
    }

    @Test
    fun rejectsAudioControlInterface() {
        assertFalse(UsbAudioDevicePolicy.hasPlaybackStreamingInterface(listOf(
            UsbAudioInterfaceDescriptor(1, 1, listOf(endpoint(1, 0)))
        )))
    }

    @Test
    fun rejectsCaptureOnlyInterface() {
        assertFalse(UsbAudioDevicePolicy.hasPlaybackStreamingInterface(listOf(
            UsbAudioInterfaceDescriptor(1, 2, listOf(endpoint(1, 0x80)))
        )))
    }

    @Test
    fun rejectsNonIsochronousPlaybackEndpoint() {
        assertFalse(UsbAudioDevicePolicy.hasPlaybackStreamingInterface(listOf(
            UsbAudioInterfaceDescriptor(1, 2, listOf(endpoint(2, 0)))
        )))
    }

    @Test
    fun acceptsValidSuperSpeedIsochronousCompanionCapacity() {
        assertTrue(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(3_072, 2, 0))
        assertTrue(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(49_152, 15, 2).not())
    }

    @Test
    fun rejectsMissingOrOutOfRangeSuperSpeedCompanionValues() {
        assertFalse(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(0, 0, 0))
        assertFalse(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(3_073, 2, 0))
        assertFalse(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(1, 16, 0))
        assertFalse(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(1, 2, 3))
        assertFalse(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(1, 0, 1))
        assertFalse(UsbAudioDevicePolicy.hasValidSuperSpeedIsochronousCompanion(48_001, 15, 2))
    }

    @Test
    fun rejectsNonAudioInterface() {
        assertFalse(UsbAudioDevicePolicy.hasPlaybackStreamingInterface(listOf(
            UsbAudioInterfaceDescriptor(0xff, 2, listOf(endpoint(1, 0)))
        )))
    }
}
