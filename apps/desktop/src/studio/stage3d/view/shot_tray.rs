//! 1:1 Jimeng-aligned floating `镜头素材` (Shot Tray) card docked bottom-right
//! inside the viewport above the XYZ orientation gizmo.
use crate::studio::{Studio, controls::glyph};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, ScrollSpec, SurfaceFit, Tx, col, el, row};

pub(super) fn draw(s: &Studio, x: f32, y: f32) -> El {
    let w = 232.0;
    let collapsed = s.stage3d.ui.shot_tray_collapsed;
    let h = if collapsed { 34.0 } else { 258.0 };
    let shots = &s.stage3d.ui.shot_tray;
    let sel_count = shots.iter().filter(|sh| sh.selected).count();

    // 1:1 Jimeng clean header: `[image] 镜头素材      [v] [×]` (`jm_deep_15_shot_tray.png`)
    let header = row()
        .absolute(0.0, 0.0)
        .size(w, 34.0)
        .px(10.0)
        .gap(5.0)
        .items_center()
        .child(glyph("image", 13.0, tone::ON_MEDIA))
        .child(caption(
            "镜头素材",
            font::MICRO,
            font::MEDIUM,
            tone::ON_MEDIA,
        ))
        .child(el().grow(1.0))
        .child(
            paida_ui::controls::action(
                "stage3d-tray-generation",
                "用选中机位准备生成提案",
                58.,
                22.,
                |s: &mut Studio, tx| s.stage_proposal_sources(true, tx),
            )
            .center()
            .radius(radius::SMALL)
            .fill(c(tone::MEDIA_BUTTON))
            .hover_fill(c(tone::BLUE))
            .press_fill(c(tone::SCRIM))
            .child(caption(
                "准备提案",
                font::MICRO,
                font::MEDIUM,
                tone::ON_MEDIA,
            )),
        )
        .child(
            el().key("stage3d-tray-collapse")
                .button_role()
                .label(if collapsed {
                    "展开镜头素材"
                } else {
                    "折叠镜头素材"
                })
                .size(20.0, 20.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::MEDIA_BUTTON))
                .cursor(Cursor::Pointer)
                .child(glyph(
                    if collapsed { "up" } else { "drop" },
                    10.0,
                    tone::MEDIA_DIM,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.shot_tray_collapsed = !s.stage3d.ui.shot_tray_collapsed;
                    tx.instant();
                }),
        )
        .child(
            el().key("stage3d-tray-close")
                .button_role()
                .label("关闭镜头素材")
                .size(20.0, 20.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::MEDIA_BUTTON))
                .cursor(Cursor::Pointer)
                .child(glyph("close", 10.5, tone::MEDIA_DIM))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.shot_tray_open = false;
                    tx.instant();
                }),
        );

    if collapsed {
        return el()
            .key("stage3d-shot-tray")
            .absolute(x, y)
            .size(w, h)
            .radius(10.0)
            .fill(c(tone::SCRIM).alpha(0.88))
            .border(1.0, c(tone::ON_MEDIA).alpha(0.10))
            .hit()
            .child(header);
    }

    let subbar = row()
        .absolute(0.0, 34.0)
        .size(w, 22.0)
        .px(10.0)
        .items_center()
        .child(
            el().key("stage3d-tray-select-all")
                .button_role()
                .label("全选")
                .cursor(Cursor::Pointer)
                .child(caption("全选", 10.0, font::NORMAL, tone::MEDIA_DIM))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    let all_on = s.stage3d.ui.shot_tray.iter().all(|sh| sh.selected);
                    for sh in &mut s.stage3d.ui.shot_tray {
                        sh.selected = !all_on;
                    }
                    tx.instant();
                }),
        )
        .child(el().grow(1.0))
        .child(
            el().key("stage3d-tray-depth")
                .button_role()
                .label("同步输出深度图")
                .h(18.0)
                .px(5.0)
                .center()
                .radius(4.0)
                .fill(c(if s.stage3d.ui.include_depth {
                    tone::BLUE
                } else {
                    tone::SCRIM
                }))
                .cursor(Cursor::Pointer)
                .child(caption(
                    "深度",
                    9.0,
                    font::MEDIUM,
                    if s.stage3d.ui.include_depth {
                        tone::ON_PRIMARY
                    } else {
                        tone::MEDIA_DIM
                    },
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.include_depth = !s.stage3d.ui.include_depth;
                    tx.instant();
                }),
        )
        .child(el().size(6.0, 1.0))
        .child(caption(
            format!("已选择 {sel_count} 张"),
            10.0,
            font::NORMAL,
            tone::MEDIA_DIM,
        ));

    let body = if shots.is_empty() {
        el().absolute(10.0, 62.0)
            .size(w - 20.0, 148.0)
            .center()
            .child(
                caption(
                    "还没有素材。点击右上角「拍摄」，保存当前机位画面。",
                    10.5,
                    font::NORMAL,
                    tone::MEDIA_DIM,
                )
                .w(w - 36.0)
                .wrap(),
            )
    } else {
        let mut grid = col().w(w - 24.0).gap(6.0);
        for pair in shots.chunks(2) {
            let mut r = row().gap(6.0);
            for sh in pair {
                let sid = sh.id;
                let selected = sh.selected;
                let mut tile = el()
                    .key(format!("stage3d-tray-item-{sid}"))
                    .button_role()
                    .label(sh.title.clone())
                    .size(98.0, 64.0)
                    .radius(radius::SMALL)
                    .clip_rounded(radius::SMALL)
                    .fill(c(tone::MEDIA_TILE))
                    .border(
                        if selected { 1.5 } else { 1.0 },
                        c(if selected {
                            tone::MEDIA_ACTIVE
                        } else {
                            tone::ON_MEDIA
                        })
                        .alpha(if selected { 0.95 } else { 0.16 }),
                    )
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        if let Some(item) = s.stage3d.ui.shot_tray.iter_mut().find(|i| i.id == sid)
                        {
                            item.selected = !item.selected;
                        }
                        tx.instant();
                    });
                let px = s.source_picture(&sh.file, 160.0).pixels().clone();
                tile = tile.child(
                    el().absolute(0.0, 0.0)
                        .size(98.0, 64.0)
                        .pixels_fit(&px, SurfaceFit::Fill),
                );
                tile = tile.child(
                    el().absolute(4.0, 44.0)
                        .h(16.0)
                        .px(5.0)
                        .center()
                        .radius(4.0)
                        .fill(c(tone::SCRIM).alpha(0.75))
                        .child(caption(&sh.camera_name, 9.0, font::MEDIUM, tone::ON_MEDIA)),
                );
                r = r.child(tile);
            }
            grid = grid.child(r);
        }
        el().absolute(10.0, 60.0)
            .size(w - 20.0, 152.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(0.0)
            .child(grid)
    };

    let footer = row()
        .absolute(10.0, h - 38.0)
        .size(w - 20.0, 28.0)
        .gap(6.0)
        .items_center()
        .child(
            el().key("stage3d-tray-clear")
                .button_role()
                .label("清空素材栏")
                .size(28.0, 28.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(tone::MEDIA_BUTTON))
                .hover(c(tone::SCRIM))
                .cursor(Cursor::Pointer)
                .child(glyph("trash", 12.0, tone::MEDIA_DIM))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.shot_tray.retain(|sh| !sh.selected);
                    tx.instant();
                }),
        )
        .child(
            el().key("stage3d-tray-export")
                .button_role()
                .label("导出选中素材到本地")
                .size(28.0, 28.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(tone::MEDIA_BUTTON))
                .hover(c(tone::SCRIM))
                .cursor(Cursor::Pointer)
                .child(glyph("download", 12.0, tone::MEDIA_DIM))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    let files: Vec<std::path::PathBuf> = s
                        .stage3d
                        .ui
                        .shot_tray
                        .iter()
                        .filter(|sh| sh.selected)
                        .map(|sh| sh.file.clone())
                        .collect();
                    if files.is_empty() {
                        s.stage3d.set_notice("请先勾选要导出的镜头素材");
                    } else {
                        let out_dir = s.session.root.join("exports");
                        let _ = std::fs::create_dir_all(&out_dir);
                        let mut saved = 0usize;
                        for src in files {
                            let abs = if src.is_absolute() {
                                src
                            } else {
                                s.session.root.join(&src)
                            };
                            if let Some(name) = abs.file_name()
                                && std::fs::copy(&abs, out_dir.join(name)).is_ok()
                            {
                                saved += 1;
                            }
                        }
                        s.stage3d
                            .set_notice(format!("已导出 {saved} 张镜头素材至项目 exports/"));
                    }
                    tx.instant();
                }),
        )
        .child(
            el().key("stage3d-tray-shoot-more")
                .button_role()
                .label("添加到画布")
                .grow(1.0)
                .h(28.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(tone::MEDIA_BUTTON))
                .hover(c(tone::BLUE))
                .cursor(Cursor::Pointer)
                .child(caption(
                    if sel_count > 0 {
                        format!("添加到画布 ({sel_count})")
                    } else {
                        "添加到画布".into()
                    },
                    font::MICRO,
                    font::MEDIUM,
                    tone::ON_MEDIA,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    let selected_nodes: Vec<u64> = s
                        .stage3d
                        .ui
                        .shot_tray
                        .iter()
                        .filter(|sh| sh.selected)
                        .map(|sh| sh.node_id)
                        .collect();
                    if selected_nodes.is_empty() {
                        s.stage_capture_now();
                    } else {
                        let mut added = 0usize;
                        for nid in selected_nodes {
                            if s.session.duplicate(nid).is_ok() {
                                added += 1;
                            }
                        }
                        if added > 0 {
                            s.stage3d
                                .set_notice(format!("已将 {added} 张选中镜头素材添加到画布"));
                        }
                    }
                    tx.instant();
                }),
        );

    el().key("stage3d-shot-tray")
        .absolute(x, y)
        .size(w, h)
        .radius(10.0)
        .fill(c(tone::SCRIM).alpha(0.88))
        .border(1.0, c(tone::ON_MEDIA).alpha(0.10))
        .hit()
        .child(header)
        .child(subbar)
        .child(
            el().absolute(0.0, 56.0)
                .size(w, 1.0)
                .fill(c(tone::ON_MEDIA).alpha(0.08)),
        )
        .child(body)
        .child(
            el().absolute(0.0, h - 44.0)
                .size(w, 1.0)
                .fill(c(tone::ON_MEDIA).alpha(0.08)),
        )
        .child(footer)
}
