//! Optional Android Performance Hint NDK integration.
//!
//! Symbols are resolved at runtime so devices below API 31 can load Flowery
//! without a hard dependency on the newer libandroid exports. Each session is
//! created by its target worker and is only used by that same worker thread.

#[cfg(target_os = "android")]
use std::{
    ffi::{c_char, c_void, CStr},
    mem,
    ptr,
    time::Duration,
};

#[cfg(target_os = "android")]
type GetManager = unsafe extern "C" fn() -> *mut c_void;
#[cfg(target_os = "android")]
type CreateSession = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
#[cfg(target_os = "android")]
type ReportDuration = unsafe extern "C" fn(*mut c_void, i64) -> i32;
#[cfg(target_os = "android")]
type CloseSession = unsafe extern "C" fn(*mut c_void);

#[cfg(target_os = "android")]
struct Api {
    _library: usize,
    get_manager: GetManager,
    create_session: CreateSession,
    report_duration: ReportDuration,
    close_session: CloseSession,
}

#[cfg(target_os = "android")]
fn load_symbol<T: Copy>(library: *mut c_void, name: &'static CStr) -> Option<T> {
    let symbol = unsafe { libc::dlsym(library, name.as_ptr()) };
    if symbol.is_null() {
        None
    } else {
        // Function pointers and data pointers have the same representation on
        // Android's supported ABIs; the symbol names are fixed NDK exports.
        Some(unsafe { mem::transmute_copy::<*mut c_void, T>(&symbol) })
    }
}

#[cfg(target_os = "android")]
fn api() -> Option<&'static Api> {
    use std::sync::OnceLock;
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let library = unsafe {
            libc::dlopen(
                b"libandroid.so\0".as_ptr().cast::<c_char>(),
                libc::RTLD_NOW,
            )
        };
        if library.is_null() {
            return None;
        }
        let get_manager = load_symbol::<GetManager>(
            library,
            CStr::from_bytes_with_nul(b"APerformanceHint_getManager\0").ok()?,
        )?;
        let create_session = load_symbol::<CreateSession>(
            library,
            CStr::from_bytes_with_nul(b"APerformanceHint_createSession\0").ok()?,
        )?;
        let report_duration = load_symbol::<ReportDuration>(
            library,
            CStr::from_bytes_with_nul(b"APerformanceHintSession_reportActualWorkDuration\0").ok()?,
        )?;
        let close_session = load_symbol::<CloseSession>(
            library,
            CStr::from_bytes_with_nul(b"APerformanceHintSession_close\0").ok()?,
        )?;
        Some(Api {
            _library: library as usize,
            get_manager,
            create_session,
            report_duration,
            close_session,
        })
    }).as_ref()
}

/// A hint session bound to the current native worker thread.
/// None means API < 31, unsupported device, or unavailable system service.
#[cfg(target_os = "android")]
pub(crate) struct WorkerHint {
    api: &'static Api,
    session: *mut c_void,
}

#[cfg(target_os = "android")]
impl WorkerHint {
    /// Create a session for this thread. Target duration is a conservative
    /// 10 ms work cycle; this is advisory and does not guarantee scheduling.
    pub(crate) fn for_current_thread() -> Option<Self> {
        const TARGET_WORK_DURATION_NS: i64 = 10_000_000;
        let api = api()?;
        let manager = unsafe { (api.get_manager)() };
        if manager.is_null() {
            return None;
        }
        let tid = unsafe { libc::gettid() };
        if tid <= 0 {
            return None;
        }
        let session = unsafe {
            (api.create_session)(manager, &tid, 1, TARGET_WORK_DURATION_NS)
        };
        if session.is_null() {
            return None;
        }
        Some(Self { api, session })
    }

    pub(crate) fn is_enabled(&self) -> bool {
        !self.session.is_null()
    }

    /// Report one measured work cycle using CLOCK_MONOTONIC-backed Instant.
    pub(crate) fn report(&mut self, elapsed: Duration) {
        if self.session.is_null() {
            return;
        }
        let nanos = elapsed.as_nanos().clamp(1, i64::MAX as u128) as i64;
        let result = unsafe { (self.api.report_duration)(self.session, nanos) };
        if result != 0 {
            // Stop sending hints after a binder/service failure. Audio continues
            // normally; performance hints must never become a playback dependency.
            unsafe { (self.api.close_session)(self.session) };
            self.session = ptr::null_mut();
        }
    }
}

#[cfg(target_os = "android")]
impl Drop for WorkerHint {
    fn drop(&mut self) {
        if !self.session.is_null() {
            unsafe { (self.api.close_session)(self.session) };
            self.session = ptr::null_mut();
        }
    }
}
