package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.json.JSONObject
import org.junit.Test

class UsbNativePlaybackSessionTest {
    @Test
    fun permitsAutomaticPcmFallbackOnlyAfterRecoverableNativeDsdFailure() {
        assertTrue(isSafeToFallbackToPcm(
            true, 6, IllegalStateException("UAC2 GET_RANGE did not advertise the requested rate")
        ))
        assertTrue(isSafeToFallbackToPcm(
            true, 4, IllegalStateException("Native UAC3 stream failed to start")
        ))
        assertFalse(isSafeToFallbackToPcm(
            true, 6, IllegalStateException("FATAL: unable to restore UAC2 clock state")
        ))
        assertFalse(isSafeToFallbackToPcm(
            false, 6, IllegalStateException("Native DSD start failed")
        ))
        assertFalse(isSafeToFallbackToPcm(
            true, 5, IllegalStateException("DoP start failed")
        ))
    }

    @Test
    fun requiresSchemaV2ClockPathToMatchTheNegotiatedTopology() {
        val metadata = JSONObject(
            """{"schema_version":2,"clock_source_entity_id":9,"clock_source_controls":3,"clock_path_entities":[5,6,9],"clock_selector_steps":[{"entity_id":5,"controls":3,"selected_pin":2,"input_sources":[7,8]}],"clock_multiplier_steps":[{"entity_id":6,"controls":5,"input_clock_id":9}]}"""
        )
        val matching = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 8))),
            multipliers = listOf(Uac2ClockMultiplierStep(6, 5, 9)),
            clockEntities = listOf(5, 6, 9)
        )
        assertTrue(uac2MetadataMatchesClockNegotiationPath(metadata, listOf(matching)))
        val mismatched = matching.copy(clockEntities = listOf(5, 7, 9))
        assertFalse(uac2MetadataMatchesClockNegotiationPath(metadata, listOf(mismatched)))
        assertFalse(uac2MetadataMatchesClockNegotiationPath(metadata, emptyList()))
    }

    @Test
    fun rejectsStaleUsbDeviceAfterDetachAndReenumeration() {
        val original = UsbDeviceIdentity(
            deviceName = "/dev/bus/usb/001/004",
            deviceId = 4,
            vendorId = 0x1234,
            productId = 0x5678
        )
        assertTrue(isSameUsbDeviceAfterReenumeration(original, original))
        assertFalse(isSameUsbDeviceAfterReenumeration(original, original.copy(deviceId = 5)))
        assertFalse(isSameUsbDeviceAfterReenumeration(original, original.copy(deviceName = "/dev/bus/usb/001/005")))
        assertFalse(isSameUsbDeviceAfterReenumeration(original, original.copy(vendorId = 0x4321)))
        assertFalse(isSameUsbDeviceAfterReenumeration(original, original.copy(productId = 0x8765)))
    }

    @Test
    fun doesNotStartNativePcmWhenClockNegotiationFails() {
        var nativeStartCalled = false
        var rollbackCalled = false
        var commitCalled = false

        val result = startUsbPlaybackTransaction(
            negotiateClock = { Result.failure(IllegalStateException("clock negotiation failed")) },
            startNativePlayback = {
                nativeStartCalled = true
                Result.success(Unit)
            },
            rollbackClock = {
                rollbackCalled = true
                Result.success(Unit)
            },
            commitClock = { commitCalled = true },
            rollbackOnStartFailure = true
        )

        assertTrue(result.isFailure)
        assertFalse(nativeStartCalled)
        assertFalse(rollbackCalled)
        assertFalse(commitCalled)
    }

    @Test
    fun rollsBackClockWhenNativeStreamFailsToStart() {
        val events = mutableListOf<String>()

        val result = startUsbPlaybackTransaction(
            negotiateClock = { events += "negotiate"; Result.success(Unit) },
            startNativePlayback = {
                events += "start"
                Result.failure(IllegalStateException("native start failed"))
            },
            rollbackClock = {
                events += "rollback"
                Result.success(Unit)
            },
            commitClock = { events += "commit" },
            rollbackOnStartFailure = true
        )

        assertTrue(result.isFailure)
        assertEquals(listOf("negotiate", "start", "rollback"), events)
        assertEquals("native start failed", result.exceptionOrNull()?.message)
    }

    @Test
    fun commitsClockOnlyAfterNativeStreamStartsSuccessfully() {
        val events = mutableListOf<String>()

        val result = startUsbPlaybackTransaction(
            negotiateClock = { events += "negotiate"; Result.success(Unit) },
            startNativePlayback = { events += "start"; Result.success(Unit) },
            rollbackClock = {
                events += "rollback"
                Result.success(Unit)
            },
            commitClock = { events += "commit" },
            rollbackOnStartFailure = true
        )

        assertTrue(result.isSuccess)
        assertEquals(listOf("negotiate", "start", "commit"), events)
    }

    @Test
    fun reportsFatalWhenStartupRollbackFails() {
        val result = startUsbPlaybackTransaction(
            negotiateClock = { Result.success(Unit) },
            startNativePlayback = {
                Result.failure(IllegalStateException("native start failed"))
            },
            rollbackClock = {
                Result.failure(IllegalStateException("FATAL: clock restore failed"))
            },
            commitClock = {},
            rollbackOnStartFailure = true
        )

        assertTrue(result.isFailure)
        assertTrue(result.exceptionOrNull()?.message?.contains("native start failed") == true)
        assertTrue(result.exceptionOrNull()?.message?.contains("FATAL: clock restore failed") == true)
    }


    @Test
    fun rollsBackClockWhenNativeStartThrows() {
        val events = mutableListOf<String>()

        val result = startUsbPlaybackTransaction(
            negotiateClock = { events += "negotiate"; Result.success(Unit) },
            startNativePlayback = {
                events += "start"
                throw IllegalStateException("native JNI start threw")
            },
            rollbackClock = {
                events += "rollback"
                Result.success(Unit)
            },
            commitClock = { events += "commit" },
            rollbackOnStartFailure = true
        )

        assertTrue(result.isFailure)
        assertEquals(listOf("negotiate", "start", "rollback"), events)
        assertEquals("native JNI start threw", result.exceptionOrNull()?.message)
    }

    @Test
    fun doesNotStartNativePlaybackWhenClockNegotiationThrows() {
        val events = mutableListOf<String>()

        val result = startUsbPlaybackTransaction(
            negotiateClock = {
                events += "negotiate"
                throw IllegalStateException("clock control transfer threw")
            },
            startNativePlayback = {
                events += "start"
                Result.success(Unit)
            },
            rollbackClock = {
                events += "rollback"
                Result.success(Unit)
            },
            commitClock = { events += "commit" },
            rollbackOnStartFailure = true
        )

        assertTrue(result.isFailure)
        assertEquals(listOf("negotiate"), events)
        assertEquals("clock control transfer threw", result.exceptionOrNull()?.message)
    }

    @Test
    fun doesNotRollbackClockForUac1StartupFailure() {
        var rollbackCalled = false
        val result = startUsbPlaybackTransaction(
            negotiateClock = { Result.success(Unit) },
            startNativePlayback = {
                Result.failure(IllegalStateException("native start failed"))
            },
            rollbackClock = {
                rollbackCalled = true
                Result.success(Unit)
            },
            commitClock = {},
            rollbackOnStartFailure = false
        )

        assertTrue(result.isFailure)
        assertFalse(rollbackCalled)
    }

    @Test
    fun convertsUsbPlayedFramesToMillisecondsWithoutOverflowOrDrift() {
        assertEquals(0L, usbFramesToMilliseconds(-1L, 48_000))
        assertEquals(0L, usbFramesToMilliseconds(1L, 0))
        assertEquals(0L, usbFramesToMilliseconds(1L, 44_100))
        assertEquals(1_000L, usbFramesToMilliseconds(44_100L, 44_100))
        assertEquals(1_000L, usbFramesToMilliseconds(44_101L, 44_100))
        assertEquals(1_000L, usbFramesToMilliseconds(48_000L, 48_000))
        assertEquals(Long.MAX_VALUE, usbFramesToMilliseconds(Long.MAX_VALUE, 1))
    }
}
