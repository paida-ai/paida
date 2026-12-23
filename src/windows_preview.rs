//! Pick the Windows presentation path before Rune starts decoder or render threads.
//! Calling into DXGI here only enumerates adapters, it does not create a D3D device.
use std::ffi::OsStr;

const OVERRIDES: [&str; 6] = [
    "PAIDA_CPU_PREVIEW",
    "RUNE_VIDEO_DECODE",
    "RUNE_CPU_FIRST",
    "RUNE_GPU_BACKEND",
    "WGPU_BACKEND",
    "WGPU_ADAPTER_NAME",
];

fn software_only(
    command: Option<&OsStr>,
    pinned: impl Fn(&str) -> bool,
    hardware: impl FnOnce() -> Option<bool>,
) -> bool {
    if command.is_some_and(|arg| arg == "--mcp" || arg == "--check-media") {
        return false;
    }
    !OVERRIDES.into_iter().any(pinned) && hardware() == Some(false)
}

#[cfg(all(windows, feature = "software-preview"))]
pub(super) fn configure() {
    if !software_only(
        std::env::args_os().nth(1).as_deref(),
        |name| std::env::var_os(name).is_some(),
        rune::gpu::pick::dxgi_has_hardware_adapter,
    ) {
        return;
    }
    // Match the shipped software launcher. Both flags are needed for the
    // CPU painter, the SDR frame bridge and the Media Foundation decoder
    // to agree that no D3D device will be created. Never persist this choice.
    // SAFETY: called only at process entry, before worker threads are created.
    unsafe {
        std::env::set_var("PAIDA_CPU_PREVIEW", "1");
        std::env::set_var("RUNE_VIDEO_DECODE", "software");
    }
    if std::env::var_os("RUNE_GPU_LOG").is_some() {
        eprintln!("paida: no hardware DXGI adapter, using software preview");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_verified_software_adapters_use_the_software_path() {
        for arg in [None, Some(OsStr::new("--mcp-window"))] {
            assert!(software_only(arg, |_| false, || Some(false)));
            assert!(!software_only(arg, |_| false, || Some(true)));
            assert!(!software_only(arg, |_| false, || None));
        }
    }

    #[test]
    fn headless_or_explicit_choices_do_not_probe_or_override_the_device() {
        for command in ["--mcp", "--check-media"] {
            assert!(!software_only(
                Some(OsStr::new(command)),
                |_| false,
                || panic!("a headless invocation must not touch DXGI"),
            ));
        }
        for name in OVERRIDES {
            assert!(!software_only(
                None,
                |key| key == name,
                || panic!("respect {name}, including an explicit opt-out"),
            ));
        }
    }
}
