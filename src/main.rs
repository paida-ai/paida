#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "verify")),
    windows_subsystem = "windows"
)]

fn main() {
    #[cfg(feature = "bundled-media")]
    {
        paida::media::use_packaged_tools().expect("无法初始化内置媒体工具");
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new("--check-media")) {
            let Some(report) = args.next() else {
                std::process::exit(2)
            };
            if let Err(error) = paida::media::diagnostic::check(std::path::Path::new(&report)) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        if let Err(e) = paida_service::Options::parse(std::env::args_os().skip(2), false)
            .and_then(paida_service::run)
        {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    paida::studio::launch();
}
