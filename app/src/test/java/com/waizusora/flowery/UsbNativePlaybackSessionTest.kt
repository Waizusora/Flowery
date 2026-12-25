package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.json.JSONObject
import org.junit.Test

class UsbNativePlaybackSessionTest {
    @Test
    fun automaticDoPEligibilityDoesNotChangeManualDoPOrPcmTupleContracts() {
        assertTrue(isAutoDopEligible(2_822_400))
        assertTrue(usbTransportPlanMatchesCompatibility(
            dopCompatibilityPlan(),
            transportPlan(
                rate = 352_800, channels = 2, bits = 24, subslot = 3, format = "pcm",
                interfaceNumber = 2, alternate = 2, endpoint = 0x04
            ),
            "pcm"
        ))
        assertTrue(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(rate = 88_200, format = "pcm"),
            transportPlan(rate = 88_200, format = "pcm"),
            "pcm"
        ))
        assertFalse(isAutoDopEligible(11_289_600))
    }

    @Test
    fun automaticDoPEligibilityIsLimitedToDsd64And128() {
        assertTrue(isAutoDopEligible(2_822_400))
        assertTrue(isAutoDopEligible(5_644_800))
        assertFalse(isAutoDopEligible(11_289_600))
        assertFalse(isAutoDopEligible(22_579_200))
        assertFalse(isAutoDopEligible(null))
    }

    @Test
    fun autoDoPFallsBackToPcmWhenExactCarrierClockIsUnavailable() {
        assertTrue(shouldFallbackFromAutoDopToPcm(
            DsdUsbTransportMode.Auto, DsdUsbTransportMode.Dop, null, 176_400
        ))
        assertTrue(shouldFallbackFromAutoDopToPcm(
            DsdUsbTransportMode.Auto, DsdUsbTransportMode.Dop, 192_000, 176_400
        ))
        assertFalse(shouldFallbackFromAutoDopToPcm(
            DsdUsbTransportMode.Auto, DsdUsbTransportMode.Dop, 176_400, 176_400
        ))
        assertFalse(shouldFallbackFromAutoDopToPcm(
            DsdUsbTransportMode.Dop, DsdUsbTransportMode.Dop, null, 176_400
        ))
        assertFalse(shouldFallbackFromAutoDopToPcm(
            DsdUsbTransportMode.Auto, DsdUsbTransportMode.Pcm, null, 176_400
        ))
    }

    @Test
    fun autoOutputPriorityIsNativeThenDopThenPcm() {
        assertEquals(
            DsdUsbTransportMode.NativeDsd,
            selectAutoDsdOutputMode(nativeSupported = true, dopSupported = true)
        )
        assertEquals(
            DsdUsbTransportMode.Dop,
            selectAutoDsdOutputMode(nativeSupported = false, dopSupported = true)
        )
        assertEquals(
            DsdUsbTransportMode.Pcm,
            selectAutoDsdOutputMode(nativeSupported = false, dopSupported = false)
        )
    }
    private fun compatibilityPlan(
        rate: Int = 48_000,
        channels: Int = 2,
        bits: Int = 24,
        subslot: Int = 3,
        format: String = "pcm",
        interfaceNumber: Int = 1,
        alternate: Int = 2,
        endpoint: Int = 0x01
    ) = JSONObject(
        """{"output_sample_rate":$rate,"output_channels":$channels,"output_valid_bits":$bits,"output_subslot_bytes":$subslot,"output_data_format":"$format","interface_number":$interfaceNumber,"alternate_setting":$alternate,"endpoint_address":$endpoint}"""
    )

    private fun transportPlan(
        rate: Int = 48_000,
        channels: Int = 2,
        bits: Int = 24,
        subslot: Int = 3,
        format: String = "pcm",
        interfaceNumber: Int = 1,
        alternate: Int = 2,
        endpoint: Int = 0x01
    ) = JSONObject(
        """{"sample_rate":$rate,"channels":$channels,"bit_resolution":$bits,"subslot_bytes":$subslot,"data_format":"$format","interface_number":$interfaceNumber,"alternate_setting":$alternate,"endpoint_address":$endpoint}"""
    )

    @Test
    fun requiresTransportToUseTheExactCompatibilityAlternateAndEndpointTuple() {
        assertTrue(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(alternate = 3), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(interfaceNumber = 2), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(endpoint = 0x02), "pcm"
        ))
    }

    @Test
    fun requiresTransportRateAndPcmGeometryToMatchTheCompatibilityPlan() {
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(rate = 44_100), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(channels = 1), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(bits = 16, subslot = 2), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(subslot = 4), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(), transportPlan(format = "ieee_float"), "pcm"
        ))
    }

    private fun dopCompatibilityPlan(
        rate: Int = 352_800,
        channels: Int = 2,
        bits: Int = 24,
        subslot: Int = 3,
        interfaceNumber: Int = 2,
        alternate: Int = 2,
        endpoint: Int = 0x04,
        transportFormat: String = "pcm"
    ): JSONObject = JSONObject().apply {
        put("output_sample_rate", rate)
        put("output_channels", channels)
        put("output_valid_bits", bits)
        put("output_subslot_bytes", subslot)
        put("output_data_format", "dop")
        put("plan", transportPlan(
            rate, channels, bits, subslot, transportFormat,
            interfaceNumber, alternate, endpoint
        ))
    }

    @Test
    fun validatesNestedDopCarrierTupleAgainstPcmTransportRepresentation() {
        assertTrue(usbTransportPlanMatchesCompatibility(
            dopCompatibilityPlan(),
            transportPlan(rate = 352_800, interfaceNumber = 2, alternate = 2, endpoint = 0x04),
            "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            dopCompatibilityPlan(bits = 16, subslot = 2),
            transportPlan(rate = 352_800, bits = 16, subslot = 2, interfaceNumber = 2, alternate = 2, endpoint = 0x04),
            "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            compatibilityPlan(format = "pcm"), transportPlan(), "ieee_float"
        ))
    }

    @Test
    fun rejectsDoPNestedTupleWhenInterfaceAlternateOrEndpointDiffers() {
        val expected = dopCompatibilityPlan()
        assertFalse(usbTransportPlanMatchesCompatibility(
            expected, transportPlan(rate = 352_800, interfaceNumber = 3, alternate = 2, endpoint = 0x04), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            expected, transportPlan(rate = 352_800, interfaceNumber = 2, alternate = 3, endpoint = 0x04), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            expected, transportPlan(rate = 352_800, interfaceNumber = 2, alternate = 2, endpoint = 0x05), "pcm"
        ))
    }

    @Test
    fun rejectsDoPNestedTupleWithMismatchedRateOrCarrierGeometry() {
        val expected = dopCompatibilityPlan()
        assertFalse(usbTransportPlanMatchesCompatibility(
            expected, transportPlan(rate = 192_000, interfaceNumber = 2, alternate = 2, endpoint = 0x04), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            expected, transportPlan(rate = 352_800, channels = 1, interfaceNumber = 2, alternate = 2, endpoint = 0x04), "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            expected, transportPlan(rate = 352_800, bits = 16, subslot = 2, interfaceNumber = 2, alternate = 2, endpoint = 0x04), "pcm"
        ))
    }

    @Test
    fun rejectsDoPCompatibilityWhenNestedTransportIsNotPcm() {
        assertFalse(usbTransportPlanMatchesCompatibility(
            dopCompatibilityPlan(transportFormat = "ieee_float"),
            transportPlan(rate = 352_800, format = "pcm", interfaceNumber = 2, alternate = 2, endpoint = 0x04),
            "pcm"
        ))
    }

    @Test
    fun acceptsExactDoP128CarrierTupleAt352800Hz() {
        assertTrue(usbTransportPlanMatchesCompatibility(
            dopCompatibilityPlan(),
            transportPlan(
                rate = 352_800, channels = 2, bits = 24, subslot = 3, format = "pcm",
                interfaceNumber = 2, alternate = 2, endpoint = 0x04
            ),
            "pcm"
        ))
        assertFalse(usbTransportPlanMatchesCompatibility(
            dopCompatibilityPlan(),
            transportPlan(
                rate = 192_000, bits = 24, subslot = 3, format = "pcm",
                interfaceNumber = 2, alternate = 2, endpoint = 0x04
            ),
            "pcm"
        ))
    }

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

    @Test
    fun hardwareVolumeAvailabilityIsSeparateFromFeatureUnitCapability() {
        assertTrue(isHardwareVolumeAvailableForTransport(1))
        assertTrue(isHardwareVolumeAvailableForTransport(2))
        assertTrue(isHardwareVolumeAvailableForTransport(3))
        assertFalse(isHardwareVolumeAvailableForTransport(4))
        assertFalse(isHardwareVolumeAvailableForTransport(5))
        assertFalse(isHardwareVolumeAvailableForTransport(6))
        assertTrue(allowsFeatureUnitVolumeTransfers(1))
        assertFalse(allowsFeatureUnitVolumeTransfers(4))
        assertFalse(allowsFeatureUnitVolumeTransfers(5))
        assertFalse(allowsFeatureUnitVolumeTransfers(6))
    }
}
