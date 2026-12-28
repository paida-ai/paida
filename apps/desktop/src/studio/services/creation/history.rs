//! Borderless collapsible history rail restoring the 05 prototype layout.
use super::super::CreateMode;
use super::{HistoryEntry, HistoryStatus};
use crate::studio::Studio;
use paida_generation::ErrorKind;
use paida_ui::{controls, glyph::icon, paint::*, tokens::*};
use rune::{El, SurfaceFit, el};

pub(super) fn render(s: &Studio, w: f32, h: f32, top_bar: f32) -> El {
    let cs = &s.gen_ui.creation;
    let t = s.shell.history_rail.read(s.shell.history_collapsed);
    let small = w < 125.;
    let fade = ((w - 89.) / 109.).clamp(0., 1.);
    let body_h = (h - top_bar).max(0.);

    // Same CANVAS background as the page — zero separate fill, zero vertical divider.
    let mut rail = el()
        .key("creation-history-rail")
        .size(w, body_h)
        .absolute(0., top_bar)
        .clip_rounded(0.);

    let brand = controls::action(
        "maker-home",
        "返回首页",
        if small { 40. } else { 118. },
        40.,
        |s: &mut Studio, _| {
            s.gen_ui.close_page();
            s.shell.home_visible = true;
            s.shell.reset_hover();
        },
    )
    .child(mark(25.).absolute(7., 7.));
    rail = rail.child(
        if small {
            brand
        } else {
            brand.child(
                caption("拍嗒 AI", 19., font::BOLD, INK)
                    .layer_opacity(fade)
                    .absolute(40., 6.),
            )
        }
        .absolute(12., 14.),
    );

    rail = rail.child(
        controls::tool(
            "create-rail-toggle",
            "side",
            if s.shell.history_collapsed {
                "展开历史"
            } else {
                "收起历史"
            },
            metrics::HIT,
            metrics::HIT,
            controls::Style::Plain,
            |s: &mut Studio, _| {
                s.shell.history_collapsed = !s.shell.history_collapsed;
                s.gen_ui.creation.sidebar_open = !s.shell.history_collapsed;
            },
        )
        .absolute(w - 49., 21. + 40. * t),
    );

    for (i, (name, ic)) in [("新建创作", "newchat"), ("默认创作", "bubble")]
        .into_iter()
        .enumerate()
    {
        let key = format!("creation-fresh-{i}");
        let mut item = controls::action(
            &key,
            name,
            (w - 24.).max(36.),
            metrics::ROW,
            move |s: &mut Studio, _| {
                if i == 0 {
                    s.gen_ui.creation.fresh_draft();
                    s.reconcile_creation_selection();
                    s.refresh_creation_quote();
                } else {
                    s.gen_ui.creation.selected_history = None;
                    s.gen_ui.creation.popover = None;
                }
            },
        )
        .radius(radius::ELEMENT)
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(
            rect(6., 6., 24., 24., radius::SMALL, LAYER)
                .center()
                .child(icon(ic, 16., if i == 0 { INK } else { MUTED })),
        );
        if small {
            item = paida_ui::hint::<Studio>(item, &key, name);
        } else {
            item = item.child(txt(name, font::BODY, LESS, 39., 9.).layer_opacity(fade));
        }
        rail = rail.child(item.absolute(12., 78. + i as f32 * 40. + 21. * t));
    }

    let top = 173. + 21. * t;
    if cs.history.is_empty() && cs.active_job.is_none() && cs.recoverable.is_empty() && !small {
        rail = rail.child(txt("暂无历史创作", font::CAPTION, SUBTLE, 20., top).layer_opacity(fade));
    }

    let vh = (body_h - top - space::MD).max(0.);
    let mut list = rune::col()
        .key("creation-history-list")
        .size(w, vh)
        .absolute(0., top)
        .gap(5.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);

    if !cs.recoverable.is_empty() {
        let count = cs.recoverable.len();
        let mut cell = controls::action(
            "creation-recoverable-open",
            &format!("待核对 {count} 项"),
            (w - 24.).max(36.),
            44.,
            |s: &mut Studio, _| {
                s.bridge.menu = false;
                s.tasks_menu = true;
                s.tasks_filter_node = None;
            },
        )
        .radius(radius::CONTROL)
        .fill(c(WARNING_BG))
        .hover_fill(c(ROW.hover))
        .child(
            rect(5., 7., 30., 30., radius::SMALL, WARNING_BG)
                .center()
                .child(icon("warning", 15., WARNING)),
        );
        if !small {
            cell = cell.child(
                label(format!("待核对 · {count} 项"), font::BODY, WARNING)
                    .single_line()
                    .max_w((w - 84.).max(20.))
                    .truncate_fade()
                    .absolute(44., 12.),
            );
        }
        list = list.child(
            el().size(w, 44.)
                .shrink_by(0.)
                .child(cell.absolute(12., 0.)),
        );
    }

    if let Some(job) = &cs.active_job {
        let progress = crate::studio::tasks::LiveProgress::new(&job.stage, job.percent);
        let jid = job.id;
        let on = cs.selected_history == Some(jid);
        let jmode = job.mode;
        let prompt = job.shot.prompt_label(&job.prompt);
        let mut cell = controls::action(
            format!("creation-entry-{jid}"),
            prompt.as_ref(),
            (w - 24.).max(36.),
            56.,
            move |s: &mut Studio, _| {
                s.show_creation_history(jid, jmode);
            },
        )
        .radius(radius::CONTROL)
        .fill(if on {
            c(LAYER)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(c(ROW.hover))
        .child(
            rect(5., 11., 32., 34., radius::SMALL, ACCENT_SOFT)
                .center()
                .child(icon("clock", 16., BLUE)),
        );
        if !small {
            cell = cell
                .child(
                    label(prompt, font::BODY, INK)
                        .single_line()
                        .max_w((w - 84.).max(20.))
                        .truncate_fade()
                        .absolute(46., 7.),
                )
                .child(
                    txt(progress.fitted(w - 82.), font::MICRO, BLUE, 46., 30.)
                        .key("creation-history-stage")
                        .label(progress.text())
                        .single_line()
                        .max_w((w - 82.).max(28.))
                        .truncate_fade()
                        .layer_opacity(fade),
                );
        }
        list = list.child(
            el().size(w, 56.)
                .shrink_by(0.)
                .child(cell.absolute(12., 0.)),
        );
    }

    for entry in &cs.history {
        let eid = entry.id;
        let on = cs.selected_history == Some(eid);
        let emode = entry.mode;
        let status_txt = entry_caption(entry);
        let prompt = entry.prompt_label();
        let mut cell = controls::action(
            format!("creation-entry-{eid}"),
            &format!("{prompt} · {status_txt}"),
            (w - 24.).max(36.),
            56.,
            move |s: &mut Studio, _| {
                s.show_creation_history(eid, emode);
            },
        )
        .radius(radius::CONTROL)
        .fill(if on {
            c(LAYER)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(c(ROW.hover))
        .child(thumb(s, entry).absolute(5., 11.));
        if !small {
            cell = cell
                .child(
                    label(prompt, font::BODY, INK)
                        .single_line()
                        .max_w((w - 84.).max(20.))
                        .truncate_fade()
                        .absolute(46., 7.),
                )
                .child(
                    txt(status_txt, font::MICRO, MUTED, 46., 30.)
                        .single_line()
                        .max_w((w - 84.).max(20.))
                        .truncate_fade()
                        .layer_opacity(fade),
                );
        }
        list = list.child(
            el().size(w, 56.)
                .shrink_by(0.)
                .child(cell.absolute(12., 0.)),
        );
    }
    rail.child(list)
}

fn entry_caption(entry: &HistoryEntry) -> String {
    match entry.status {
        HistoryStatus::Succeeded if entry.handed_off_node.is_some() => "已添加到画布".into(),
        HistoryStatus::Succeeded if entry.mode == CreateMode::Video => {
            format!(
                "{} · {} 条",
                entry.params.capability.label(),
                entry.params.count.max(1)
            )
        }
        HistoryStatus::Succeeded => format!("{} 张", entry.params.count.max(1)),
        HistoryStatus::Failed if entry.error_kind == Some(ErrorKind::Rejected) => {
            "请求被拒绝".into()
        }
        HistoryStatus::RemoteFailed => "生成失败".into(),
        HistoryStatus::Failed => "状态不明".into(),
        HistoryStatus::Cancelled => "已停止".into(),
    }
}

fn thumb(s: &Studio, entry: &HistoryEntry) -> El {
    let base = el()
        .size(32., 34.)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL);
    match entry.status {
        HistoryStatus::Succeeded if entry.mode == CreateMode::Image => {
            if let Some(path) = &entry.temp_path {
                let handle = s
                    .pictures
                    .file_resized(path, [64., 68.], 1., SurfaceFit::Fill);
                if s.snapshot {
                    let _ = handle.wait();
                }
                return base
                    .fill(c(MEDIA))
                    .pixels_fit(handle.pixels(), SurfaceFit::Fill);
            }
            base.fill(c(LAYER))
                .center()
                .child(icon("image", 15., MUTED))
        }
        HistoryStatus::Succeeded => {
            if let Some(poster) = &entry.poster_path
                && poster.is_file()
            {
                let handle = s
                    .pictures
                    .file_resized(poster, [64., 68.], 1., SurfaceFit::Fill);
                if s.snapshot {
                    let _ = handle.wait();
                }
                return base
                    .fill(c(MEDIA))
                    .pixels_fit(handle.pixels(), SurfaceFit::Fill);
            }
            base.fill(c(MEDIA))
                .center()
                .child(icon("play", 13., ON_MEDIA))
        }
        HistoryStatus::Failed if entry.error_kind == Some(ErrorKind::Rejected) => base
            .fill(c(WARNING_BG))
            .center()
            .child(icon("warning", 14., WARNING)),
        HistoryStatus::Failed | HistoryStatus::RemoteFailed => base
            .fill(c(DANGER_BG))
            .center()
            .child(icon("warning", 14., DANGER)),
        HistoryStatus::Cancelled => base
            .fill(c(WARNING_BG))
            .center()
            .child(icon("clock", 14., WARNING)),
    }
}

impl Studio {
    /// Open the correct draft first. Restoring the saved draft afterwards
    /// would overwrite the entry the operator picked in the task centre.
    pub(in crate::studio) fn show_creation_history(&mut self, id: u64, mode: CreateMode) {
        self.open_creation(mode);
        if self.gen_ui.page() != Some(mode) {
            return;
        }
        self.gen_ui.creation.stop_preview();
        self.gen_ui.creation.selected_history = Some(id);
        self.gen_ui.creation.popover = None;
    }
}
