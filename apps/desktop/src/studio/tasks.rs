//! 05-baseline aligned Task Center popover for canvas & standalone generation tasks.
//! Read-only reconciliation only (`Operation::TaskReconcile` / `recover_receipt` GET).
//! Never sends POST requests automatically and never displays URLs, API keys, or host paths.
mod progress;
#[cfg(test)]
mod tests;
pub(super) use progress::LiveProgress;

use super::controls::shell;
use super::*;
use crate::canvas::Kind;
use crate::studio::shell::Stage;
use paida_core::jobs::Receipt;
use paida_service::{
    Operation,
    operations::{Task, TaskReconcile},
};
use paida_ui::{
    appearance::Elevation,
    glyph::icon as glyph,
    paint::{caption, trim},
};
use rune::{Cursor, El, ScrollSpec, col, el, row};

/// Redact URLs, credential tokens, and absolute host paths before rendering or persisting.
pub(super) fn sanitize_text(raw: &str) -> String {
    let flat = raw.replace(['\r', '\n', '\t'], " ");
    flat.split(' ')
        .filter(|w| !w.is_empty())
        .map(|token| {
            let trimmed = token.trim_matches(|c: char| {
                matches!(
                    c,
                    '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
                )
            });
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("http://")
                || lower.starts_with("https://")
                || lower.contains("://")
            {
                "[URL]"
            } else if lower.starts_with("bearer:")
                || lower.starts_with("sk-")
                || lower.starts_with("aiza")
                || lower.starts_with("key-")
                || lower.starts_with("rk-")
                || lower.starts_with("ak-")
                || lower.starts_with("pk_")
            {
                "[REDACTED]"
            } else if trimmed.starts_with("/Users/")
                || trimmed.starts_with("/home/")
                || trimmed.starts_with("/tmp/")
                || trimmed.starts_with("/var/")
                || trimmed.starts_with("/etc/")
                || trimmed.starts_with("/private/")
                || trimmed.starts_with("\\\\")
                || (trimmed.len() >= 3
                    && trimmed.as_bytes()[0].is_ascii_alphabetic()
                    && trimmed.as_bytes()[1] == b':'
                    && matches!(trimmed.as_bytes()[2], b'\\' | b'/'))
            {
                "[PATH]"
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

pub(super) fn badge_counts(s: &Studio) -> (usize, usize) {
    let all = s.session.list_tasks(true, false);
    let mut running = all
        .iter()
        .filter(|r| matches!(r.status, "running" | "stopping"))
        .count();
    let mut recoverable = all.iter().filter(|r| r.recoverable).count();
    if s.gen_ui.creation.active_job.is_some() {
        running += 1;
    }
    running += s.gen_ui.creation.recovering.len();
    recoverable += s.gen_ui.creation.recoverable.len();
    (running, recoverable)
}

pub(super) fn menu_button(s: &Studio, right_x: f32, header_y: f32) -> El {
    let (running, recoverable) = badge_counts(s);
    let bw = if recoverable >= 10 {
        tone::metrics::TASKS_MAX_WIDTH
    } else if recoverable > 0 {
        98.
    } else if running > 0 {
        86.
    } else {
        76.
    };
    let drama = s.drama_canvas();
    let height = if drama {
        tone::metrics::ROW
    } else {
        tone::metrics::HIT
    };
    let surface = if drama { tone::drama::BAR } else { tone::PANEL };
    let ink = if drama { tone::INK } else { tone::SECONDARY };
    let mut btn = row()
        .key("tasks-menu")
        .label(if recoverable > 0 {
            format!("任务中心（{recoverable} 项待核对）")
        } else if running > 0 {
            format!("任务中心（{running} 项进行中）")
        } else {
            "任务中心".into()
        })
        .button_role()
        .absolute(right_x - bw, header_y)
        .size(bw, height)
        .gap(5.)
        .center()
        .fill(c(if s.tasks_menu {
            tone::ACCENT_SOFT
        } else {
            surface
        }))
        .border(
            1.,
            c(if recoverable > 0 {
                tone::WARNING
            } else if s.tasks_menu {
                tone::BLUE
            } else {
                if drama {
                    tone::drama::BAR_EDGE
                } else {
                    tone::EDGE
                }
            }),
        )
        .hover(c(tone::ACCENT_ACTIVE))
        .press(c(tone::ROW.pressed))
        .radius(if drama {
            tone::radius::ELEMENT
        } else {
            height * 0.5
        })
        .cursor(Cursor::Pointer)
        .child(paida_ui::glyph::scaled(
            "task-compact",
            tone::metrics::LABEL_ICON,
            if recoverable > 0 {
                tone::WARNING
            } else if running > 0 {
                tone::BLUE
            } else {
                ink
            },
        ))
        .child(label("任务", tone::font::BODY, ink));
    if recoverable > 0 {
        btn = btn
            .child(el().size(6., 6.).radius(3.).fill(c(tone::WARNING)))
            .child(caption(
                recoverable.to_string(),
                tone::font::MICRO,
                tone::font::MEDIUM,
                tone::WARNING,
            ));
    } else if running > 0 {
        btn = btn.child(el().size(6., 6.).radius(3.).fill(c(tone::BLUE)));
    }
    btn.on_press(|s: &mut Studio, tx: &mut Tx| {
        s.toggle_task_menu();
        tx.instant();
    })
}

impl Studio {
    pub(super) fn toggle_task_menu(&mut self) {
        self.bridge.menu = false;
        self.tasks_menu = !self.tasks_menu;
        if self.tasks_menu {
            self.tasks_filter_node = None;
            self.ensure_standalone_journal_loaded();
        }
    }

    pub(super) fn reconcile_task_ui(&mut self, task_id: u64, attach_as_new: bool) {
        let op = Operation::TaskReconcile(TaskReconcile {
            task_id,
            attach_as_new,
        });
        if let Err(err) = self.enqueue(op, Some(self.session.revision)) {
            self.session.jobs.note(sanitize_text(&err));
        }
    }

    pub(super) fn dismiss_task_ui(&mut self, task_id: u64) {
        self.edit(Operation::TaskDismiss(Task { task_id }));
    }

    // Receipts belong to the project, even while the originating canvas
    // is parked. Only a deliberate navigation action may switch canvases.
    fn reveal_task_origin(&mut self, id: u64, missing: &'static str) -> bool {
        if self.project_transition_pending() {
            return false;
        }
        if self.session.board.project_node(id).is_none() {
            self.session.jobs.note(missing);
            return false;
        }
        if !self.shell.work.stage.on_canvas() {
            self.enter_stage(Stage::Canvas);
            if !self.shell.work.stage.on_canvas() {
                return false;
            }
        }
        if !self.activate_origin(id) {
            return false;
        }
        if self.gen_ui.page().is_some() {
            self.gen_ui.close_page();
        }
        if self.shell.home_visible {
            self.shell.reveal(self.session.root.clone());
        }
        true
    }

    pub(super) fn focus_task_node(&mut self, id: u64) {
        if self.reveal_task_origin(id, "原节点已不存在，可作为新节点导入恢复结果")
        {
            self.center_task_node(id);
        }
    }

    fn center_task_node(&mut self, id: u64) {
        self.update_viewport();
        let Some(node) = self.session.board.get(id) else {
            return;
        };
        let center = [
            node.pos[0] + node.size[0] * 0.5,
            node.pos[1] + node.size[1] * 0.5,
        ];
        let zoom = self.session.board.view.zoom.max(0.45);
        let vp = self.session.viewport;
        let target = [
            vp.origin[0] + vp.size[0] * 0.5,
            vp.origin[1] + vp.size[1] * 0.5,
        ];
        self.session.board.view.zoom = zoom;
        self.session.board.view.offset =
            [target[0] - center[0] * zoom, target[1] - center[1] * zoom];
        self.session.selected = vec![id];
        self.session.changed();
        self.sync_text();
    }

    pub(super) fn open_task_target(&mut self, node_id: Option<u64>, take_id: Option<u64>) {
        self.tasks_menu = false;
        self.tasks_filter_node = None;
        let Some(id) = node_id else { return };
        if !self.reveal_task_origin(id, "原节点已移除") {
            return;
        }
        if let Some(node) = self.session.board.get(id)
            && node.kind == Kind::Video
            && !node.roll.is_empty()
        {
            let main_id = node.roll.main().map(|c| c.id).unwrap_or(0);
            let idx = take_id
                .and_then(|tid| {
                    node.roll
                        .iter()
                        .filter(|c| c.id != main_id)
                        .position(|c| c.id == tid)
                })
                .unwrap_or(0);
            self.start_comparison(id, idx);
        } else {
            self.center_task_node(id);
        }
    }
}

fn short_ext(ext: &str) -> String {
    let chars: Vec<char> = ext.chars().collect();
    if chars.len() <= 14 {
        ext.to_owned()
    } else {
        let head: String = chars[..6].iter().collect();
        let tail: String = chars[chars.len() - 6..].iter().collect();
        format!("{head}…{tail}")
    }
}

fn service_label(s: &Studio, service_id: Option<&str>, model_id: Option<&str>) -> String {
    if service_id.is_none() && model_id.is_none() {
        return "本机任务".into();
    }
    let svc = service_id
        .and_then(|sid| {
            s.session
                .services
                .profiles()
                .iter()
                .find(|p| p.id == sid)
                .map(|p| p.name.as_str())
        })
        .unwrap_or("外部服务");
    match model_id.filter(|m| !m.trim().is_empty()) {
        Some(m) => sanitize_text(&format!("{svc} · {m}")),
        None => sanitize_text(svc),
    }
}

fn task_title(s: &Studio, r: &Receipt) -> String {
    if let Some(nid) = r.node_id
        && let Some(node) = s.session.board.project_node(nid)
    {
        if s.session.board.get(nid).is_none()
            && let Some(name) = s.session.board.source_name(nid)
        {
            return sanitize_text(&format!("{name} · {}", retake::node_label(node)));
        }
        return retake::node_label(node).into_owned();
    }
    match r.kind {
        Some("text") => "文本节点（已删除）".into(),
        Some("video")
        | Some("image_to_video")
        | Some("first_last_frame")
        | Some("reference_to_video") => "视频节点（已删除）".into(),
        Some("image") | Some("edit") | Some("inpaint") | Some("panorama") => {
            "图片节点（已删除）".into()
        }
        _ => format!("任务 #{}", r.task_id % 10000),
    }
}

fn pill_btn(
    key: String,
    text: &str,
    fg: tone::Swatch,
    bg: tone::Swatch,
    edge: tone::Swatch,
    on_press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let w = (text.chars().count() as f32 * 12.2 + 18.).max(48.);
    row()
        .key(key)
        .button_role()
        .label(text.to_owned())
        .h(26.)
        .w(w)
        .shrink_by(0.)
        .radius(tone::radius::ELEMENT)
        .fill(c(bg))
        .border(tone::space::HAIR, c(edge))
        .hover(c(tone::ROW.hover))
        .cursor(Cursor::Pointer)
        .center()
        .child(caption(text, tone::font::CAPTION, tone::font::MEDIUM, fg))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            on_press(s, tx);
            tx.wake_after(Duration::from_millis(80));
            tx.instant();
        })
}

fn section_head(title: &str, count: usize, tone_color: tone::Swatch, w: f32) -> El {
    row()
        .size(w, 22.)
        .shrink_by(0.)
        .gap(6.)
        .items_center()
        .child(el().size(6., 6.).radius(3.).fill(c(tone_color)))
        .child(caption(
            format!("{title} ({count})"),
            tone::font::CAPTION,
            tone::font::MEDIUM,
            tone::SECONDARY,
        ))
}

fn recoverable_card(
    s: &Studio,
    task_id: u64,
    title_text: String,
    meta: String,
    ext_id: Option<&str>,
    note: &str,
    standalone: bool,
    cw: f32,
) -> El {
    let detail = if let Some(ext) = ext_id {
        format!("{meta} · #{}", short_ext(ext))
    } else {
        meta
    };
    let clean_note = if note.trim().is_empty() {
        "上次退出前未完成，可只读核对外部结果".to_owned()
    } else {
        sanitize_text(note)
    };
    let mut actions = row().gap(6.).items_center().shrink_by(0.);
    if standalone {
        actions = actions
            .child(pill_btn(
                format!("task-reconcile-{task_id}"),
                "核对并取回",
                tone::WARNING,
                tone::WARNING_BG,
                tone::WARNING,
                move |s, _| s.reconcile_standalone_task(task_id),
            ))
            .child(pill_btn(
                format!("task-dismiss-{task_id}"),
                "移除",
                tone::LESS,
                tone::CARD,
                tone::EDGE,
                move |s, _| s.dismiss_standalone_task(task_id),
            ));
    } else {
        actions = actions
            .child(pill_btn(
                format!("task-reconcile-{task_id}"),
                "核对并取回",
                tone::WARNING,
                tone::WARNING_BG,
                tone::WARNING,
                move |s, _| s.reconcile_task_ui(task_id, false),
            ))
            .child(pill_btn(
                format!("task-reconcile-new-{task_id}"),
                "作为新节点导入",
                tone::INK,
                tone::PANEL,
                tone::EDGE,
                move |s, _| s.reconcile_task_ui(task_id, true),
            ))
            .child(pill_btn(
                format!("task-dismiss-{task_id}"),
                "移除",
                tone::LESS,
                tone::CARD,
                tone::EDGE,
                move |s, _| s.dismiss_task_ui(task_id),
            ));
    }
    let _ = s;
    col()
        .w(cw)
        .shrink_by(0.)
        .padding(10.)
        .gap(5.)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::CARD))
        .border(tone::space::HAIR, c(tone::WARNING).alpha(0.42))
        .child(
            caption(title_text, tone::font::BODY, tone::font::MEDIUM, tone::INK)
                .single_line()
                .max_w(cw - 20.)
                .truncate_fade(),
        )
        .child(
            label(detail, tone::font::MICRO, tone::MUTED)
                .single_line()
                .max_w(cw - 20.)
                .truncate_fade(),
        )
        .child(
            label(clean_note, tone::font::MICRO, tone::WARNING)
                .max_w(cw - 20.)
                .wrap(),
        )
        .child(actions)
}

fn running_card(
    task_id: u64,
    title_text: String,
    meta: String,
    progress: LiveProgress,
    node_id: Option<u64>,
    standalone: bool,
    cw: f32,
) -> El {
    let actions = row()
        .gap(6.)
        .items_center()
        .shrink_by(0.)
        .child(pill_btn(
            format!("task-locate-{task_id}"),
            "定位",
            tone::BLUE,
            tone::ACCENT_SOFT,
            tone::EDGE,
            move |s, _| {
                s.tasks_menu = false;
                s.tasks_filter_node = None;
                if standalone {
                    if let Some(job) = s.gen_ui.creation.active_job.as_ref()
                        && job.journal_id == task_id
                    {
                        s.show_creation_history(job.id, job.mode);
                    }
                } else if let Some(nid) = node_id {
                    s.focus_task_node(nid);
                }
            },
        ))
        .child(pill_btn(
            format!("task-cancel-{task_id}"),
            "停止接收",
            tone::SECONDARY,
            tone::PANEL,
            tone::EDGE,
            move |s, _| {
                if standalone {
                    s.stop_creation_job();
                } else {
                    s.edit(Operation::Cancel(Task { task_id }));
                }
            },
        ));
    // Maintain the same hit targets while a measured sampling pass gives
    // way to a stage with no numeric progress (e.g. download).
    let rail_width = cw - 20.;
    let meter = progress
        .meter(format!("task-progress-{task_id}"), rail_width)
        .unwrap_or_else(|| el().size(rail_width, tone::space::HAIR * 2.));
    col()
        .w(cw)
        .shrink_by(0.)
        .padding(10.)
        .gap(5.)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::CARD))
        .border(tone::space::HAIR, c(tone::EDGE))
        .child(
            row()
                .w(cw - 20.)
                .gap(6.)
                .items_center()
                .child(el().size(6., 6.).radius(3.).fill(c(tone::BLUE)))
                .child(
                    caption(title_text, tone::font::BODY, tone::font::MEDIUM, tone::INK)
                        .key(format!("task-title-{task_id}"))
                        .single_line()
                        .max_w(cw - 36.)
                        .truncate_fade(),
                ),
        )
        .child(
            label(
                format!("{} · {meta}", progress.text()),
                tone::font::MICRO,
                tone::BLUE,
            )
            .key(format!("task-stage-{task_id}"))
            .single_line()
            .max_w(rail_width)
            .truncate_fade(),
        )
        .child(meter)
        .child(actions)
}

fn finished_card(
    task_id: u64,
    title_text: String,
    meta: String,
    status: &str,
    message: &str,
    node_id: Option<u64>,
    take_id: Option<u64>,
    standalone_entry: Option<(u64, super::services::CreateMode)>,
    cw: f32,
) -> El {
    let (badge, fg, bg) = match status {
        "completed" => ("已完成", tone::SUCCESS, tone::SUCCESS_BG),
        "cancelled" => ("已停止", tone::WARNING, tone::WARNING_BG),
        _ => ("失败", tone::DANGER, tone::DANGER_BG),
    };
    let clean_msg = sanitize_text(message);
    let mut actions = row().gap(6.).items_center().shrink_by(0.);
    if status == "completed" && (node_id.is_some() || standalone_entry.is_some()) {
        actions = actions.child(pill_btn(
            format!("task-open-{task_id}"),
            "前往查看",
            tone::BLUE,
            tone::ACCENT_SOFT,
            tone::EDGE,
            move |s, _| {
                if let Some((eid, mode)) = standalone_entry {
                    s.tasks_menu = false;
                    s.tasks_filter_node = None;
                    s.show_creation_history(eid, mode);
                } else {
                    s.open_task_target(node_id, take_id);
                }
            },
        ));
    }
    if standalone_entry.is_none() {
        actions = actions.child(pill_btn(
            format!("task-dismiss-{task_id}"),
            "移除",
            tone::LESS,
            tone::PANEL,
            tone::EDGE,
            move |s, _| s.dismiss_task_ui(task_id),
        ));
    }
    let mut card = col()
        .w(cw)
        .shrink_by(0.)
        .padding(10.)
        .gap(5.)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::CARD))
        .border(tone::space::HAIR, c(tone::EDGE_SOFT))
        .child(
            row()
                .w(cw - 20.)
                .gap(6.)
                .items_center()
                .child(
                    caption(title_text, tone::font::BODY, tone::font::MEDIUM, tone::INK)
                        .single_line()
                        .max_w((cw - 78.).max(60.))
                        .truncate_fade(),
                )
                .child(
                    el().h(18.)
                        .px(6.)
                        .radius(4.)
                        .fill(c(bg))
                        .center()
                        .child(caption(badge, tone::font::DETAIL, tone::font::MEDIUM, fg)),
                ),
        )
        .child(
            label(meta, tone::font::MICRO, tone::MUTED)
                .single_line()
                .max_w(cw - 20.)
                .truncate_fade(),
        );
    if status != "completed" && !clean_msg.is_empty() {
        card = card.child(
            label(clean_msg, tone::font::MICRO, tone::LESS)
                .max_w(cw - 20.)
                .wrap(),
        );
    }
    card.child(actions)
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32, header_y: f32, right: f32, root: El) -> El {
    let filter = s.tasks_filter_node;
    let pw = 420_f32.min(right - 32.);
    let top = header_y + 43.;
    let ph = (h - top - 20.).clamp(240., 560.);
    let px = (right - pw - 20.).max(16.);
    let inner_w = pw - 32.;

    let all = s.session.list_tasks(true, false);
    let canvas_rec: Vec<&Receipt> = all
        .iter()
        .filter(|r| r.recoverable && filter.is_none_or(|f| r.node_id == Some(f)))
        .collect();
    let canvas_run: Vec<&Receipt> = all
        .iter()
        .filter(|r| {
            matches!(r.status, "running" | "stopping")
                && filter.is_none_or(|f| r.node_id == Some(f))
        })
        .collect();
    let canvas_done: Vec<&Receipt> = all
        .iter()
        .filter(|r| {
            !r.recoverable
                && !matches!(r.status, "running" | "stopping")
                && filter.is_none_or(|f| r.node_id == Some(f))
        })
        .take(20)
        .collect();
    let standalone_rec = if filter.is_none() {
        s.gen_ui.creation.recoverable.as_slice()
    } else {
        &[]
    };
    let standalone_run = if filter.is_none() {
        s.gen_ui.creation.active_job.as_ref()
    } else {
        None
    };
    let standalone_done = if filter.is_none() {
        &s.gen_ui.creation.history[..s.gen_ui.creation.history.len().min(6)]
    } else {
        &[]
    };

    let rec_total = canvas_rec.len() + standalone_rec.len();
    let run_total = canvas_run.len() + usize::from(standalone_run.is_some());
    let done_total = canvas_done.len() + standalone_done.len();

    let mut panel = shell()
        .key("tasks-panel")
        .role("dialog")
        .label("任务中心")
        .modal(true, |s: &mut Studio| {
            s.tasks_menu = false;
            s.tasks_filter_node = None;
        })
        .elevation(tone::WINDOW_SHADOW)
        .hit()
        .size(pw, ph)
        .absolute(px, top)
        .child(label("任务中心", 16., tone::INK).absolute(18., 15.))
        .child(
            controls::icon("tasks-close", "close", "收起", false, |s, _| {
                s.tasks_menu = false;
                s.tasks_filter_node = None;
            })
            .absolute(pw - 42., 9.),
        );

    let body_top = if let Some(fid) = filter {
        panel = panel
            .child(
                label(format!("当前仅显示节点 #{fid} 相关任务"), 12., tone::LESS)
                    .absolute(18., 46.),
            )
            .child(
                pill_btn(
                    "tasks-show-all".into(),
                    "显示全部",
                    tone::BLUE,
                    tone::ACCENT_SOFT,
                    tone::EDGE,
                    |s, _| s.tasks_filter_node = None,
                )
                .absolute(pw - 92., 43.),
            );
        74.
    } else {
        panel = panel.child(
            label("中断任务只做只读核对，不会自动重发请求", 12., tone::LESS).absolute(18., 44.),
        );
        68.
    };

    let list_h = (ph - body_top - 14.).max(80.);
    let mut list = col()
        .key("tasks-scroll")
        .size(pw - 16., list_h)
        .absolute(16., body_top)
        .gap(8.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);

    if rec_total == 0 && run_total == 0 && done_total == 0 {
        list = list.child(
            col()
                .size(inner_w, (list_h - 12.).max(100.))
                .center()
                .gap(8.)
                .child(glyph("task", 28., tone::MUTED))
                .child(caption(
                    "当前没有生成任务",
                    tone::font::CONTROL,
                    tone::font::MEDIUM,
                    tone::INK,
                ))
                .child(label(
                    "发起生成或导入后，可在这里核对进度与恢复结果。",
                    tone::font::CAPTION,
                    tone::MUTED,
                )),
        );
    } else {
        if rec_total > 0 {
            list = list.child(section_head(
                "待核对与恢复",
                rec_total,
                tone::WARNING,
                inner_w,
            ));
            for r in canvas_rec {
                list = list.child(recoverable_card(
                    s,
                    r.task_id,
                    task_title(s, r),
                    service_label(s, r.service_id.as_deref(), r.model_id.as_deref()),
                    r.external_id.as_deref(),
                    &r.message,
                    false,
                    inner_w,
                ));
            }
            for item in standalone_rec {
                list = list.child(recoverable_card(
                    s,
                    item.task_id,
                    format!("独立生成 · {}", trim(&item.prompt, 18)),
                    service_label(s, Some(&item.service_id), Some(&item.model_id)),
                    Some(&item.external_id),
                    &item.message,
                    true,
                    inner_w,
                ));
            }
        }
        if run_total > 0 {
            list = list.child(section_head("进行中", run_total, tone::BLUE, inner_w));
            for r in canvas_run {
                list = list.child(running_card(
                    r.task_id,
                    task_title(s, r),
                    service_label(s, r.service_id.as_deref(), r.model_id.as_deref()),
                    LiveProgress::for_task(&s.session.jobs, r),
                    r.node_id,
                    false,
                    inner_w,
                ));
            }
            if let Some(job) = standalone_run {
                list = list.child(running_card(
                    job.journal_id,
                    format!("独立生成 · {}", trim(&job.prompt, 18)),
                    service_label(s, Some(&job.service_id), Some(&job.model_id)),
                    LiveProgress::new(&job.stage, job.percent),
                    None,
                    true,
                    inner_w,
                ));
            }
        }
        if done_total > 0 {
            list = list.child(section_head(
                "最近完成 / 失败",
                done_total,
                tone::MUTED,
                inner_w,
            ));
            for r in canvas_done {
                list = list.child(finished_card(
                    r.task_id,
                    task_title(s, r),
                    service_label(s, r.service_id.as_deref(), r.model_id.as_deref()),
                    r.status,
                    &r.message,
                    r.node_id,
                    r.take_id,
                    None,
                    inner_w,
                ));
            }
            for e in standalone_done {
                let st = match e.status {
                    super::services::HistoryStatus::Succeeded => "completed",
                    super::services::HistoryStatus::Cancelled => "cancelled",
                    super::services::HistoryStatus::Failed
                    | super::services::HistoryStatus::RemoteFailed => "failed",
                };
                list = list.child(finished_card(
                    1_000_000_000 + e.id,
                    format!("独立生成 · {}", trim(&e.prompt, 18)),
                    service_label(s, Some(&e.service_id), Some(&e.model_id)),
                    st,
                    e.error.as_deref().unwrap_or(""),
                    None,
                    None,
                    Some((e.id, e.mode)),
                    inner_w,
                ));
            }
        }
    }

    root.child(
        super::shell::scrim(w, h)
            .fill(c(tone::SHADE).alpha(0.20))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.tasks_menu = false;
                s.tasks_filter_node = None;
                tx.instant();
            }),
    )
    .child(panel.child(list))
}
