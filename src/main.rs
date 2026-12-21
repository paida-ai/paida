#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "verify")),
    windows_subsystem = "windows"
)]

fn main() {
    paida::studio::launch();
}
