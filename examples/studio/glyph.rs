//! Original 24-unit icon set for the studio study.
use super::*;
pub fn icon(name: &str, size: f32, tone: u32) -> El {
    let d = match name {
        "home" => "M3 10 12 3l9 7v10H15v-7H9v7H3z",
        "grid" => "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
        "panels" => "M3 4h18v16H3zM9 4v16M9 11h12",
        "script" => {
            "M6 3h9l4 4v13a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM14 3v5h5M8 12h8m-8 4h6"
        }
        "book" => "M3 5q4-2 9 0 5-2 9 0v15q-4-2-9 0-5-2-9 0ZM12 5v15",
        "assets" => "M3 6h7l2 2h9v11H3zM5 3h6l2 2h6",
        "cube" => "m12 2 9 5v10l-9 5-9-5V7zM3 7l9 5 9-5M12 12v10M8 4.5l9 5",
        "canvas" => "M3 4h6v6H3zM15 14h6v6h-6zM9 7h6q3 0 3 3v4M15 17H9q-3 0-3-3v-4",
        "board" => {
            "M4 4h16q1 0 1 1v14q0 1-1 1H4q-1 0-1-1V5q0-1 1-1ZM3 8h18M3 16h18M7 4v4m5-4v4m5-4v4M7 16v4m5-4v4m5-4v4"
        }
        "clip" => "M4 8h16v12H4zM4 8l-1-4 16-3 1 4zM8 3l3 3m3-4 3 3m-7 7 5 2-5 3z",
        "cut" => "M10 10 20 3M10 14l10 7M6 4a3 3 0 1 0 .1 0M6 14a3 3 0 1 0 .1 0M8 9l5 5m-5 1 3-3",
        "tracks" => "M3 5h6v5H3zM12 5h9v5h-9zM4 14h11v5H4zM18 14h3v5h-3z",
        "film" => {
            "M4 5h11a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Zm12 5 5-3v10l-5-3z"
        }
        "image" => {
            "M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2Zm2.5 4a1.5 1.5 0 1 0 .1 0ZM3 18l5-5 3 3 5-6 5 6"
        }
        "music" => "M9 18V6l11-3v13M9 9l11-3M6 16a3 2.4 0 1 0 .1 0m11-2a3 2.4 0 1 0 .1 0",
        "layers" => "m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5",
        "sparkle" => "M11 3q1 8 9 9-8 1-9 9-1-8-9-9 8-1 9-9ZM19 2v5m-2.5-2.5h5M5 17v4m-2-2h4",
        "prompt" => "M4 19 17 6l2 2L6 21zM5 3v6M2 6h6m11 6v7m-3.5-3.5h7M12 2v3",
        "search" => "M10.5 3A7.5 7.5 0 1 0 10.6 3M16 16l5 5",
        "clock" => "M12 3a9 9 0 1 0 .1 0M12 7v5l3 2",
        "task" => "M9 6h12M9 12h12M9 18h12M2 5l1.5 1.5L6 3M2 11l1.5 1.5L6 9m-4 8 1.5 1.5L6 15",
        "sliders" => {
            "M3 5h7M14 5h7M3 12h11m4 0h3M3 19h3m4 0h11M10 3v4h4V3ZM14 10v4h4v-4ZM6 17v4h4v-4Z"
        }
        "settings" => {
            "M9 4 10 2h4l1 2 2 1 2.5-.2 2 3.4L20 11v2l1.5 2.8-2 3.4-2.5-.2-2 1-1 2h-4l-1-2-2-1-2.5.2-2-3.4L4 13v-2L2.5 8.2l2-3.4L7 5ZM12 8.5a3.5 3.5 0 1 0 .1 0"
        }
        "cloud" => {
            "M7 18H6a4.5 4.5 0 0 1-.6-8.9A7 7 0 0 1 19 9a4.6 4.6 0 0 1 0 9h-1M9 15l2.3 2.3L16 12.5"
        }
        "disc" => "M5 4h12l3 3v13H4V4ZM8 4v6h8V4M8 20v-6h8v6",
        "harddrive" => {
            "M3 13 5.5 5h13l2.5 8v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zM3 13h18m-5 3h.1m2.8 0h.1"
        }
        "laptop" => "M4 5h16v12H4zM2 20h20",
        "check" => "M4.5 12 10 17.5 20 7",
        "done" => "M12 3a9 9 0 1 0 .1 0M8 12l3 3 5-6",
        "drop" => "m6 9 6 6 6-6",
        "up" => "m6 15 6-6 6 6",
        "left" => "m15 5-7 7 7 7",
        "right" => "m9 5 7 7-7 7",
        "arrow" => "M4 12h16m-7-7 7 7-7 7",
        "back" => "M20 12H4m7-7-7 7 7 7",
        "send" => "M12 20V4M5 11l7-7 7 7",
        "export" => "M12 15V3m-5 5 5-5 5 5M4 13v6q0 2 2 2h12q2 0 2-2v-6",
        "import" => "M12 3v12m-5-5 5 5 5-5M4 14v5q0 2 2 2h12q2 0 2-2v-5",
        "download" => "M12 3v12m-5-5 5 5 5-5M4 14v5q0 2 2 2h12q2 0 2-2v-5",
        "swap" => "M3 8h17l-4-4M21 16H4l4 4",
        "add" => "M5 12h14M12 5v14",
        "minus" => "M5 12h14",
        "close" => "M6 6l12 12M6 18 18 6",
        "more" => "M5 12h.2M12 12h.2M19 12h.2",
        "eye" => "M2 12q10-15 20 0Q12 27 2 12ZM12 9a3 3 0 1 0 .1 0",
        "list" => "M8 5h13M8 12h13M8 19h13M3 5h.1M3 12h.1M3 19h.1",
        "note" => "M4 4h16v12H9l-5 4zM8 8h8m-8 4h6",
        "pin" => "M5 5h14m-3 0v6l3 4H5l3-4V5m4 10v6",
        "person" => "M12 3a4.2 4.2 0 1 0 .01 0ZM4 21v-1q0-5 8-5t8 5v1",
        "audio" => "M3 10v4M7 6v12M12 3v18M17 8v8M21 10v4",
        "link" => "M9 15L15 9M7 11L5 13C0 18 6 24 11 19L14 16M10 8L13 5C18 0 24 6 19 11L17 13",
        "at" => "M16 8v6q0 3 3 2 2-1 2-5A9 9 0 1 0 17 20M12 8a4 4 0 1 0 .1 0",
        "focus" => "M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5M8 12h8m-4-4v8",
        "frame" => "M6 2v20M18 2v20M2 6h20M2 18h20",
        "expand" => "M4 9V4h5M15 4h5v5M4 15v5h5m6 0h5v-5",
        "collapse" => "M9 4v5H4m11-5v5h5m-11 11v-5H4m11 5v-5h5",
        "compare" => "M12 2v20M9 5H4a1 1 0 0 0-1 1v12q0 1 1 1h5M15 5h5a1 1 0 0 1 1 1v12q0 1-1 1h-5",
        "play" => "M6 4q0-1 1-.5L20 11q1 .8 0 1.7L7 20.5q-1 .5-1-.5z",
        "pause" => "M5 4h5v16H5ZM14 4h5v16h-5z",
        "prev" => "M5 5v14M19 5 9 12l10 7z",
        "next" => "M19 5v14M5 5l10 7-10 7z",
        "mute" => "M3 9h4l5-4v14l-5-4H3zm13 1 5 5m0-5-5 5",
        "volume" => "M3 9h4l5-4v14l-5-4H3zm13-1a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14",
        "repeat" => "M17 2l3 3-3 3M4 11V9q0-4 5-4h11M7 22l-3-3 3-3m13-3v2q0 4-5 4H4",
        "pencil" => "M4 16 16 4q1-1 2 0l2 2q1 1 0 2L8 20l-5 1zM14 6l4 4",
        "trash" => "M4 6h16m-12 0V3h8v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
        "copy" => "M9 8h10q1 0 1 1v11H9ZM4 16V3h11",
        "select" => "M5 3 20 13l-7 1-3 7z",
        "hand" => {
            "M5 13V8q0-2 3-1v5-8q1-2 3 0v7-9q1-2 3 0v9-7q1-2 3 0v7-4q3-2 3 1v8q0 5-5 5h-4q-3 0-5-3l-4-6q1-2 3 1"
        }
        "undo" => "m8 5-5 5 5 5M3 10h11a6 6 0 0 1 0 12",
        "redo" => "m16 5 5 5-5 5M21 10H10a6 6 0 0 0 0 12",
        "fit" => "M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5M8 9h8v6H8z",
        "menu" => "M3 6h18M3 12h18M3 18h18",
        "side" => "M4 4h16q1 0 1 1v14q0 1-1 1H4q-1 0-1-1V5q0-1 1-1ZM9 4v16",
        "sideR" => "M4 4h16q1 0 1 1v14q0 1-1 1H4q-1 0-1-1V5q0-1 1-1ZM15 4v16",
        "text" => "M4 8V5h16v3M12 5v15M9 20h6",
        "camera" => {
            "M4 7h3l2-3h6l2 3h3q2 0 2 2v9q0 2-2 2H4q-2 0-2-2V9q0-2 2-2ZM12 9a4 4 0 1 0 .1 0"
        }
        "lock" => "M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 15v2",
        "globe" => "M12 3a9 9 0 1 0 .1 0M3 12h18M12 3q-8 9 0 18M12 3q8 9 0 18",
        "brush" => "M4 15q5-2 6 2 0 5-8 4 3-2 2-6Zm4-2L18 3q3-2 3 2L11 16",
        "keyboard" => {
            "M3 5h18v14H3zM6 9h.1m3 0h.1m3 0h.1m3 0h.1m3 0h.1M6 12h.1m3 0h.1m3 0h.1m3 0h.1m3 0h.1M8 15h8"
        }
        "sub" => "M3 4h18v16H3ZM6 13h4m3 0h5M6 16h7m3 0h2",
        "reset" => "M3 5v6h6M3 11a9 9 0 1 1 2 7",
        "warning" => "m12 3 10 18H2zM12 10v4M12 17h.1",
        "merge" => "M3 6h5v12H3zM16 6h5v12h-5zM8 12h8m-5-3-3 3 3 3m2-6 3 3-3 3",
        "sort" => "M8 5v15M4 9l4-4 4 4M16 19V4m-4 11 4 4 4-4",
        "compass" => "M12 2a10 10 0 1 0 .1 0Zm4.5 5.5-3 6-6 3 3-6Z",
        "stars" => {
            "M12 2c1.2 5.5 4.5 8.8 10 10-5.5 1.2-8.8 4.5-10 10C10.8 16.5 7.5 13.2 2 12 7.5 10.8 10.8 7.5 12 2Z"
        }
        "toolkit" => "m8 3 5 5-5 5-5-5zM18 4v6m-3-3h6M3 16h7v5H3zM17 14a3.5 3.5 0 1 0 .1 0",
        "newchat" => "M4 4h16v13H9l-5 4zM9 10h6m-3-3v6",
        "crop" => "M3 5h18v14H3zM8 15l3-4 2 2 3-5 3 7",
        "open" => "M15 4h5v5M20 4l-7 7M9 20H4v-5M4 20l7-7",
        "service" => {
            "M3 6h9m4 0h5M3 12h3m4 0h11M3 18h9m4 0h5M12 4h4v4h-4zM6 10h4v4H6zM12 16h4v4h-4z"
        }
        "question" => "M12 3a9 9 0 1 0 .1 0M9.2 9q0-2 2.8-2 3 0 3 2.5c0 2-3 1.8-3 4M12 17h.01",
        "palette" => {
            "M12 3a9 9 0 0 0 0 18c2.5 0 1-2 1-3q0-2 2-2h3q4 0 3-5-1-8-9-8ZM7 11h.2m3-4h.2m4 0h.2m3 4h.2"
        }
        "group" => "M7 4h5M4 7v5m16-5v5M7 20h5M2 2h5v5H2zm15 0h5v5h-5zM2 17h5v5H2zm15 0h5v5h-5z",
        "bubble" => {
            "M12 3C6 3 2 7 2 12c0 2.3 1 4.3 2.5 6L4 22l5-2q2 1 4 1c5 0 9-4 9-9S18 3 12 3ZM8 10h8m-8 4h5"
        }
        "memory" => {
            "M9 3a4 4 0 0 0-4 5 4 4 0 0 0 0 8 4 4 0 0 0 7 4 4 4 0 0 0 7-4 4 4 0 0 0 0-8 4 4 0 0 0-7-4 4 4 0 0 0-3-1ZM12 4v16M8 8q4 0 4 4m4 1q-4 0-4 4"
        }
        "bell" => "M4 17q2-2 2-7a6 6 0 0 1 12 0q0 5 2 7zM10 20q2 2 4 0",
        "aim" => "M12 4a8 8 0 1 0 .1 0M12 2v4m0 12v4m-10-10h4m12 0h4",
        "microphone" => {
            "M12 2q3 0 3 3v6a3 3 0 0 1-6 0V5q0-3 3-3ZM5 10v1a7 7 0 0 0 14 0v-1M12 18v3m-3 0h6"
        }
        "video" => "M6 4h12q3 0 3 3v10q0 3-3 3H6q-3 0-3-3V7q0-3 3-3Zm4 5 5 3-5 3Z",
        "homeOn" => {
            "M3 11Q3 9 5 8L11 3Q12 2 13 3L20 9Q21 10 21 11V19Q21 21 19 21H14V16Q12 14 10 16V21H5Q3 21 3 19Z"
        }
        "folder" => "M3 7V5Q3 4 5 4H9L12 7H19Q21 7 21 9V18Q21 20 19 20H5Q3 20 3 18ZM3 10H21",
        "headset" => {
            "M3 15V11a9 9 0 1 1 18 0v4M3 12q0-1 1-1h2q1 0 1 1v5H4q-1 0-1-1Zm18 0q0-1-1-1h-2q-1 0-1 1v5h3q1 0 1-1Zm0 4q0 5-8 5"
        }
        "map" => "M3 6L9 3L15 6L21 3V18L15 21L9 18L3 21ZM9 3V18M15 6V21",
        "sound" => "M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4",
        "circle" => "M12 3a9 9 0 1 0 .01 0",
        "tag" => "M4 4h8l9 9-8 8-9-9ZM8 8h.01",
        "assistant" => "M5 17 13 4M6 21 18 3M11 21 19 8",
        "filmstrip" => "M6 4h12q3 0 3 3v10q0 3-3 3H6q-3 0-3-3V7q0-3 3-3ZM3 9h18M8 4v5m5-5v5m5-5v5",
        _ => "M5 12h.2M12 12h.2M19 12h.2",
    };
    let path = if matches!(name, "homeOn" | "play" | "stars") {
        Shape::new().fill_svg(d, c(tone))
    } else {
        Shape::new().stroke_svg(
            d,
            if name == "more" { 3. } else { 1.75 },
            LineCap::Round,
            c(tone),
        )
    };
    canvas(path.view_box(24., 24.)).size(size, size)
}
