//! Capability-gated consistency & motion controls appended to `shot-parameters-list`,
//! plus transparent wire preview formatting for «生成参数与费用».
use super::ShotParameters;
use crate::canvas::Id;
use crate::studio::Studio;
use paida_core::render::Estimate;
use paida_generation::{AnchorStrength, CreationSpec, MotionGuidance};
use paida_ui::{controls, glyph::scaled as glyph, paint::*, tokens::*};
use rune::{El, TextEdit, TextStyle, Tx, el, row, text_input};

const HEIGHT: f32 = 28.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum ContinuityTarget {
    Canvas(Id),
    Review,
    Standalone,
}

#[derive(Clone, Debug)]
pub(in crate::studio) struct ContinuityContext {
    pub target: ContinuityTarget,
    pub packs: Vec<(Id, String, bool)>,
    pub selected_pack_id: Option<Id>,
    pub inherited_no_onscreen_text: bool,
    pub has_anchors: bool,
    pub has_videos: bool,
    pub audio_count: usize,
    pub is_video: bool,
    pub negative_field: Option<TextEdit>,
    pub lip_window_start: Option<TextEdit>,
    pub lip_window_end: Option<TextEdit>,
    pub default_lip_window: Option<paida_generation::LipSyncWindow>,
}

impl ContinuityContext {
    pub(in crate::studio) fn for_canvas(
        s: &Studio,
        id: Id,
        is_video: bool,
        has_anchors: bool,
        has_videos: bool,
    ) -> Self {
        let packs = s
            .session
            .continuity_pack_list()
            .into_iter()
            .map(|h| (h.pack.id, h.pack.name, h.healthy))
            .collect();
        let prefs = s.draft.prefs_for(id);
        let selected_pack_id = prefs.and_then(|p| p.continuity_pack_id);
        let audio_count = if is_video {
            prefs.map_or(0, |p| p.audio_reference_ids.len())
        } else {
            0
        };
        let inherited_no_onscreen_text = selected_pack_id
            .and_then(|pid| s.board.continuity_packs.get(&pid))
            .is_some_and(|p| p.no_onscreen_text);
        let negative_field = Some(if s.draft.owner == Some(id) {
            s.draft.negative_prompt_edit.clone()
        } else {
            TextEdit::new(
                prefs
                    .and_then(|p| p.negative_prompt.as_deref())
                    .unwrap_or(""),
            )
        });
        let (lip_window_start, lip_window_end) = if s.draft.owner == Some(id) {
            (
                Some(s.draft.lip_sync_start_edit.clone()),
                Some(s.draft.lip_sync_end_edit.clone()),
            )
        } else {
            let win = prefs.and_then(|p| p.lip_sync_window);
            (
                Some(TextEdit::new(
                    win.map(|w| w.start_ms.to_string()).unwrap_or_default(),
                )),
                Some(TextEdit::new(
                    win.map(|w| w.end_ms.to_string()).unwrap_or_default(),
                )),
            )
        };
        let default_lip_window = s
            .board
            .get(id)
            .and_then(|n| n.dialogue.as_deref())
            .and_then(|t| {
                t.lines
                    .iter()
                    .find(|l| {
                        !l.muted
                            && l.delivery
                                == paida_core::dialogue::DialogueDelivery::SpeakingOnCamera
                    })
                    .or_else(|| t.lines.iter().find(|l| !l.muted))
            })
            .map(|l| paida_generation::LipSyncWindow {
                start_ms: l.start_ms,
                end_ms: l.end_ms,
            });
        Self {
            target: ContinuityTarget::Canvas(id),
            packs,
            selected_pack_id,
            inherited_no_onscreen_text,
            has_anchors,
            has_videos,
            audio_count,
            is_video,
            negative_field,
            lip_window_start,
            lip_window_end,
            default_lip_window,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::studio) fn for_review(
        s: &Studio,
        node_id: Id,
        selected_pack_id: Option<Id>,
        is_video: bool,
        has_anchors: bool,
        has_videos: bool,
        audio_count: usize,
        negative_field: TextEdit,
        lip_window_start: TextEdit,
        lip_window_end: TextEdit,
    ) -> Self {
        let packs = s
            .session
            .continuity_pack_list()
            .into_iter()
            .map(|h| (h.pack.id, h.pack.name, h.healthy))
            .collect();
        let inherited_no_onscreen_text = selected_pack_id
            .and_then(|pid| s.board.continuity_packs.get(&pid))
            .is_some_and(|p| p.no_onscreen_text);
        let default_lip_window = s
            .board
            .get(node_id)
            .and_then(|n| n.dialogue.as_deref())
            .and_then(|t| {
                t.lines
                    .iter()
                    .find(|l| {
                        !l.muted
                            && l.delivery
                                == paida_core::dialogue::DialogueDelivery::SpeakingOnCamera
                    })
                    .or_else(|| t.lines.iter().find(|l| !l.muted))
            })
            .map(|l| paida_generation::LipSyncWindow {
                start_ms: l.start_ms,
                end_ms: l.end_ms,
            });
        Self {
            target: ContinuityTarget::Review,
            packs,
            selected_pack_id,
            inherited_no_onscreen_text,
            has_anchors,
            has_videos,
            audio_count,
            is_video,
            negative_field: Some(negative_field),
            lip_window_start: Some(lip_window_start),
            lip_window_end: Some(lip_window_end),
            default_lip_window,
        }
    }

    pub(in crate::studio) fn standalone(
        is_video: bool,
        has_anchors: bool,
        has_videos: bool,
    ) -> Self {
        Self {
            target: ContinuityTarget::Standalone,
            packs: Vec::new(),
            selected_pack_id: None,
            inherited_no_onscreen_text: false,
            has_anchors,
            has_videos,
            audio_count: 0,
            is_video,
            negative_field: None,
            lip_window_start: None,
            lip_window_end: None,
            default_lip_window: None,
        }
    }
}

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
        .fill(c(if on && enabled {
            ACCENT_SOFT
        } else {
            SLOT
        }))
        .hover_fill(c(if on { ACCENT_ACTIVE } else { ROW.hover }))
        .press_fill(c(ROW.pressed))
        .center()
        .child(label(title, font::CAPTION, fg).truncate());
    paida_ui::hint::<Studio>(btn, &key, tip)
}

/// Build the 4 capability-gated consistency control blocks for `shot-parameters-list`.
pub(in crate::studio) fn sections(
    spec: Option<&CreationSpec>,
    ctx: &ContinuityContext,
    current: &ShotParameters,
    w: f32,
    set: impl Fn(&mut Studio, ShotParameters) + Copy + 'static,
) -> Vec<El> {
    let mut out = Vec::new();
    let target = ctx.target;

    // 1. Project-level Consistency Lock Pack selector (canvas & review only).
    if target != ContinuityTarget::Standalone {
        out.push(section_head("一致性锁定包", w));
        if ctx.packs.is_empty() {
            out.push(
                label(
                    "暂无锁定包 · 可在资产库「锁定包」标签页新建",
                    font::MICRO,
                    MUTED,
                )
                .w(w)
                .wrap()
                .shrink_by(0.),
            );
        } else {
            let mut choices: Vec<(Option<Id>, String, String, bool)> = vec![(
                None,
                "不使用".into(),
                "取消当前镜头的一致性锁定包".into(),
                true,
            )];
            for (pid, name, healthy) in &ctx.packs {
                let tip = if *healthy {
                    format!("绑定锁定包「{name}」")
                } else {
                    format!("绑定锁定包「{name}」（含待修复资产）")
                };
                choices.push((Some(*pid), name.clone(), tip, *healthy));
            }
            let cols = if w >= 290. { 3 } else { 2 };
            let cw = (w - space::XS * (cols - 1) as f32) / cols as f32;
            for chunk in choices.chunks(cols) {
                let mut line = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
                for (pid, name, tip, healthy) in chunk {
                    let pid = *pid;
                    let on = ctx.selected_pack_id == pid;
                    let key = match pid {
                        Some(id) => format!("shot-pack-{id}"),
                        None => "shot-pack-none".into(),
                    };
                    let label_text = if *healthy {
                        name.clone()
                    } else {
                        format!("! {name}")
                    };
                    line = line.child(seg_choice(
                        key,
                        &label_text,
                        tip,
                        cw,
                        on,
                        true,
                        move |s, tx| {
                            match target {
                                ContinuityTarget::Canvas(id) => {
                                    s.draft.prefs_mut(id).continuity_pack_id = pid;
                                    s.sync_text();
                                }
                                ContinuityTarget::Review => {
                                    if let Some(r) = s.gen_ui.review.as_mut() {
                                        r.continuity_pack_id = pid;
                                        r.invalidate_plan();
                                    }
                                    s.refresh_review_plan();
                                }
                                ContinuityTarget::Standalone => {}
                            }
                            tx.instant();
                        },
                    ));
                }
                out.push(line);
            }
        }
    }

    // 2. Anchor adherence strength (`严格` / `自然` / `宽松`).
    if ctx.is_video {
        let model_ok = spec.is_some_and(|sp| sp.supports_anchor_strength);
        let enabled = model_ok && ctx.has_anchors;
        let reason = if !model_ok {
            "当前模型不支持起收幅保护力度"
        } else if !ctx.has_anchors {
            "请先设置首尾帧或起幅锚点"
        } else {
            "控制画面对起/收幅构图的贴合程度"
        };
        let active = current.anchor_strength.unwrap_or(AnchorStrength::Strict);
        out.push(section_head("起收幅保护", w));
        let cw = (w - space::XS * 2.) / 3.;
        let mut line = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
        for (val, key, title) in [
            (AnchorStrength::Strict, "shot-anchor-strict", "严格"),
            (AnchorStrength::Balanced, "shot-anchor-balanced", "自然"),
            (AnchorStrength::Loose, "shot-anchor-loose", "宽松"),
        ] {
            let on = active == val;
            let mut next = current.clone();
            next.anchor_strength = (val != AnchorStrength::Strict).then_some(val);
            line = line.child(seg_choice(
                key,
                title,
                reason,
                cw,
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
        out.push(line);

        // 3. 3D Motion guidance (`均衡 0.23MP` / `纯动作语义` / `完整画面`).
        let motion_ok = spec.is_some_and(|sp| sp.supports_motion_guidance);
        let motion_enabled = motion_ok && ctx.has_videos;
        let motion_reason = if !motion_ok {
            "当前模型不支持 3D 动作视频引导模式"
        } else if !ctx.has_videos {
            "勾选参考视频后可用"
        } else {
            "控制 3D 动作参考视频的编码像素，避免白模覆盖服化道"
        };
        let active_motion = current.motion_guidance.unwrap_or(MotionGuidance::Balanced);
        out.push(section_head("3D 动作视频引导", w));
        let mut mline = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
        for (val, key, title) in [
            (
                MotionGuidance::Balanced,
                "shot-motion-balanced",
                "均衡 0.23MP",
            ),
            (
                MotionGuidance::SemanticOnly,
                "shot-motion-semantic_only",
                "纯动作语义",
            ),
            (MotionGuidance::Full, "shot-motion-full", "完整画面"),
        ] {
            let on = active_motion == val;
            let mut next = current.clone();
            next.motion_guidance = Some(val);
            mline = mline.child(seg_choice(
                key,
                title,
                motion_reason,
                cw,
                on,
                motion_enabled,
                move |s, tx| {
                    if !on {
                        set(s, next.clone());
                        tx.instant();
                    }
                },
            ));
        }
        out.push(mline);
    }

    // 4. Screen cleanliness: anti-onscreen-text toggle + single-line negative constraint input.
    let cfg_note = if spec.is_some_and(|sp| sp.cfg_active) {
        "画面洁净 · CFG 已开"
    } else {
        "画面洁净 · 洁净提示词"
    };
    out.push(section_head(cfg_note, w));
    let inherited_on = current.no_onscreen_text.is_none() && ctx.inherited_no_onscreen_text;
    let no_text_on = current
        .no_onscreen_text
        .unwrap_or(ctx.inherited_no_onscreen_text);
    let mut next_no_text = current.clone();
    next_no_text.no_onscreen_text = Some(!no_text_on);
    let toggle_tip = if inherited_on {
        "当前继承锁定包的防画面文字设置；点击可为本镜头单独关闭"
    } else {
        "剥离反话诱因并叠加防文字基线，不修改原提示词"
    };
    let toggle_label = if inherited_on {
        "防画面文字（继承锁定包）"
    } else {
        "防画面文字"
    };
    let toggle = controls::action(
        "shot-no-onscreen-text",
        toggle_tip,
        w,
        HEIGHT,
        move |s, tx| {
            set(s, next_no_text.clone());
            tx.instant();
        },
    )
    .role("checkbox")
    .checked(no_text_on)
    .shrink_by(0.)
    .radius(radius::ELEMENT)
    .fill(c(if no_text_on { ACCENT_SOFT } else { SLOT }))
    .hover_fill(c(if no_text_on {
        ACCENT_ACTIVE
    } else {
        ROW.hover
    }))
    .child(
        row()
            .size(w, HEIGHT)
            .px(space::XS)
            .gap(space::XS)
            .items_center()
            .child(if no_text_on {
                glyph("check", 12., BLUE).shrink_by(0.)
            } else {
                el().size(12., 12.)
                    .radius(3.)
                    .border(space::HAIR, c(EDGE_STRONG))
                    .shrink_by(0.)
            })
            .child(
                label(toggle_label, font::CAPTION, if no_text_on { BLUE } else { INK })
                    .truncate(),
            ),
    );
    out.push(paida_ui::hint::<Studio>(
        toggle,
        "shot-no-onscreen-text",
        toggle_tip,
    ));

    let neg_supported = spec.is_none_or(|sp| sp.supports_negative_prompt);
    if let Some(field) = &ctx.negative_field {
        let neg_box = if neg_supported {
            let input = text_input(field, TextStyle::new(font::CAPTION, font::NORMAL))
                .single_line()
                .key("shot-negative-prompt")
                .label("负向约束")
                .on_edit_opt(move |s: &mut Studio| match target {
                    ContinuityTarget::Canvas(id) => {
                        if s.draft.owner == Some(id) {
                            Some(&mut s.draft.negative_prompt_edit)
                        } else {
                            None
                        }
                    }
                    ContinuityTarget::Review => s.gen_ui.review.as_mut().map(|r| {
                        r.invalidate_plan();
                        &mut r.negative_prompt
                    }),
                    ContinuityTarget::Standalone => None,
                })
                .placeholder("负向约束（不希望出现的元素）…", c(PLACEHOLDER))
                .color(c(INK))
                .caret(c(BLUE), c(SELECTION))
                .size(w - space::MD, 18.)
                .absolute(space::XS, 5.);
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
        } else {
            let disabled = el()
                .key("shot-negative-prompt")
                .disabled(true)
                .size(w, HEIGHT)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(SLOT))
                .px(space::XS)
                .items_center()
                .child(label("当前模型不支持负向约束", font::CAPTION, DISABLED));
            paida_ui::hint::<Studio>(disabled, "shot-negative-prompt", "当前模型不支持负向约束")
        };
        out.push(neg_box);
    }

    out
}

/// Format authoritative `<Picture 1..N>` / `<Video 1..M>` order, `wire_negative_prompt`,
/// `cfg_active` state, and `Estimate.warnings` for the transparent preview sheet.
pub(in crate::studio::services) fn preview_details(s: &Studio, est: &Estimate) -> String {
    let mut lines = Vec::new();
    let mut pic_idx = 0usize;
    let mut pic_items = Vec::new();
    for &id in &est.reference_ids {
        pic_idx += 1;
        let name = s
            .board
            .project_node(id)
            .map(|n| n.title.as_str())
            .unwrap_or("图片");
        let tag = if est.pack_asset_ids.contains(&id) {
            "[锁定包]"
        } else {
            ""
        };
        pic_items.push(format!("<Picture {pic_idx}>{tag} {name}"));
    }
    if let Some(fid) = est.first_frame_id {
        pic_idx += 1;
        let name = s
            .board
            .project_node(fid)
            .map(|n| n.title.as_str())
            .unwrap_or("起幅");
        pic_items.push(format!("<Picture {pic_idx}>[起幅] {name}"));
    }
    if let Some(lid) = est.last_frame_id {
        pic_idx += 1;
        let name = s
            .board
            .project_node(lid)
            .map(|n| n.title.as_str())
            .unwrap_or("收幅");
        pic_items.push(format!("<Picture {pic_idx}>[收幅] {name}"));
    }
    if !pic_items.is_empty() {
        lines.push(format!("图片发送顺序：{}", pic_items.join("  →  ")));
    }
    if !est.video_reference_ids.is_empty() {
        let vids: Vec<String> = est
            .video_reference_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let name = s
                    .board
                    .project_node(*id)
                    .map(|n| n.title.as_str())
                    .unwrap_or("视频");
                format!("<Video {}> {name}", i + 1)
            })
            .collect();
        lines.push(format!("视频发送顺序：{}", vids.join("  →  ")));
    }
    if !est.audio_reference_ids.is_empty() {
        let auds: Vec<String> = est
            .audio_reference_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let name = s
                    .board
                    .project_node(*id)
                    .map(|n| n.title.as_str())
                    .unwrap_or("音频");
                format!("<Audio {}> {name}", i + 1)
            })
            .collect();
        lines.push(format!("音频发送顺序：{}", auds.join("  →  ")));
    }
    if let Some(pid) = est.continuity_pack_id {
        let pack_name = s
            .board
            .continuity_packs
            .get(&pid)
            .map(|p| p.name.as_str())
            .unwrap_or("锁定包");
        lines.push(format!("一致性锁定包：{pack_name}（#{}）", pid));
    }
    let mut controls = Vec::new();
    if let Some(strength) = est.anchor_strength {
        let label = match strength {
            AnchorStrength::Strict => "严格",
            AnchorStrength::Balanced => "自然",
            AnchorStrength::Loose => "宽松",
        };
        controls.push(format!("起收幅保护：{label}"));
    }
    if let Some(motion) = est.motion_guidance {
        let label = match motion {
            MotionGuidance::Balanced => "均衡 0.23MP",
            MotionGuidance::SemanticOnly => "纯动作语义",
            MotionGuidance::Full => "完整画面",
        };
        controls.push(format!("动作视频引导：{label}"));
    }
    if est.no_onscreen_text {
        controls.push("防画面文字：开".into());
    }
    if !controls.is_empty() {
        lines.push(controls.join("  ·  "));
    }
    if let Some(proto) = super::dialogue::protocol_summary(s, est) {
        lines.push(proto);
    }
    lines.push(if est.cfg_active {
        "CFG 负向引导：已启用（模型按 CFG + prompt_neg 执行双通道引导）".into()
    } else {
        "CFG 负向引导：未启用（当前依赖洁净提示词防线保护）".into()
    });
    if let Some(neg) = est
        .wire_negative_prompt
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("合并后负向词：{neg}"));
    }
    for warn in &est.warnings {
        lines.push(format!("提示：{warn}"));
    }
    lines.join("\n")
}
