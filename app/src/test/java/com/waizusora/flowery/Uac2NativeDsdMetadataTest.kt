package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class Uac2NativeDsdMetadataTest {
    private fun valid() = Uac2NativeDsdMetadata(
        vendorId = 0x1234, productId = 0x5678, controlInterfaceNumber = 0,
        streamingInterfaceNumber = 1, alternateSetting = 2, endpointAddress = 0x01,
        maxPacketSize = 512, interval = 1, synchronizationType = 2,
        feedbackEndpointAddress = null, channels = 2, subslotBytes = 4,
        bitResolution = 32, packing = "Word32Le", bitOrder = "MostSignificantBitFirst",
        clockDivisor = 32, dsdRate = 2_822_400, transportRate = 88_200,
        clockSourceEntityId = 7, clockSourceControls = 3, clockPathEntities = listOf(7)
    )

    @Test fun serializesVersionedContract() {
        val json = org.json.JSONObject(valid().toJson())
        assertEquals(Uac2NativeDsdMetadata.SCHEMA_VERSION, json.getInt("schema_version"))
        assertEquals(0x1234, json.getInt("vendor_id"))
        assertEquals(88_200, json.getInt("transport_rate"))
        assertEquals(7, json.getJSONArray("clock_path_entities").getInt(0))
    }

    @Test fun rejectsInvalidClockRatioAndDuplicatePath() {
        assertThrows(IllegalArgumentException::class.java) { valid().copy(transportRate = 96_000).toJson() }
        assertThrows(IllegalArgumentException::class.java) { valid().copy(clockPathEntities = listOf(7, 7)).toJson() }
    }

    @Test fun rejectsImplicitFeedbackWithoutAssociation() {
        assertThrows(IllegalArgumentException::class.java) { valid().copy(synchronizationType = 1).toJson() }
    }
}
