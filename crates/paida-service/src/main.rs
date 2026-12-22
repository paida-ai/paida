use paida_service::{Options, run};
fn main() {
    #[cfg(feature = "bundled-media")]
    paida_core::media::use_packaged_tools().expect("无法定位服务内置媒体工具");
    if let Err(e) = Options::parse(std::env::args_os().skip(1), false).and_then(run) {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
