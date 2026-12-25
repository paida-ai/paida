//! Media actions share a single row. Switch to labelled icon buttons when a
//! floating conversation leaves too little room for the full captions.
use super::*;
use paida_ui::controls::{self as kit, Style};
use tone::{metrics, radius, space};

impl Studio {
    pub(in crate::studio) fn previewing_still(&self) -> Option<&Node> {
        if !self.draft.preview || self.draft.owner != self.current() {
            return None;
        }
        self.board.get(self.draft.owner?).filter(|node| {
            node.kind == Kind::Image && node.image.is_some() && node.camera().is_none()
        })
    }

    pub(in crate::studio) fn close_still(&mut self, tx: &mut Tx) {
        self.draft.preview = false;
        tx.focus("media-preview", false);
        tx.instant();
    }

    pub(in crate::studio) fn still_preview(&self, w: f32, h: f32) -> Option<El> {
        let node = self.previewing_still()?;
        let image = self.flat_image(node.id, node.image.as_deref()?, [w, h], true);
        let button = kit::tool(
            "close-still-preview",
            "collapse",
            "返回原节点 · Esc",
            metrics::ROW,
            metrics::ROW,
            Style::Media,
            Studio::close_still,
        )
        .radius(radius::TILE)
        .fill(c(tone::MEDIA_BUTTON).alpha(0.86));
        Some(
            el().key("still-preview")
                .role("dialog")
                .label(format!("图片预览 · {}", node.title))
                .size(w, h)
                .fill(c(tone::MEDIA_TILE))
                .child(image)
                .child(button.absolute(w - metrics::ROW - space::LG, h - metrics::ROW - space::LG)),
        )
    }
}

fn act(
    compact: bool,
    key: &str,
    cap: &str,
    ico: &str,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    if compact {
        return icon(key, ico, cap, false, f);
    }
    row()
        .key(key.to_string())
        .button_role()
        .label(cap.to_string())
        .gap(tone::space::XXS)
        .items_center()
        .h(tone::metrics::HIT)
        .px(tone::space::XS)
        .radius(tone::radius::ELEMENT)
        .cursor(Cursor::Pointer)
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .child(paida_ui::glyph::scaled(ico, tone::font::SECTION, tone::INK))
        .child(label(cap, tone::font::CAPTION, tone::INK).single_line())
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            f(s, tx);
        })
}
pub(super) fn tools(compact: bool, n: &Node, pending_count: usize, recoverable_count: usize) -> El {
    let id = n.id;
    let pending = pending_count > 0;
    let mut bar = row()
        .items_center()
        .gap(2.)
        .padding(tone::space::XXS)
        .h(tone::metrics::COMMAND)
        .key("shot-tools")
        .radius(tone::radius::MENU)
        .fill(c(tone::SURF))
        .border(tone::space::HAIR, c(tone::EDGE_SOFT))
        .elevation(tone::BUTTON_SHADOW);
    if n.kind == Kind::Image && n.image.is_some() {
        if n.camera().is_some() {
            bar = bar
                .child(act(
                    compact,
                    "orbit-open",
                    "取景",
                    "expand",
                    move |s, _| s.open_sheet(id, lab::Entry::Viewer, true),
                ))
                .child(act(
                    compact,
                    "orbit-photo",
                    "拍照",
                    "camera",
                    move |s, _| {
                        if s.lab.in_card(id) {
                            s.submit_picture(false)
                        } else {
                            s.open_sheet(id, lab::Entry::Viewer, true)
                        }
                    },
                ));
        } else {
            bar = bar
                .child(act(
                    compact,
                    "image-edit",
                    "局部修改",
                    "brush",
                    move |s, _| s.open_sheet(id, lab::Entry::Edit, true),
                ))
                .child(act(
                    compact,
                    "image-generate",
                    if pending {
                        "停止生成"
                    } else {
                        "生成新图"
                    },
                    if pending { "close" } else { "star" },
                    move |s, _| s.open_generation(id),
                ))
                .child(act(
                    compact,
                    "image-scene",
                    "3D 场景",
                    "pano",
                    move |s, _| s.open_sheet(id, lab::Entry::Scene, true),
                ))
                .child(icon(
                    "replace",
                    "import",
                    "替换图片",
                    false,
                    move |s, tx| s.pick(Some(id), tx),
                ));
        }
        if n.camera().is_none() {
            bar = bar.child(icon(
                "media-preview",
                "expand",
                "放大预览图片",
                false,
                move |s, tx| {
                    if s.draft.owner == Some(id) {
                        s.sync_text();
                        s.deck.stop();
                        s.reconcile();
                        s.draft.preview = true;
                        tx.focus("close-still-preview", false);
                    }
                },
            ));
        }
        return bar
            .child(el().size(1., 16.).fill(c(tone::OUTLINE)))
            .child(icon("clone", "copy", "复制节点", false, move |s, _| {
                s.duplicate(id)
            }))
            .child(icon(
                "download",
                "export",
                "导出素材",
                false,
                move |s, tx| s.download(id, tx),
            ))
            .child(icon(
                "delete-node",
                "trash",
                "移除节点",
                false,
                |s, _| s.delete_selection(),
            ));
    }
    if n.kind == Kind::Audio && pending {
        bar = bar.child(act(
            compact,
            "audio-generate",
            "停止生成",
            "close",
            move |s, _| s.open_audio_generation(id),
        ));
    }
    if n.kind == Kind::Video && (!n.roll.is_empty() || pending_count > 0 || recoverable_count > 0) {
        bar = bar.child(act(
            compact,
            &format!("video-takes-{id}"),
            &format!("候选 ({})", n.roll.len()),
            "compare",
            move |s, _| {
                s.compare = Some((id, 0));
                s.compare_grid = false;
                s.deck.stop();
                s.reconcile();
            },
        ));
    }
    if n.kind != Kind::Text {
        bar = bar.child(act(
            compact,
            "replace",
            match n.kind {
                Kind::Video => "导入候选",
                Kind::Audio if n.audio.is_some() => "替换音频",
                Kind::Audio => "导入音频",
                _ if n.image.is_some() => "替换图片",
                _ => "导入图片",
            },
            "import",
            move |s, tx| s.pick(Some(id), tx),
        ));
    }
    if n.kind == Kind::Audio && n.audio.is_some() {
        bar = bar.child(icon(
            "reveal-audio",
            "folder",
            "在文件夹中显示 WAV",
            false,
            move |s, tx| s.reveal_audio_file(id, tx),
        ));
        bar = bar.child(icon(
            "copy-audio-path",
            "link",
            "复制 WAV 相对路径",
            false,
            move |s, tx| s.copy_audio_relative_path(id, tx),
        ));
    }
    if n.kind == Kind::Video && n.roll.main().is_some() {
        bar = bar.child(icon(
            "media-preview",
            "expand",
            "放大预览视频",
            false,
            move |s, _| {
                if let Some(clip) = s.board.get(id).and_then(|node| s.visible_clip(node)) {
                    let target = Target {
                        node: id,
                        take: clip.id,
                    };
                    s.deck.enlarge(target);
                    s.reconcile();
                }
            },
        ));
    }
    bar = bar.child(act(
        compact,
        "clone",
        "复制节点",
        "copy",
        move |s, _| s.duplicate(id),
    ));
    if n.roll.main().is_some() || n.image.is_some() || n.audio.is_some() {
        bar = bar.child(act(
            compact,
            "download",
            "导出",
            "export",
            move |s, tx| s.download(id, tx),
        ));
    }
    bar.child(el().size(1., 17.).fill(c(tone::OUTLINE)))
        .child(icon(
            "delete-node",
            "trash",
            "移除节点",
            false,
            |s, _| s.delete_selection(),
        ))
}
