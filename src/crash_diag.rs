//! Diagnostic crash hook for smoke runs. Isolated outside `src/studio/`
//! so platform exception codes stay outside UI token boundary checks.

/// Registers a minimal Windows unhandled-exception logger when
/// `PAIDA_SMOKE_REPORT` is set. Keeps default crash termination via
/// `EXCEPTION_CONTINUE_SEARCH`. No-op on non-Windows targets.
pub fn install_if_smoke() {
    #[cfg(windows)]
    if std::env::var_os("PAIDA_SMOKE_REPORT").is_some() {
        win::install();
    }
}

#[cfg(any(windows, test))]
mod format {
    use core::fmt::{self, Write as _};

    pub(super) struct StackBuf<const N: usize> {
        buf: [u8; N],
        len: usize,
    }

    impl<const N: usize> StackBuf<N> {
        pub(super) const fn new() -> Self {
            Self {
                buf: [0; N],
                len: 0,
            }
        }

        pub(super) fn finish_line(&mut self) {
            if self.len < N {
                self.buf[self.len] = b'\n';
                self.len += 1;
            } else if N > 0 {
                self.buf[N - 1] = b'\n';
            }
        }

        pub(super) fn as_bytes(&self) -> &[u8] {
            &self.buf[..self.len]
        }
    }

    impl<const N: usize> fmt::Write for StackBuf<N> {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            let cap = N.saturating_sub(1);
            for ch in s.chars() {
                let mut encoded = [0u8; 4];
                let bytes = ch.encode_utf8(&mut encoded).as_bytes();
                if self.len + bytes.len() > cap {
                    break;
                }
                self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
                self.len += bytes.len();
            }
            Ok(())
        }
    }

    fn write_utf16<const N: usize>(buf: &mut StackBuf<N>, units: &[u16]) {
        for ch in char::decode_utf16(units.iter().copied()) {
            let _ = buf.write_char(ch.unwrap_or('\u{FFFD}'));
        }
    }

    fn utf16_basename(units: &[u16]) -> &[u16] {
        match units
            .iter()
            .rposition(|&u| u == b'\\' as u16 || u == b'/' as u16)
        {
            Some(pos) if pos + 1 < units.len() => &units[pos + 1..],
            _ => units,
        }
    }

    pub(super) fn write_crash_line<const N: usize>(
        buf: &mut StackBuf<N>,
        code: u32,
        flags: u32,
        addr: usize,
        module: Option<(&[u16], usize)>,
        params: &[usize],
    ) {
        let _ = write!(
            buf,
            "paida-crash: code=0x{code:08X} flags=0x{flags:08X} addr=0x{addr:016X} module="
        );
        match module {
            Some((path, offset)) if !path.is_empty() => {
                write_utf16(buf, utf16_basename(path));
                let _ = write!(buf, "+0x{offset:X}");
            }
            Some((_, offset)) => {
                let _ = write!(buf, "<unnamed>+0x{offset:X}");
            }
            None => {
                let _ = buf.write_str("<unknown>");
            }
        }
        if !params.is_empty() {
            let _ = buf.write_str(" params=[");
            for (i, &p) in params.iter().enumerate() {
                if i > 0 {
                    let _ = buf.write_str(",");
                }
                let _ = write!(buf, "0x{p:X}");
            }
            let _ = buf.write_str("]");
        }
        if let Some((path, _)) = module
            && !path.is_empty()
        {
            let _ = buf.write_str(" path=");
            write_utf16(buf, path);
        }
        buf.finish_line();
    }
}

#[cfg(windows)]
mod win {
    use super::format::{StackBuf, write_crash_line};
    use core::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
    const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
    const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x0000_0004;
    const STD_ERROR_HANDLE: u32 = (-12_i32) as u32;
    const INVALID_HANDLE_VALUE: *mut c_void = (-1_isize) as *mut c_void;
    const MAX_EXCEPTION_PARAMS: usize = 15;

    #[repr(C)]
    struct ExceptionRecord {
        exception_code: u32,
        exception_flags: u32,
        exception_record: *const ExceptionRecord,
        exception_address: *const c_void,
        number_parameters: u32,
        exception_information: [usize; MAX_EXCEPTION_PARAMS],
    }

    #[repr(C)]
    struct ExceptionPointers {
        exception_record: *const ExceptionRecord,
        context_record: *const c_void,
    }

    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(core::mem::size_of::<ExceptionRecord>() == 152);
        assert!(core::mem::offset_of!(ExceptionRecord, exception_address) == 16);
        assert!(core::mem::offset_of!(ExceptionRecord, exception_information) == 32);
        assert!(core::mem::size_of::<ExceptionPointers>() == 16);
    };

    type UnhandledExceptionFilter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(
            filter: Option<UnhandledExceptionFilter>,
        ) -> Option<UnhandledExceptionFilter>;
        fn GetModuleHandleExW(
            flags: u32,
            module_name: *const u16,
            module: *mut *mut c_void,
        ) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, filename: *mut u16, size: u32) -> u32;
        fn GetStdHandle(std_handle: u32) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            buffer: *const u8,
            bytes_to_write: u32,
            bytes_written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static IN_FILTER: AtomicBool = AtomicBool::new(false);

    fn write_stderr(bytes: &[u8]) {
        // SAFETY: Standard error handle is validated before writing a valid
        // stack-allocated byte slice directly via Win32 WriteFile.
        unsafe {
            let handle = GetStdHandle(STD_ERROR_HANDLE);
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return;
            }
            let mut written = 0u32;
            let _ = WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len().min(u32::MAX as usize) as u32,
                &mut written,
                core::ptr::null_mut(),
            );
        }
    }

    unsafe extern "system" fn unhandled_filter(info: *const ExceptionPointers) -> i32 {
        if IN_FILTER.swap(true, Ordering::AcqRel) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        // SAFETY: OS exception pointers are checked for null before reading.
        let record = unsafe { info.as_ref().and_then(|p| p.exception_record.as_ref()) };
        if let Some(rec) = record {
            let addr = rec.exception_address;
            let mut module: *mut c_void = core::ptr::null_mut();
            let mut path_utf16 = [0u16; 260];
            let module_info = if !addr.is_null() {
                // SAFETY: FROM_ADDRESS passes an instruction pointer rather than
                // a string; UNCHANGED_REFCOUNT avoids mutating loader refcounts.
                let ok = unsafe {
                    GetModuleHandleExW(
                        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                            | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                        addr.cast::<u16>(),
                        &mut module,
                    )
                };
                if ok != 0 && !module.is_null() {
                    let len = unsafe {
                        GetModuleFileNameW(
                            module,
                            path_utf16.as_mut_ptr(),
                            path_utf16.len() as u32,
                        )
                    } as usize;
                    let len = len.min(path_utf16.len());
                    let offset = (addr as usize).wrapping_sub(module as usize);
                    Some((&path_utf16[..len], offset))
                } else {
                    None
                }
            } else {
                None
            };
            let count = (rec.number_parameters as usize)
                .min(4)
                .min(MAX_EXCEPTION_PARAMS);
            let mut buf = StackBuf::<1024>::new();
            write_crash_line(
                &mut buf,
                rec.exception_code,
                rec.exception_flags,
                addr as usize,
                module_info,
                &rec.exception_information[..count],
            );
            write_stderr(buf.as_bytes());
        } else {
            write_stderr(b"paida-crash: unhandled exception without ExceptionRecord\n");
        }
        IN_FILTER.store(false, Ordering::Release);
        EXCEPTION_CONTINUE_SEARCH
    }

    pub(super) fn install() {
        if !INSTALLED.swap(true, Ordering::AcqRel) {
            // SAFETY: `unhandled_filter` matches Win32 LPTOP_LEVEL_EXCEPTION_FILTER.
            unsafe {
                let _ = SetUnhandledExceptionFilter(Some(unhandled_filter));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::format::{StackBuf, write_crash_line};

    #[test]
    fn formats_exception_code_module_and_offset_without_heap() {
        let path: Vec<u16> = r"C:\Windows\System32\d3d10warp.dll".encode_utf16().collect();
        let mut buf = StackBuf::<256>::new();
        write_crash_line(
            &mut buf,
            0xC000_0005,
            0,
            0x0000_7FF8_1234_5678,
            Some((&path, 0x1A2B0)),
            &[0, 0x10],
        );
        let line = std::str::from_utf8(buf.as_bytes()).unwrap();
        assert_eq!(
            line,
            "paida-crash: code=0xC0000005 flags=0x00000000 addr=0x00007FF812345678 module=d3d10warp.dll+0x1A2B0 params=[0x0,0x10] path=C:\\Windows\\System32\\d3d10warp.dll\n"
        );
    }

    #[test]
    fn formats_unknown_module_and_truncates_safely() {
        let mut buf = StackBuf::<64>::new();
        write_crash_line(&mut buf, 0xC000_0409, 1, 0x1234, None, &[]);
        let line = std::str::from_utf8(buf.as_bytes()).unwrap();
        assert!(line.ends_with('\n'));
        assert!(line.starts_with("paida-crash: code=0xC0000409 "));
    }
}
