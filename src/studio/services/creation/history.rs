//! Collapsible left history rail with NO vertical divider line (per #11).
use super::super::{CreateMode, widgets};
use super::HistoryStatus;
use crate::studio::Studio;
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, el, row};

pub(super) fn render(s: &Studio, w: f32, h: f32, top_bar: f32) -> El {
    let cs = &s.gen_ui.creation;
    let mut rail = el()
        .key("creation-history-rail")
        .size(w, h - top_bar)
        .absolute(0., top_bar)
        .fill(c(NAV));

    if !cs.sidebar_open {
        return rail
            .child(
                widgets::icon_btn("create-rail-toggle", "side", "展开历史栏", false, |s, _| {
                    s.gen_ui.creation.sidebar_open = true;
                })
                .absolute(14., 10.),
            )
            .child(
                widgets::icon_btn(
                    "create-rail-home",
                    "home",
                    "返回首页",
                    false,
                    |s, _| {
                        s.gen_ui.close_page();
                        s.shell.home_visible = true;
                    },
                )
                .absolute(14., 52.),
            )
            .child(
                widgets::icon_btn(
                    "create-rail-img",
                    "image",
                    "图片生成",
                    cs.mode == CreateMode::Image,
                    |s, _| s.gen_ui.creation.set_mode(CreateMode::Image),
                )
                .absolute(14., 92.),
            )
            .child(
                widgets::icon_btn(
                    "create-rail-vid",
                    "video",
                    "视频生成",
                    cs.mode == CreateMode::Video,
                    |s, _| s.gen_ui.creation.set_mode(CreateMode::Video),
                )
                .absolute(14., 132.),
            );
    }

    rail = rail
        .child(
            row()
                .size(w - 60., 32.)
                .absolute(14., 10.)
                .gap(8.)
                .items_center()
                .child(mark(22.))
                .child(caption("生成工作台", font::CONTROL, font::BOLD, INK)),
        )
        .child(
            widgets::icon_btn("create-rail-toggle", "side", "收起历史栏", false, |s, _| {
                s.gen_ui.creation.sidebar_open = false;
            })
            .absolute(w - 42., 10.),
        )
        .child(
            widgets::secondary("create-back-home", "返回首页", w - 24., 32., |s, _| {
                s.gen_ui.close_page();
                s.shell.home_visible = true;
            })
            .absolute(12., 50.),
        )
        .child(label("本机生成历史（暂存）", font::CAPTION, LESS).absolute(14., 96.));

    let mut y = 122.;
    if cs.history.is_empty() && cs.active_job.is_none() {
        rail = rail.child(
            label("尚未发起生成\n结果暂存临时目录，退出自动清理", font::CAPTION, MUTED)
                .size(w - 28., 44.)
                .absolute(14., y),
        );
    }
    if let Some(job) = &cs.active_job {
        rail = rail.child(
            el().size(w - 24., 54.)
                .absolute(12., y)
                .radius(radius::CONTROL)
                .fill(c(ACCENT_SOFT))
                .child(widgets::status_dot(7., BLUE).absolute(10., 13.))
                .child(
                    caption(&job.prompt, font::CAPTION, font::MEDIUM, BLUE)
                        .size(w - 54., 18.)
                        .absolute(24., 7.)
                        .truncate(),
                )
                .child(
                    label(&job.stage, font::DETAIL, LESS)
                        .size(w - 54., 16.)
                        .absolute(24., 28.)
                        .truncate(),
                ),
        );
        y += 62.;
    }
    for entry in &cs.history {
        if y + 58. > h - top_bar - 16. {
            break;
        }
        let eid = entry.id;
        let dot = match entry.status {
            HistoryStatus::Succeeded => SUCCESS,
            HistoryStatus::Failed => DANGER,
            HistoryStatus::Cancelled => WARNING,
        };
        let status_text = match entry.status {
            HistoryStatus::Succeeded => {
                if entry.handed_off_node.is_some() {
                    "已入画布"
                } else {
                    "已完成"
                }
            }
            HistoryStatus::Failed => "失败",
            HistoryStatus::Cancelled => "已停止",
        };
        rail = rail.child(
            el().key(format!("history-item-{eid}"))
                .label(format!("复用 {}", entry.prompt))
                .button_role()
                .size(w - 24., 52.)
                .absolute(12., y)
                .radius(radius::CONTROL)
                .fill(c(CARD))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .child(widgets::status_dot(6., dot).absolute(10., 13.))
                .child(
                    label(&entry.prompt, font::CAPTION, INK)
                        .size(w - 54., 18.)
                        .absolute(22., 6.)
                        .truncate(),
                )
                .child(
                    icon(
                        if entry.mode == CreateMode::Video {
                            "video"
                        } else {
                            "image"
                        },
                        12.,
                        LESS,
                    )
                    .absolute(10., 29.),
                )
                .child(
                    label(format!("{status_text} · 点击恢复参数"), font::DETAIL, LESS)
                        .size(w - 54., 16.)
                        .absolute(26., 27.)
                        .truncate(),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(item) = s
                        .gen_ui
                        .creation
                        .history
                        .iter()
                        .find(|e| e.id == eid)
                        .cloned()
                    {
                        s.gen_ui.creation.restore_entry(&item);
                    }
                    tx.instant();
                }),
        );
        y += 58.;
    }
    rail
}
