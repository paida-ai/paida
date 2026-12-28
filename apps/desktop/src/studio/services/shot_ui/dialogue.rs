//! Capability-gated dialogue & lip-sync performance controls for
//! `shot-parameters-list` plus transparent audio protocol summaries for
//! «生成参数与费用» (ADR 0016). Zero hardcoded colors or provider-private leaks.
use super::{
    ShotParameters,
    continuity::{ContinuityContext, ContinuityTarget},
};
use crate::studio::Studio;
use paida_core::render::Estimate;
use paida_generation::{
    CreationSpec, Driver, LipSyncWindow, PerformanceMode, validate_lip_sync_window,
};
use paida_ui::{controls, paint::*, tokens::*};
use rune::{El, TextStyle, Tx, el, row, text_input};

const HEIGHT: f32 = 28.;

fn section_head(title: impl Into<String>, w: f32) -> El {
    row()
        .size(w, 21.)
        .shrink_by(0.)
        .items_center()
        .child(caption(title.into(), font::DETAIL, font::MEDIUM, LESS).truncate())
}

fn seg_choice(
    key: impl Into<String>,
    title: &str,
    tip: &str,
    width: f32,
    on: bool,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let fg = if !enabled {
        DISABLED
    } else if on {
        BLUE
    } else {
        INK
    };
    let btn = controls::action(&key, tip, width, HEIGHT, act)
        .shrink_by(0.)
        .disabled(!enabled)
        .a11y_selected(on)
        .radius(radius::ELEMENT)
        .fill(c(if on && enabled { ACCENT_SOFT } else { SLOT }))
        .hover_fill(c(if on { ACCENT_ACTIVE } else { ROW.hover }))
        .press_fill(c(ROW.pressed))
        .center()
        .child(label(title, font::CAPTION, fg).truncate());
    paida_ui::hint::<Studio>(btn, &key, tip)
}

pub(in crate::studio) fn mode_label(mode: PerformanceMode) -> &'static str {
    match mode {
        PerformanceMode::Auto => "自动",
        PerformanceMode::LipSync => "口型同步",
        PerformanceMode::VoiceGuide => "音色引导",
        PerformanceMode::SilentListen => "闭嘴聆听",
        PerformanceMode::AmbientOnly => "纯环境",
    }
}

fn mode_gate(
    spec: Option<&CreationSpec>,
    audio_count: usize,
    mode: PerformanceMode,
) -> (bool, &'static str) {
    match mode {
        PerformanceMode::Auto => (true, "按模型默认与声音开关自动决定"),
        PerformanceMode::LipSync => {
            if !spec.is_some_and(|sp| sp.supports_lip_sync) {
                (false, "当前模型不支持口型同步")
            } else if audio_count != 1 {
                (false, "口型同步需恰好选择 1 条参考音频")
            } else {
                (true, "由 1 条对白音频强驱动口型并保留原声")
            }
        }
        PerformanceMode::VoiceGuide => {
            if !spec.is_some_and(|sp| sp.supports_voice_guide) {
                (false, "当前模型不支持音色引导")
            } else if audio_count == 0 {
                (false, "音色引导需至少选择 1 条参考音频")
            } else {
                (true, "使用 1–3 条音频引导音色与节奏自由生成")
            }
        }
        PerformanceMode::SilentListen => {
            if audio_count > 0 {
                (false, "闭嘴聆听严禁上传画外音，请先移除参考音频")
            } else {
                (true, "静音生成闭嘴聆听画面，回片后本地无损合入画外/电话声")
            }
        }
        PerformanceMode::AmbientOnly => {
            if audio_count > 0 {
                (false, "纯环境模式不支持上传参考音频，请先移除参考音频")
            } else {
                (true, "无对白纯环境画面，抑制人物张嘴与字幕")
            }
        }
    }
}

/// Appends capability-gated «对白与口型表演» controls to `shot-parameters-list`.
pub(in crate::studio) fn sections(
    spec: Option<&CreationSpec>,
    ctx: &ContinuityContext,
    current: &ShotParameters,
    w: f32,
    set: impl Fn(&mut Studio, ShotParameters) + Copy + 'static,
) -> Vec<El> {
    if !ctx.is_video {
        return Vec::new();
    }
    let mut out = vec![section_head("对白与口型表演", w)];
    let active = current.performance_mode.unwrap_or(PerformanceMode::Auto);

    let row1_modes = [
        (PerformanceMode::Auto, "shot-perf-auto"),
        (PerformanceMode::LipSync, "shot-perf-lip_sync"),
        (PerformanceMode::VoiceGuide, "shot-perf-voice_guide"),
    ];
    let cw3 = (w - space::XS * 2.) / 3.;
    let mut line1 = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
    for (mode, key) in row1_modes {
        let (enabled, tip) = mode_gate(spec, ctx.audio_count, mode);
        let on = active == mode;
        let mut next = current.clone();
        next.performance_mode = (!mode.is_default()).then_some(mode);
        if mode != PerformanceMode::LipSync {
            next.lip_sync_window = None;
        }
        if matches!(mode, PerformanceMode::LipSync | PerformanceMode::VoiceGuide)
            && next.generate_audio == Some(false)
        {
            next.generate_audio = Some(true);
        }
        line1 = line1.child(seg_choice(
            key,
            mode_label(mode),
            tip,
            cw3,
            on,
            enabled,
            move |s, tx| {
                if !on {
                    set(s, next.clone());
                    tx.instant();
                }
            },
        ));
    }
    out.push(line1);

    let row2_modes = [
        (PerformanceMode::SilentListen, "shot-perf-silent_listen"),
        (PerformanceMode::AmbientOnly, "shot-perf-ambient_only"),
    ];
    let cw2 = (w - space::XS) * 0.5;
    let mut line2 = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
    for (mode, key) in row2_modes {
        let (enabled, tip) = mode_gate(spec, ctx.audio_count, mode);
        let on = active == mode;
        let mut next = current.clone();
        next.performance_mode = Some(mode);
        next.lip_sync_window = None;
        if mode == PerformanceMode::SilentListen {
            next.generate_audio = Some(false);
        }
        line2 = line2.child(seg_choice(
            key,
            mode_label(mode),
            tip,
            cw2,
            on,
            enabled,
            move |s, tx| {
                if !on {
                    set(s, next.clone());
                    tx.instant();
                }
            },
        ));
    }
    out.push(line2);

    if active == PerformanceMode::LipSync {
        let win_supported = spec.is_some_and(|sp| sp.supports_lip_sync_window);
        if !win_supported {
            out.push(
                label("当前模型仅支持整段口型同步，不支持局部时段锁口型", font::MICRO, MUTED)
                    .key("shot-lip-window-unsupported")
                    .w(w)
                    .wrap()
                    .shrink_by(0.),
            );
        } else {
            let has_win = current.lip_sync_window.is_some();
            let mut clear_next = current.clone();
            clear_next.lip_sync_window = None;
            let mut enable_next = current.clone();
            enable_next.lip_sync_window = Some(ctx.default_lip_window.unwrap_or(LipSyncWindow {
                start_ms: 0,
                end_ms: 2000,
            }));
            let mut win_row = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
            win_row = win_row
                .child(seg_choice(
                    "shot-lip-window-full",
                    "整段口型",
                    "整条视频按音频驱动口型",
                    cw2,
                    !has_win,
                    true,
                    move |s, tx| {
                        if has_win {
                            set(s, clear_next.clone());
                            tx.instant();
                        }
                    },
                ))
                .child(seg_choice(
                    "shot-lip-window-local",
                    "局部时段 (ms)",
                    "仅在指定毫秒区间内锁口型，区间外生成环境声",
                    cw2,
                    has_win,
                    true,
                    move |s, tx| {
                        if !has_win {
                            set(s, enable_next.clone());
                            tx.instant();
                        }
                    },
                ));
            out.push(win_row);
            if has_win
                && let (Some(sf), Some(ef)) = (&ctx.lip_window_start, &ctx.lip_window_end)
            {
                let target = ctx.target;
                let apply_w = 56.;
                let fw = ((w - apply_w - space::XS * 2.) * 0.5).max(52.);
                let start_box = ms_input("shot-lip-window-start", "起(ms)", sf, fw, target, true);
                let end_box = ms_input("shot-lip-window-end", "止(ms)", ef, fw, target, false);
                let cur_for_apply = current.clone();
                let apply_btn = seg_choice(
                    "shot-lip-window-apply",
                    "应用",
                    "应用局部口型起止毫秒",
                    apply_w,
                    false,
                    true,
                    move |s, tx| {
                        let (raw_s, raw_e) = match target {
                            ContinuityTarget::Canvas(_) => (
                                s.draft.lip_sync_start_edit.text.trim().to_owned(),
                                s.draft.lip_sync_end_edit.text.trim().to_owned(),
                            ),
                            ContinuityTarget::Review => s
                                .gen_ui
                                .review
                                .as_ref()
                                .map(|r| {
                                    (
                                        r.lip_sync_start_edit.text.trim().to_owned(),
                                        r.lip_sync_end_edit.text.trim().to_owned(),
                                    )
                                })
                                .unwrap_or_default(),
                            ContinuityTarget::Standalone => return,
                        };
                        match (raw_s.parse::<u32>(), raw_e.parse::<u32>()) {
                            (Ok(start_ms), Ok(end_ms)) => {
                                match validate_lip_sync_window(LipSyncWindow { start_ms, end_ms }) {
                                    Ok(win) => {
                                        let mut next = cur_for_apply.clone();
                                        next.lip_sync_window = Some(win);
                                        set(s, next);
                                    }
                                    Err(err) => s.session.jobs.note(err),
                                }
                            }
                            _ => s.session.jobs.note("局部口型区间请输入有效毫秒整数"),
                        }
                        tx.instant();
                    },
                );
                out.push(
                    row()
                        .size(w, HEIGHT)
                        .gap(space::XS)
                        .shrink_by(0.)
                        .child(start_box)
                        .child(end_box)
                        .child(apply_btn),
                );
            }
        }
    }

    out
}

fn ms_input(
    key: &'static str,
    placeholder: &'static str,
    field: &rune::TextEdit,
    w: f32,
    target: ContinuityTarget,
    is_start: bool,
) -> El {
    let input = text_input(field, TextStyle::new(font::CAPTION, font::NORMAL))
        .single_line()
        .key(key)
        .label(placeholder)
        .on_edit_opt(move |s: &mut Studio| match target {
            ContinuityTarget::Canvas(id) => {
                if s.draft.owner == Some(id) {
                    Some(if is_start {
                        &mut s.draft.lip_sync_start_edit
                    } else {
                        &mut s.draft.lip_sync_end_edit
                    })
                } else {
                    None
                }
            }
            ContinuityTarget::Review => s.gen_ui.review.as_mut().map(|r| {
                r.invalidate_plan();
                if is_start {
                    &mut r.lip_sync_start_edit
                } else {
                    &mut r.lip_sync_end_edit
                }
            }),
            ContinuityTarget::Standalone => None,
        })
        .placeholder(placeholder, c(PLACEHOLDER))
        .color(c(INK))
        .caret(c(BLUE), c(SELECTION))
        .size((w - space::SM).max(20.), 18.)
        .absolute(space::XXS, 5.);
    el().size(w, HEIGHT)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(INPUT))
        .border(
            space::HAIR,
            c(if field.focused {
                FIELD.focus
            } else {
                FIELD.normal
            }),
        )
        .child(input)
}

/// Transparent audio protocol summary for «生成参数与费用» (never exposes raw secrets/URLs).
pub(in crate::studio::services) fn protocol_summary(s: &Studio, est: &Estimate) -> Option<String> {
    let mode = est.performance_mode.filter(|m| !m.is_default())?;
    let is_tela = s
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == est.service_id)
        .is_some_and(|p| p.driver == Driver::Tela);
    let text = match (mode, est.lip_sync_window, is_tela) {
        (PerformanceMode::LipSync, Some(w), true) => format!(
            "对白与音频协议：口型同步 (Tela audio=forced:{}ms-{}ms · 局部锁口型)",
            w.start_ms, w.end_ms
        ),
        (PerformanceMode::LipSync, Some(w), false) => {
            format!("对白与音频协议：口型同步（局部 {}–{} ms）", w.start_ms, w.end_ms)
        }
        (PerformanceMode::LipSync, None, true) => {
            "对白与音频协议：口型同步 (Tela audio=forced · 纯 WAV 强驱口型)".into()
        }
        (PerformanceMode::LipSync, None, false) => "对白与音频协议：口型同步".into(),
        (PerformanceMode::VoiceGuide, _, true) => {
            "对白与音频协议：音色引导 (Tela audio=generate · 纯 WAV 引导)".into()
        }
        (PerformanceMode::VoiceGuide, _, false) => "对白与音频协议：音色引导".into(),
        (PerformanceMode::SilentListen, _, true) => {
            "对白与音频协议：闭嘴聆听 (Tela audio=none · 不上传画外音，回片后本地合轨)".into()
        }
        (PerformanceMode::SilentListen, _, false) => {
            "对白与音频协议：闭嘴聆听 (不上传画外音，回片后本地合轨)".into()
        }
        (PerformanceMode::AmbientOnly, _, true) => {
            if est.generate_audio == Some(false) {
                "对白与音频协议：纯环境静音 (Tela audio=none · 零音频上传)".into()
            } else {
                "对白与音频协议：纯环境无对白 (Tela audio=generate · 零音频上传)".into()
            }
        }
        (PerformanceMode::AmbientOnly, _, false) => "对白与音频协议：纯环境无对白".into(),
        (PerformanceMode::Auto, _, _) => return None,
    };
    Some(text)
}
