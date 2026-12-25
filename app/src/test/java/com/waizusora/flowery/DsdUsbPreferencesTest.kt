package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Test

class DsdUsbPreferencesTest {
    @Test
    fun exposesAutoNativeDopAndPcmOutputModes() {
        assertEquals(DsdUsbTransportMode.Auto, DsdUsbOutputMode.Auto.toTransportMode())
        assertEquals(DsdUsbTransportMode.NativeDsd, DsdUsbOutputMode.NativeDsd.toTransportMode())
        assertEquals(DsdUsbTransportMode.Dop, DsdUsbOutputMode.Dop.toTransportMode())
        assertEquals(DsdUsbTransportMode.Pcm, DsdUsbOutputMode.Pcm.toTransportMode())
    }
}
