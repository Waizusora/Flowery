use std::ffi::c_void;
#[cfg(target_os = "android")]
use std::ffi::CString;
use std::fs::File;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::ptr;
#[cfg(target_os = "android")]
use std::os::raw::c_char;

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
}

#[cfg(target_os = "android")]
fn log_wavpack(message: &str) {
    if let Ok(message) = CString::new(message) {
        let tag = c"FloweryWavPack";
        unsafe { __android_log_write(4, tag.as_ptr().cast(), message.as_ptr().cast()); }
    }
}

#[cfg(target_os = "android")]
use crate::pcm_format::UsbPcmSamples;

#[repr(C)]
struct WavpackContext {
    _private: [u8; 0],
}

#[repr(C)]
struct WavpackStreamReader64 {
    read_bytes: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> i32>,
    write_bytes: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> i32>,
    get_pos: Option<unsafe extern "C" fn(*mut c_void) -> i64>,
    set_pos_abs: Option<unsafe extern "C" fn(*mut c_void, i64) -> i32>,
    set_pos_rel: Option<unsafe extern "C" fn(*mut c_void, i64, i32) -> i32>,
    push_back_byte: Option<unsafe extern "C" fn(*mut c_void, i32) -> i32>,
    get_length: Option<unsafe extern "C" fn(*mut c_void) -> i64>,
    can_seek: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    truncate_here: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    close: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
}

extern "C" {
    fn WavpackOpenFileInputEx64(
        reader: *const WavpackStreamReader64,
        wv_id: *mut c_void,
        wvc_id: *mut c_void,
        error: *mut i8,
        flags: i32,
        norm_offset: i32,
    ) -> *mut WavpackContext;
    #[cfg(target_os = "android")]
    fn WavpackUnpackSamples(wpc: *mut WavpackContext, buffer: *mut i32, samples: u32) -> u32;
    fn WavpackSeekSample64(wpc: *mut WavpackContext, sample: i64) -> i32;
    fn WavpackGetMode(wpc: *mut WavpackContext) -> i32;
    fn WavpackGetNumSamples64(wpc: *mut WavpackContext) -> i64;
    fn WavpackGetBitsPerSample(wpc: *mut WavpackContext) -> i32;
    fn WavpackGetSampleRate(wpc: *mut WavpackContext) -> u32;
    fn WavpackGetNumChannels(wpc: *mut WavpackContext) -> i32;
    fn WavpackCloseFile(wpc: *mut WavpackContext) -> *mut WavpackContext;
}

const OPEN_NORMALIZE: i32 = 0x10;
const MODE_WVC: i32 = 0x1;
const MODE_LOSSLESS: i32 = 0x2;
const MODE_HYBRID: i32 = 0x4;
const MODE_FLOAT: i32 = 0x8;
#[cfg(target_os = "android")]
const DECODE_CHUNK_FRAMES: usize = 8192;

#[inline]
fn left_align_20bit_sample(sample: i32) -> i32 {
    sample << 12
}

struct FileState {
    file: File,
    position: i64,
    length: i64,
}

impl FileState {
    fn fd(&self) -> i32 {
        self.file.as_raw_fd()
    }
}

unsafe fn state_mut<'a>(id: *mut c_void) -> Option<&'a mut FileState> {
    if id.is_null() {
        None
    } else {
        Some(&mut *(id as *mut FileState))
    }
}

unsafe extern "C" fn read_bytes(id: *mut c_void, data: *mut c_void, count: i32) -> i32 {
    if count < 0 || (count > 0 && data.is_null()) {
        return -1;
    }
    let Some(state) = state_mut(id) else { return -1; };
    if count == 0 {
        return 0;
    }
    loop {
        let read = libc::pread(
            state.fd(),
            data,
            count as usize,
            state.position as libc::off_t,
        );
        if read < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return -1;
        }
        state.position = state.position.saturating_add(read as i64);
        return read as i32;
    }
}

unsafe extern "C" fn get_pos(id: *mut c_void) -> i64 {
    state_mut(id).map(|state| state.position).unwrap_or(-1)
}

unsafe extern "C" fn set_pos_abs(id: *mut c_void, position: i64) -> i32 {
    let Some(state) = state_mut(id) else { return -1; };
    if position < 0 || position > state.length {
        return -1;
    }
    state.position = position;
    0
}

unsafe extern "C" fn set_pos_rel(id: *mut c_void, delta: i64, mode: i32) -> i32 {
    let Some(state) = state_mut(id) else { return -1; };
    let base = match mode {
        libc::SEEK_SET => 0,
        libc::SEEK_CUR => state.position,
        libc::SEEK_END => state.length,
        _ => return -1,
    };
    let Some(position) = base.checked_add(delta) else { return -1; };
    if position < 0 || position > state.length {
        return -1;
    }
    state.position = position;
    0
}

unsafe extern "C" fn push_back_byte(id: *mut c_void, value: i32) -> i32 {
    let Some(state) = state_mut(id) else { return -1; };
    if state.position <= 0 || !(0..=255).contains(&value) {
        return -1;
    }
    let mut byte = 0u8;
    let read = libc::pread(
        state.fd(),
        &mut byte as *mut u8 as *mut c_void,
        1,
        (state.position - 1) as libc::off_t,
    );
    if read != 1 || byte as i32 != value {
        return -1;
    }
    state.position -= 1;
    value
}

unsafe extern "C" fn get_length(id: *mut c_void) -> i64 {
    state_mut(id).map(|state| state.length).unwrap_or(0)
}

unsafe extern "C" fn can_seek(id: *mut c_void) -> i32 {
    state_mut(id).map(|state| if state.length > 0 { 1 } else { 0 }).unwrap_or(0)
}

static WAVPACK_READER: WavpackStreamReader64 = WavpackStreamReader64 {
    read_bytes: Some(read_bytes),
    write_bytes: None,
    get_pos: Some(get_pos),
    set_pos_abs: Some(set_pos_abs),
    set_pos_rel: Some(set_pos_rel),
    push_back_byte: Some(push_back_byte),
    get_length: Some(get_length),
    can_seek: Some(can_seek),
    truncate_here: None,
    close: None,
};

pub(super) struct WavpackDecoder {
    context: *mut WavpackContext,
    _file_state: Box<FileState>,
    _correction_file_state: Option<Box<FileState>>,
    sample_rate: u32,
    channels: usize,
    bits_per_sample: u8,
    is_float: bool,
    total_frames: i64,
}

// The context is only accessed while StreamDecoder's mutex is held.
unsafe impl Send for WavpackDecoder {}

impl WavpackDecoder {
    pub(super) fn new(fd: i32, correction_fd: i32) -> Result<Self, String> {
        let duplicate = unsafe { libc::dup(fd) };
        if duplicate < 0 {
            return Err(format!("Unable to duplicate the WavPack document descriptor: {}", std::io::Error::last_os_error()));
        }
        let file = unsafe { File::from_raw_fd(duplicate) };
        let mut stat = MaybeUninit::<libc::stat>::zeroed();
        if unsafe { libc::fstat(duplicate, stat.as_mut_ptr()) } != 0 {
            return Err(format!("Unable to inspect the WavPack document: {}", std::io::Error::last_os_error()));
        }
        let stat = unsafe { stat.assume_init() };
        if (stat.st_mode & libc::S_IFMT) != libc::S_IFREG || stat.st_size <= 0 {
            return Err("WavPack playback requires a seekable document descriptor".into());
        }
        let mut file_state = Box::new(FileState {
            file,
            position: 0,
            length: stat.st_size,
        });
        let mut correction_file_state = if correction_fd >= 0 {
            let duplicate = unsafe { libc::dup(correction_fd) };
            if duplicate < 0 {
                return Err(format!("Unable to duplicate the WavPack correction descriptor: {}", std::io::Error::last_os_error()));
            }
            let correction_file = unsafe { File::from_raw_fd(duplicate) };
            let mut correction_stat = MaybeUninit::<libc::stat>::zeroed();
            if unsafe { libc::fstat(duplicate, correction_stat.as_mut_ptr()) } != 0 {
                return Err(format!("Unable to inspect the WavPack correction document: {}", std::io::Error::last_os_error()));
            }
            let correction_stat = unsafe { correction_stat.assume_init() };
            if (correction_stat.st_mode & libc::S_IFMT) != libc::S_IFREG || correction_stat.st_size <= 0 {
                return Err("WavPack correction playback requires a seekable document descriptor".into());
            }
            Some(Box::new(FileState {
                file: correction_file, position: 0, length: correction_stat.st_size,
            }))
        } else { None };
        let state_ptr = (&mut *file_state) as *mut FileState as *mut c_void;
        let correction_state_ptr = correction_file_state.as_mut()
            .map(|state| (&mut **state) as *mut FileState as *mut c_void)
            .unwrap_or(ptr::null_mut());
        let mut error = [0i8; 80];
        let context = unsafe {
            WavpackOpenFileInputEx64(
                &WAVPACK_READER,
                state_ptr,
                correction_state_ptr,
                error.as_mut_ptr(),
                OPEN_NORMALIZE,
                0,
            )
        };
        if context.is_null() {
            let message = unsafe {
                let end = error.iter().position(|value| *value == 0).unwrap_or(error.len());
                String::from_utf8_lossy(std::slice::from_raw_parts(error.as_ptr() as *const u8, end)).into_owned()
            };
            return Err(if message.is_empty() {
                "The selected file is not a valid WavPack stream".into()
            } else {
                format!("Unable to open WavPack stream: {message}")
            });
        }

        let mode = unsafe { WavpackGetMode(context) };
        #[cfg(target_os = "android")]
        log_wavpack(&format!(
            "DECODER_OPEN correctionFdPresent={} mode=0x{mode:x} hybrid={} lossless={} wvc={} ",
            correction_file_state.is_some(),
            mode & MODE_HYBRID != 0,
            mode & MODE_LOSSLESS != 0,
            mode & MODE_WVC != 0,
        ));
        // A hybrid stream without its correction sidecar is still playable as
        // lossy base audio. Never treat that mode as lossless.
        if mode & MODE_HYBRID == 0 && mode & MODE_LOSSLESS == 0 {
            unsafe { WavpackCloseFile(context); }
            return Err("The selected WavPack stream is neither lossless nor a supported hybrid stream".into());
        }
        if correction_file_state.is_some() && mode & MODE_WVC == 0 {
            unsafe { WavpackCloseFile(context); }
            return Err("The selected .wvc file does not match this WavPack stream".into());
        }

        let sample_rate = unsafe { WavpackGetSampleRate(context) };
        let channels = unsafe { WavpackGetNumChannels(context) };
        let bits = unsafe { WavpackGetBitsPerSample(context) };
        let total_frames = unsafe { WavpackGetNumSamples64(context) };
        if sample_rate == 0 || !(1..=8).contains(&channels) || !(8..=32).contains(&bits) {
            unsafe { WavpackCloseFile(context); }
            return Err("WavPack stream has unsupported sample rate, channel count, or bit depth".into());
        }
        if mode & MODE_FLOAT == 0 && !matches!(bits, 8 | 16 | 20 | 24 | 32) {
            unsafe { WavpackCloseFile(context); }
            return Err(format!("WavPack integer PCM at {bits} bits is not supported by the current output pipeline"));
        }

        Ok(Self {
            context,
            _file_state: file_state,
            _correction_file_state: correction_file_state,
            sample_rate,
            channels: channels as usize,
            bits_per_sample: bits as u8,
            is_float: mode & MODE_FLOAT != 0,
            total_frames,
        })
    }

    pub(super) fn sample_rate(&self) -> usize {
        self.sample_rate as usize
    }

    pub(super) fn channels(&self) -> usize {
        self.channels
    }

    pub(super) fn bits_per_sample(&self) -> u8 {
        if self.is_float { 32 } else { self.bits_per_sample }
    }

    pub(super) fn data_format(&self) -> u8 {
        if self.is_float { 3 } else if self.bits_per_sample == 8 { 2 } else { 1 }
    }

    pub(super) fn duration_ms(&self) -> u64 {
        if self.total_frames <= 0 {
            return 0;
        }
        (self.total_frames as u128 * 1_000 / u128::from(self.sample_rate))
            .min(u128::from(u64::MAX)) as u64
    }

    pub(super) fn seek_to_ms(&mut self, position_ms: u64) -> Result<u64, String> {
        let requested = (u128::from(position_ms) * u128::from(self.sample_rate) / 1_000)
            .min(i64::MAX as u128) as i64;
        let target = if self.total_frames >= 0 { requested.min(self.total_frames) } else { requested };
        if unsafe { WavpackSeekSample64(self.context, target) } == 0 {
            return Err("WavPack seek operation failed".into());
        }
        Ok((target as u128 * 1_000 / u128::from(self.sample_rate))
            .min(u128::from(u64::MAX)) as u64)
    }

    #[cfg(target_os = "android")]
    pub(super) fn read_pcm(&mut self) -> Result<Option<UsbPcmSamples>, String> {
        let sample_count = DECODE_CHUNK_FRAMES;
        let value_count = sample_count.checked_mul(self.channels)
            .ok_or_else(|| "WavPack decode buffer size overflow".to_string())?;
        let mut decoded = vec![0i32; value_count];
        let frames = unsafe {
            WavpackUnpackSamples(self.context, decoded.as_mut_ptr(), sample_count as u32)
        } as usize;
        if frames == 0 {
            return Ok(None);
        }
        decoded.truncate(frames * self.channels);

        let samples = if self.is_float {
            UsbPcmSamples::F32(decoded.into_iter().map(|value| f32::from_bits(value as u32)).collect())
        } else {
            match self.bits_per_sample {
                8 => UsbPcmSamples::U8(decoded.into_iter().map(|value| (value as i8 as u8) ^ 0x80).collect()),
                16 => UsbPcmSamples::S16(decoded.into_iter().map(|value| value as i16).collect()),
                // WavPack returns integer samples right-justified in i32.
                // Flowery's 20-bit S32 representation is left-aligned, matching
                // the existing FLAC/ALAC path and preserving all 20 source bits.
                20 => UsbPcmSamples::S32(decoded.into_iter().map(left_align_20bit_sample).collect()),
                24 => UsbPcmSamples::S24(decoded),
                32 => UsbPcmSamples::S32(decoded),
                _ => return Err(format!("Unsupported WavPack integer bit depth: {}", self.bits_per_sample)),
            }
        };
        Ok(Some(samples))
    }
}

impl Drop for WavpackDecoder {
    fn drop(&mut self) {
        if !self.context.is_null() {
            #[cfg(target_os = "android")]
            log_wavpack(&format!(
                "NATIVE_DECODER_CLOSE stage=wavpack_context result=begin correctionFdPresent={}",
                self._correction_file_state.is_some(),
            ));
            unsafe { WavpackCloseFile(self.context); }
            self.context = ptr::null_mut();
            #[cfg(target_os = "android")]
            log_wavpack(&format!(
                "NATIVE_DECODER_CLOSE stage=wavpack_context result=success correctionFdPresent={}",
                self._correction_file_state.is_some(),
            ));
        }
        // The retained source and optional correction FileState values are
        // dropped immediately after this method, after WavpackCloseFile has
        // released the decoder's references to both reader IDs.
    }
}


#[cfg(test)]
mod tests {
    use super::left_align_20bit_sample;

    #[test]
    fn wavpack_20_bit_samples_are_left_aligned_without_losing_precision() {
        let input = [
            -(1 << 19),
            -1,
            0,
            1,
            (1 << 19) - 1,
        ];
        let expected = [
            i32::MIN,
            -4_096,
            0,
            4_096,
            i32::MAX & !0x0fff,
        ];

        let actual: Vec<i32> = input.into_iter().map(left_align_20bit_sample).collect();
        assert_eq!(actual, expected);
        assert!(actual.iter().all(|sample| sample & 0x0fff == 0));
    }
}
