//! 1:1 Jimeng-aligned Left-Panel `版本历史` view: swaps into the left sidebar
//! without blocking the 3D viewport with a modal scrim. Supports restoring any
//! immutable `StageSnapshot` (single-undo) or resending the shot to the canvas.
use crate::studio::{Studio, controls::glyph};
use paida_core::stage3d::StageHistoryKind;
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, ScrollSpec, SurfaceFit, Tx, col, el, row};

pub fn draw_left_panel(s: &Studio, w: f32, h: f32) -> El {
    let inner_w = (w - 20.0).max(120.0);
    let entries = s
        .stage3d
        .ui
        .open_node_id
        .and_then(|nid| s.session.stage_list_history(nid).ok())
        .unwrap_or_default();

    let header = row()
        .absolute(0.0, 0.0)
        .size(w, 36.0)
        .px(12.0)
        .items_center()
        .gap(6.0)
        .child(glyph("clock", 13.0, tone::SECONDARY))
        .child(caption("版本历史", font::CAPTION, font::MEDIUM, tone::INK));

    let hint = caption(
        "选择一个拍摄快照进行恢复或重发。应用前当前草稿不会改变。",
        font::MICRO,
        font::NORMAL,
        tone::MUTED,
    )
    .w(inner_w)
    .wrap()
    .absolute(10.0, 38.0);

    let back_btn = el()
        .key("stage3d-history-close")
        .button_role()
        .label("返回编辑")
        .absolute(10.0, 78.0)
        .size(inner_w, 30.0)
        .center()
        .radius(radius::ELEMENT)
        .fill(c(tone::CARD))
        .hover(c(tone::HOVER))
        .border(1.0, c(tone::EDGE))
        .cursor(Cursor::Pointer)
        .child(caption("返回编辑", font::MICRO, font::MEDIUM, tone::INK))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.stage3d.ui.history_open = false;
            tx.instant();
        });

    let selected_snap = s
        .stage3d
        .ui
        .selected_history_id
        .as_deref()
        .and_then(|id| entries.iter().find(|e| e.id == id))
        .or_else(|| entries.last())
        .map(|e| (e.id.clone(), e.snapshot_id.clone()));

    let mut list = col().w(inner_w - 4.0).gap(8.0);
    if entries.is_empty() {
        list = list.child(caption(
            "暂无已保存的快照版本",
            font::MICRO,
            font::NORMAL,
            tone::MUTED,
        ));
    } else {
        for entry in entries.into_iter().rev() {
            let eid = entry.id.clone();
            let eid_sel = entry.id.clone();
            let snap_id = entry.snapshot_id.clone();
            let is_sel = selected_snap
                .as_ref()
                .is_some_and(|(id, _)| id == &entry.id);
            let kind_label = match entry.kind {
                StageHistoryKind::Photo => "静态拍摄",
                StageHistoryKind::Depth => "深度图",
                StageHistoryKind::Video => "预演视频",
            };
            let card_w = inner_w - 4.0;
            let mut card = col()
                .key(format!("stage3d-hist-card-{eid}"))
                .w(card_w)
                .px(8.0)
                .py(8.0)
                .gap(6.0)
                .radius(radius::ELEMENT)
                .fill(c(tone::CARD))
                .border(
                    if is_sel { 1.5 } else { 1.0 },
                    c(if is_sel { tone::BLUE } else { tone::EDGE_SOFT }),
                )
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.selected_history_id = Some(eid_sel.clone());
                    tx.instant();
                });

            if entry.kind != StageHistoryKind::Video && s.session.root.join(&entry.file).is_file() {
                let px = s.source_picture(&entry.file, 180.0).pixels().clone();
                card = card.child(
                    el().size((card_w - 16.0).max(40.0), 86.0)
                        .radius(radius::SMALL)
                        .clip_rounded(radius::SMALL)
                        .fill(c(tone::MEDIA_TILE))
                        .pixels_fit(&px, SurfaceFit::Fill),
                );
            }

            let btn_w = ((card_w - 22.0) * 0.5).floor();
            card = card
                .child(
                    row()
                        .gap(5.0)
                        .items_center()
                        .child(glyph(
                            if entry.kind == StageHistoryKind::Video {
                                "film"
                            } else {
                                "camera"
                            },
                            11.5,
                            tone::SECONDARY,
                        ))
                        .child(caption(
                            format!("{} · {kind_label}", entry.camera_name),
                            font::MICRO,
                            font::MEDIUM,
                            tone::INK,
                        )),
                )
                .child(
                    caption(
                        entry.prompt.chars().take(64).collect::<String>(),
                        9.5,
                        font::NORMAL,
                        tone::MUTED,
                    )
                    .w((card_w - 16.0).max(40.0))
                    .wrap(),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            el().key(format!("stage3d-hist-restore-{eid}"))
                                .button_role()
                                .label("应用此版本")
                                .size(btn_w, 24.0)
                                .center()
                                .radius(radius::SMALL)
                                .fill(c(tone::PAPER))
                                .hover(c(tone::HOVER))
                                .border(1.0, c(tone::EDGE))
                                .cursor(Cursor::Pointer)
                                .child(caption("应用版本", font::MICRO, font::MEDIUM, tone::INK))
                                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                    if let Some(nid) = s.stage3d.ui.open_node_id {
                                        match s.stage_flush_pending().and_then(|()| {
                                            s.session.stage_snapshot_restore(nid, &snap_id)
                                        }) {
                                            Ok(_) => {
                                                s.stage_reload_if_open();
                                                s.stage3d
                                                    .set_notice("已恢复该拍摄快照（可单步撤销）");
                                            }
                                            Err(e) => {
                                                s.stage3d.set_notice(format!("恢复失败：{e}"))
                                            }
                                        }
                                    }
                                    tx.instant();
                                }),
                        )
                        .child(
                            el().key(format!("stage3d-hist-resend-{eid}"))
                                .button_role()
                                .label("重发到画布")
                                .size(btn_w, 24.0)
                                .center()
                                .radius(radius::SMALL)
                                .fill(c(tone::ACCENT_ACTIVE))
                                .hover(c(tone::HOVER))
                                .cursor(Cursor::Pointer)
                                .child(caption("重发画布", font::MICRO, font::MEDIUM, tone::BLUE))
                                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                    if let Some(nid) = s.stage3d.ui.open_node_id {
                                        match s.session.stage_history_resend(nid, &eid) {
                                            Ok(_) => s.stage3d.set_notice("已重新发送到画布"),
                                            Err(e) => {
                                                s.stage3d.set_notice(format!("重发失败：{e}"))
                                            }
                                        }
                                    }
                                    tx.instant();
                                }),
                        ),
                );
            list = list.child(card);
        }
    }

    // Jimeng bottom-pinned full-width `应用此版本` button (`jimeng_11_history.png`)
    let can_apply = selected_snap.is_some();
    let apply_snap_id = selected_snap.map(|(_, sid)| sid);
    let mut bottom_apply = el()
        .key("stage3d-history-apply-selected")
        .button_role()
        .label("应用此版本")
        .absolute(10.0, (h - 42.0).max(160.0))
        .size(inner_w, 32.0)
        .center()
        .radius(radius::ELEMENT)
        .fill(c(if can_apply { tone::INK } else { tone::CARD }))
        .border(1.0, c(tone::EDGE))
        .child(caption(
            "应用此版本",
            font::MICRO,
            font::MEDIUM,
            if can_apply {
                tone::ON_PRIMARY
            } else {
                tone::DISABLED
            },
        ));
    if let Some(sid) = apply_snap_id {
        bottom_apply = bottom_apply
            .hover(c(tone::EMPHASIS_HOVER))
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if let Some(nid) = s.stage3d.ui.open_node_id {
                    match s
                        .stage_flush_pending()
                        .and_then(|()| s.session.stage_snapshot_restore(nid, &sid))
                    {
                        Ok(_) => {
                            s.stage_reload_if_open();
                            s.stage3d.ui.history_open = false;
                            s.stage3d.set_notice("已应用所选快照版本（可单步撤销）");
                        }
                        Err(e) => s.stage3d.set_notice(format!("恢复失败：{e}")),
                    }
                }
                tx.instant();
            });
    }

    el().key("stage3d-history-drawer")
        .size(w, h)
        .fill(c(tone::PANEL_SIDE))
        .child(el().absolute(w - 1.0, 0.0).size(1.0, h).fill(c(tone::EDGE)))
        .child(header)
        .child(hint)
        .child(back_btn)
        .child(
            el().key("stage3d-history-scroll")
                .absolute(10.0, 118.0)
                .size(inner_w, (h - 170.0).max(80.0))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .clip_rounded(0.0)
                .child(list),
        )
        .child(bottom_apply)
}
