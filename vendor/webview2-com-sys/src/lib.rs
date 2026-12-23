#[allow(
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    dead_code,
    clippy::all
)]
pub mod Microsoft {
    pub mod Web {
        pub mod WebView2 {
            pub mod Win32 {
                mod windows_link {
                    // CircuitForge patch: resolve the loader at run time instead of
                    // importing WebView2Loader.dll at process start, so the
                    // executable runs without the DLL until a window is opened.
                    macro_rules! link_webview2 {
                        ($library:literal $abi:literal fn $name:ident($($arg:ident : $ty:ty),* $(,)?) -> $ret:ty) => (
                            #[allow(non_snake_case, clippy::missing_safety_doc)]
                            pub unsafe fn $name($($arg: $ty),*) -> $ret {
                                type F = unsafe extern "system" fn($($ty),*) -> $ret;
                                let p = crate::loader::proc(concat!(stringify!($name), "\0"));
                                if p.is_null() {
                                    // HRESULT_FROM_WIN32(ERROR_MOD_NOT_FOUND)
                                    return windows_core::HRESULT(0x8007_007Eu32 as i32);
                                }
                                let f: F = unsafe { core::mem::transmute(p) };
                                unsafe { f($($arg),*) }
                            }
                        )
                    }

                    pub(crate) use link_webview2 as link;
                }

                include!("bindings.rs");
            }
        }
    }
}

pub mod declared_interfaces;

/// Finds WebView2Loader.dll: an already loaded copy (the application can load
/// one from any path first) or the normal DLL search order.
pub mod loader {
    use core::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }
    /// # Safety
    /// `name` must end with a NUL byte.
    pub unsafe fn proc(name: &str) -> *mut c_void {
        let dll: Vec<u16> = "WebView2Loader.dll\0".encode_utf16().collect();
        unsafe {
            let mut module = GetModuleHandleW(dll.as_ptr());
            if module.is_null() {
                module = LoadLibraryW(dll.as_ptr());
            }
            if module.is_null() {
                return core::ptr::null_mut();
            }
            GetProcAddress(module, name.as_ptr())
        }
    }
}

#[cfg(test)]
mod test {
    use windows_core::w;

    use crate::Microsoft::Web::WebView2::Win32::*;

    #[test]
    fn compare_eq() {
        let mut result = 1;
        unsafe { CompareBrowserVersions(w!("1.0.0"), w!("1.0.0"), &mut result) }.unwrap();
        assert_eq!(0, result);
    }

    #[test]
    fn compare_lt() {
        let mut result = 0;
        unsafe { CompareBrowserVersions(w!("1.0.0"), w!("1.0.1"), &mut result) }.unwrap();
        assert_eq!(-1, result);
    }

    #[test]
    fn compare_gt() {
        let mut result = 0;
        unsafe { CompareBrowserVersions(w!("2.0.0"), w!("1.0.1"), &mut result) }.unwrap();
        assert_eq!(1, result);
    }
}
