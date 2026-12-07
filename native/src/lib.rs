mod streaming;
mod lyrics;
mod lyrics_api;
mod library;
mod catalog;
mod queue;
mod playback_controller;
mod playback_session;
#[cfg(test)]
mod gapless;
#[cfg(test)]
mod dsd_engine;
mod playlists;
mod pcm_format;
mod pcm_transport;
mod playback_policy;
mod usb_audio;
mod output_compatibility;
mod high_quality_resampler;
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
use jni::JNIEnv;
