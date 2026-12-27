//! Both entry points use the same local write operation as MCP. A separate
//! native save dialog can copy a finished project asset to a user-picked path.
use super::*;
use paida_core::video::{TimelineAspect, TimelineExport, timeline_export_available};
use paida_ui::appearance::Elevation;

#[derive(Default)]
pub(super) struct Export {
    pub open: bool,
    task: Option<Id>,
    reviewed: TimelineInfo,
    mute_original: bool,
    error: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Review,
    ToggleOriginal,
    Submit,
    Cancel,
    Close,
    SaveAs,
    Locate,
}

fn receipt(s: &Studio) -> Option<&paida_core::jobs::Receipt> {
    s.timeline.export.task.and_then(|task| s.jobs.receipt(task))
}
fn running(s: &Studio) -> bool {
    receipt(s).is_some_and(|r| matches!(r.status, "running" | "stopping"))
}
fn output(s: &Studio) -> Option<Id> {
    let receipt = receipt(s).filter(|r| r.status == "completed")?;
    let id = receipt.node_id?;
    let clip = s.board.get(id)?.roll.main()?;
    if Some(clip.id) != receipt.take_id {
        return None;
    }
    Some(id)
}
pub(super) fn available(s: &Studio, id: Id, info: &TimelineInfo) -> (&'static str, Option<Action>) {
    let blocked = if s.timeline.owner == Some(id) && receipt(s).is_some() {
        None
    } else if info.videos.is_empty() {
        Some("添加视频后即可导出")
    } else if info
        .videos
        .iter()
        .any(|v| v.media_id.is_none() || v.duration <= 0.)
    {
        Some("先为每个镜头选择主片")
    } else if info.videos.len() > 32 || info.duration > 600. {
        Some("本地导出最多 32 个镜头、10 分钟")
    } else if !timeline_export_available() {
        Some("本地导出需要可用的 FFmpeg 和 FFprobe")
    } else {
        None
    };
    if let Some(reason) = blocked {
        (reason, None)
    } else {
        ("本地导出剪辑成片", Some(Action::Export(Command::Review)))
    }
}
pub(super) fn header(s: &Studio, id: Id, x: f32) -> El {
    let (tip, action) = available(s, id, &s.timeline.snapshot);
    let title = if running(s) {
        "导出中"
    } else if output(s).is_some() {
        "查看成片"
    } else {
        "导出"
    };
    let (bg, fg) = if action.is_some() {
        (ink::INK, ink::CANVAS)
    } else {
        (ink::CONTROL, ink::MUTED)
    };
    card::button(
        id,
        "export",
        tip,
        action,
        box_at(x, 11., 75., 34.)
            .radius(8.)
            .center()
            .fill(c(bg))
            .child(label(title, 14., fg)),
    )
}

fn ratio(s: &Studio) -> TimelineAspect {
    if s.timeline.screen.open {
        s.timeline.screen.export_ratio()
    } else {
        TimelineAspect::Source
    }
}

pub(super) fn command(s: &mut Studio, id: Id, cmd: Command, tx: &mut Tx) {
    use Command::*;
    let export = &s.timeline.export;
    if !matches!(cmd, Review) && !export.open {
        return;
    }
    match cmd {
        Review => {
            s.timeline.playback = None;
            if receipt(s).is_none() {
                s.timeline.export = Export {
                    reviewed: s.timeline.snapshot.clone(),
                    ..Default::default()
                };
            }
            s.timeline.export.open = true;
            tx.blur();
        }
        Close => {
            if running(s) {
                s.timeline.export.open = false;
            } else {
                s.timeline.export = Export::default();
            }
            tx.blur();
        }
        ToggleOriginal if export.task.is_none() => {
            s.timeline.export.mute_original = !export.mute_original;
        }
        Submit if export.task.is_none() => {
            if s.timeline.snapshot != export.reviewed {
                s.timeline.export.error = Some("剪辑已变化，请关闭后重新打开导出".into());
                return;
            }
            let request = TimelineExport {
                node_id: id,
                aspect_ratio: ratio(s),
                mute_original_audio: export.mute_original,
                muted_audio_node_ids: s.timeline.muted.iter().copied().collect(),
            };
            match s.enqueue(Operation::TimelineExport(request), None) {
                Ok(task) => {
                    s.timeline.export.task = Some(task);
                    s.timeline.export.error = None;
                }
                Err(err) => s.timeline.export.error = Some(err),
            }
        }
        Cancel if running(s) => {
            if let Some(task_id) = export.task {
                s.edit(Operation::Cancel(paida_service::operations::Task {
                    task_id,
                }));
            }
        }
        SaveAs => {
            if let Some(result) = output(s) {
                s.download(result, tx);
            }
        }
        Locate => {
            if let Some(result) = output(s) {
                s.timeline.export = Export::default();
                if s.timeline.screen.open {
                    full::leave(s, tx);
                }
                let [w, h] = s.editor.viewport.get();
                s.locate_node(result, w, h);
            }
        }
        _ => {}
    }
}

fn item(id: Id, key: &str, text: &str, cmd: Command, x: f32, y: f32, width: f32) -> El {
    card::button(
        id,
        key,
        text,
        Some(Action::Export(cmd)),
        box_at(x, y, width, 36.)
            .radius(9.)
            .center()
            .fill(c(ink::CONTROL))
            .child(label(text, 14., ink::INK)),
    )
}

pub(super) fn overlay(s: &Studio, id: Id, w: f32, h: f32, root: El) -> El {
    if !s.timeline.export.open {
        return root;
    }
    let width = (w - 40.).min(478.);
    let height = 276.;
    let export = &s.timeline.export;
    let info = &export.reviewed;
    let task = receipt(s);
    let title = match task.map(|r| r.status) {
        None => "导出剪辑成片",
        Some("running") => "正在本地合成",
        Some("completed") => "成片已添加到画布",
        Some("stopping") => "正在停止导出",
        _ => "导出未完成",
    };
    let mut box_view = box_at((w - width) * 0.5, (h - height) * 0.5, width, height)
        .key(format!("timeline-export-dialog-{id}"))
        .role("dialog")
        .label(title)
        .radius(16.)
        .fill(c(ink::POPOVER))
        .border(1., c(ink::TRACK))
        .elevation(tone::POPOVER_SHADOW)
        .child(label(title, 18., ink::INK).absolute(24., 20.))
        .child(card::button(
            id,
            "export-close",
            "关闭导出面板",
            Some(Action::Export(Command::Close)),
            box_at(width - 49., 12., 34., 34.)
                .center()
                .radius(8.)
                .child(icon("close", 16., ink::MUTED)),
        ));
    let details = |text: String, y: f32| {
        label(text, 14., ink::MUTED)
            .max_w(width - 48.)
            .single_line()
            .truncate_fade()
            .absolute(24., y)
    };
    if let Some(receipt) = task {
        let summary = if receipt.message.is_empty() {
            format!(
                "{} 个镜头 · {:.2} 秒 · MP4",
                info.videos.len(),
                info.duration
            )
        } else {
            receipt.message.clone()
        };
        box_view = box_view.child(details(summary, 72.));
        if output(s).is_some() {
            box_view = box_view
                .child(details("原素材、选片和剪辑顺序已保留".into(), 108.))
                .child(item(
                    id,
                    "export-locate",
                    "定位成片",
                    Command::Locate,
                    width - 255.,
                    216.,
                    106.,
                ))
                .child(item(
                    id,
                    "export-save",
                    "另存为…",
                    Command::SaveAs,
                    width - 137.,
                    216.,
                    112.,
                ));
        } else if running(s) {
            box_view = box_view
                .child(details("可以关闭面板，任务继续在本机运行".into(), 108.))
                .child(item(
                    id,
                    "export-dismiss",
                    "后台运行",
                    Command::Close,
                    width - 137.,
                    216.,
                    112.,
                ));
            if receipt.status == "running" {
                box_view = box_view.child(item(
                    id,
                    "export-cancel",
                    "停止导出",
                    Command::Cancel,
                    width - 255.,
                    216.,
                    106.,
                ));
            }
        } else {
            box_view = box_view.child(item(
                id,
                "export-dismiss",
                "关闭",
                Command::Close,
                width - 137.,
                216.,
                112.,
            ));
        }
    } else {
        let [ow, oh] = info
            .videos
            .first()
            .and_then(|v| s.board.project_node(v.node_id))
            .and_then(|n| n.roll.main())
            .map(|clip| ratio(s).dimensions([clip.width, clip.height]))
            .unwrap_or_default();
        let tracks = info
            .audio
            .iter()
            .filter(|v| !s.timeline.muted.contains(&v.node_id))
            .count();
        let description = format!("{ow} × {oh} · 24 fps · MP4 · {:.2} 秒", info.duration);
        let mix = format!(
            "{} 个镜头  ·  {} 条声音轨  ·  输出到当前画布",
            info.videos.len(),
            tracks
        );
        let original = if export.mute_original {
            "镜头原声  关"
        } else {
            "镜头原声  开"
        };
        box_view = box_view
            .child(details(description, 63.))
            .child(details(mix, 94.))
            .child(item(
                id,
                "export-original",
                original,
                Command::ToggleOriginal,
                24.,
                132.,
                124.,
            ))
            .child(item(
                id,
                "export-dismiss",
                "取消",
                Command::Close,
                width - 244.,
                216.,
                94.,
            ))
            .child(
                item(
                    id,
                    "export-submit",
                    "开始导出",
                    Command::Submit,
                    width - 137.,
                    216.,
                    112.,
                )
                .fill(c(ink::SELECTED)),
            );
        if let Some(err) = &export.error {
            box_view = box_view.child(
                label(err, 13., tone::DANGER)
                    .max_w(width - 48.)
                    .single_line()
                    .truncate_fade()
                    .absolute(24., 181.),
            );
        }
    }
    root.child(
        box_at(0., 0., w, h)
            .key(format!("timeline-export-dimmer-{id}"))
            .fill(c(tone::SCRIM).alpha(0.43)),
    )
    .child(box_view.modal_tx(true, move |s: &mut Studio, tx| {
        act(s, id, Action::Export(Command::Close), tx)
    }))
}
