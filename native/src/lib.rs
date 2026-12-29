mod jni_helpers;
mod streaming;
mod wavpack;
mod lyrics;
mod lyrics_api;
mod library;
mod catalog;
mod queue;
mod playback_controller;
mod playback_session;
#[cfg(test)]
mod gapless;
mod playlists;
mod pcm_format;
mod pcm_transport;
mod playback_policy;
mod usb_audio;
mod output_compatibility;
mod high_quality_resampler;
mod dsd_engine;
mod dsd_pipeline;
mod dsd_usb_transport;
#[allow(dead_code)]
mod dsd_uac2_profiles;
#[allow(dead_code)]
mod dsd_uac2_profile_manifest;
mod dsd_uac2_metadata;
#[allow(dead_code)]
mod dsd_file_reader;
#[allow(dead_code)]
mod dst_decoder;
#[allow(dead_code)]
mod dst_crc;
#[allow(dead_code)]
mod dst_dff_reader;
mod replay_gain;
mod usb_uac2;
mod usb_isochronous;
mod usb_feedback;
#[cfg(any(target_os = "android", test))]
mod usb_libusb;
#[cfg(any(target_os = "android", test))]
mod usb_stream;
#[cfg(target_os = "android")]
mod aaudio;
#[cfg(target_os = "android")]
mod performance_hint;
use base64::Engine;

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jint, jstring};
use jni::{Env, EnvUnowned};

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeValidateUac2NativeDsdMetadata(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, metadata_json: JString, descriptor_snapshot: JByteArray,
    actual_vendor_id: jint, actual_product_id: jint,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let json = match metadata_json.try_to_string(env) {
        Ok(value) => value.to_string(),
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string());
            return std::ptr::null_mut();
        }
    };
    let descriptors = match jbytes_limited(env, &descriptor_snapshot, MAX_USB_DESCRIPTOR_SNAPSHOT_BYTES, "USB descriptor snapshot") {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string());
            return std::ptr::null_mut();
        }
    };
    let result = if !(1..=u16::MAX as jint).contains(&actual_vendor_id)
        || !(1..=u16::MAX as jint).contains(&actual_product_id) {
        serde_json::json!({"ok": false, "error": "Invalid connected USB VID/PID"})
    } else { match crate::dsd_uac2_metadata::validate_json_against_descriptors(
        &json, &descriptors, actual_vendor_id as u16, actual_product_id as u16,
    ) {
        Ok(metadata) => serde_json::json!({"ok": true, "schema_version": metadata.schema_version, "descriptor_validated": true}),
        Err(error) => serde_json::json!({"ok": false, "error": error}),
    }};
    write_text_to_java(env, &result.to_string())

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeOpenUsbAudioSession(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, fd: jint, interface_number: jint, alternate_setting: jint,
) -> jni::sys::jlong {
    unowned_env.with_env(|env| -> jni::errors::Result<jni::sys::jlong> {
        Ok((|| -> jni::sys::jlong {
    if !(0..=255).contains(&interface_number) || !(0..=255).contains(&alternate_setting) {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "USB interface and alternate setting must fit in one byte");
        return 0;
    }
    match crate::usb_libusb::open_android_fd(fd, interface_number as u8, alternate_setting as u8) {
        Ok(handle) => handle as jni::sys::jlong,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
            0
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetUsbBusSpeed(
    _env: EnvUnowned<'_>, _class: JClass, handle: jni::sys::jlong,
) -> jint {
    crate::usb_libusb::bus_speed(handle)
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeCloseUsbAudioSession(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, handle: jni::sys::jlong,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok(match crate::usb_libusb::close_session(handle) {
            Ok(()) => 0,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                -1
            }
        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}


#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeStartUsbIsochronousPlayback(
    mut unowned_env: EnvUnowned<'_>, _class: JClass,
    session: jni::sys::jlong, decoder: jni::sys::jlong,
    endpoint: jint, raw_max_packet_size: jint, interval: jint,
    sample_rate: jint, channels: jint, valid_bits: jint, subslot_bytes: jint,
    data_format: jint, feedback_endpoint: jint, feedback_max_packet_size: jint,
    feedback_interval: jint, feedback_interval_mode: jint, initial_position_ms: jni::sys::jlong,
    metadata_json: JString, descriptor_snapshot: JByteArray,
    actual_vendor_id: jint, actual_product_id: jint,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok((|| -> jint {
    if session <= 0 || decoder <= 0 || !(0..=255).contains(&endpoint)
        || !(0..=u16::MAX as jint).contains(&raw_max_packet_size)
        || !(1..=16).contains(&interval)
        || sample_rate <= 0 || !(1..=8).contains(&channels)
        || !matches!(
            (data_format, valid_bits, subslot_bytes),
            (1, 16 | 20 | 24 | 32, 2..=4)
                | (2, 8, 1)
                | (3, 32, 4)
                | (4, 64, 8)
                | (5, 24, 3 | 4)
                | (6, 1..=64, 1..=8)
        )
        || !((feedback_endpoint == 0 && feedback_max_packet_size == 0 && feedback_interval == 0 && feedback_interval_mode == 0)
            || ((0x81..=0x8f).contains(&feedback_endpoint)
                && (3..=4).contains(&feedback_max_packet_size)
                && ((feedback_interval_mode == 1 && (1..=9).contains(&feedback_interval))
                    || (feedback_interval_mode == 2 && (1..=16).contains(&feedback_interval)))))
        || initial_position_ms < 0 {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "Invalid native USB playback parameters");
        return -1;
    }

    if data_format == 5 {
        if metadata_json.is_null() || descriptor_snapshot.is_null()
            || !(1..=u16::MAX as jint).contains(&actual_vendor_id)
            || !(1..=u16::MAX as jint).contains(&actual_product_id)
        {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "DoP requires an authorized descriptor-backed plan, descriptor snapshot, and connected VID/PID",
            );
            return -1;
        }
        let json = match java_text(env, &metadata_json) {
            Ok(value) => value,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
                return -1;
            }
        };
        let metadata: serde_json::Value = match serde_json::from_str(&json) {
            Ok(value) => value,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", format!("Invalid DoP plan JSON: {error}"));
                return -1;
            }
        };
        let descriptors = match jbytes_limited(env, &descriptor_snapshot, MAX_USB_DESCRIPTOR_SNAPSHOT_BYTES, "USB descriptor snapshot") {
            Ok(value) => value,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string());
                return -1;
            }
        };
        let plan = &metadata["plan"];
        let number = |key: &str| plan[key].as_i64();
        let plan_dsd_rate = number("dsd_rate").unwrap_or(0);
        let plan_channels = number("channels").unwrap_or(0);
        let plan_interface = number("interface_number").unwrap_or(-1);
        let plan_alternate = number("alternate_setting").unwrap_or(-1);
        let plan_endpoint = number("endpoint_address").unwrap_or(-1);
        let plan_packet = number("max_packet_size").unwrap_or(-1);
        let plan_interval = number("interval").unwrap_or(-1);
        let plan_feedback_endpoint = number("feedback_endpoint_address").unwrap_or(0);
        let plan_feedback_packet = number("feedback_max_packet_size").unwrap_or(0);
        let plan_feedback_interval = number("feedback_interval").unwrap_or(0);
        if metadata["ok"].as_bool() != Some(true)
            || metadata["dop_authorized"].as_bool() != Some(true)
            || plan["data_format"].as_str() != Some("pcm")
            || plan["protocol"].as_i64() != Some(0x20)
            || plan["bit_resolution"].as_i64() != Some(24)
            || plan_dsd_rate <= 0 || plan_dsd_rate % 16 != 0
            || plan_dsd_rate / 16 != i64::from(sample_rate)
            || plan_channels != i64::from(channels)
            || plan["sample_rate"].as_i64() != Some(i64::from(sample_rate))
            || plan["subslot_bytes"].as_i64() != Some(i64::from(subslot_bytes))
            || !(0..=255).contains(&plan_interface)
            || !(1..=255).contains(&plan_alternate)
            || plan_endpoint != i64::from(endpoint)
            || plan_packet != i64::from(raw_max_packet_size)
            || plan_interval != i64::from(interval)
            || plan_feedback_endpoint != i64::from(feedback_endpoint)
            || plan_feedback_packet != i64::from(feedback_max_packet_size)
            || plan_feedback_interval != i64::from(feedback_interval)
            || valid_bits != 24 || !matches!(subslot_bytes, 3 | 4)
        {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "DoP metadata does not match the requested PCM24 DSD/16 USB transfer tuple",
            );
            return -1;
        }
        let decoder_ref = match crate::streaming::decoder_ref(decoder) {
            Some(value) => value,
            None => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "Unknown DSD decoder for DoP transfer");
                return -1;
            }
        };
        let source_info = {
            let guard = decoder_ref.lock().unwrap_or_else(|error| error.into_inner());
            guard.dsd_source_info()
        };
        let matches_source = source_info.is_some_and(|(rate, source_channels, _)| {
            rate == plan_dsd_rate as u32 && source_channels == channels as usize
        });
        if !matches_source {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "DoP plan DSD rate/channel count does not match the opened source",
            );
            return -1;
        }
        let parsed = crate::usb_audio::parse_configuration_descriptors(&descriptors);
        let matched_format = parsed.formats.iter().find(|format| {
            format.interface_number == plan_interface as u8
                && format.alternate_setting == plan_alternate as u8
                && format.protocol == 0x20
                && format.endpoint_address == Some(endpoint as u8)
                && format.max_packet_size == Some(raw_max_packet_size as u16)
                && format.interval == Some(interval as u8)
                && format.channels == Some(channels as u8)
                && format.bit_resolution == Some(24)
                && format.subslot_bytes == Some(subslot_bytes as u8)
                && format.format_type == Some(1)
                && (format.data_format == Some(crate::usb_audio::UsbAudioDataFormat::Pcm)
                    || format.supported_data_formats.contains(&crate::usb_audio::UsbAudioDataFormat::Pcm))
                && format.feedback_endpoint_address.unwrap_or(0) == feedback_endpoint as u8
                && format.feedback_max_packet_size.unwrap_or(0) == feedback_max_packet_size as u16
                && format.feedback_interval.unwrap_or(0) == feedback_interval as u8
        });
        let Some(format) = matched_format else {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "DoP endpoint/alternate is not present in the supplied UAC2 descriptor snapshot",
            );
            return -1;
        };
        if crate::dsd_usb_transport::resolve_dop_usb(
            format, plan_dsd_rate as u32, sample_rate as u32, true,
        ).is_err() {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "DoP descriptor tuple failed native capability revalidation",
            );
            return -1;
        }
        let clock = match crate::usb_uac2::parse_playback_clock_info_for_interface(
            &descriptors, Some(format.interface_number),
        ) {
            Ok(value) if !value.clock_paths.is_empty() => value,
            _ => {
                let _ = crate::jni_helpers::throw_new(env, 
                    "java/lang/IllegalArgumentException",
                    "DoP UAC2 playback clock topology is missing or invalid",
                );
                return -1;
            }
        };
        let current_clock_paths = serde_json::to_value(&clock.clock_paths)
            .unwrap_or(serde_json::Value::Null);
        if plan["uac2_control_interface_number"].as_i64() != Some(i64::from(clock.control_interface_number))
            || plan["uac2_clock_source_entity_id"].as_i64() != Some(i64::from(clock.clock_source_entity_id))
            || plan["uac2_clock_controls"].as_i64() != Some(i64::from(clock.clock_controls))
            || plan["uac2_clock_paths"] != current_clock_paths
        {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "DoP clock topology metadata is stale or does not match the descriptor snapshot",
            );
            return -1;
        }
        let Some(open_session) = crate::usb_libusb::session_ref(session) else {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "Unknown USB session for DoP transfer");
            return -1;
        };
        if open_session.interface_number != plan_interface as u8 {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "Opened USB interface does not match the descriptor-backed DoP plan",
            );
            return -1;
        }
        let device = unsafe { libusb1_sys::libusb_get_device(open_session.handle) };
        let mut descriptor: libusb1_sys::libusb_device_descriptor = unsafe { std::mem::zeroed() };
        if device.is_null() || unsafe { libusb1_sys::libusb_get_device_descriptor(device, &mut descriptor) } != 0
            || descriptor.idVendor != actual_vendor_id as u16
            || descriptor.idProduct != actual_product_id as u16
            || plan["vendor_id"].as_i64() != Some(i64::from(actual_vendor_id))
            || plan["product_id"].as_i64() != Some(i64::from(actual_product_id))
        {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "Opened USB device VID/PID does not match the authorized DoP plan",
            );
            return -1;
        }
    } else if data_format != 5 && data_format != 6 && (!metadata_json.is_null() || !descriptor_snapshot.is_null()
        || actual_vendor_id != 0 || actual_product_id != 0)
    {
        let _ = crate::jni_helpers::throw_new(env, 
            "java/lang/IllegalArgumentException",
            "Descriptor-backed DSD metadata is only accepted for DoP and UAC2 Native DSD transports",
        );
        return -1;
    }

    let uac2_profile = if data_format == 6 {
        if metadata_json.is_null() || descriptor_snapshot.is_null()
            || !(1..=u16::MAX as jint).contains(&actual_vendor_id)
            || !(1..=u16::MAX as jint).contains(&actual_product_id)
        {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "UAC2 Native DSD requires schema v2 metadata, a descriptor snapshot, and the connected VID/PID",
            );
            return -1;
        }
        let json = match metadata_json.try_to_string(env) {
            Ok(value) => value.to_string(),
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string());
                return -1;
            }
        };
        let descriptors = match jbytes_limited(env, &descriptor_snapshot, MAX_USB_DESCRIPTOR_SNAPSHOT_BYTES, "USB descriptor snapshot") {
            Ok(value) => value,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string());
                return -1;
            }
        };
        let feedback_descriptor_matches = crate::usb_audio::parse_configuration_descriptors(&descriptors)
            .formats.iter().any(|format| {
                format.protocol == 0x20
                    && format.endpoint_address == Some(endpoint as u8)
                    && format.max_packet_size == Some(raw_max_packet_size as u16)
                    && format.interval == Some(interval as u8)
                    && format.feedback_endpoint_address.unwrap_or(0) == feedback_endpoint as u8
                    && format.feedback_max_packet_size.unwrap_or(0) == feedback_max_packet_size as u16
                    && format.feedback_interval.unwrap_or(0) == feedback_interval as u8
            });
        match crate::dsd_uac2_metadata::resolve_profile_for_transfer(
            &json, &descriptors, actual_vendor_id as u16, actual_product_id as u16,
        ) {
            Ok((profile, metadata))
                if feedback_descriptor_matches
                    && metadata.endpoint_address == endpoint as u8
                    && metadata.max_packet_size == raw_max_packet_size as u16
                    && metadata.interval == interval as u8
                    && metadata.transport_rate == sample_rate as u32
                    && metadata.channels == channels as u8
                    && metadata.bit_resolution == valid_bits as u8
                    && metadata.subslot_bytes == subslot_bytes as u8
                    && metadata.feedback_endpoint_address.unwrap_or(0) == feedback_endpoint as u8 =>
            {
                Some(profile)
            }
            Ok(_) => {
                let _ = crate::jni_helpers::throw_new(env, 
                    "java/lang/IllegalArgumentException",
                    "UAC2 schema v2 metadata does not match the requested endpoint, sample geometry, or negotiated clock",
                );
                return -1;
            }
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
                return -1;
            }
        }
    } else if data_format == 5 {
        None
    } else {
        if !metadata_json.is_null() || !descriptor_snapshot.is_null()
            || actual_vendor_id != 0 || actual_product_id != 0
        {
            let _ = crate::jni_helpers::throw_new(env, 
                "java/lang/IllegalArgumentException",
                "Descriptor-backed metadata is only accepted for DoP and profile-driven UAC2 Native DSD transports",
            );
            return -1;
        }
        None
    };

    match crate::usb_stream::start(crate::usb_stream::StreamStartRequest {
        session_handle: session,
        decoder_handle: decoder,
        format: crate::usb_stream::StreamFormatRequest {
            endpoint: endpoint as u8,
            raw_max_packet_size: raw_max_packet_size as u16,
            interval: interval as u8,
            sample_rate: sample_rate as u32,
            channels: channels as u8,
            valid_bits: valid_bits as u8,
            subslot_bytes: subslot_bytes as u8,
            data_format: data_format as u8,
            uac2_profile,
        },
        feedback: crate::usb_stream::FeedbackEndpointRequest {
            endpoint: feedback_endpoint as u8,
            max_packet_size: feedback_max_packet_size as u16,
            interval: feedback_interval as u8,
            interval_mode: feedback_interval_mode as u8,
        },
        initial_position_ms: initial_position_ms as u64,
    }) {
        Ok(()) => 0,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
            -1
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeSeekUsbPlayback(
    mut unowned_env: EnvUnowned<'_>, _class: JClass,
    session: jni::sys::jlong, decoder: jni::sys::jlong,
    position_ms: jni::sys::jlong,
) -> jni::sys::jlong {
    unowned_env.with_env(|env| -> jni::errors::Result<jni::sys::jlong> {
        Ok((|| -> jni::sys::jlong {
    if session <= 0 || decoder <= 0 || position_ms < 0 {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "Invalid USB seek parameters");
        return -1;
    }
    match crate::usb_stream::seek(session, decoder, position_ms as u64) {
        Ok(position) => position.min(i64::MAX as u64) as jni::sys::jlong,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
            -1
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativePauseUsbPlayback(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, session: jni::sys::jlong,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok(match crate::usb_stream::set_paused(session, true) {
            Ok(()) => 0,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                -1
            }
        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeResumeUsbPlayback(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, session: jni::sys::jlong,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok(match crate::usb_stream::set_paused(session, false) {
            Ok(()) => 0,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                -1
            }
        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeStopUsbPlayback(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, session: jni::sys::jlong,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok(match crate::usb_stream::stop_session(session) {
            Ok(()) => 0,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                -1
            }
        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetUsbPlaybackStatus(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, session: jni::sys::jlong,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok({
            let stream_status = crate::usb_stream::status(session);
    let payload = serde_json::json!({
        "status": stream_status.status,
        "error": stream_status.error,
        "positionFrames": stream_status.position_frames,
        "paused": stream_status.paused,
        "feedbackEndpointConfigured": stream_status.feedback_configured,
        "feedbackEstimatedRateHz": stream_status.feedback_rate_hz,
        "feedbackLastObservedRateHz": stream_status.feedback_last_rate_hz,
        "feedbackAgeMs": stream_status.feedback_age_ms,
        "feedbackSampleCount": stream_status.feedback_sample_count,
        "feedbackRejectedSamples": stream_status.feedback_rejected_samples,
        "feedbackStale": stream_status.feedback_stale
    }).to_string();
            write_text_to_java(env, &payload)
        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeParseUsbAudioDescriptors(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    descriptors: JByteArray,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let bytes = match jbytes(env, &descriptors) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            return std::ptr::null_mut();
        }
    };
    let parsed = crate::usb_audio::parse_configuration_descriptors(&bytes);
    match serde_json::to_string(&parsed) {
        Ok(json) => write_text_to_java(env, &json),
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string());
            std::ptr::null_mut()
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}


#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativePlanUsbAudioPlayback(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    descriptors: JByteArray,
    sample_rate: jint,
    channels: jint,
    bit_resolution: jint,
    data_format: jint,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let bytes = match jbytes(env, &descriptors) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            return std::ptr::null_mut();
        }
    };
    let result = if sample_rate <= 0 || channels <= 0 || channels > u8::MAX as jint
        || bit_resolution <= 0 || bit_resolution > u8::MAX as jint
        || !(1..=3).contains(&data_format)
    {
        serde_json::json!({"ok": false, "error": "Invalid PCM parameters"})
    } else {
        let requested_format = match data_format {
            1 => crate::usb_audio::UsbAudioDataFormat::Pcm,
            2 => crate::usb_audio::UsbAudioDataFormat::Pcm8,
            3 => crate::usb_audio::UsbAudioDataFormat::IeeeFloat,
            _ => unreachable!(),
        };
        match crate::usb_audio::plan_pcm_playback_with_format(
            &bytes, sample_rate as u32, channels as u8, bit_resolution as u8, requested_format
        ) {
            Ok(plan) => {
                let mut plan_value = match serde_json::to_value(&plan) {
                    Ok(value) => value,
                    Err(error) => return write_text_to_java(env, &serde_json::json!({
                        "ok": false, "error": format!("Unable to serialize USB playback plan: {error}")
                    }).to_string()),
                };
                if plan.requires_uac2_clock_negotiation {
                    match crate::usb_uac2::parse_playback_clock_info_for_interface(&bytes, Some(plan.interface_number)) {
                        Ok(clock) if clock.streaming_interface_number == plan.interface_number => {
                            plan_value["uac2_control_interface_number"] = serde_json::json!(clock.control_interface_number);
                            plan_value["uac2_clock_source_entity_id"] = serde_json::json!(clock.clock_source_entity_id);
                            plan_value["uac2_clock_controls"] = serde_json::json!(clock.clock_controls);
                            plan_value["uac2_clock_selector_entity_id"] = serde_json::json!(clock.clock_selector_entity_id);
                            plan_value["uac2_clock_selector_controls"] = serde_json::json!(clock.clock_selector_controls);
                            plan_value["uac2_selector_clock_sources"] = serde_json::json!(clock.selector_clock_sources);
                            plan_value["uac2_selector_source_controls"] = serde_json::json!(clock.selector_source_controls);
                            plan_value["uac2_clock_multiplier_entity_id"] = serde_json::json!(clock.clock_multiplier_entity_id);
                            plan_value["uac2_clock_multiplier_controls"] = serde_json::json!(clock.clock_multiplier_controls);
                            plan_value["uac2_clock_paths"] = serde_json::json!(clock.clock_paths);
                        }
                        Ok(_) => return write_text_to_java(env, &serde_json::json!({
                            "ok": false, "error": "Resolved UAC2 clock path does not belong to the selected playback interface"
                        }).to_string()),
                        Err(error) => return write_text_to_java(env, &serde_json::json!({
                            "ok": false, "error": error
                        }).to_string()),
                    }
                }
                serde_json::json!({"ok": true, "plan": plan_value})
            },
            Err(error) => serde_json::json!({"ok": false, "error": error}),
        }
    };
    match serde_json::to_string(&result) {
        Ok(json) => write_text_to_java(env, &json),
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string());
            std::ptr::null_mut()
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetDsdSourceInfo(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    handle: jni::sys::jlong,
) -> jni::sys::jlongArray {
    unowned_env.with_env(|env| -> jni::errors::Result<jni::sys::jlongArray> {
        Ok((|| -> jni::sys::jlongArray {
    let Some(decoder) = crate::streaming::decoder_ref(handle) else {
        return std::ptr::null_mut();
    };
    let info = {
        let guard = decoder.lock().unwrap_or_else(|error| error.into_inner());
        guard.dsd_source_info()
    };
    let Some((dsd_rate, channels, duration_ms)) = info else {
        return std::ptr::null_mut();
    };
    let values = [
        jni::sys::jlong::from(dsd_rate),
        jni::sys::jlong::try_from(channels).unwrap_or(-1),
        jni::sys::jlong::try_from(duration_ms).unwrap_or(jni::sys::jlong::MAX),
    ];
    match env.new_long_array(values.len()) {
        Ok(array) => {
            if let Err(error) = array.set_region(env, 0, &values) {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string());
                return std::ptr::null_mut();
            }
            array.into_raw()
        }
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string());
            std::ptr::null_mut()
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetDsdPcmOutputRate(
    _env: EnvUnowned<'_>,
    _class: JClass,
    handle: jni::sys::jlong,
    max_output_rate: jint,
    output_bits: jint,
) -> jint {
    if max_output_rate <= 0 || !(16..=32).contains(&output_bits) {
        return -1;
    }
    let Some(decoder) = crate::streaming::decoder_ref(handle) else {
        return -1;
    };
    let info = {
        let guard = decoder.lock().unwrap_or_else(|error| error.into_inner());
        guard.dsd_source_info()
    };
    let Some((dsd_rate, channels, _)) = info else {
        return -1;
    };
    match crate::dsd_engine::DsdPcmConverter::new(
        dsd_rate, channels, max_output_rate as u32, output_bits as u32, 0,
    ) {
        Ok(converter) => converter.output_rate().min(i32::MAX as u32) as jint,
        Err(_) => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativePlanUsbNativeDsd(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    descriptors: JByteArray,
    vendor_id: jint,
    product_id: jint,
    dsd_rate: jint,
    channels: jint,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let bytes = match jbytes(env, &descriptors) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            return std::ptr::null_mut();
        }
    };
    let result = if !(0..=u16::MAX as jint).contains(&vendor_id)
        || !(0..=u16::MAX as jint).contains(&product_id)
        || dsd_rate <= 0 || !(1..=8).contains(&channels)
    {
        serde_json::json!({"ok": false, "error": "Invalid USB VID/PID, Native DSD source rate, or channel count"})
    } else {
        match crate::usb_audio::plan_uac3_native_dsd(&bytes, dsd_rate as u32, channels as u8) {
            Ok(plan) => {
                match crate::usb_uac2::parse_playback_clock_info_for_interface(
                    &bytes, Some(plan.interface_number),
                ) {
                    Err(error) => serde_json::json!({
                        "ok": false,
                        "error": format!("UAC3 Native DSD clock topology could not be resolved: {error}")
                    }),
                    Ok(clock) if clock.streaming_interface_number != plan.interface_number
                        || clock.clock_paths.is_empty()
                        || clock.clock_source_entity_id == 0
                        || (clock.clock_controls & 0x03) != 0x03
                        || clock.clock_paths.iter().any(|path| (path.source_controls & 0x03) != 0x03) =>
                    {
                        serde_json::json!({
                            "ok": false,
                            "error": "UAC3 Native DSD requires a complete playback Clock Source path with readable and writable frequency controls"
                        })
                    }
                    Ok(clock) => {
                        let mut value = match serde_json::to_value(&plan) {
                            Ok(value) => value,
                            Err(error) => return write_text_to_java(env, &serde_json::json!({
                                "ok": false, "error": format!("Unable to serialize Native DSD plan: {error}")
                            }).to_string()),
                        };
                        value["data_format"] = serde_json::json!("native_dsd");
                        value["uac2_control_interface_number"] = serde_json::json!(clock.control_interface_number);
                        value["uac2_clock_source_entity_id"] = serde_json::json!(clock.clock_source_entity_id);
                        value["uac2_clock_controls"] = serde_json::json!(clock.clock_controls);
                        value["uac2_clock_selector_entity_id"] = serde_json::json!(clock.clock_selector_entity_id);
                        value["uac2_clock_selector_controls"] = serde_json::json!(clock.clock_selector_controls);
                        value["uac2_selector_clock_sources"] = serde_json::json!(clock.selector_clock_sources);
                        value["uac2_selector_source_controls"] = serde_json::json!(clock.selector_source_controls);
                        value["uac2_clock_multiplier_entity_id"] = serde_json::json!(clock.clock_multiplier_entity_id);
                        value["uac2_clock_multiplier_controls"] = serde_json::json!(clock.clock_multiplier_controls);
                        value["uac2_clock_paths"] = serde_json::json!(clock.clock_paths);
                        value["uac2_terminal_link"] = serde_json::json!(clock.terminal_link);
                        serde_json::json!({
                            "ok": true, "plan": value,
                            "output_sample_rate": plan.sample_rate,
                            "output_valid_bits": 64, "output_subslot_bytes": 8,
                            "output_data_format": "native_dsd",
                            "requires_uac2_clock_negotiation": true,
                            "requires_uac1_sample_rate_control": false,
                            "rate_authority": "uac3_clock_source",
                            "requires_resampling": false,
                            "requires_bit_depth_conversion": false,
                            "requires_sample_format_conversion": false,
                            "bit_perfect_candidate": true,
                            "bit_perfect": "candidate",
                            "bit_perfect_reason": "Native UAC3 DSD with validated 64-bit transport slots"
                        })
                    }
                }
            }
            Err(uac3_error) => {
                let parsed = crate::usb_audio::parse_configuration_descriptors(&bytes);
                match crate::dsd_uac2_profiles::resolve_device_profile(
                    vendor_id as u16, product_id as u16, &parsed.formats,
                    dsd_rate as u32, channels as u8,
                ) {
                    Err(profile_error) => serde_json::json!({
                        "ok": false,
                        "error": format!("{uac3_error}; UAC2 profile resolution: {profile_error}")
                    }),
                    Ok(profile_plan) => {
                        let candidate = (|| -> Result<serde_json::Value, String> {
                            let format = parsed.formats.iter().find(|format| {
                                format.interface_number == profile_plan.profile.interface_number
                                    && format.alternate_setting == profile_plan.profile.alternate_setting
                            }).ok_or_else(|| {
                                "Resolved UAC2 profile alternate is absent from parsed descriptors".to_string()
                            })?;
                            let clock = crate::usb_uac2::parse_playback_clock_info_for_interface(
                                &bytes, Some(profile_plan.profile.interface_number),
                            )?;
                            let metadata_json = crate::dsd_uac2_metadata::candidate_json(
                                &profile_plan, format, &clock,
                            )?;
                            crate::dsd_uac2_metadata::validate_json_against_descriptors(
                                &metadata_json, &bytes, vendor_id as u16, product_id as u16,
                            )?;
                            let metadata_value: serde_json::Value = serde_json::from_str(&metadata_json)
                                .map_err(|error| format!("Unable to decode UAC2 schema v2 candidate: {error}"))?;
                            let plan_value = serde_json::json!({
                                "interface_number": profile_plan.profile.interface_number,
                                "alternate_setting": profile_plan.profile.alternate_setting,
                                "endpoint_address": profile_plan.endpoint_address,
                                "max_packet_size": format.max_packet_size.unwrap_or(0),
                                "interval": format.interval.unwrap_or(0),
                                "synchronization_type": format.synchronization_type.unwrap_or(0),
                                "sample_rate": profile_plan.transport_rate,
                                "channels": profile_plan.profile.channels,
                                "subslot_bytes": profile_plan.profile.subslot_bytes,
                                "bit_resolution": profile_plan.profile.bit_resolution,
                                "data_format": "native_dsd",
                                "feedback_endpoint_address": format.feedback_endpoint_address.unwrap_or(0),
                                "feedback_max_packet_size": format.feedback_max_packet_size.unwrap_or(0),
                                "feedback_interval": format.feedback_interval.unwrap_or(0),
                                "ss_max_burst": format.ss_max_burst,
                                "ss_mult": format.ss_mult,
                                "requires_uac2_clock_negotiation": true,
                                "requires_uac1_sample_rate_control": false,
                                "uac2_control_interface_number": clock.control_interface_number,
                                "uac2_clock_source_entity_id": clock.clock_source_entity_id,
                                "uac2_clock_controls": clock.clock_controls,
                                "uac2_clock_selector_entity_id": clock.clock_selector_entity_id,
                                "uac2_clock_selector_controls": clock.clock_selector_controls,
                                "uac2_selector_clock_sources": clock.selector_clock_sources,
                                "uac2_selector_source_controls": clock.selector_source_controls,
                                "uac2_clock_multiplier_entity_id": clock.clock_multiplier_entity_id,
                                "uac2_clock_multiplier_controls": clock.clock_multiplier_controls,
                                "uac2_clock_paths": clock.clock_paths,
                                "uac2_terminal_link": clock.terminal_link,
                                "uac2_native_dsd_metadata": metadata_value
                            });
                            Ok(serde_json::json!({
                                "ok": true,
                                "plan": plan_value.clone(),
                                "uac2_native_dsd_metadata": plan_value["uac2_native_dsd_metadata"].clone(),
                                "output_sample_rate": profile_plan.transport_rate,
                                "output_valid_bits": profile_plan.profile.bit_resolution,
                                "output_subslot_bytes": profile_plan.profile.subslot_bytes,
                                "output_data_format": "native_dsd",
                                "requires_uac2_clock_negotiation": true,
                                "requires_uac1_sample_rate_control": false,
                                "rate_authority": "uac2_clock_source_get_range_pending",
                                "requires_resampling": false,
                                "requires_bit_depth_conversion": false,
                                "requires_sample_format_conversion": false,
                                "bit_perfect_candidate": true,
                                "bit_perfect": "candidate",
                                "bit_perfect_reason": "Exact UAC2 Native DSD profile, descriptor tuple, packing and bit order validated"
                            }))
                        })();
                        match candidate {
                            Ok(value) => value,
                            Err(error) => serde_json::json!({
                                "ok": false,
                                "error": format!("UAC2 profile candidate validation failed: {error}")
                            })
                        }
                    }
                }
            }
        }
    };
    write_text_to_java(env, &result.to_string())

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativePlanUsbDop(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    descriptors: JByteArray,
    vendor_id: jint,
    product_id: jint,
    dsd_rate: jint,
    channels: jint,
    dop_authorized: jni::sys::jboolean,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let bytes = match jbytes(env, &descriptors) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            return std::ptr::null_mut();
        }
    };
    let result = if !(1..=u16::MAX as jint).contains(&vendor_id)
        || !(1..=u16::MAX as jint).contains(&product_id)
        || !matches!(dsd_rate, 2_822_400 | 5_644_800)
        || !(1..=8).contains(&channels)
        || !dop_authorized
    {
        serde_json::json!({
            "ok": false,
            "error": "DoP requires a selected output policy, a supported DSD64/128 rate, valid VID/PID, and 1..=8 channels"
        })
    } else {
        let parsed = crate::usb_audio::parse_configuration_descriptors(&bytes);
        let carrier_rate = (dsd_rate as u32) / 16;
        let candidates: Vec<_> = parsed.formats.iter().filter_map(|format| {
            if format.protocol != 0x20 {
                return None;
            }
            crate::dsd_usb_transport::resolve_dop_usb(
                format, dsd_rate as u32, carrier_rate, true,
            ).ok().filter(|plan| plan.channels == channels as usize)
                .map(|plan| (format, plan))
        }).collect();
        match candidates.as_slice() {
            [] => serde_json::json!({
                "ok": false,
                "error": format!(
                    "No UAC2 Type I PCM24 alternate matches DoP carrier {carrier_rate} Hz, {channels} channel(s), and explicit feedback requirements"
                )
            }),
            [(format, plan)] if plan.channels == channels as usize => {
                match crate::usb_uac2::parse_playback_clock_info_for_interface(
                    &bytes, Some(format.interface_number),
                ) {
                    Err(error) => serde_json::json!({
                        "ok": false,
                        "error": format!("DoP UAC2 clock topology could not be resolved: {error}")
                    }),
                    Ok(clock) if clock.streaming_interface_number != format.interface_number
                        || clock.clock_paths.is_empty()
                        || clock.clock_source_entity_id == 0
                        || !clock.clock_paths.iter().any(|path| path.source_controls & 0x03 != 0) =>
                    {
                        serde_json::json!({
                            "ok": false,
                            "error": "DoP requires a complete UAC2 playback Clock Source path with readable frequency control"
                        })
                    }
                    Ok(clock) => serde_json::json!({
                        "ok": true,
                        "dop_authorized": true,
                        "plan": {
                            "interface_number": plan.interface_number,
                            "alternate_setting": plan.alternate_setting,
                            "endpoint_address": plan.endpoint_address,
                            "max_packet_size": format.max_packet_size.unwrap_or(0),
                            "interval": format.interval.unwrap_or(0),
                            "synchronization_type": format.synchronization_type.unwrap_or(0),
                            "protocol": format.protocol,
                            "sample_rate": plan.carrier_rate,
                            "dsd_rate": plan.dsd_rate,
                            "channels": plan.channels,
                            "subslot_bytes": plan.subslot_bytes,
                            "bit_resolution": 24,
                            "data_format": "pcm",
                            "requires_uac2_clock_negotiation": true,
                            "requires_uac1_sample_rate_control": false,
                            "uac2_control_interface_number": clock.control_interface_number,
                            "uac2_clock_source_entity_id": clock.clock_source_entity_id,
                            "uac2_clock_controls": clock.clock_controls,
                            "uac2_clock_selector_entity_id": clock.clock_selector_entity_id,
                            "uac2_clock_selector_controls": clock.clock_selector_controls,
                            "uac2_selector_clock_sources": clock.selector_clock_sources,
                            "uac2_selector_source_controls": clock.selector_source_controls,
                            "uac2_clock_multiplier_entity_id": clock.clock_multiplier_entity_id,
                            "uac2_clock_multiplier_controls": clock.clock_multiplier_controls,
                            "uac2_clock_paths": clock.clock_paths,
                            "uac2_terminal_link": clock.terminal_link,
                            "feedback_endpoint_address": format.feedback_endpoint_address.unwrap_or(0),
                            "feedback_max_packet_size": format.feedback_max_packet_size.unwrap_or(0),
                            "feedback_interval": format.feedback_interval.unwrap_or(0),
                            "ss_max_burst": format.ss_max_burst,
                            "ss_mult": format.ss_mult,
                            "vendor_id": vendor_id,
                            "product_id": product_id
                        },
                        "uac2_clock_info": clock,
                        "output_sample_rate": plan.carrier_rate,
                        "output_channels": plan.channels,
                        "output_valid_bits": 24,
                        "output_subslot_bytes": plan.subslot_bytes,
                        "output_data_format": "dop",
                        "requires_uac2_clock_negotiation": true,
                        "requires_uac1_sample_rate_control": false,
                        "requires_resampling": false,
                        "requires_bit_depth_conversion": false,
                        "requires_sample_format_conversion": false,
                        "bit_perfect_candidate": true,
                        "bit_perfect": "candidate",
                        "bit_perfect_reason": "DSD payload is framed as DoP over the exact descriptor-backed PCM24 alternate"
                    }),
                }
            }
            [(_, plan)] => serde_json::json!({
                "ok": false,
                "error": format!(
                    "DoP alternate channel count {} does not match DSD source channel count {channels}",
                    plan.channels
                )
            }),
            _ => serde_json::json!({
                "ok": false,
                "error": "Multiple descriptor-backed DoP alternates match; refusing ambiguous interface selection"
            }),
        }
    };
    write_text_to_java(env, &result.to_string())

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativePlanUsbOutputCompatibility(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    descriptors: JByteArray,
    sample_rate: jint,
    channels: jint,
    valid_bits: jint,
    source_data_format: jint,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let bytes = match jbytes(env, &descriptors) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            return std::ptr::null_mut();
        }
    };
    let result = if sample_rate <= 0 || !(1..=8).contains(&channels)
        || !(1..=32).contains(&valid_bits) || !(1..=3).contains(&source_data_format)
    {
        serde_json::json!({"ok": false, "error": "Invalid source PCM parameters"})
    } else {
        let source_format = match crate::output_compatibility::SourceSampleFormat::from_uac_code(source_data_format as u8) {
            Ok(value) => value,
            Err(error) => return write_text_to_java(env, &serde_json::json!({"ok": false, "error": error}).to_string()),
        };
        let source = crate::output_compatibility::SourcePcm {
            sample_rate: sample_rate as u32,
            channels: channels as u8,
            valid_bits: valid_bits as u8,
            sample_format: source_format,
        };
        let plan = crate::output_compatibility::plan_usb_output_compatibility(&bytes, source);
        match serde_json::to_value(plan) {
            Ok(value) => value,
            Err(error) => serde_json::json!({"ok": false, "error": format!("Unable to serialize output compatibility plan: {error}")}),
        }
    };
    write_text_to_java(env, &result.to_string())

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}


#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativePlanUsbOutputCompatibilityAtRate(
    mut unowned_env: EnvUnowned<'_>,
    _class: JClass,
    descriptors: JByteArray,
    sample_rate: jint,
    channels: jint,
    valid_bits: jint,
    source_data_format: jint,
    forced_output_rate: jint,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let bytes = match jbytes(env, &descriptors) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            return std::ptr::null_mut();
        }
    };
    let result = if sample_rate <= 0 || !(1..=8).contains(&channels)
        || !(1..=32).contains(&valid_bits) || !(1..=3).contains(&source_data_format) || forced_output_rate < 0
    {
        serde_json::json!({"ok": false, "error": "Invalid source PCM parameters"})
    } else {
        let source_format = match crate::output_compatibility::SourceSampleFormat::from_uac_code(source_data_format as u8) {
            Ok(value) => value,
            Err(error) => return write_text_to_java(env, &serde_json::json!({"ok": false, "error": error}).to_string()),
        };
        let source = crate::output_compatibility::SourcePcm {
            sample_rate: sample_rate as u32,
            channels: channels as u8,
            valid_bits: valid_bits as u8,
            sample_format: source_format,
        };
        let forced_rate = if forced_output_rate > 0 { Some(forced_output_rate as u32) } else { None };
        let plan = crate::output_compatibility::plan_usb_output_compatibility_at_rate(&bytes, source, forced_rate);
        match serde_json::to_value(plan) {
            Ok(value) => value,
            Err(error) => serde_json::json!({"ok": false, "error": format!("Unable to serialize output compatibility plan: {error}")}),
        }
    };
    write_text_to_java(env, &result.to_string())

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{Picture, PictureType};
use lofty::tag::{ItemKey, Tag, TagExt, TagType};
use std::fs;
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TAG_TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn temporary_audio_path(temp_dir: &str, extension: &str) -> PathBuf {
    let safe_extension = extension.trim_start_matches('.').chars()
        .filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
    let id = TAG_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    PathBuf::from(temp_dir).join(format!("flowery-tag-{}-{}.{}", std::process::id(), id, safe_extension))
}

const MAX_ARTWORK_BYTES: usize = 25 * 1024 * 1024;
const MAX_USB_DESCRIPTOR_SNAPSHOT_BYTES: usize = 1024 * 1024;

fn checked_jbyte_array_len(len: usize, max_len: usize, label: &str) -> Result<usize, String> {
    if len > max_len {
        return Err(format!("{label} exceeds the {} MiB limit", max_len / (1024 * 1024)));
    }
    Ok(len)
}

fn jbytes(env: &mut Env<'_>, input: &JByteArray) -> Result<Vec<u8>, String> {
    jbytes_limited(
        env,
        input,
        MAX_USB_DESCRIPTOR_SNAPSHOT_BYTES,
        "USB descriptor snapshot",
    )
}

fn jbytes_limited(
    env: &mut Env<'_>,
    input: &JByteArray,
    max_len: usize,
    label: &str,
) -> Result<Vec<u8>, String> {
    let len = input.len(env).map_err(|e| e.to_string())?;
    let len = checked_jbyte_array_len(len, max_len, label)?;
    let mut signed = vec![0_i8; len];
    input.get_region(env, 0, &mut signed).map_err(|e| e.to_string())?;
    Ok(signed.into_iter().map(|v| v as u8).collect())
}

fn java_text(env: &mut Env<'_>, value: &JString) -> Result<String, String> {
    value.try_to_string(env).map(|s| s.to_string()).map_err(|e| e.to_string())
}

fn write_text_to_java(env: &mut Env<'_>, value: &str) -> jstring {
    match env.new_string(value) {
        Ok(output) => output.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn read_ape_front_cover(path: &std::path::Path) -> Option<Picture> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    if file_len < 32 {
        return None;
    }

    // APEv2 normally ends immediately before an optional ID3v1/Lyrics3 trailer.
    // Search a bounded tail window rather than loading a potentially large audio
    // file solely to find the footer.
    const SEARCH_WINDOW: u64 = 16 * 1024 * 1024;
    let window_start = file_len.saturating_sub(SEARCH_WINDOW);
    let window_len = usize::try_from(file_len - window_start).ok()?;
    file.seek(SeekFrom::Start(window_start)).ok()?;
    let mut tail = vec![0; window_len];
    file.read_exact(&mut tail).ok()?;
    if tail.len() < 32 {
        return None;
    }

    for footer_offset in (0..=tail.len() - 32).rev() {
        if tail.get(footer_offset..footer_offset + 8)? != b"APETAGEX" {
            continue;
        }

        let footer = &tail[footer_offset..footer_offset + 32];
        let version = u32::from_le_bytes(footer[8..12].try_into().ok()?);
        let tag_size = u32::from_le_bytes(footer[12..16].try_into().ok()?) as usize;
        let item_count = u32::from_le_bytes(footer[16..20].try_into().ok()?) as usize;
        let footer_flags = u32::from_le_bytes(footer[20..24].try_into().ok()?);

        const CONTAINS_FOOTER: u32 = 1 << 30;
        if !matches!(version, 1000 | 2000)
            || footer_flags & CONTAINS_FOOTER == 0
            || tag_size < 32
            || item_count > 1_000_000
        {
            continue;
        }

        let tag_end = footer_offset.checked_add(32)?;
        let Some(mut cursor) = tag_end.checked_sub(tag_size) else {
            continue;
        };
        if cursor > footer_offset {
            continue;
        }

        for _ in 0..item_count {
            let Some(value_size_bytes) = tail.get(cursor..cursor + 4) else {
                break;
            };
            let value_size =
                u32::from_le_bytes(value_size_bytes.try_into().ok()?) as usize;
            cursor += 4;

            let Some(item_flags_bytes) = tail.get(cursor..cursor + 4) else {
                break;
            };
            let item_flags = u32::from_le_bytes(item_flags_bytes.try_into().ok()?);
            cursor += 4;

            let key_end = tail.get(cursor..footer_offset)?
                .iter()
                .position(|byte| *byte == 0)
                .map(|offset| cursor + offset)?;
            let key = std::str::from_utf8(tail.get(cursor..key_end)?).ok()?;
            cursor = key_end + 1;

            let value_end = cursor.checked_add(value_size)?;
            let value = tail.get(cursor..value_end)?;
            cursor = value_end;

            // APE item value type 1 is binary. Only the front-cover key is
            // surfaced as the selected album artwork in Flowery.
            if key.eq_ignore_ascii_case("Cover Art (Front)")
                && ((item_flags >> 1) & 0b11) == 1
            {
                if let Ok(picture) = Picture::from_ape_bytes(key, value) {
                    if picture.pic_type() == PictureType::CoverFront {
                        return Some(picture);
                    }
                }
            }
        }
    }

    None
}

fn encode_artwork_base64(data: &[u8], max_len: usize) -> Option<String> {
    (data.len() <= max_len)
        .then(|| base64::engine::general_purpose::STANDARD.encode(data))
}

fn tag_json(path: &std::path::Path) -> Result<String, String> {
    let tagged = lofty::read_from_path(path).map_err(|e| format!("Lofty could not read this file: {e}"))?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let value = if let Some(tag) = tag {
        // Lofty's generic Tag view does not expose APEv2 cover items through
        // Tag::pictures(); APE stores them as binary "Cover Art (...)" items.
        let ape_picture = if tag.tag_type() == TagType::Ape {
            read_ape_front_cover(path)
        } else {
            None
        };
        let picture = ape_picture.as_ref().or_else(|| {
            tag.pictures().iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first())
        });
        serde_json::json!({
            "title": tag.get_string(ItemKey::TrackTitle).unwrap_or_default(),
            "artist": tag.get_string(ItemKey::TrackArtist).unwrap_or_default(),
            "album": tag.get_string(ItemKey::AlbumTitle).unwrap_or_default(),
            "albumArtist": tag.get_string(ItemKey::AlbumArtist).unwrap_or_default(),
            "genre": tag.get_string(ItemKey::Genre).unwrap_or_default(),
            "year": tag.get_string(ItemKey::RecordingDate).or_else(|| tag.get_string(ItemKey::Year)).unwrap_or_default(),
            "track": tag.get_string(ItemKey::TrackNumber).unwrap_or_default(),
            "disc": tag.get_string(ItemKey::DiscNumber).unwrap_or_default(),
            "comment": tag.get_string(ItemKey::Comment).unwrap_or_default(),
            "composer": tag.get_string(ItemKey::Composer).unwrap_or_default(),
            "lyrics": tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics)).unwrap_or_default(),
            "replayGainTrackGain": tag.get_string(ItemKey::ReplayGainTrackGain).unwrap_or_default(),
            "replayGainTrackPeak": tag.get_string(ItemKey::ReplayGainTrackPeak).unwrap_or_default(),
            "replayGainAlbumGain": tag.get_string(ItemKey::ReplayGainAlbumGain).unwrap_or_default(),
            "replayGainAlbumPeak": tag.get_string(ItemKey::ReplayGainAlbumPeak).unwrap_or_default(),
            "pictureMime": picture.and_then(|p| p.mime_type()).map(|mime| format!("{mime:?}")).unwrap_or_default(),
            "pictureBase64": picture.and_then(|p| encode_artwork_base64(p.data(), MAX_ARTWORK_BYTES)).unwrap_or_default(),
            "tagType": format!("{:?}", tag.tag_type()),
            "fileType": format!("{:?}", tagged.file_type()),
            "sampleRate": tagged.properties().sample_rate(),
            "bitDepth": tagged.properties().bit_depth(),
            "channels": tagged.properties().channels(),
            "bitrateKbps": tagged.properties().overall_bitrate(),
            "durationMs": tagged.properties().duration().as_millis(),
            "writable": tagged.tag_support(tagged.primary_tag_type()).is_writable(),
        })
    } else {
        serde_json::json!({
            "title": "", "artist": "", "album": "", "albumArtist": "", "genre": "",
            "year": "", "track": "", "disc": "", "comment": "", "composer": "",
            "lyrics": "", "pictureMime": "", "pictureBase64": "",
            "replayGainTrackGain": "", "replayGainTrackPeak": "",
            "replayGainAlbumGain": "", "replayGainAlbumPeak": "",
            "tagType": "None", "fileType": format!("{:?}", tagged.file_type()),
            "sampleRate": tagged.properties().sample_rate(), "bitDepth": tagged.properties().bit_depth(),
            "channels": tagged.properties().channels(), "bitrateKbps": tagged.properties().overall_bitrate(),
            "durationMs": tagged.properties().duration().as_millis(), "writable": tagged.tag_support(tagged.primary_tag_type()).is_writable()
        })
    };
    serde_json::to_string(&value).map_err(|e| e.to_string())
}


fn replace_album_artwork(tag: &mut Tag, artwork: &[u8]) -> Result<(), String> {
    tag.remove_picture_type(PictureType::CoverFront);
    // MP4 stores cover art as PictureType::Other; replace that generic cover too.
    tag.remove_picture_type(PictureType::Other);
    if !artwork.is_empty() {
        let mut cursor = std::io::Cursor::new(artwork);
        let mut picture = Picture::from_reader(&mut cursor)
            .map_err(|error| format!("Unsupported or invalid album artwork image: {error}"))?;
        picture.set_pic_type(PictureType::CoverFront);
        tag.push_picture(picture);
    }
    Ok(())
}

fn write_tags_to_path(path: &std::path::Path, values: Vec<String>, artwork: Vec<u8>) -> Result<(), String> {
    let mut tagged = lofty::read_from_path(path)
        .map_err(|e| format!("This format cannot be edited by Lofty: {e}"))?;
    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag_mut().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    if !tagged.tag_support(tag_type).is_writable() {
        return Err("Lofty can read this tag format but cannot write it. The original file was not changed.".to_string());
    }
    let tag = tagged.primary_tag_mut().ok_or("The format does not support a writable primary tag")?;
    let mut values = values.into_iter();
    set_tag_text(tag, ItemKey::TrackTitle, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::TrackArtist, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::AlbumTitle, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::AlbumArtist, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::Genre, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::RecordingDate, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::TrackNumber, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::DiscNumber, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::Comment, values.next().unwrap_or_default());
    set_tag_text(tag, ItemKey::Composer, values.next().unwrap_or_default());
    let lyric_key = if tag.tag_type() == lofty::tag::TagType::Id3v2 { ItemKey::UnsyncLyrics } else { ItemKey::Lyrics };
    set_tag_text(tag, lyric_key, values.next().unwrap_or_default());
    replace_album_artwork(tag, &artwork)?;
    // Lofty 0.26.0's generic Tag writer omits Tag::pictures() for APEv2.
    // Convert through ApeTag directly so Cover Art items are merged into the
    // binary APE item list instead of silently dropping the artwork.
    let ape_tag = if tag_type == TagType::Ape {
        Some(tag.clone())
    } else {
        None
    };
    let write_options = WriteOptions::default().implicit_truncation(false);
    if let Some(tag) = ape_tag {
        let concrete: lofty::ape::ApeTag = tag.into();
        concrete.save_to_path(path, write_options)
            .map_err(|e| format!("Lofty could not write APEv2 tags without truncation: {e}"))?;
    } else {
        // The generic path API requires an already-open read/write handle;
        // File::create() truncates the source before opening it write-only.
        tagged.save_to_path(path, write_options)
            .map_err(|e| format!("Lofty could not write tags without truncation: {e}"))?;
    }

    Ok(())
}

fn copy_descriptor_to_temp(fd: i32, extension: &str, temp_dir: &str) -> Result<PathBuf, String> {
    if fd < 0 { return Err("Invalid audio document descriptor".to_string()); }
    let duplicate = unsafe { libc::dup(fd) };
    if duplicate < 0 { return Err(format!("Unable to duplicate audio descriptor: {}", std::io::Error::last_os_error())); }

    // dup() shares the open-file-description offset with the caller. Read the
    // complete document from byte zero, then restore the caller's prior offset.
    let current_offset = unsafe { libc::lseek(duplicate, 0, libc::SEEK_CUR) };
    let restore_offset = if current_offset >= 0 {
        if unsafe { libc::lseek(duplicate, 0, libc::SEEK_SET) } < 0 {
            let error = std::io::Error::last_os_error();
            unsafe { libc::close(duplicate); }
            return Err(format!("Unable to rewind audio document descriptor: {error}"));
        }
        Some(current_offset)
    } else {
        let error = std::io::Error::last_os_error();
        // Some SAF providers expose a pipe rather than a seekable file. Keep
        // their previous streaming behavior; only regular/seekable descriptors
        // can be rewound and have their caller offset restored.
        if error.raw_os_error() == Some(libc::ESPIPE) {
            None
        } else {
            unsafe { libc::close(duplicate); }
            return Err(format!("Unable to inspect audio document descriptor offset: {error}"));
        }
    };

    let mut source = unsafe { std::fs::File::from_raw_fd(duplicate) };
    let path = temporary_audio_path(temp_dir, extension);
    let copy_result = (|| -> Result<(), String> {
        let mut destination = fs::File::create(&path)
            .map_err(|e| format!("Unable to stage audio file: {e}"))?;
        std::io::copy(&mut source, &mut destination)
            .map_err(|e| format!("Unable to copy audio document: {e}"))?;
        destination.sync_all()
            .map_err(|e| format!("Unable to flush staged audio file: {e}"))?;
        Ok(())
    })();

    if let Some(offset) = restore_offset {
        if unsafe { libc::lseek(duplicate, offset, libc::SEEK_SET) } < 0 {
            let error = std::io::Error::last_os_error();
            let _ = fs::remove_file(&path);
            return Err(format!("Unable to restore audio document descriptor offset: {error}"));
        }
    }
    if let Err(error) = copy_result {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

fn set_tag_text(tag: &mut Tag, key: ItemKey, value: String) {
    if value.trim().is_empty() { tag.remove_key(key); } else { tag.insert_text(key, value); }
}


fn embedded_lyrics(path: &std::path::Path) -> Result<String, String> {
    let tagged = lofty::read_from_path(path)
        .map_err(|e| format!("Lofty could not read this file: {e}"))?;
    let lyrics = tagged.primary_tag().or_else(|| tagged.first_tag())
        .and_then(|tag| tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics)))
        .unwrap_or_default();
    if lyrics.len() > 2 * 1024 * 1024 {
        return Err("Embedded lyrics exceed the 2 MiB index limit".to_string());
    }
    Ok(lyrics.to_owned())
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeReadEmbeddedLyricsFromFd(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, file_descriptor: jint, extension: JString, temp_dir: JString,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let ext = match java_text(env, &extension) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let temp_dir = match java_text(env, &temp_dir) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let path = match copy_descriptor_to_temp(file_descriptor, &ext, &temp_dir) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let result = embedded_lyrics(&path);
    let _ = fs::remove_file(&path);
    match result {
        Ok(value) => write_text_to_java(env, &value),
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); std::ptr::null_mut() }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeReadTagsFromFd(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, file_descriptor: jint, extension: JString, temp_dir: JString,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let ext = match java_text(env, &extension) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let temp_dir = match java_text(env, &temp_dir) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let path = match copy_descriptor_to_temp(file_descriptor, &ext, &temp_dir) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let result = tag_json(&path);
    let _ = fs::remove_file(&path);
    match result {
        Ok(value) => write_text_to_java(env, &value),
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); std::ptr::null_mut() }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeWriteTagsFromFd(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, file_descriptor: jint, extension: JString, temp_dir: JString,
    title: JString, artist: JString, album: JString, album_artist: JString, genre: JString,
    year: JString, track: JString, disc: JString, comment: JString, composer: JString, lyrics: JString,
    artwork: JByteArray,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok((|| -> jstring {
    let inputs = [&extension, &temp_dir, &title, &artist, &album, &album_artist, &genre,
        &year, &track, &disc, &comment, &composer, &lyrics];
    let mut values = Vec::with_capacity(inputs.len());
    for input in inputs {
        match java_text(env, input) {
            Ok(value) => values.push(value),
            Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
        }
    }
    let artwork = match jbytes_limited(env, &artwork, MAX_ARTWORK_BYTES, "Album artwork") {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    let ext = values.remove(0);
    let temp_dir = values.remove(0);
    let path = match copy_descriptor_to_temp(file_descriptor, &ext, &temp_dir) {
        Ok(value) => value,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error); return std::ptr::null_mut(); }
    };
    match write_tags_to_path(&path, values, artwork) {
        Ok(()) => write_text_to_java(env, &path.display().to_string()),
        Err(error) => {
            let _ = fs::remove_file(&path);
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error);
            std::ptr::null_mut()
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}


#[cfg(test)]
mod jni_byte_array_limit_tests {
    use super::*;

    #[test]
    fn byte_array_limit_accepts_empty_and_exact_boundary() {
        const LIMIT: usize = 25 * 1024 * 1024;
        assert_eq!(checked_jbyte_array_len(0, LIMIT, "Album artwork"), Ok(0));
        assert_eq!(checked_jbyte_array_len(LIMIT, LIMIT, "Album artwork"), Ok(LIMIT));
    }

    #[test]
    fn byte_array_limit_rejects_oversized_input_before_copy() {
        const LIMIT: usize = 25 * 1024 * 1024;
        let error = checked_jbyte_array_len(LIMIT + 1, LIMIT, "Album artwork").unwrap_err();
        assert!(error.contains("25 MiB"));
    }

    #[test]
    fn artwork_base64_encoding_is_bounded() {
        assert_eq!(encode_artwork_base64(&[1, 2, 3], 3).as_deref(), Some("AQID"));
        assert_eq!(encode_artwork_base64(&[1, 2, 3, 4], 3), None);
    }

    #[test]
    fn descriptor_snapshot_limit_is_one_mib() {
        const LIMIT: usize = 1024 * 1024;
        assert_eq!(checked_jbyte_array_len(LIMIT, LIMIT, "USB descriptor snapshot"), Ok(LIMIT));
        assert!(checked_jbyte_array_len(LIMIT + 1, LIMIT, "USB descriptor snapshot")
            .unwrap_err().contains("1 MiB"));
    }
}

#[cfg(test)]
mod artwork_tag_tests {
    use super::*;

    fn picture(kind: PictureType, marker: u8) -> Picture {
        Picture::unchecked(vec![marker])
            .pic_type(kind)
            .mime_type(lofty::picture::MimeType::Jpeg)
            .build()
    }

    #[test]
    fn replacing_album_art_preserves_typed_non_cover_pictures() {
        let mut tag = Tag::new(lofty::tag::TagType::Id3v2);
        tag.push_picture(picture(PictureType::CoverFront, 1));
        tag.push_picture(picture(PictureType::CoverBack, 2));
        tag.push_picture(picture(PictureType::Other, 3));

        replace_album_artwork(&mut tag, &[]).unwrap();

        assert_eq!(tag.pictures().len(), 1);
        assert_eq!(tag.pictures()[0].pic_type(), PictureType::CoverBack);
    }

    #[test]
    fn adding_album_art_embeds_a_front_cover() {
        let mut tag = Tag::new(lofty::tag::TagType::Id3v2);
        let png_header = [137, 80, 78, 71, 13, 10, 26, 10];

        replace_album_artwork(&mut tag, &png_header).unwrap();

        assert_eq!(tag.pictures().len(), 1);
        assert_eq!(tag.pictures()[0].pic_type(), PictureType::CoverFront);
    }

    fn metadata_fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("metadata")
            .join(name)
    }

    fn metadata_values() -> Vec<String> {
        [
            "Flowery regression title",
            "Flowery regression artist",
            "Flowery regression album",
            "Flowery regression album artist",
            "Regression genre",
            "2024",
            "3",
            "2",
            "Regression comment",
            "Regression composer",
            "Regression lyrics line 1\nRegression lyrics line 2",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn assert_metadata_round_trip(fixture: &str, extension: &str) {
        let source = metadata_fixture(fixture);
        assert!(source.is_file(), "missing metadata fixture: {}", source.display());
        let target = std::env::temp_dir().join(format!(
            "flowery-metadata-roundtrip-{}-{}.{}",
            std::process::id(),
            TAG_TEMP_ID.fetch_add(1, Ordering::Relaxed),
            extension
        ));
        fs::copy(&source, &target).unwrap();

        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jx1sAAAAASUVORK5CYII=")
            .unwrap();
        let expected_picture = base64::engine::general_purpose::STANDARD.encode(&png);
        let result = write_tags_to_path(&target, metadata_values(), png);
        assert!(result.is_ok(), "{fixture}: {result:?}");

        let json: serde_json::Value = serde_json::from_str(&tag_json(&target).unwrap()).unwrap();
        for (field, expected) in [
            ("title", "Flowery regression title"),
            ("artist", "Flowery regression artist"),
            ("album", "Flowery regression album"),
            ("albumArtist", "Flowery regression album artist"),
            ("genre", "Regression genre"),
            ("year", "2024"),
            ("track", "3"),
            ("disc", "2"),
            ("comment", "Regression comment"),
            ("composer", "Regression composer"),
            ("lyrics", "Regression lyrics line 1\nRegression lyrics line 2"),
        ] {
            assert_eq!(json[field].as_str(), Some(expected), "{fixture}: field {field}");
        }
        assert_eq!(
            json["pictureBase64"].as_str(),
            Some(expected_picture.as_str()),
            "{fixture}: written front cover bytes did not round-trip exactly"
        );

        let _ = fs::remove_file(target);
    }

    #[test]
    fn aac_id3v2_metadata_round_trips() {
        assert_metadata_round_trip("full_test.aac", "aac");
    }

    #[test]
    fn aiff_id3v2_metadata_round_trips() {
        assert_metadata_round_trip("full_test.aiff", "aiff");
    }

    #[test]
    fn ape_metadata_round_trips() {
        assert_metadata_round_trip("full_test.ape", "ape");
    }

    #[test]
    fn dff_id3v2_metadata_round_trips() {
        assert_metadata_round_trip("full_test.dff", "dff");
    }

    #[test]
    fn dsf_id3v2_metadata_round_trips() {
        assert_metadata_round_trip("full_test.dsf", "dsf");
    }

    #[test]
    fn mpc_ape_metadata_round_trips() {
        assert_metadata_round_trip("mpc_sv7.mpc", "mpc");
    }

    #[test]
    fn speex_vorbis_comments_metadata_round_trips() {
        assert_metadata_round_trip("full_test.spx", "spx");
    }

    #[test]
    fn wavpack_ape_metadata_round_trips() {
        assert_metadata_round_trip("full_test.wv", "wv");
    }

    #[test]
    fn mp3_id3v2_metadata_round_trips() {
        assert_metadata_round_trip("full_test.mp3", "mp3");
    }

    #[test]
    fn flac_vorbis_comments_metadata_round_trips() {
        assert_metadata_round_trip("full_test.flac", "flac");
    }

    #[test]
    fn ogg_vorbis_comments_metadata_round_trips() {
        assert_metadata_round_trip("full_test.ogg", "ogg");
    }

    #[test]
    fn opus_vorbis_comments_metadata_round_trips() {
        assert_metadata_round_trip("full_test.opus", "opus");
    }

    #[test]
    fn mp4_ilst_metadata_round_trips() {
        assert_metadata_round_trip("m4a_codec_aac.m4a", "m4a");
    }

    #[test]
    fn wav_id3v2_metadata_round_trips() {
        assert_metadata_round_trip("wav_format_pcm.wav", "wav");
    }

    #[test]
    fn descriptor_staging_reads_from_zero_and_restores_original_offset() {
        use std::io::{Read, Seek, SeekFrom, Write};
        use std::os::fd::AsRawFd;

        let source_path = std::env::temp_dir().join(format!(
            "flowery-tag-source-{}-{}.bin",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let mut source = fs::File::create(&source_path).unwrap();
        let original = b"complete audio document bytes";
        source.write_all(original).unwrap();
        source.flush().unwrap();
        drop(source);

        let mut source = fs::File::open(&source_path).unwrap();
        source.seek(SeekFrom::Start(9)).unwrap();
        let staged_path = copy_descriptor_to_temp(source.as_raw_fd(), "bin", &std::env::temp_dir().to_string_lossy())
            .unwrap();

        assert_eq!(source.stream_position().unwrap(), 9);
        let mut staged = Vec::new();
        fs::File::open(&staged_path).unwrap().read_to_end(&mut staged).unwrap();
        assert_eq!(staged, original);

        let _ = fs::remove_file(staged_path);
        let _ = fs::remove_file(source_path);
    }
}
