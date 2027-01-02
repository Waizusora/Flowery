package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UsbLibusbSessionTest {
    @Test
    fun setsAndVerifiesUac1EndpointSamplingFrequency() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)

        val result = session.setUac1SampleRate(0x02, 48_000)

        assertTrue(result.isSuccess)
        assertTrue(fake.requests.contains("34:1:256:0")) // SET_CUR, class/endpoint OUT
        assertTrue(fake.requests.contains("162:129:256:0")) // GET_CUR, class/endpoint IN
        assertEquals("uac1:48000", fake.writes.last())
        val snapshot = session.lastClockNegotiationSnapshot()
        assertEquals("verified", snapshot?.confidence)
        assertEquals(48_000, snapshot?.activeSourceHz)
    }

    @Test
    fun rejectsUac1SetCurWhenGetCurReportsDifferentSampleRate() {
        // SET_CUR transfers the requested 44.1 kHz value, but GET_CUR
        // reports 48 kHz. The session must reject the unverified clock rate.
        val fake = FakeUsbControl().apply { uac1ReadbackOverride = 48_000 }
        val session = UsbLibusbSession(null, 1L, fake)

        val result = session.setUac1SampleRate(0x02, 44_100)

        assertTrue(result.isFailure)
        assertTrue(result.exceptionOrNull()?.message?.contains("requested 44100 Hz, device reports 48000 Hz") == true)
        assertTrue(fake.rawRequests.contains("34:1:256:2:3"))
        assertTrue(fake.rawRequests.contains("162:129:256:2:3"))
        assertEquals(listOf(0x44.toByte(), 0xAC.toByte(), 0x00.toByte()), fake.uac1SetPayloads.single().toList())
        assertEquals("uac1:44100", fake.writes.last())
        val snapshot = session.lastClockNegotiationSnapshot()
        assertEquals("unconfirmed", snapshot?.confidence)
        assertEquals(44_100, snapshot?.requiredOutputHz)
        assertEquals(48_000, snapshot?.activeSourceHz)
    }

    @Test
    fun rejectsUac1ClockWhenGetCurReportsDifferentRate() {
        val fake = FakeUsbControl().apply { uac1ReadbackOverride = 44_100 }
        val session = UsbLibusbSession(null, 1L, fake)

        val result = session.setUac1SampleRate(0x02, 48_000)

        assertTrue(result.isFailure)
        assertTrue(result.exceptionOrNull()?.message?.contains("clock mismatch") == true)
        val snapshot = session.lastClockNegotiationSnapshot()
        assertEquals("unconfirmed", snapshot?.confidence)
        assertEquals(44_100, snapshot?.activeSourceHz)
    }

    @Test
    fun preservesUnverifiedUac1StatusWhenGetCurIsUnavailable() {
        val fake = FakeUsbControl().apply { failUac1Readback = true }
        val session = UsbLibusbSession(null, 1L, fake)

        val result = session.setUac1SampleRate(0x02, 48_000)

        assertTrue(result.isSuccess)
        val snapshot = session.lastClockNegotiationSnapshot()
        assertEquals("set_without_readback", snapshot?.confidence)
        assertEquals(null, snapshot?.activeSourceHz)
    }

    @Test
    fun rejectsUac1SamplingFrequencyAboveSpecificationLimit() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)

        val result = session.setUac1SampleRate(0x02, 0x800000)

        assertTrue(result.isFailure)
        assertTrue(fake.requests.isEmpty())
    }

    @Test
    fun probesNearestActiveUac2ClockRateWithoutMutatingClockState() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 1,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.probeNearestUac2ClockOutputRate(
            controlInterfaceNumber = 0,
            paths = listOf(path),
            requestedOutputRateHz = 44_100
        )

        assertTrue(result.isSuccess)
        assertEquals(48_000, result.getOrNull())
        assertTrue(fake.writes.isEmpty())
        assertTrue(fake.requests.any { it.startsWith("161:2:256:9") })
    }

    @Test
    fun parsesUac2ClockFrequencyRangesAndChecksResolution() {
        val payload = ByteArray(26)
        payload[0] = 2
        payload[1] = 0
        fun putU32(offset: Int, value: Long) {
            repeat(4) { index -> payload[offset + index] = (value ushr (index * 8)).toByte() }
        }
        putU32(2, 44_100); putU32(6, 48_000); putU32(10, 100)
        putU32(14, 88_200); putU32(18, 96_000); putU32(22, 100)
        val ranges = parseUac2ClockFrequencyRanges(payload, payload.size)
        assertEquals(2, ranges?.size)
        assertTrue(ranges!![0].supports(44_100))
        assertTrue(ranges[0].supports(47_900))
        assertFalse(ranges[0].supports(47_950))
        assertTrue(ranges[1].supports(96_000))
    }

    @Test
    fun formatsUac2GetRangeDiagnosticsFor352800And384000HzSeparately() {
        val raw = byteArrayOf(0x01, 0x00, 0x44, 0xAC.toByte())
        val wideRange = listOf(Uac2ClockFrequencyRange(44_100, 384_000, 100))
        val wide = formatUac2ClockGetRangeDiagnostic(wideRange, raw, raw.size, emptyList())

        assertTrue(wide.contains("ranges=44100-384000/100"))
        assertTrue(wide.contains("supportsOutput352800=true"))
        assertTrue(wide.contains("supportsOutput384000=true"))
        assertTrue(wide.contains("multipliers=1/1"))
        assertTrue(wide.contains("raw=010044AC"))

        val cappedRange = listOf(Uac2ClockFrequencyRange(44_100, 352_800, 100))
        val capped = formatUac2ClockGetRangeDiagnostic(cappedRange, raw, raw.size, emptyList())
        assertTrue(capped.contains("supportsOutput352800=true"))
        assertTrue(capped.contains("supportsOutput384000=false"))
    }

    @Test
    fun negotiatesExactDoP128CarrierWhenClockRangeAdvertises352800Hz() {
        val fake = FakeUsbControl().apply {
            clockRangeMinimumHz = 44_100
            clockRangeMaximumHz = 384_000
            clockRangeResolutionHz = 100
        }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 3,
            sampleRate = 352_800,
            clockPaths = listOf(path)
        )

        assertTrue(result.isSuccess)
        assertEquals(listOf("source:352800"), fake.writes)
        assertEquals(352_800, session.lastClockNegotiationSnapshot()?.requiredOutputHz)
        assertEquals(352_800, session.lastClockNegotiationSnapshot()?.activeSourceHz)
    }

    @Test
    fun rejectsDoP128CarrierWhenClockRangeStopsAt192kHz() {
        val fake = FakeUsbControl().apply {
            clockRangeMinimumHz = 44_100
            clockRangeMaximumHz = 192_000
            clockRangeResolutionHz = 100
        }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 3,
            sampleRate = 352_800,
            clockPaths = listOf(path)
        )

        assertTrue(result.isFailure)
        assertTrue(fake.writes.isEmpty())
    }

    @Test
    fun rejectsMalformedOrTruncatedUac2ClockFrequencyRanges() {
        val payload = ByteArray(26)
        payload[0] = 2
        assertEquals(null, parseUac2ClockFrequencyRanges(payload, 25))
        assertEquals(null, parseUac2ClockFrequencyRanges(payload, 27))
        payload[0] = 0
        assertEquals(null, parseUac2ClockFrequencyRanges(payload, payload.size))
        payload[0] = 1
        assertEquals(null, parseUac2ClockFrequencyRanges(payload, payload.size))
    }

    @Test
    fun mapsAdvertisedClockSourceRatesThroughUac2MultiplierRatios() {
        val sourceRanges = listOf(Uac2ClockFrequencyRange(44_100, 48_000, 100))
        val doubleRate = listOf(Uac2ClockMultiplierRatio(2, 1))
        assertEquals(96_000, selectNearestUac2ClockOutputRate(sourceRanges, 96_000, doubleRate))
        assertEquals(96_000, selectNearestUac2ClockOutputRate(sourceRanges, 192_000, doubleRate))
        assertEquals(88_200, selectNearestUac2ClockOutputRate(
            listOf(Uac2ClockFrequencyRange(44_100, 44_100, 0)), 96_000, doubleRate
        ))
    }

    @Test
    fun rejectsInvalidOrOverflowingUac2ClockMultiplierRatios() {
        val ranges = listOf(Uac2ClockFrequencyRange(44_100, 48_000, 0))
        assertEquals(null, selectNearestUac2ClockOutputRate(
            ranges, 48_000, listOf(Uac2ClockMultiplierRatio(0, 1))
        ))
        assertEquals(null, selectNearestUac2ClockOutputRate(
            ranges, Int.MAX_VALUE, listOf(Uac2ClockMultiplierRatio(Long.MAX_VALUE, 1))
        ))
    }

    @Test
    fun selectsNearestClockRateOnAdvertisedResolutionGrid() {
        val ranges = listOf(
            Uac2ClockFrequencyRange(44_100, 48_000, 100),
            Uac2ClockFrequencyRange(88_200, 96_000, 100)
        )
        assertEquals(48_000, selectNearestUac2ClockRate(ranges, 48_000))
        assertEquals(47_900, selectNearestUac2ClockRate(ranges, 47_950))
        assertEquals(96_000, selectNearestUac2ClockRate(ranges, 192_000))
        assertEquals(null, selectNearestUac2ClockRate(ranges, 0))
    }
    @Test
    fun acceptsOnlyDefinedUac2ClockSelectorControlValues() {
        assertTrue(isValidUac2ClockSelectorControls(0x01))
        assertTrue(isValidUac2ClockSelectorControls(0x03))
        assertFalse(isValidUac2ClockSelectorControls(0x00))
        assertFalse(isValidUac2ClockSelectorControls(0x02))
        assertFalse(isValidUac2ClockSelectorControls(0x05))
    }

    @Test
    fun acceptsOnlyReadableUac2ClockMultiplierControlEncodings() {
        assertTrue(isValidUac2ClockMultiplierControls(0x05)) // read-only / read-only
        assertTrue(isValidUac2ClockMultiplierControls(0x0F)) // read-write / read-write
        assertTrue(isValidUac2ClockMultiplierControls(0x07)) // read-write / read-only
        assertFalse(isValidUac2ClockMultiplierControls(0x00)) // absent / absent
        assertFalse(isValidUac2ClockMultiplierControls(0x06)) // reserved numerator encoding
        assertFalse(isValidUac2ClockMultiplierControls(0x09)) // reserved denominator encoding
        assertFalse(isValidUac2ClockMultiplierControls(0x15)) // reserved upper bits
    }

    private class FakeUsbControl : UsbControlTransfer {
        var selectorPin = 1
        var secondSelectorPin = 1
        var failSelectorRestore = false
        var failSecondSelectorSet = false
        var failSecondSelectorGet = false
        var failSourceVerification = false
        var sourceWriteCompleted = false
        var sourceRate = 44_100
        var clockRangeMinimumHz = 48_000
        var clockRangeMaximumHz = 48_000
        var clockRangeResolutionHz = 0
        val writes = mutableListOf<String>()
        val requests = mutableListOf<String>()
        val rawRequests = mutableListOf<String>()
        val uac1SetPayloads = mutableListOf<ByteArray>()
        var failNextSourceWrite = false
        var failSourceRestore = false
        var failUac1Readback = false
        var uac1CurrentRate = 44_100
        var uac1ReadbackOverride: Int? = null

        override fun transfer(
            requestType: Int,
            request: Int,
            value: Int,
            index: Int,
            buffer: ByteArray,
            length: Int,
            timeoutMs: Int
        ): Int {
            val entityId = index ushr 8
            requests += "$requestType:$request:$value:$entityId"
            rawRequests += "$requestType:$request:$value:$index:$length"
            if (requestType == 0x22 && request == 0x01 && value == 0x0100 &&
                index in 1..127 && length == 3
            ) {
                uac1SetPayloads += buffer.copyOf(length)
                uac1CurrentRate = readU24(buffer)
                writes += "uac1:$uac1CurrentRate"
                return 3
            }
            if (requestType == 0xA2 && request == 0x81 && value == 0x0100 &&
                index in 1..127 && length == 3
            ) {
                if (failUac1Readback) return -1
                val rate = uac1ReadbackOverride ?: uac1CurrentRate
                buffer[0] = rate.toByte()
                buffer[1] = (rate ushr 8).toByte()
                buffer[2] = (rate ushr 16).toByte()
                return 3
            }
            if (requestType == 0xA1 && request == 0x02 && entityId == 9) {
                // Configurable single range for exact-rate negotiation tests.
                buffer[0] = 1
                buffer[1] = 0
                putU32(buffer, 2, clockRangeMinimumHz)
                putU32(buffer, 6, clockRangeMaximumHz)
                putU32(buffer, 10, clockRangeResolutionHz)
                return 14
            }
            if (requestType == 0xA1 && request == 0x01 && value == 0x0100) {
                if (entityId == 5 || entityId == 6) {
                    if (entityId == 6 && failSecondSelectorGet) return -1
                    buffer[0] = (if (entityId == 5) selectorPin else secondSelectorPin).toByte()
                    return 1
                }
                if (entityId == 9) {
                    putU32(buffer, 0, if (failSourceVerification && sourceWriteCompleted) 47_999 else sourceRate)
                    if (sourceWriteCompleted) failSourceVerification = false
                    return 4
                }
            }
            if (requestType == 0x21 && request == 0x01 && value == 0x0100) {
                if (entityId == 5 || entityId == 6) {
                    val pin = buffer[0].toInt() and 0xFF
                    if (entityId == 6 && failSecondSelectorSet) { failSecondSelectorSet = false; return -1 }
                    if (entityId == 5 && pin == 1 && failSelectorRestore) return -1
                    if (entityId == 5) selectorPin = pin else secondSelectorPin = pin
                    writes += "selector$entityId:$pin"
                    return 1
                }
                if (entityId == 9) {
                    if (failSourceRestore && readU32(buffer) == 44_100) return -1
                    if (failNextSourceWrite) {
                        failNextSourceWrite = false
                        return -1
                    }
                    sourceRate = readU32(buffer)
                    sourceWriteCompleted = true
                    writes += "source:$sourceRate"
                    return 4
                }
            }
            return -1
        }

        private fun readU24(bytes: ByteArray): Int =
            (bytes[0].toInt() and 0xFF) or
                ((bytes[1].toInt() and 0xFF) shl 8) or
                ((bytes[2].toInt() and 0xFF) shl 16)

        private fun putU32(bytes: ByteArray, offset: Int, value: Int) {
            bytes[offset] = value.toByte()
            bytes[offset + 1] = (value ushr 8).toByte()
            bytes[offset + 2] = (value ushr 16).toByte()
            bytes[offset + 3] = (value ushr 24).toByte()
        }

        private fun readU32(bytes: ByteArray): Int =
            (bytes[0].toInt() and 0xFF) or
                ((bytes[1].toInt() and 0xFF) shl 8) or
                ((bytes[2].toInt() and 0xFF) shl 16) or
                ((bytes[3].toInt() and 0xFF) shl 24)
    }

    @Test
    fun rejectsClockSourceWithoutFrequencyControlBeforeSendingControlRequests() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 0x00,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 0x00,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )

        assertTrue(result.isFailure)
        assertTrue(result.exceptionOrNull()?.message?.contains("has no Clock Frequency control") == true)
        assertTrue(fake.requests.isEmpty())
    }

    @Test
    fun acceptsReadOnlyClockWhenRequestedRateIsAlreadyActive() {
        val fake = FakeUsbControl().apply { sourceRate = 48_000 }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 3,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )

        assertTrue(result.isSuccess)
        assertTrue(fake.writes.isEmpty())
    }

    @Test
    fun acceptsReadOnlyClockWhenGetRangeAdvertisesRequestedRate() {
        // Frequency control 0b01 (read-only). Current GET_CUR is 44100; the requested
        // rate is 48000 and is advertised by GET_RANGE. Read-only sources must not
        // require GET_CUR to already match, and no SET_CUR may be issued.
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 1,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 1,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )

        assertTrue(result.isSuccess)
        assertTrue(fake.writes.isEmpty())
        assertEquals(44_100, fake.sourceRate)
    }

    @Test
    fun programsClockWhenFrequencyControlIsHostProgrammable() {
        // bmControls bit pair 0b11 is "present and host-programmable" in UAC2. A
        // mismatching GET_CUR must be corrected and verified; otherwise the DAC plays
        // at its stale rate and the audio is pitch-shifted.
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 3,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )

        assertTrue(result.isSuccess)
        assertEquals(listOf("source:48000"), fake.writes)
        assertEquals(48_000, fake.sourceRate)
    }

    @Test
    fun rejectsClockPathWhenHostProgrammableSourceRefusesSetCur() {
        val fake = FakeUsbControl().apply { failNextSourceWrite = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 3,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )

        assertTrue(result.isFailure)
        assertEquals(44_100, fake.sourceRate)
    }

    @Test
    fun rejectsReadOnlyClockWhenGetRangeDoesNotAdvertiseRequestedRate() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 3,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 3,
            sampleRate = 96_000,
            clockPaths = listOf(path)
        )

        assertTrue(result.isFailure)
        assertTrue(fake.writes.isEmpty())
        assertTrue(
            result.exceptionOrNull()?.message?.contains("does not advertise") == true ||
                result.exceptionOrNull()?.message?.contains("No UAC2 clock path") == true
        )
    }

    @Test
    fun preservesUac3ProtocolInConfirmedClockSnapshot() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = emptyList(),
            multipliers = emptyList(),
            clockEntities = listOf(9)
        )

        val result = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 2,
            sampleRate = 48_000,
            clockPaths = listOf(path),
            protocol = 0x30
        )

        assertTrue(result.isSuccess)
        assertEquals(0x30, session.lastClockNegotiationSnapshot()?.protocol)
    }

    @Test
    fun restoresClockSourceAndSelectorAfterStartupRollback() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 9))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        val negotiated = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 2,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )
        assertTrue(negotiated.isSuccess)
        assertEquals(2, fake.selectorPin)
        assertEquals(48_000, fake.sourceRate)

        val rollback = session.rollbackClockNegotiation()
        assertTrue(rollback.isSuccess)
        assertEquals(1, fake.selectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertEquals(listOf("selector5:2", "source:48000", "source:44100", "selector5:1"), fake.writes)
    }

    @Test
    fun restoresSelectorWhenClockSourceSetCurFails() {
        val fake = FakeUsbControl().apply { failNextSourceWrite = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 9))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        val negotiated = session.negotiateUac2Clock(
            controlInterfaceNumber = 0,
            clockSourceEntityId = 9,
            clockControls = 2,
            sampleRate = 48_000,
            clockPaths = listOf(path)
        )

        assertTrue(negotiated.isFailure)
        assertEquals(1, fake.selectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertEquals(listOf("selector5:2", "source:44100", "selector5:1"), fake.writes)
    }

    @Test
    fun rollsBackMultipleSelectorsInReverseOrder() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(
                Uac2ClockSelectorStep(5, 3, 2, listOf(7, 6)),
                Uac2ClockSelectorStep(6, 3, 3, listOf(7, 8, 9))
            ),
            multipliers = emptyList(),
            clockEntities = listOf(5, 6, 9)
        )

        assertTrue(session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path)).isSuccess)
        assertEquals(2, fake.selectorPin)
        assertEquals(3, fake.secondSelectorPin)
        assertTrue(session.rollbackClockNegotiation().isSuccess)
        assertEquals(1, fake.selectorPin)
        assertEquals(1, fake.secondSelectorPin)
        assertEquals(
            listOf("selector5:2", "selector6:3", "source:48000", "source:44100", "selector6:1", "selector5:1"),
            fake.writes
        )
    }

    @Test
    fun reportsFatalWhenClockRollbackCannotRestoreDeviceState() {
        val fake = FakeUsbControl().apply { failSelectorRestore = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 9))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        assertTrue(session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path)).isSuccess)
        val rollback = session.rollbackClockNegotiation()
        assertTrue(rollback.isFailure)
        assertTrue(rollback.exceptionOrNull()?.message?.contains("FATAL") == true)
        assertEquals(2, fake.selectorPin)
        assertEquals(44_100, fake.sourceRate)
    }


    @Test
    fun restoresEarlierSelectorWhenSecondSelectorSetFails() {
        val fake = FakeUsbControl().apply { failSecondSelectorSet = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(
                Uac2ClockSelectorStep(5, 3, 2, listOf(7, 6)),
                Uac2ClockSelectorStep(6, 3, 3, listOf(7, 8, 9))
            ),
            multipliers = emptyList(),
            clockEntities = listOf(5, 6, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path))
        assertTrue(result.isFailure)
        assertEquals(1, fake.selectorPin)
        assertEquals(1, fake.secondSelectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertEquals(listOf("selector5:2", "selector6:1", "selector5:1"), fake.writes)
    }

    @Test
    fun doesNotMutateClockWhenLaterSelectorGetCurFails() {
        val fake = FakeUsbControl().apply { failSecondSelectorGet = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(
                Uac2ClockSelectorStep(5, 3, 2, listOf(7, 6)),
                Uac2ClockSelectorStep(6, 3, 3, listOf(7, 8, 9))
            ),
            multipliers = emptyList(),
            clockEntities = listOf(5, 6, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path))
        assertTrue(result.isFailure)
        assertEquals(1, fake.selectorPin)
        assertEquals(1, fake.secondSelectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertTrue(fake.writes.isEmpty())
    }

    @Test
    fun restoresClockSourceAndSelectorWhenSourceVerificationFails() {
        val fake = FakeUsbControl().apply { failSourceVerification = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 9))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path))
        assertTrue(result.isFailure)
        assertEquals(1, fake.selectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertEquals(listOf("selector5:2", "source:48000", "source:44100", "selector5:1"), fake.writes)
    }


    @Test
    fun acceptsReadableClockMultiplierControls() {
        assertTrue(isValidUac2ClockMultiplierControls(0x05)) // read-only / read-only
        assertTrue(isValidUac2ClockMultiplierControls(0x07)) // writable / read-only
        assertTrue(isValidUac2ClockMultiplierControls(0x0D)) // read-only / writable
        assertTrue(isValidUac2ClockMultiplierControls(0x0F)) // writable / writable
    }

    @Test
    fun rejectsUnavailableOrReservedClockMultiplierControls() {
        assertFalse(isValidUac2ClockMultiplierControls(0x00)) // both absent
        assertFalse(isValidUac2ClockMultiplierControls(0x03)) // denominator absent
        assertFalse(isValidUac2ClockMultiplierControls(0x09)) // denominator reserved
        assertFalse(isValidUac2ClockMultiplierControls(0x0B)) // denominator reserved
        assertFalse(isValidUac2ClockMultiplierControls(0x0E)) // numerator reserved
    }

    @Test
    fun rejectsClockPathWhenSelectorInputDoesNotMatchNextEntity() {
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 1, listOf(8, 9))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        assertFalse(path.hasConsistentTopology())
    }

    @Test
    fun rejectsClockPathWhenMultiplierLinkDoesNotMatchNextEntity() {
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = emptyList(),
            multipliers = listOf(Uac2ClockMultiplierStep(5, 0x05, 8)),
            clockEntities = listOf(5, 9)
        )

        assertFalse(path.hasConsistentTopology())
    }

    @Test
    fun acceptsInterleavedSelectorAndMultiplierChain() {
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 1, listOf(6, 7))),
            multipliers = listOf(Uac2ClockMultiplierStep(6, 0x05, 9)),
            clockEntities = listOf(5, 6, 9)
        )

        assertTrue(path.hasConsistentTopology())
    }

    @Test
    fun rejectsActiveSelectorPinOutsideDescriptorInputCountBeforeMutation() {
        val fake = FakeUsbControl().apply { selectorPin = 3 }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 8))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path))

        assertTrue(result.isFailure)
        assertEquals(3, fake.selectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertTrue(fake.writes.isEmpty())
    }

    @Test
    fun rejectsRequestedSelectorPinOutsideDescriptorInputCountBeforeMutation() {
        val fake = FakeUsbControl()
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 3, listOf(7, 8))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path))

        assertTrue(result.isFailure)
        assertEquals(1, fake.selectorPin)
        assertEquals(44_100, fake.sourceRate)
        assertTrue(fake.writes.isEmpty())
    }

    @Test
    fun reportsFatalWhenClockSourceRestoreFails() {
        val fake = FakeUsbControl().apply { failSourceRestore = true }
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 9))),
            multipliers = emptyList(),
            clockEntities = listOf(5, 9)
        )

        assertTrue(session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path)).isSuccess)
        val rollback = session.rollbackClockNegotiation()
        assertTrue(rollback.isFailure)
        assertTrue(rollback.exceptionOrNull()?.message?.contains("FATAL") == true)
        assertEquals(1, fake.selectorPin)
        assertEquals(48_000, fake.sourceRate)
    }


    private class ClockTopologyFake(
        private val supportedRates: Map<Int, Set<Int>>,
        private val ratios: Map<Int, Pair<Int, Int>>,
        initialSourceRates: Map<Int, Int>,
        initialSelectorPins: Map<Int, Int> = emptyMap()
    ) : UsbControlTransfer {
        val sourceRates = initialSourceRates.toMutableMap()
        val selectorPins = initialSelectorPins.toMutableMap()
        val writes = mutableListOf<String>()

        override fun transfer(
            requestType: Int,
            request: Int,
            value: Int,
            index: Int,
            buffer: ByteArray,
            length: Int,
            timeoutMs: Int
        ): Int {
            val entity = index ushr 8
            val selector = value ushr 8
            if (requestType == 0xA1 && request == 0x02) {
                val rates = supportedRates[entity] ?: return -1
                if (rates.isEmpty()) return -1
                buffer[0] = rates.size.toByte()
                buffer[1] = 0
                var offset = 2
                rates.sorted().forEach { rate ->
                    putU32(buffer, offset, rate)
                    putU32(buffer, offset + 4, rate)
                    putU32(buffer, offset + 8, 0)
                    offset += 12
                }
                return offset
            }
            if (requestType == 0xA1 && request == 0x01) {
                if (value == 0x0100 && selectorPins.containsKey(entity)) {
                    buffer[0] = selectorPins.getValue(entity).toByte()
                    return 1
                }
                if (value == 0x0100 && sourceRates.containsKey(entity)) {
                    putU32(buffer, 0, sourceRates.getValue(entity))
                    return 4
                }
                if (selector == 1 || selector == 2) {
                    val ratio = ratios[entity] ?: return -1
                    putU32(buffer, 0, if (selector == 1) ratio.first else ratio.second)
                    return 4
                }
            }
            if (requestType == 0x21 && request == 0x01 && value == 0x0100) {
                if (selectorPins.containsKey(entity)) {
                    val pin = buffer[0].toInt() and 0xFF
                    selectorPins[entity] = pin
                    writes += "selector$entity:$pin"
                    return 1
                }
                if (sourceRates.containsKey(entity)) {
                    val rate = readU32(buffer)
                    sourceRates[entity] = rate
                    writes += "source$entity:$rate"
                    return 4
                }
            }
            return -1
        }

        private fun putU32(bytes: ByteArray, offset: Int, value: Int) {
            bytes[offset] = value.toByte()
            bytes[offset + 1] = (value ushr 8).toByte()
            bytes[offset + 2] = (value ushr 16).toByte()
            bytes[offset + 3] = (value ushr 24).toByte()
        }

        private fun readU32(bytes: ByteArray): Int =
            (bytes[0].toInt() and 0xFF) or
                ((bytes[1].toInt() and 0xFF) shl 8) or
                ((bytes[2].toInt() and 0xFF) shl 16) or
                ((bytes[3].toInt() and 0xFF) shl 24)
    }

    @Test
    fun selectsLaterClockPathWhenFirstSourceCannotProduceRequestedRate() {
        val fake = ClockTopologyFake(
            supportedRates = mapOf(7 to setOf(44_100), 8 to setOf(48_000)),
            ratios = emptyMap(),
            initialSourceRates = mapOf(7 to 44_100, 8 to 44_100),
            initialSelectorPins = mapOf(5 to 1)
        )
        val session = UsbLibusbSession(null, 1L, fake)
        val paths = listOf(
            Uac2ClockPath(7, 2, listOf(Uac2ClockSelectorStep(5, 3, 1, listOf(7, 8))), emptyList(), listOf(5, 7)),
            Uac2ClockPath(8, 2, listOf(Uac2ClockSelectorStep(5, 3, 2, listOf(7, 8))), emptyList(), listOf(5, 8))
        )

        val result = session.negotiateUac2Clock(0, 7, 2, 48_000, clockPaths = paths)

        assertTrue(result.isSuccess)
        assertEquals(2, fake.selectorPins[5])
        assertEquals(48_000, fake.sourceRates[8])
        assertEquals(listOf("selector5:2", "source8:48000"), fake.writes)
        assertTrue(session.rollbackClockNegotiation().isSuccess)
        assertEquals(1, fake.selectorPins[5])
        assertEquals(44_100, fake.sourceRates[8])
    }

    @Test
    fun calculatesSourceRateAcrossNestedClockMultipliers() {
        val fake = ClockTopologyFake(
            supportedRates = mapOf(9 to setOf(16_000)),
            ratios = mapOf(6 to (2 to 1), 7 to (3 to 2)),
            initialSourceRates = mapOf(9 to 44_100)
        )
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = emptyList(),
            multipliers = listOf(
                Uac2ClockMultiplierStep(6, 0x05, 7),
                Uac2ClockMultiplierStep(7, 0x05, 9)
            ),
            clockEntities = listOf(6, 7, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 48_000, clockPaths = listOf(path))

        assertTrue(result.isSuccess)
        assertEquals(16_000, fake.sourceRates[9])
        assertEquals(listOf("source9:16000"), fake.writes)
        assertTrue(session.rollbackClockNegotiation().isSuccess)
        assertEquals(44_100, fake.sourceRates[9])
    }

    @Test
    fun skipsClockPathWhenMultiplierRequiresFractionalSourceRate() {
        val fake = ClockTopologyFake(
            supportedRates = mapOf(9 to setOf(22_050)),
            ratios = mapOf(6 to (2 to 1)),
            initialSourceRates = mapOf(9 to 44_100)
        )
        val session = UsbLibusbSession(null, 1L, fake)
        val path = Uac2ClockPath(
            sourceEntityId = 9,
            sourceControls = 2,
            selectors = emptyList(),
            multipliers = listOf(Uac2ClockMultiplierStep(6, 0x05, 9)),
            clockEntities = listOf(6, 9)
        )

        val result = session.negotiateUac2Clock(0, 9, 2, 44_101, clockPaths = listOf(path))

        assertTrue(result.isFailure)
        assertTrue(fake.writes.isEmpty())
        assertEquals(44_100, fake.sourceRates[9])
    }


    @Test
    fun retriesPendingClockRollbackBeforeNativeDrainAndConnectionClose() {
        val events = mutableListOf<String>()
        closeUsbConnectionAfterNativeDrain(
            beforeNativeClose = { events += "clock-rollback" },
            nativeClose = { events += "native-close"; 0 },
            closeConnection = { events += "fd-close" },
            retainConnection = { events += "retain" }
        )
        assertEquals(listOf("clock-rollback", "native-close", "fd-close"), events)
    }

    @Test
    fun closesAndroidConnectionOnlyAfterNativeTransferDrainSucceeds() {
        val events = mutableListOf<String>()

        closeUsbConnectionAfterNativeDrain(
            nativeClose = { events += "native-close"; 0 },
            closeConnection = { events += "fd-close" },
            retainConnection = { events += "retain" }
        )

        assertEquals(listOf("native-close", "fd-close"), events)
    }

    @Test
    fun retainsAndroidConnectionWhenNativeDrainReturnsFailure() {
        val events = mutableListOf<String>()
        val failure = runCatching {
            closeUsbConnectionAfterNativeDrain(
                nativeClose = { events += "native-close"; -1 },
                closeConnection = { events += "fd-close" },
                retainConnection = { events += "retain" }
            )
        }.exceptionOrNull()

        assertTrue(failure is IllegalStateException)
        assertTrue(failure?.message?.contains("retaining the Android USB connection") == true)
        assertEquals(listOf("native-close", "retain"), events)
    }

    @Test
    fun retainsAndroidConnectionWhenNativeCloseThrows() {
        val events = mutableListOf<String>()
        val nativeFailure = IllegalArgumentException("native close failed")
        val failure = runCatching {
            closeUsbConnectionAfterNativeDrain(
                nativeClose = { events += "native-close"; throw nativeFailure },
                closeConnection = { events += "fd-close" },
                retainConnection = { events += "retain" }
            )
        }.exceptionOrNull()

        assertTrue(failure is IllegalStateException)
        assertTrue(failure?.cause === nativeFailure)
        assertEquals(listOf("native-close", "retain"), events)
    }

}
