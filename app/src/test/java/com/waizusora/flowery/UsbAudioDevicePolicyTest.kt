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
    fun rejectsNonAudioInterface() {
        assertFalse(UsbAudioDevicePolicy.hasPlaybackStreamingInterface(listOf(
            UsbAudioInterfaceDescriptor(0xff, 2, listOf(endpoint(1, 0)))
        )))
    }
}
