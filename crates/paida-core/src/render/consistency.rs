//! Continuity lock-pack resolution, structured prompt compilation, and
//! anti-onscreen-text double defense. Never mutates `node.prompt` on canvas.
use super::{Options, VideoMode};
use crate::{
    Session,
    canvas::{AssetRole, Id, Kind},
    continuity::{ContinuityPack, ContinuityTrace, MAX_SAFE_ID, validate_safe_line},
    generation::{
        Capability, Driver, MAX_MEDIA_PROMPT_BYTES, MAX_NEGATIVE_PROMPT_BYTES, PerformanceMode,
        Profile, RefImageRole, validate_negative_prompt,
    },
    session::Result,
    stage::check_safe_existing_file,
};
use std::{collections::BTreeSet, path::PathBuf};

/// English-heavy negative baseline for anti-text defense (Defense B),
/// aligned with Tela H3 / Wan / SDXL / Flux negative conditioning.
pub const ANTI_TEXT_NEGATIVE_BASELINE: &str = "text, subtitle, caption, watermark, logo, title card, speech bubble, signage text, Chinese characters, English letters, UI overlay, lower third";

const CLEAN_PHOTOGRAPHY_DIRECTIVE: &str =
    "Clean live-action cinematic footage, continuous pure photographic frame, silent visual acting.";

/// Chinese and English reverse-trigger phrases that paradoxically induce
/// hallucinated onscreen text/subtitles when left in the positive prompt.
const REVERSE_TEXT_PHRASES: &[&str] = &[
    "画面不要出现任何文字",
    "画面不要出现文字",
    "画面不要有字",
    "画面中不要出现文字",
    "画面中不要有字",
    "画面中无字",
    "画面无任何文字",
    "画面无文字",
    "画面无字",
    "不要出现任何文字",
    "不要出现文字",
    "不要出现字幕",
    "不出现任何文字",
    "不出现文字",
    "不出现字幕",
    "不要有文字",
    "不要有字幕",
    "不要文字",
    "不要字幕",
    "不要字母",
    "无任何文字",
    "不含任何文字",
    "不含文字",
    "不含字幕",
    "无字幕",
    "无文字",
    "没有文字",
    "没有字幕",
    "no onscreen text",
    "no on-screen text",
    "no subtitles",
    "no subtitle",
    "no captions",
    "no caption",
    "no watermark",
    "no text",
];

pub(super) struct ResolvedInputs {
    pub target_node_id: Id,
    pub originals: Vec<(Id, PathBuf)>,
    pub roles: Vec<RefImageRole>,
    pub pack: Option<ContinuityPack>,
    pub pack_asset_ids: Vec<Id>,
    pub pack_images_skipped_in_flf: bool,
    /// Populated only for anchored `ReferenceToVideo` (not `FirstLastFrame`).
    pub first_frame: Option<(Id, PathBuf)>,
    pub last_frame: Option<(Id, PathBuf)>,
    /// Populated whenever anchors were explicitly requested (including `FirstLastFrame`).
    pub trace_first_frame_id: Option<Id>,
    pub trace_last_frame_id: Option<Id>,
    pub shot_scale: Option<String>,
    pub no_onscreen_text: bool,
    pub explicit_negative_prompt: Option<String>,
}

pub(super) struct CompiledConsistency {
    pub wire_prompt: String,
    pub wire_negative_prompt: Option<String>,
    pub image_roles: Vec<RefImageRole>,
    pub warnings: Vec<String>,
    pub trace: Option<Box<ContinuityTrace>>,
}

fn asset_role_to_ref_role(role: AssetRole) -> RefImageRole {
    match role {
        AssetRole::Character => RefImageRole::Character,
        AssetRole::Scene => RefImageRole::Scene,
        AssetRole::Prop => RefImageRole::Prop,
        _ => RefImageRole::General,
    }
}

fn role_label(role: RefImageRole) -> &'static str {
    match role {
        RefImageRole::Character => "角色",
        RefImageRole::Scene => "场景",
        RefImageRole::Prop => "道具",
        RefImageRole::General => "参考",
    }
}

impl Session {
    pub(super) fn resolve_consistency_inputs(
        &self,
        target: Id,
        kind: Kind,
        options: &Options,
    ) -> Result<ResolvedInputs> {
        let shot_scale = options
            .shot_scale
            .as_deref()
            .map(|s| validate_safe_line(s, "景别", 32).map(str::to_owned))
            .transpose()?;
        let shot_neg = validate_negative_prompt(options.negative_prompt.as_deref())?
            .map(str::to_owned);

        if kind != Kind::Video {
            if options.first_frame_id.is_some() || options.last_frame_id.is_some() {
                return Err("起收幅锚点仅适用于视频节点".into());
            }
            if options.anchor_strength.is_some() {
                return Err("起收幅保护力度仅适用于视频节点".into());
            }
            if options.motion_guidance.is_some() {
                return Err("动作视频引导模式仅适用于视频节点".into());
            }
            if options.performance_mode.is_some() || options.lip_sync_window.is_some() {
                return Err("对白表演与口型同步参数仅适用于视频节点".into());
            }
        }
        if options.last_frame_id.is_some() && options.first_frame_id.is_none() {
            return Err("指定尾帧锚点前必须先指定首帧锚点".into());
        }
        if options.first_frame_id.is_some_and(|v| v == 0 || v > MAX_SAFE_ID)
            || options.last_frame_id.is_some_and(|v| v == 0 || v > MAX_SAFE_ID)
            || (options.first_frame_id.is_some() && options.first_frame_id == options.last_frame_id)
        {
            return Err("首尾帧锚点节点编号无效或重复".into());
        }

        let pack = match options.continuity_pack_id {
            Some(pid) => {
                if pid == 0 || pid > MAX_SAFE_ID {
                    return Err("一致性锁定包编号无效".into());
                }
                let p = self
                    .board
                    .continuity_packs
                    .get(&pid)
                    .ok_or_else(|| format!("找不到一致性锁定包 {pid}"))?;
                p.validate()?;
                Some(p.clone())
            }
            None => None,
        };

        let mut originals = Vec::new();
        let mut roles = Vec::new();
        let mut pack_asset_ids = Vec::new();
        let mut pack_images_skipped_in_flf = false;
        let mut seen = BTreeSet::new();

        if let Some(p) = &pack {
            let ordered = p.ordered_assets();
            if options.video_mode == Some(VideoMode::FirstLastFrame) && !ordered.is_empty() {
                pack_images_skipped_in_flf = true;
            } else {
                for (asset_id, role) in ordered {
                    let node = match self.board.project_node(asset_id) {
                        Some(n) => n,
                        None if self.board.stored_nodes().any(|n| n.id == asset_id) => {
                            return Err(format!(
                                "锁定包中的资产节点 {asset_id} 所在画布已删除，请先还原画布或更新锁定包"
                            ));
                        }
                        None => {
                            return Err(format!(
                                "锁定包中的资产节点 {asset_id} 已删除，请更新锁定包"
                            ));
                        }
                    };
                    if node.kind != Kind::Image {
                        return Err(format!("锁定包中的节点 {asset_id} 不是图片资产"));
                    }
                    let rel = node.image.as_ref().ok_or_else(|| {
                        format!("锁定包中的资产节点 {asset_id} 尚未导入或生成图片")
                    })?;
                    if check_safe_existing_file(&self.root, rel)?.is_none() {
                        return Err(format!("锁定包中的资产图片（节点 {asset_id}）缺失，未提交"));
                    }
                    seen.insert(asset_id);
                    pack_asset_ids.push(asset_id);
                    originals.push((asset_id, rel.clone()));
                    roles.push(role);
                }
            }
        }

        let explicit_flf_anchors = options.video_mode == Some(VideoMode::FirstLastFrame)
            && options.first_frame_id.is_some();
        if explicit_flf_anchors && options.references.as_ref().is_some_and(|r| !r.is_empty()) {
            return Err("首尾帧模式下请勿同时传递 references 与 first_frame_id".into());
        }

        let mut first_frame = None;
        let mut last_frame = None;
        let mut trace_first_frame_id = options.first_frame_id;
        let mut trace_last_frame_id = options.last_frame_id;

        if explicit_flf_anchors {
            for fid in [options.first_frame_id, options.last_frame_id]
                .into_iter()
                .flatten()
            {
                let item = self.node(fid)?;
                let rel = item
                    .image
                    .as_ref()
                    .ok_or_else(|| format!("首尾帧节点 {fid} 没有图片"))?;
                if check_safe_existing_file(&self.root, rel)?.is_none() {
                    return Err(format!("首尾帧图片（节点 {fid}）缺失，未提交"));
                }
                seen.insert(fid);
                originals.push((fid, rel.clone()));
                roles.push(RefImageRole::General);
            }
        } else {
            let manual_ids = options.references.clone().unwrap_or_else(|| {
                if !pack_asset_ids.is_empty()
                    || options.first_frame_id.is_some()
                    || !options.video_reference_ids.is_empty()
                    || !options.audio_reference_ids.is_empty()
                {
                    Vec::new()
                } else {
                    self.linked_images(target)
                }
            });
            let mut manual_seen = BTreeSet::new();
            for &mid in &manual_ids {
                if !manual_seen.insert(mid) {
                    return Err("请勿重复引用同一张图片".into());
                }
                // Deduplicate against already-expanded pack assets cleanly.
                if seen.contains(&mid) {
                    continue;
                }
                let item = self.node(mid)?;
                let rel = item.image.as_ref().ok_or("参考节点没有图片")?;
                if !self.root.join(rel).is_file() {
                    return Err("参考图片缺失，未提交".into());
                }
                seen.insert(mid);
                originals.push((mid, rel.clone()));
                roles.push(asset_role_to_ref_role(item.role()));
            }
            if let Some(fid) = options.first_frame_id {
                if seen.contains(&fid) {
                    return Err("起幅锚点不可与锁定包资产或参考图重复".into());
                }
                let item = self.node(fid)?;
                let rel = item
                    .image
                    .as_ref()
                    .ok_or_else(|| format!("起幅锚点节点 {fid} 没有图片"))?;
                if check_safe_existing_file(&self.root, rel)?.is_none() {
                    return Err(format!("起幅锚点图片（节点 {fid}）缺失，未提交"));
                }
                first_frame = Some((fid, rel.clone()));
            }
            if let Some(lid) = options.last_frame_id {
                if seen.contains(&lid) {
                    return Err("收幅锚点不可与锁定包资产或参考图重复".into());
                }
                let item = self.node(lid)?;
                let rel = item
                    .image
                    .as_ref()
                    .ok_or_else(|| format!("收幅锚点节点 {lid} 没有图片"))?;
                if check_safe_existing_file(&self.root, rel)?.is_none() {
                    return Err(format!("收幅锚点图片（节点 {lid}）缺失，未提交"));
                }
                last_frame = Some((lid, rel.clone()));
            }
            if options.video_mode == Some(VideoMode::FirstLastFrame) && trace_first_frame_id.is_none() {
                trace_first_frame_id = originals.first().map(|(id, _)| *id);
                trace_last_frame_id = originals.get(1).map(|(id, _)| *id);
            }
        }

        let no_onscreen_text = options
            .no_onscreen_text
            .unwrap_or_else(|| pack.as_ref().is_some_and(|p| p.no_onscreen_text));

        let explicit_negative_prompt = merge_negative_parts(
            pack.as_ref().and_then(|p| p.negative_prompt.as_deref()),
            shot_neg.as_deref(),
            None,
        )?;

        Ok(ResolvedInputs {
            target_node_id: target,
            originals,
            roles,
            pack,
            pack_asset_ids,
            pack_images_skipped_in_flf,
            first_frame,
            last_frame,
            trace_first_frame_id,
            trace_last_frame_id,
            shot_scale,
            no_onscreen_text,
            explicit_negative_prompt,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn compile_consistency(
        &self,
        resolved: &ResolvedInputs,
        profile: &Profile,
        active_model: &str,
        cap: Capability,
        base_wire_prompt: String,
        options: &Options,
        total_images: usize,
        video_count: usize,
        audio_count: usize,
    ) -> Result<CompiledConsistency> {
        let mut warnings = Vec::new();
        if resolved.pack_images_skipped_in_flf {
            warnings.push(
                "首尾帧模式仅发送起收幅图片，未附加锁定包中的角色/场景/道具图（已保留光色与防文字约束；如需同时锁定资产与起收幅请切至全能参考）"
                    .into(),
            );
        }
        let routed = profile.has_model_routes(active_model);
        let use_picture_tags = routed || profile.driver == Driver::Tela;

        // 1. Build structured preamble only when continuity metadata is active.
        let mut preamble_lines = Vec::new();
        let has_asset_cards = resolved.originals.iter().any(|(id, _)| {
            self.board
                .project_node(*id)
                .is_some_and(|n| n.asset_card.is_some())
        });
        if resolved.pack.is_some() || has_asset_cards {
            for (idx, ((id, _), role)) in resolved
                .originals
                .iter()
                .zip(&resolved.roles)
                .enumerate()
            {
                let Some(node) = self.board.project_node(*id) else {
                    continue;
                };
                let is_pack_member = resolved.pack_asset_ids.contains(id);
                if !is_pack_member && node.asset_card.is_none() {
                    continue;
                }
                let tag = if use_picture_tags {
                    format!("<Picture {}>", idx + 1)
                } else {
                    format!("参考图 {}", idx + 1)
                };
                let title = clean_inline(&node.title);
                let mut line = format!("{tag}（{}：{}）", role_label(*role), title);
                if let Some(card) = node.asset_card.as_deref() {
                    if let Some(v) = &card.variant_label {
                        line.push_str(&format!("[{}]", v.trim()));
                    }
                    if !card.locked_traits.is_empty() {
                        line.push_str(&format!("，锁定特征：{}", card.locked_traits.join("、")));
                    }
                    if !card.variable_traits.is_empty() {
                        line.push_str(&format!("，当前造型：{}", card.variable_traits.join("、")));
                    }
                }
                preamble_lines.push(line);
            }
        }
        let mut effective_shot_scale = resolved.shot_scale.clone();
        if let Some(pack) = &resolved.pack {
            if !pack.style_constraints.is_empty() {
                preamble_lines.push(format!(
                    "跨镜光色与画风：{}",
                    pack.style_constraints.join("；")
                ));
            }
            if let Some(anchor) = &pack.stage_anchor {
                if effective_shot_scale.is_none() {
                    effective_shot_scale = anchor.shot_scale.clone();
                }
                if let Some(note) = &anchor.framing_note {
                    preamble_lines.push(format!("空间与机位构图：{note}"));
                }
            }
        }
        if let Some(scale) = &effective_shot_scale {
            preamble_lines.push(format!("景别：{scale}"));
        }

        let (supports_neg, cfg_inactive_tela) = model_negative_support(
            profile,
            active_model,
            cap,
            total_images,
            video_count,
            audio_count,
        );
        let dlg = super::dialogue_compile::compile_dialogue(
            self,
            resolved.target_node_id,
            resolved,
            options,
            use_picture_tags,
            audio_count,
            supports_neg,
            cfg_inactive_tela,
        )?;
        preamble_lines.extend(dlg.preamble_lines);
        warnings.extend(dlg.warnings);

        // 2. Anti-text Defense A (sanitize outgoing wire prompt, never node.prompt).
        let mut body = base_wire_prompt;
        if resolved.no_onscreen_text {
            let (cleaned, stripped) = strip_reverse_text_phrases(&body);
            if stripped {
                warnings.push(
                    "已自动从发送提示词中移除易诱发画内文字的反话短语，改由防文字正向与负向约束处理（原节点提示词未改动）"
                        .into(),
                );
            }
            if (options.generate_audio == Some(false)
                || options.performance_mode == Some(PerformanceMode::SilentListen))
                && contains_dialogue_quotes(&cleaned)
            {
                warnings.push(
                    "当前镜头为静音模式但提示词包含引号对白，模型可能将对白渲染为画内字幕；建议改为动作神态描述"
                        .into(),
                );
            }
            body = cleaned;
        }

        let mut wire_prompt = String::new();
        if !preamble_lines.is_empty() {
            wire_prompt.push_str("[一致性锁定] ");
            wire_prompt.push_str(&preamble_lines.join("；"));
            if !body.trim().is_empty() {
                wire_prompt.push('\n');
            }
        }
        wire_prompt.push_str(&body);
        if let Some(directive) = dlg.trailing_directive
            && !wire_prompt.contains(directive)
        {
            if !wire_prompt.trim().is_empty() {
                wire_prompt.push('\n');
            }
            wire_prompt.push_str(directive);
        }
        let spoken_mode = matches!(
            options.performance_mode,
            Some(PerformanceMode::LipSync | PerformanceMode::VoiceGuide)
        );
        let clean_directive = if spoken_mode {
            super::dialogue_compile::CLEAN_SPOKEN_DIRECTIVE
        } else {
            CLEAN_PHOTOGRAPHY_DIRECTIVE
        };
        if resolved.no_onscreen_text && !wire_prompt.contains(clean_directive) {
            if !wire_prompt.trim().is_empty() {
                wire_prompt.push('\n');
            }
            wire_prompt.push_str(clean_directive);
        }
        if wire_prompt.len() > MAX_MEDIA_PROMPT_BYTES {
            return Err(format!(
                "附加一致性锁定约束后的发送提示词超过 {MAX_MEDIA_PROMPT_BYTES} 字节上限，请精简描述或锁定特征"
            ));
        }

        // 3. Anti-text & Anti-mouth-speaking Defense B (negative prompt merging).
        let base_neg = if resolved.no_onscreen_text {
            if supports_neg {
                merge_negative_parts(
                    Some(ANTI_TEXT_NEGATIVE_BASELINE),
                    resolved.pack.as_ref().and_then(|p| p.negative_prompt.as_deref()),
                    options.negative_prompt.as_deref(),
                )?
            } else {
                warnings.push("当前模型不支持负向提示词，仅启用了正向防文字净化".into());
                // Explicit user/pack negative prompt still propagates so unsupported models reject honestly.
                resolved.explicit_negative_prompt.clone()
            }
        } else {
            resolved.explicit_negative_prompt.clone()
        };
        let wire_negative_prompt = merge_negative_parts(
            base_neg.as_deref(),
            dlg.extra_negative,
            None,
        )?;
        if wire_negative_prompt.is_some()
            && cfg_inactive_tela
            && options.performance_mode != Some(PerformanceMode::SilentListen)
        {
            warnings.push(
                "已发送负向提示词，但当前 Tela 模型未开启 CFG > 1.0，负向引导尚未激活（可在模型设置中调整）"
                    .into(),
            );
        }

        // 4. Image roles (only for ReferenceToVideo when at least one non-General role exists).
        let image_roles = if cap == Capability::ReferenceToVideo
            && resolved.roles.iter().any(|r| *r != RefImageRole::General)
        {
            resolved.roles.clone()
        } else {
            Vec::new()
        };

        // 5. Immutable ContinuityTrace provenance.
        let stage_snapshot_id = resolved.pack.as_ref().and_then(|p| {
            p.stage_anchor.as_ref().and_then(|a| {
                a.snapshot_id.clone().or_else(|| {
                    self.board
                        .project_node(a.stage_node_id)
                        .and_then(|n| n.stage.as_ref())
                        .and_then(|st| st.latest_snapshot.clone())
                })
            })
        });
        let trace = ContinuityTrace {
            pack_id: resolved.pack.as_ref().map(|p| p.id),
            pack_name: resolved.pack.as_ref().map(|p| p.name.clone()),
            pack_asset_ids: resolved.pack_asset_ids.clone(),
            first_frame_id: if cap == Capability::ReferenceToVideo {
                resolved.first_frame.as_ref().map(|(id, _)| *id)
            } else if options.first_frame_id.is_some() {
                resolved.trace_first_frame_id
            } else {
                None
            },
            last_frame_id: if cap == Capability::ReferenceToVideo {
                resolved.last_frame.as_ref().map(|(id, _)| *id)
            } else if options.last_frame_id.is_some() {
                resolved.trace_last_frame_id
            } else {
                None
            },
            anchor_strength: options.anchor_strength,
            motion_guidance: options.motion_guidance,
            shot_scale: effective_shot_scale,
            no_onscreen_text: resolved.no_onscreen_text,
            negative_prompt: resolved.explicit_negative_prompt.clone(),
            stage_snapshot_id,
            performance_mode: options.performance_mode.filter(|m| !m.is_default()),
            lip_sync_window: options.lip_sync_window,
            dialogue_line_ids: dlg.active_line_ids,
        };
        let trace = (!trace.is_empty()).then(|| Box::new(trace));

        Ok(CompiledConsistency {
            wire_prompt,
            wire_negative_prompt,
            image_roles,
            warnings,
            trace,
        })
    }
}

fn clean_inline(raw: &str) -> String {
    let s: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        "未命名".into()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn contains_dialogue_quotes(text: &str) -> bool {
    (text.contains('“') && text.contains('”')) || (text.contains('「') && text.contains('」'))
}

pub(crate) fn strip_reverse_text_phrases(input: &str) -> (String, bool) {
    let mut out = input.to_owned();
    let mut stripped = false;
    for &phrase in REVERSE_TEXT_PHRASES {
        if phrase.is_ascii() {
            loop {
                let lower = out.to_ascii_lowercase();
                let Some(pos) = lower.find(phrase) else {
                    break;
                };
                out.replace_range(pos..pos + phrase.len(), "");
                stripped = true;
            }
        } else if out.contains(phrase) {
            out = out.replace(phrase, "");
            stripped = true;
        }
    }
    if stripped {
        for (bad, good) in [
            ("，，", "，"),
            ("。。", "。"),
            ("、、", "、"),
            ("；；", "；"),
            (", ,", ","),
            (",,", ","),
            ("  ", " "),
        ] {
            while out.contains(bad) {
                out = out.replace(bad, good);
            }
        }
        out = out
            .trim()
            .trim_start_matches(['，', ',', '、', '；', ';', '。'])
            .trim()
            .to_owned();
    }
    (out, stripped)
}

fn merge_negative_parts(
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
) -> Result<Option<String>> {
    let mut parts = Vec::new();
    for raw in [a, b, c].into_iter().flatten() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !parts.iter().any(|existing: &String| existing == trimmed) {
            parts.push(trimmed.to_owned());
        }
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let merged = parts.join(", ");
    if merged.len() > MAX_NEGATIVE_PROMPT_BYTES {
        return Err(format!(
            "合并后的负向提示词超过 {MAX_NEGATIVE_PROMPT_BYTES} 字节限制，请精简锁定包或镜头的负向约束"
        ));
    }
    validate_negative_prompt(Some(&merged))?;
    Ok(Some(merged))
}

/// Returns `(supports_negative_prompt, is_tela_with_cfg_inactive)`.
fn model_negative_support(
    profile: &Profile,
    active_model: &str,
    cap: Capability,
    total_images: usize,
    video_count: usize,
    audio_count: usize,
) -> (bool, bool) {
    if profile.has_model_routes(active_model) {
        if let Ok(Some(spec)) = profile.creation_spec_for_inputs(
            active_model,
            cap,
            total_images,
            video_count,
            audio_count,
        ) {
            let cfg_inactive_tela = profile.driver == Driver::Tela && !spec.cfg_active;
            return (spec.supports_negative_prompt, cfg_inactive_tela);
        }
        if profile.driver == Driver::Tela {
            let cfg_active = profile
                .models
                .iter()
                .find(|m| m.id == active_model)
                .and_then(|m| m.tela.as_ref())
                .is_some_and(|t| t.cfg_active());
            return (true, !cfg_active);
        }
        let any_neg = profile.workflows.iter().any(|wf| {
            wf.model_id == active_model
                && wf.capability == cap
                && wf.ready()
                && profile
                    .preview_workflow(wf)
                    .is_ok_and(|s| s.supports_negative_prompt)
        });
        return (any_neg, false);
    }
    match profile.driver {
        Driver::Plugin => (true, false),
        Driver::Openai | Driver::Tela => (false, false),
        Driver::Comfyui => {
            let has_neg = profile.workflow.as_ref().is_some_and(|w| {
                w.bindings.contains_key("negative_prompt")
                    || w.graph
                        .to_string()
                        .contains("{{negative_prompt}}")
            });
            (has_neg, false)
        }
        Driver::Custom => {
            let has_neg = profile
                .http
                .as_ref()
                .is_some_and(|m| m.body.to_string().contains("{{negative_prompt}}"));
            (has_neg, false)
        }
    }
}
