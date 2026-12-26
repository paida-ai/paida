//! Preserve Rune's structure-only replay path when a caller does not request pixels.
//! A registered compositor otherwise forces rasterization of every scripted frame.
use rune::tooling::{self, Args, headless::run_pool::skip_gpu_upfront};

pub(super) fn structure_only() -> bool {
    if !std::env::args_os().skip(1).any(|arg| arg == "--tree") {
        return false;
    }
    tooling::try_parse_process_split().is_ok_and(|(args, _)| permits_tree_only(&args))
}

fn permits_tree_only(args: &Args) -> bool {
    // Paida registers no frame sink or pre-existing GPU on this launch path.
    // Ask the pinned host what it would draw without the custom compositor.
    !args.native
        && args.plan.is_none()
        && args.desktop.is_none()
        && args.inspect_socket.is_none()
        && skip_gpu_upfront(args, false, false, false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn structure(args: &[&str]) -> bool {
        let argv = args.iter().map(|arg| arg.to_string()).collect();
        let (options, _) = tooling::try_parse_from(argv).unwrap();
        permits_tree_only(&options)
    }

    #[test]
    fn structure_queries_can_skip_paint_but_snapshots_movies_and_windows_cannot() {
        assert!(structure(&["--tree", "ui.json", "--frames", "4"]));
        assert!(structure(&[
            "--tree",
            "ui.json",
            "--script",
            "steps.json",
            "--tree-at",
            "0.5"
        ]));
        assert!(!structure(&[]));
        assert!(!structure(&["--frames", "5"]));
        assert!(!structure(&["--snap", "still.png"]));
        assert!(!structure(&[
            "--tree",
            "ui.json",
            "--snap",
            "stage.png",
            "--scene",
            "stage3d-editor"
        ]));
        assert!(!structure(&["--tree", "ui.json", "--out", "frames"]));
    }
}
