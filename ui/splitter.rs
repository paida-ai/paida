//! The 12-point drag target never changes size when the grip fades in.
use crate::{paint::*, tokens::*};
use rune::{Cursor, El};

pub fn rail(key: &str, label: &str, id: usize, height: f32, progress: f32, held: bool) -> El {
    let base = box_at(0., 0., space::SM, height)
        .key(key.to_owned())
        .role("separator")
        .label(label.to_owned())
        .cursor(Cursor::ResizeEw);
    if progress <= 0.001 {
        return base;
    }
    let length = 26. + progress * 19.;
    base.child(
        rect(
            4.5,
            (height - length) * 0.5,
            3.,
            length,
            1.5,
            if held { LINK } else { MUTED },
        )
        .key(format!("split-grip-{id}"))
        .layer_opacity(progress * if held { 1. } else { 0.76 }),
    )
}
