package com.waizusora.flowery

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DsdUsbPreferencesTest {
    @Test
    fun autoDoPRequiresItsSeparateExplicitAuthorization() {
        assertFalse(isDopAuthorizedForSession(DsdUsbOutputMode.Auto, allowDopInAuto = false))
        assertTrue(isDopAuthorizedForSession(DsdUsbOutputMode.Auto, allowDopInAuto = true))
    }

    @Test
    fun manualDoPRemainsExplicitAndIndependentOfAutoAuthorization() {
        assertTrue(isDopAuthorizedForSession(DsdUsbOutputMode.Dop, allowDopInAuto = false))
        assertTrue(isDopAuthorizedForSession(DsdUsbOutputMode.Dop, allowDopInAuto = true))
    }

    @Test
    fun pcmModeNeverAuthorizesDoP() {
        assertFalse(isDopAuthorizedForSession(DsdUsbOutputMode.Pcm, allowDopInAuto = false))
        assertFalse(isDopAuthorizedForSession(DsdUsbOutputMode.Pcm, allowDopInAuto = true))
    }
}
