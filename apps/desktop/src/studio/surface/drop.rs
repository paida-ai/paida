use super::*;
use crate::canvas::{Id, Point};
use paida_ui::tokens::{font, radius};
use std::path::PathBuf;

pub(super) const MEDIA_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "mp4", "m4v", "mov", "webm", "mkv", "wav", "mp3", "m4a", "ogg",
    "flac", "aac",
];
pub(super) const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp"];
pub(super) const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv"];
pub(super) const AUDIO_EXTS: &[&str] = &["wav", "mp3", "m4a", "ogg", "flac", "aac"];

#[derive(Clone, Copy, Debug)]
pub(super) enum DropHover {
    Canvas { pos: Point, rejected: bool },
    Node { id: Id, rejected: bool },
}

impl Studio {
    pub(super) fn drop_files_on_canvas(&mut self, files: &[PathBuf], tx: &mut Tx) {
        self.editor.drop_hover = None;
        let screen = tx.drop_point().map(|p| [p.x, p.y]).unwrap_or_else(|| {
            let [w, h] = self.editor.viewport.get();
            [w * 0.5, h * 0.5]
        });
        let base = self.session.board.view.world(screen);
        for (idx, path) in files.iter().enumerate() {
            let world = [base[0] + idx as f32 * 40., base[1] + idx as f32 * 40.];
            if let Err(err) = self
                .session
                .queue_import_at(None, path.to_owned(), Some(world))
            {
                self.session.jobs.note(err);
                break;
            }
        }
        tx.wake_after(Duration::from_millis(50));
    }

    pub(super) fn drop_files_on_node(&mut self, id: Id, files: &[PathBuf], tx: &mut Tx) {
        self.editor.drop_hover = None;
        if let Some(first) = files.first()
            && let Err(err) = self
                .session
                .queue_import_at(Some(id), first.to_owned(), None)
        {
            self.session.jobs.note(err);
        }
        tx.wake_after(Duration::from_millis(50));
    }

    pub(super) fn reject_drop(&mut self, files: &[PathBuf], tx: &mut Tx) {
        self.editor.drop_hover = None;
        let ext_hint = files
            .first()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .unwrap_or("未知");
        self.session.jobs.note(format!(
            "不支持 .{ext_hint} 格式，请拖入常用图片、视频或音频"
        ));
        tx.instant();
    }
}

pub(super) fn attach_canvas_drop(page: El) -> El {
    page.accepts_extensions(MEDIA_EXTS)
        .on_drop_hover(|s: &mut Studio, over, tx| {
            if over {
                if let Some(p) = tx.drop_point() {
                    s.editor.drop_hover = Some(DropHover::Canvas {
                        pos: [p.x, p.y],
                        rejected: false,
                    });
                }
            } else if matches!(
                s.editor.drop_hover,
                Some(DropHover::Canvas {
                    rejected: false,
                    ..
                })
            ) {
                s.editor.drop_hover = None;
            }
            tx.instant();
        })
        .on_drop_move(|s: &mut Studio, p, tx| {
            s.editor.drop_hover = Some(DropHover::Canvas {
                pos: [p.x, p.y],
                rejected: false,
            });
            tx.instant();
        })
        .on_drop_rejected_hover(|s: &mut Studio, over, tx| {
            if over {
                if let Some(p) = tx.drop_point() {
                    s.editor.drop_hover = Some(DropHover::Canvas {
                        pos: [p.x, p.y],
                        rejected: true,
                    });
                }
            } else if matches!(
                s.editor.drop_hover,
                Some(DropHover::Canvas { rejected: true, .. })
            ) {
                s.editor.drop_hover = None;
            }
            tx.instant();
        })
        .on_drop_rejected(Studio::reject_drop)
        .on_drop_files(Studio::drop_files_on_canvas)
}

pub(super) fn attach_node_drop(el: El, id: Id, kind: Kind) -> El {
    let exts = match kind {
        Kind::Image => IMAGE_EXTS,
        Kind::Video => VIDEO_EXTS,
        Kind::Audio => AUDIO_EXTS,
        Kind::Text | Kind::Stage3D | Kind::Timeline => return el,
    };
    el.accepts_extensions(exts)
        .on_drop_hover(move |s: &mut Studio, over, tx| {
            if over {
                s.editor.drop_hover = Some(DropHover::Node {
                    id,
                    rejected: false,
                });
            } else if matches!(s.editor.drop_hover, Some(DropHover::Node { id: cur, rejected: false }) if cur == id) {
                s.editor.drop_hover = None;
            }
            tx.instant();
        })
        .on_drop_rejected_hover(move |s: &mut Studio, over, tx| {
            if over {
                s.editor.drop_hover = Some(DropHover::Node { id, rejected: true });
            } else if matches!(s.editor.drop_hover, Some(DropHover::Node { id: cur, rejected: true }) if cur == id) {
                s.editor.drop_hover = None;
            }
            tx.instant();
        })
        .on_drop_rejected(Studio::reject_drop)
        .on_drop_files(move |s: &mut Studio, files, tx| s.drop_files_on_node(id, files, tx))
}

pub(super) fn draw_indicator(s: &Studio, mut page: El) -> El {
    let Some(DropHover::Canvas { pos, rejected }) = s.editor.drop_hover else {
        return page;
    };
    let tint = if rejected { tone::DANGER } else { tone::BLUE };
    let msg = if rejected {
        "不支持此文件格式"
    } else {
        "松开导入到此处"
    };
    page = page.child(
        el().key("drop-indicator")
            .size(164., 42.)
            .absolute(pos[0] - 82., pos[1] - 21.)
            .center()
            .radius(radius::CONTROL)
            .fill(c(if rejected {
                tone::DANGER_BG
            } else {
                tone::ACCENT_SOFT
            }))
            .border(1.5, c(tint))
            .child(label(msg, font::BODY, tint)),
    );
    page
}

pub(super) fn draw_node_badge(
    s: &Studio,
    id: Id,
    kind: Kind,
    x: f32,
    y: f32,
    nw: f32,
    nh: f32,
    mut page: El,
) -> El {
    let Some(DropHover::Node { id: cur, rejected }) = s.editor.drop_hover else {
        return page;
    };
    if cur != id {
        return page;
    }
    let tint = if rejected { tone::DANGER } else { tone::BLUE };
    let text = if rejected {
        "格式不匹配"
    } else if kind == Kind::Video {
        "松开导入候选"
    } else if kind == Kind::Audio {
        "松开导入音频"
    } else {
        "松开替换图片"
    };
    page = page
        .child(
            el().size(nw + 8., nh + 8.)
                .absolute(x - 4., y - 4.)
                .radius(14.)
                .border(2., c(tint))
                .fill(c(tint).alpha(0.08)),
        )
        .child(
            el().size(116., 28.)
                .absolute(x + (nw - 116.) * 0.5, y + (nh - 28.) * 0.5)
                .center()
                .radius(14.)
                .fill(c(if rejected {
                    tone::DANGER_BG
                } else {
                    tone::ACCENT_SOFT
                }))
                .border(1., c(tint))
                .child(label(text, font::CAPTION, tint)),
        );
    page
}
