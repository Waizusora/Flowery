package com.waizusora.flowery

import org.json.JSONObject

internal data class Uac2DsdSelectorStep(
    val entityId: Int, val controls: Int, val inputSources: List<Int>, val selectedPin: Int
)

internal data class Uac2DsdMultiplierStep(
    val entityId: Int, val controls: Int, val inputClockId: Int
)

/**
 * Version 1 of the Kotlin -> JNI UAC2 Native DSD metadata contract.
 * This is descriptive metadata only: native descriptor/profile validation and
 * clock readback are separate gates. Construct only from a native planner result.
 */
internal data class Uac2NativeDsdMetadata(
    val vendorId: Int,
    val productId: Int,
    val controlInterfaceNumber: Int,
    val streamingInterfaceNumber: Int,
    val alternateSetting: Int,
    val endpointAddress: Int,
    val maxPacketSize: Int,
    val interval: Int,
    val synchronizationType: Int,
    val feedbackEndpointAddress: Int?,
    val channels: Int,
    val subslotBytes: Int,
    val bitResolution: Int,
    val packing: String,
    val bitOrder: String,
    val clockDivisor: Int,
    val dsdRate: Int,
    val transportRate: Int,
    val clockSourceEntityId: Int,
    val clockSourceControls: Int,
    val clockPathEntities: List<Int>,
    val clockSelectorSteps: List<Uac2DsdSelectorStep> = emptyList(),
    val clockMultiplierSteps: List<Uac2DsdMultiplierStep> = emptyList()
) {
    fun validate(): Uac2NativeDsdMetadata {
        require(vendorId in 1..0xffff && productId in 1..0xffff) { "Invalid USB VID/PID" }
        require(controlInterfaceNumber in 0..255 && streamingInterfaceNumber in 0..255 &&
            controlInterfaceNumber != streamingInterfaceNumber && alternateSetting in 0..255) { "Invalid UAC2 interface identity" }
        require(endpointAddress in 1..0x0f && maxPacketSize in 1..0xffff && interval in 1..16) { "Invalid UAC2 data endpoint tuple" }
        require(synchronizationType in 0..3 && (feedbackEndpointAddress == null || feedbackEndpointAddress in 0x81..0x8f)) { "Invalid UAC2 feedback tuple" }
        require(channels in 1..8 && subslotBytes in 1..8 && bitResolution in 1..(subslotBytes * 8)) { "Invalid UAC2 sample tuple" }
        require(packing in setOf("ByteInterleaved", "Word16Le", "Word32Le", "Word32Be")) { "Invalid UAC2 packing identifier" }
        val wordBytes = when (packing) { "ByteInterleaved" -> 1; "Word16Le" -> 2; else -> 4 }
        require(subslotBytes % wordBytes == 0) { "Packing word does not fit the UAC2 subslot" }
        require(bitOrder == "MostSignificantBitFirst" || bitOrder == "LeastSignificantBitFirst") { "Invalid UAC2 bit order" }
        require(clockDivisor in 1..255 && dsdRate > 0 && transportRate > 0 && dsdRate % clockDivisor == 0 && dsdRate / clockDivisor == transportRate) { "Invalid UAC2 DSD clock ratio" }
        require(clockSourceEntityId in 1..255 && clockSourceControls in 1..255 && (clockSourceControls and 0x03) in setOf(1, 3)) { "Invalid UAC2 Clock Source controls" }
        require(clockPathEntities.isNotEmpty() && clockPathEntities.size <= 16 && clockPathEntities.last() == clockSourceEntityId && clockPathEntities.all { it in 1..255 } && clockPathEntities.distinct().size == clockPathEntities.size) { "Invalid UAC2 clock entity path" }
        require(clockSelectorSteps.size <= 16 && clockSelectorSteps.all { step ->
            step.entityId in 1..255 && step.controls in 0..255 &&
                step.inputSources.isNotEmpty() && step.inputSources.size <= 255 &&
                step.inputSources.all { it in 1..255 } && step.selectedPin in 1..step.inputSources.size &&
                (step.controls and 0x03) in setOf(1, 3)
        }) { "Invalid UAC2 Clock Selector topology" }
        require(clockMultiplierSteps.size <= 16 && clockMultiplierSteps.all { step ->
            step.entityId in 1..255 && step.inputClockId in 1..255 && step.controls in 0..255 &&
                (step.controls and 0x03) in setOf(1, 3) && ((step.controls shr 2) and 0x03) in setOf(1, 3)
        }) { "Invalid UAC2 Clock Multiplier topology" }
        require(synchronizationType != 1 || feedbackEndpointAddress != null) { "Implicit feedback requires an associated endpoint" }
        return this
    }

    fun toJson(): String {
        validate()
        return JSONObject().apply {
            put("schema_version", SCHEMA_VERSION)
            put("vendor_id", vendorId); put("product_id", productId)
            put("control_interface_number", controlInterfaceNumber)
            put("streaming_interface_number", streamingInterfaceNumber)
            put("alternate_setting", alternateSetting); put("endpoint_address", endpointAddress)
            put("max_packet_size", maxPacketSize); put("interval", interval)
            put("synchronization_type", synchronizationType)
            put("feedback_endpoint_address", feedbackEndpointAddress ?: JSONObject.NULL)
            put("channels", channels); put("subslot_bytes", subslotBytes)
            put("bit_resolution", bitResolution); put("packing", packing); put("bit_order", bitOrder)
            put("clock_divisor", clockDivisor); put("dsd_rate", dsdRate); put("transport_rate", transportRate)
            put("clock_source_entity_id", clockSourceEntityId); put("clock_source_controls", clockSourceControls)
            put("clock_path_entities", org.json.JSONArray(clockPathEntities))
            put("clock_selector_steps", org.json.JSONArray().apply {
                clockSelectorSteps.forEach { step -> put(JSONObject().apply {
                    put("entity_id", step.entityId); put("controls", step.controls)
                    put("input_sources", org.json.JSONArray(step.inputSources)); put("selected_pin", step.selectedPin)
                }) }
            })
            put("clock_multiplier_steps", org.json.JSONArray().apply {
                clockMultiplierSteps.forEach { step -> put(JSONObject().apply {
                    put("entity_id", step.entityId); put("controls", step.controls)
                    put("input_clock_id", step.inputClockId)
                }) }
            })
        }.toString()
    }


    /** Cross-check the versioned payload at the native boundary before later stages use it. */
    fun validateWithNative(descriptorSnapshot: ByteArray, actualVendorId: Int, actualProductId: Int): Result<Unit> = try {
        require(actualVendorId in 1..0xffff && actualProductId in 1..0xffff) { "Invalid connected USB VID/PID" }
        require(vendorId == actualVendorId && productId == actualProductId) { "Metadata VID/PID does not match connected USB device" }
        val response = JSONObject(NativeAudio.nativeValidateUac2NativeDsdMetadata(toJson(), descriptorSnapshot, actualVendorId, actualProductId))
        if (response.optBoolean("ok") && response.optBoolean("descriptor_validated") && response.optInt("schema_version", -1) == SCHEMA_VERSION) {
            Result.success(Unit)
        } else {
            Result.failure(IllegalArgumentException(response.optString("error", "Native UAC2 metadata validation failed")))
        }
    } catch (error: Exception) {
        Result.failure(error)
    }

    companion object { const val SCHEMA_VERSION = 2 }
}
