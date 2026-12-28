//! Compare one instant by handing the paused playhead to the other take.
//! The studio deliberately has a single video decoder. A poster has no PTS.
use super::*;

#[derive(Clone, Copy)]
struct Switch {
    from: Target,
    to: Target,
    seconds: f64,
    seek: f64,
}

fn match_point(s: &Studio, left: Target, right: Target) -> Result<Switch, &'static str> {
    let start = "点视频开始审看，切换时原位置显示封面";
    let Some(from) = s.deck.active() else {
        return Err(start);
    };
    if !matches!(s.deck.mode(), Mode::Playing | Mode::Paused | Mode::Ended) {
        return Err(start);
    }
    let to = if from == left {
        right
    } else if from == right {
        left
    } else {
        return Err(start);
    };
    let player = s.player_for(from).ok_or("正在准备视频")?;
    if matches!(player.state(), PlayerState::Failed(_)) {
        return Err("预览失败，请先重试播放");
    }
    if player.is_seeking() || s.scrub.is_some() {
        return Err("正在定位画面");
    }
    let seconds = player.presented_time().ok_or("正在等待画面")?;
    let target = s
        .board
        .get(to.node)
        .and_then(|n| n.roll.clip(to.take))
        .ok_or("找不到另一版")?;
    if s.missing.contains(&target.file) {
        return Err("另一版文件缺失，请先还原");
    }
    if s.preparing_preview(target) {
        return Err("正在准备另一版的预览");
    }
    if !in_range(seconds, target.duration) {
        return Err("当前时间超出另一版片长，请往前拖动");
    }
    let (seconds, seek) = context::picture_times(s, from, to, seconds);
    Ok(Switch {
        from,
        to,
        seconds,
        seek,
    })
}

fn in_range(seconds: f64, duration: f64) -> bool {
    seconds.is_finite() && duration.is_finite() && seconds >= 0. && seconds < duration
}

fn switch(s: &mut Studio, left: Target, right: Target, expected: Option<Target>) {
    let Some((node, index)) = s.compare else {
        return;
    };
    if s.compare_grid || s.deck.expanded() || node != left.node {
        return;
    }
    let Some(board_node) = s.board.get(node) else {
        return;
    };
    let others = alternatives(board_node, left.take);
    if left_clip(s, board_node).map(|c| c.id) != Some(left.take)
        || others.is_empty()
        || others[index % others.len()].1.id != right.take
    {
        return;
    }
    // Resolve the actual displayed frame on activation, not on a previous
    // layout pass while the source could still have been playing.
    let Ok(at) = match_point(s, left, right) else {
        return;
    };
    if Some(at.from) != expected {
        return;
    }
    let linked = context::handoff(s, at.from, at.to, at.seconds);
    s.stop_audio_playback();
    s.deck.pause(at.to);
    s.reconcile();
    s.seek_media(at.to, at.seek, false);
    s.compare_context = linked;
    s.show_controls(false);
}

pub(super) fn controls(s: &Studio, left: Target, right: Target, w: f32) -> El {
    let point = match_point(s, left, right);
    let (text, status) = match point {
        Ok(at) if at.from == left => (
            "同刻看右侧",
            format!("左侧 {:.2} 秒 · 右侧显示封面", at.seconds),
        ),
        Ok(at) => (
            "同刻看左侧",
            format!("右侧 {:.2} 秒 · 左侧显示封面", at.seconds),
        ),
        Err(reason) => ("同刻切换", reason.to_owned()),
    };
    let expected = point.ok().map(|at| at.from);
    let button = kit::button(
        "compare-match-time",
        text,
        108.,
        tone::metrics::HIT,
        false,
        point.is_ok(),
        move |s: &mut Studio, _| switch(s, left, right, expected),
    )
    .radius(tone::radius::TILE);
    row()
        .size(w, tone::metrics::HIT)
        .center()
        .items_center()
        .gap(tone::space::SM)
        .child(
            el().size(252., tone::metrics::HIT)
                .center()
                .key("compare-match-status")
                .label(status.clone())
                .child(label(status, tone::font::CAPTION, tone::LESS).single_line()),
        )
        .child(paida_ui::hint::<Studio>(
            button,
            "compare-match-time",
            "暂停并切到另一版的同一时点，原位置恢复为封面",
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_actual_instants_within_the_target_are_comparable() {
        assert!(in_range(0., 1.));
        assert!(in_range(123. / 24., 124. / 24.));
        assert!(!in_range(124. / 24., 124. / 24.));
        assert!(!in_range(-0.1, 5.));
        assert!(!in_range(f64::NAN, 5.));
        assert!(!in_range(1., f64::INFINITY));
    }
}
