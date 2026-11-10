//! The operating system's library loader, the only `unsafe` in this crate (`DECISIONS.md`, "ECS tier 1,
//! systems from a dylib, Phase 5 step 3"): opening a library, looking up its two entry points, and
//! closing it. Everything else in the crate is safe code over [`Library`].
//!
//! Windows: `LoadLibraryW`, `GetProcAddress` and `FreeLibrary` from kernel32. Unix: `dlopen`, `dlsym`
//! and `dlclose`.

use crate::dylib::Registrar;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::NonNull;

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn LoadLibraryW(name: *const u16) -> *mut c_void;
        pub fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        pub fn FreeLibrary(module: *mut c_void) -> i32;
    }
}

#[cfg(unix)]
mod sys {
    use std::ffi::{c_char, c_int, c_void};

    /// Resolve every symbol at load, so a broken library fails then rather than mid-frame.
    pub const RTLD_NOW: c_int = 2;

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    unsafe extern "C" {
        pub fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
        pub fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        pub fn dlclose(handle: *mut c_void) -> c_int;
    }
}

/// An open library, closed when dropped.
#[derive(Debug)]
pub(crate) struct Library(NonNull<c_void>);

// SAFETY: a library handle is a process-wide token the OS lets any thread use or close.
unsafe impl Send for Library {}

/// The game library's entry points: its build id, and the function that registers its systems.
pub(crate) type BuildIdFn = extern "C" fn() -> u64;
pub(crate) type RegisterFn = for<'a, 'b> fn(&'a mut Registrar<'b>);

impl Library {
    /// Opens a library file.
    pub(crate) fn open(path: &Path) -> std::io::Result<Library> {
        #[cfg(windows)]
        let handle = {
            use std::os::windows::ffi::OsStrExt;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call.
            unsafe { sys::LoadLibraryW(wide.as_ptr()) }
        };
        #[cfg(unix)]
        let handle = {
            use std::os::unix::ffi::OsStrExt;
            let c = std::ffi::CString::new(path.as_os_str().as_bytes())
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
            // SAFETY: `c` is a NUL-terminated path that outlives the call.
            unsafe { sys::dlopen(c.as_ptr(), sys::RTLD_NOW) }
        };
        NonNull::new(handle)
            .map(Library)
            .ok_or_else(std::io::Error::last_os_error)
    }

    /// A symbol's address, if the library exports it.
    fn symbol(&self, name: &str) -> Option<NonNull<c_void>> {
        let c = std::ffi::CString::new(name).ok()?;
        #[cfg(windows)]
        // SAFETY: the handle is open while `self` lives, and `c` is NUL-terminated.
        let address = unsafe { sys::GetProcAddress(self.0.as_ptr(), c.as_ptr().cast()) };
        #[cfg(unix)]
        // SAFETY: the handle is open while `self` lives, and `c` is NUL-terminated.
        let address = unsafe { sys::dlsym(self.0.as_ptr(), c.as_ptr()) };
        NonNull::new(address)
    }

    /// The library's build-id entry point.
    pub(crate) fn build_id_fn(&self) -> Option<BuildIdFn> {
        let address = self.symbol(crate::dylib::BUILD_ID_SYMBOL)?;
        // SAFETY: `export_systems!` defines this symbol as `extern "C" fn() -> u64`; a library that
        // exports the name with another type is outside the contract this loader is for.
        Some(unsafe { std::mem::transmute::<*mut c_void, BuildIdFn>(address.as_ptr()) })
    }

    /// The library's registration entry point. Only called after the build ids match, so both sides
    /// agree on `Registrar`'s layout.
    pub(crate) fn register_fn(&self) -> Option<RegisterFn> {
        let address = self.symbol(crate::dylib::REGISTER_SYMBOL)?;
        // SAFETY: `export_systems!` defines this symbol as `fn(&mut Registrar)`, and the caller has
        // checked the library was built by the same toolchain from the same workspace as the host.
        Some(unsafe { std::mem::transmute::<*mut c_void, RegisterFn>(address.as_ptr()) })
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: the handle came from `LoadLibraryW` and is closed once, here.
        unsafe {
            sys::FreeLibrary(self.0.as_ptr());
        }
        #[cfg(unix)]
        // SAFETY: the handle came from `dlopen` and is closed once, here.
        unsafe {
            sys::dlclose(self.0.as_ptr());
        }
    }
}
