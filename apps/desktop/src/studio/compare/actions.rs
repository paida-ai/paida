//! Each button is bound to a take ID. Neither playing a take nor opening
//! the local editor is an instruction to adopt the candidate.
use super::*;

pub(super) const RECUT_W: f32 = 84.;
pub(super) const RETAKE_W: f32 = 84.;
pub(super) const CHOOSE_W: f32 = 108.;
pub(super) const EDIT_SMALL: f32 = 68.;
pub(super) const CHOOSE_SMALL: f32 = 84.;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Recut,
    Retake,
    Choose,
}

impl Action {
    pub(super) fn button(self, s: &Studio, target: Target, version: usize, compact: bool) -> El {
        let node = s.board.get(target.node);
        let link = node
            .and_then(|n| n.retake_plan.as_deref())
            .filter(|_| matches!(self, Self::Retake));
        let (name, title, hint, w) = match self {
            Self::Recut => (
                "recut",
                "本地重剪",
                format!("调整 V{version} 的动作时点和环境声，原片保留"),
                if compact { EDIT_SMALL } else { RECUT_W },
            ),
            Self::Retake if link.is_some() => (
                "retake",
                "补回原片",
                format!("用 V{version} 补回关联原片，在对比页选用前主片不变"),
                if compact { EDIT_SMALL } else { RETAKE_W },
            ),
            Self::Retake => (
                "retake",
                "局部重拍",
                format!("选择 V{version} 中的画面区间进行替换，保留原声和前后画面"),
                if compact { EDIT_SMALL } else { RETAKE_W },
            ),
            Self::Choose => (
                "choose",
                if compact {
                    "设为主版本"
                } else {
                    "设为主视频"
                },
                format!("将 V{version} 设为主视频，保留其他候选"),
                if compact { CHOOSE_SMALL } else { CHOOSE_W },
            ),
        };
        let key = format!("{name}-{}-{}", target.node, target.take);
        let source_ready = link.is_none_or(|p| {
            s.board
                .get(p.node_id)
                .and_then(|n| n.roll.clip(p.take_id))
                .is_some_and(|clip| !s.missing.contains(&clip.file))
        });
        let available = source_ready
            && node
                .and_then(|node| node.roll.clip(target.take))
                .is_some_and(|clip| !s.missing.contains(&clip.file));
        let hint = if available {
            hint
        } else if !source_ready {
            "关联原片已移除或文件缺失，请还原后重试".into()
        } else {
            format!("V{version} 缺少视频文件，请还原后重试")
        };
        let h = if compact {
            tone::metrics::PROMPT_TOOL
        } else {
            tone::metrics::HIT
        };
        let mut button = kit::button(
            &key,
            title,
            w,
            h,
            false,
            available,
            move |s: &mut Studio, tx| {
                if s.compare.map(|(id, _)| id) != Some(target.node) {
                    return;
                }
                s.compare_context = None;
                match self {
                    Self::Recut => s.open_recut(target),
                    Self::Retake => s.open_retake(target.node, target.take, tx),
                    Self::Choose => adopt(s, target),
                }
            },
        )
        .radius(h * 0.5)
        .label(format!("{title} · V{version}"));
        if available && matches!(self, Self::Choose) {
            button = button
                .fill(c(tone::ACCENT_SOFT))
                .hover_fill(c(tone::ACCENT_ACTIVE))
                .press_fill(c(tone::TOOL.pressed));
        }
        paida_ui::hint::<Studio>(button, &key, &hint)
    }
}

fn adopt(s: &mut Studio, target: Target) {
    let Some(node) = s.board.get(target.node) else {
        return;
    };
    if node.roll.main().is_some_and(|c| c.id == target.take) {
        return;
    }
    let Some((i, clip)) = node
        .roll
        .iter()
        .enumerate()
        .find(|(_, c)| c.id == target.take)
    else {
        return;
    };
    // The original can disappear between drawing the poster and the click.
    if !s.session.root.join(&clip.file).is_file() {
        let missing = clip.file.clone();
        s.missing.insert(missing);
        s.jobs.note("候选文件缺失，主视频未改变");
        return;
    }
    if s.choose(target.node, target.take) {
        s.compare_grid = false;
        s.compare_reference = None;
        s.jobs.note(format!("已将 V{} 设为主视频，可撤销", i + 1));
    }
}
