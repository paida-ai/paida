//! Jimeng-style node bottom composer card (`edit-panel`) for Image (empty or
//! populated), Video, Audio, and Text nodes with inline model/param triggers.
use super::NodePopover;
use crate::canvas::{Id, Kind, Node};
use crate::studio::services::{MediaConstraints, MediaTuple, shot_ui};
use crate::studio::*;
use paida_core::{audio::AudioCapability, render};
use paida_feature_audio::AudioCapabilityKind;
use paida_generation::{Capability, ModelEntry, Profile};
use paida_ui::glyph::scaled as glyph;
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    paint::caption,
    provider_logo::{ProviderBrand, logo as provider_logo},
};
use rune::{Cursor, TextStyle, row, text_input};

pub(in crate::studio) mod anchors;
pub(in crate::studio) mod keyframes;
#[cfg(test)]
mod keyframes_tests;
mod media;
pub(super) mod ref_picker;
mod references;
pub(super) use references::open_reference_files;
#[cfg(test)]
mod references_tests;
pub(super) mod shot;

pub(super) struct ResolvedMedia<'a> {
    pub cap: Capability,
    pub profile: Option<&'a Profile>,
    pub model: Option<ModelEntry>,
    pub constraints: Option<MediaConstraints>,
    pub tuple: MediaTuple,
    pub count: u32,
    pub values: shot_ui::ShotParameters,
    pub inherited_ratio: Option<&'static str>,
    pub counts: shot_ui::Counts,
    pub spec: Option<paida_generation::CreationSpec>,
}

pub(in crate::studio) struct ResolvedAudio<'a> {
    pub cap: AudioCapabilityKind,
    pub profile: Option<&'a Profile>,
    pub model: Option<ModelEntry>,
    pub voice: Option<String>,
    pub seconds: Option<u32>,
}

pub(super) fn provider_mark(
    profile: Option<&Profile>,
    model_hint: Option<&str>,
    fallback_icon: &'static str,
    size: f32,
    fallback_tone: tone::Swatch,
) -> El {
    let brand = profile
        .and_then(|p| ProviderBrand::resolve(p.preset_id.as_deref(), &p.base_url, &p.name))
        .or_else(|| model_hint.and_then(ProviderBrand::from_model_id));
    if let Some(brand) = brand {
        return provider_logo(brand, size);
    }
    glyph(fallback_icon, size, fallback_tone)
}

/// Keep the editor's selected model contract and the approval's upload list
/// in lockstep, including self-edit, ordered references and an empty selection.
pub(in crate::studio) fn image_inputs(s: &Studio, n: &Node) -> (Vec<Id>, Vec<Id>) {
    let id = n.id;
    let prefs = s.draft.prefs_for(id);
    let mut available = s.session.linked_images(id);
    let ordered = s.draft.order_director_sources(id, &mut available);
    let mut uploads = available.clone();
    if n.image.is_some() {
        available.insert(0, id);
        let prompt = prompt_text(s, n);
        uploads = if render::has_image_mentions(prompt) {
            render::mentioned_images(prompt, &available)
        } else if ordered && !uploads.is_empty() {
            uploads
        } else {
            vec![id]
        };
    }
    if n.kind == Kind::Video
        && prefs.is_some_and(|p| p.video_mode == render::VideoMode::FirstLastFrame)
    {
        uploads = keyframes::keyframe_uploads(s, id);
    } else if let Some(ids) = prefs.and_then(|p| p.image_reference_ids.as_ref()) {
        uploads = ids.clone();
    }
    if n.kind == Kind::Video
        && prefs.is_none_or(|p| p.video_mode == render::VideoMode::Reference)
    {
        let (first, last) = anchors::resolve_reference_anchors(s, id);
        if first.is_some() || last.is_some() {
            uploads.retain(|uid| Some(*uid) != first && Some(*uid) != last);
        }
    }
    (available, uploads)
}

fn node_media_capability(s: &Studio, n: &Node, count: usize) -> Capability {
    if n.kind == Kind::Video {
        let prefs = s.draft.prefs_for(n.id);
        let mode = prefs.map(|p| p.video_mode).unwrap_or_default();
        let sid = prefs.and_then(|p| p.service_id.as_deref());
        if mode == render::VideoMode::FirstLastFrame && count == 0 {
            return Capability::FirstLastFrame;
        }
        let (first, last) = if mode == render::VideoMode::Reference {
            anchors::resolve_reference_anchors(s, n.id)
        } else {
            (None, None)
        };
        let pack_count = if mode == render::VideoMode::Reference {
            anchors::pack_assets(s, n.id).len()
        } else {
            0
        };
        return render::capability_for_request_with_anchors(
            &s.session.services,
            sid,
            prefs.and_then(|p| p.model_id.as_deref()),
            Kind::Video,
            count + pack_count,
            first.is_some(),
            last.is_some(),
            prefs.map_or(0, |p| p.video_reference_ids.len()),
            prefs.map_or(0, |p| p.audio_reference_ids.len()),
            Some(mode),
        )
        .unwrap_or(Capability::Video);
    }
    let pack_count = anchors::pack_assets(s, n.id).len();
    let has_refs = count + pack_count > 0;
    render::capability(n.kind, has_refs).unwrap_or(Capability::Image)
}

pub(super) fn prompt_text<'a>(s: &'a Studio, n: &'a Node) -> &'a str {
    if s.draft.owner == Some(n.id) {
        s.draft.input.text.as_str()
    } else {
        n.prompt.as_str()
    }
}

pub(super) fn resolve_media<'a>(s: &'a Studio, n: &Node) -> ResolvedMedia<'a> {
    let images = image_inputs(s, n).1.len();
    let cap = node_media_capability(s, n, images);
    let prefs = s.draft.prefs_for(n.id).cloned().unwrap_or_default();
    let (profile, model) = shot::profile_model(s, &prefs, cap);
    let typed = profile
        .zip(model.as_ref())
        .filter(|(p, m)| shot_ui::typed(p, &m.id));
    let cap = if let Some((p, m)) = typed {
        let requested = if cap == Capability::FirstLastFrame && images == 0 {
            Capability::ImageToVideo
        } else {
            cap
        };
        shot_ui::editing_capability(
            p,
            &m.id,
            (n.kind == Kind::Video).then_some(prefs.video_mode),
            requested,
        )
    } else {
        cap
    };
    let constraints = profile
        .zip(model.as_ref())
        .map(|(p, m)| MediaConstraints::build(p, m, cap, None));
    let mut raw = MediaTuple {
        seconds: prefs.seconds,
        resolution: prefs.resolution.clone(),
        aspect_ratio: prefs.aspect_ratio.clone(),
        generate_audio: prefs.generate_audio,
    };
    let mut values = shot_ui::parameters(raw.clone(), prefs.seed);
    values.anchor_strength = prefs.anchor_strength;
    values.motion_guidance = prefs.motion_guidance;
    values.negative_prompt = prefs.negative_prompt.clone();
    values.no_onscreen_text = prefs.no_onscreen_text;
    values.shot_scale = prefs.shot_scale.clone();
    values.performance_mode = prefs.performance_mode;
    values.lip_sync_window = prefs.lip_sync_window;
    let pack_assets = anchors::pack_assets(s, n.id);
    let (ref_first, ref_last) = if n.kind == Kind::Video
        && prefs.video_mode == render::VideoMode::Reference
    {
        anchors::resolve_reference_anchors(s, n.id)
    } else {
        (None, None)
    };
    let anchor_count = usize::from(ref_first.is_some()) + usize::from(ref_last.is_some());
    let pack_count = if n.kind == Kind::Video && prefs.video_mode == render::VideoMode::FirstLastFrame
    {
        0
    } else {
        pack_assets.len()
    };
    let counts = if typed.is_some() {
        shot_ui::Counts {
            images: images + pack_count + anchor_count,
            videos: prefs.video_reference_ids.len(),
            audios: prefs.audio_reference_ids.len(),
        }
    } else {
        Default::default()
    };
    let spec = typed.and_then(|(p, m)| counts.spec(p, &m.id, cap));
    let inherited_ratio = s.drama_ratio().filter(|value| {
        if raw.aspect_ratio.is_some() {
            return false;
        }
        if let Some(spec) = &spec {
            spec.choose_format(Some(*value), raw.resolution.as_deref())
                .is_some()
        } else {
            typed.is_none()
                && constraints.as_ref().is_some_and(|c| {
                    let (ratios, constrained) =
                        c.legal_ratios(raw.seconds, raw.resolution.as_deref());
                    !constrained || ratios.iter().any(|r| r == value)
                })
        }
    });
    if let Some(ratio) = inherited_ratio {
        raw.aspect_ratio = Some(ratio.into());
    }
    let tuple = match (profile, constraints.as_ref()) {
        _ if typed.is_some() => spec.as_ref().map_or_else(
            || raw.clone(),
            |spec| shot_ui::effective(&shot_ui::parameters(raw.clone(), prefs.seed), spec),
        ),
        (Some(p), Some(mc)) => mc.reconcile_tuple(raw, p.seconds, true),
        (Some(p), None) => MediaTuple {
            seconds: if cap.video() {
                raw.seconds.or(p.seconds)
            } else {
                None
            },
            resolution: raw.resolution,
            aspect_ratio: raw.aspect_ratio,
            generate_audio: None,
        },
        _ => raw,
    };
    let count = if n.kind == Kind::Video {
        let pending = s.session.jobs.generating_all(n.id).len() as u32;
        let max_c = 4u32.saturating_sub(pending).max(1);
        prefs.count.clamp(1, max_c)
    } else {
        1
    };
    ResolvedMedia {
        cap,
        profile,
        model,
        constraints,
        tuple,
        count,
        values,
        counts,
        spec,
        inherited_ratio,
    }
}

pub(super) fn to_gen_audio_cap(cap: AudioCapabilityKind) -> Capability {
    match cap {
        AudioCapabilityKind::Speech => Capability::Speech,
        AudioCapabilityKind::Music => Capability::Music,
        AudioCapabilityKind::SoundEffect => Capability::SoundEffect,
    }
}

pub(in crate::studio) fn to_feat_audio_cap(cap: AudioCapability) -> AudioCapabilityKind {
    match cap {
        AudioCapability::Speech => AudioCapabilityKind::Speech,
        AudioCapability::Music => AudioCapabilityKind::Music,
        AudioCapability::SoundEffect => AudioCapabilityKind::SoundEffect,
    }
}

pub(in crate::studio) fn resolve_audio<'a>(s: &'a Studio, n: &Node) -> ResolvedAudio<'a> {
    let prefs = s.draft.prefs_for(n.id).cloned().unwrap_or_default();
    let default_cap = n
        .audio
        .as_ref()
        .and_then(|a| a.capability)
        .map(to_feat_audio_cap)
        .unwrap_or(AudioCapabilityKind::Speech);
    let cap = prefs.audio_cap.unwrap_or(default_cap);
    let gen_cap = to_gen_audio_cap(cap);
    let profile = s
        .session
        .services
        .resolve(gen_cap, prefs.service_id.as_deref())
        .ok()
        .or_else(|| s.session.services.resolve(gen_cap, None).ok());
    let model = profile.and_then(|p| {
        if let Some(mid) = prefs.model_id.as_deref()
            && let Ok(m) = p.select_model(gen_cap, Some(mid))
        {
            return Some(m);
        }
        p.select_model(gen_cap, None)
            .ok()
            .or_else(|| p.models_for(gen_cap).into_iter().next())
    });
    let voice = if cap == AudioCapabilityKind::Speech {
        prefs
            .audio_voice
            .or_else(|| model.as_ref().and_then(|m| m.voices.first().cloned()))
    } else {
        None
    };
    let seconds = if cap.uses_duration() {
        prefs
            .audio_seconds
            .or_else(|| profile.and_then(|p| p.seconds))
    } else {
        None
    };
    ResolvedAudio {
        cap,
        profile,
        model,
        voice,
        seconds,
    }
}

pub(super) fn build_panel(
    s: &Studio,
    n: &Node,
    [px, py, pw, ph]: [f32; 4],
    compact: bool,
    stop_in_panel: bool,
) -> El {
    let id = n.id;
    use paida_ui::tokens::drama as d;
    let drama = super::drama::panel_enabled(s, n);
    let drama_media = drama && matches!(n.kind, Kind::Image | Kind::Video);
    let lower_refs = drama && matches!(n.kind, Kind::Text | Kind::Stage3D);
    let linked = lower_refs && !s.board.inputs(id).is_empty();
    let character = drama_media && n.role() == crate::canvas::AssetRole::Character;
    let with_sheet = character && ph >= 168.;
    let (outer_y, outer_h) = (py, ph);
    let (px_local, py, ph) = if with_sheet {
        (0., 52., ph - 52.)
    } else {
        (px, py, ph)
    };
    let mut panel = el()
        .key(if with_sheet {
            "character-composer-body"
        } else {
            "edit-panel"
        })
        .size(pw, ph)
        .absolute(px_local, py)
        .radius(tone::radius::PANEL)
        .fill(c(if drama {
            d::COMPOSER
        } else {
            tone::PROMPT_CARD
        }))
        .elevation(tone::BUTTON_SHADOW)
        .hit()
        // Disabled controls have no action. Catch the pointer here, before it
        // can clear the selection on the canvas underneath the composer.
        .child(
            super::panel_backing(pw, ph).on_press(move |s: &mut Studio| {
                if drama {
                    s.draft.close_popover();
                }
            }),
        );
    if drama {
        panel = panel.border(tone::space::HAIR, c(d::COMPOSER_EDGE));
    }
    let separate = s.separate_instruction(n);
    let field = if separate {
        s.instruction(id)
    } else {
        &s.draft.input
    };
    let has_prompt = !field.text.trim().is_empty();
    let copy_text = field.text.clone();
    let action_top = if compact { 6. } else { 10. };
    let foldable = s.ordinary_media(n) && !s.draft.expanded;
    let action_right = if foldable && !drama_media {
        panel = panel.child(
            kit::scaled_tool(
                "fold-generator",
                "fold-prompt",
                "收起生成面板",
                [tone::metrics::PROMPT_TOOL; 2],
                tone::font::SECTION,
                Style::Plain,
                move |s: &mut Studio, tx| s.fold_prompt(id, tx),
            )
            .absolute(
                pw - tone::space::XS - tone::metrics::PROMPT_TOOL,
                action_top,
            ),
        );
        pw - tone::metrics::PROMPT_TOOL
    } else {
        pw
    };
    if drama_media {
        panel = panel.child(
            super::writing::expand("node-expand", s.draft.expanded, 28.)
                .absolute(pw - 41., if ph >= 180. { 13. } else { 6. }),
        );
    } else {
        panel = panel
            .child(
                kit::scaled_tool(
                    "node-copy-prompt",
                    "copy",
                    "复制提示词",
                    [28.; 2],
                    tone::font::CONTROL,
                    if has_prompt {
                        Style::Plain
                    } else {
                        Style::Disabled
                    },
                    move |studio: &mut Studio, tx| {
                        tx.copy(copy_text.clone());
                        studio.session.jobs.note("已复制提示词");
                    },
                )
                .absolute(action_right - 64., action_top),
            )
            .child(
                super::writing::expand("node-expand", s.draft.expanded, 28.)
                    .absolute(action_right - 36., action_top),
            );
    }
    let large = ph >= 180.;
    let side = if large {
        48.
    } else if ph < 134. {
        28.
    } else {
        36.
    };
    if n.kind != Kind::Audio && (!lower_refs || linked) {
        panel = panel.child(references::strip(s, n, action_right, side, large, compact));
        if character && s.board.inputs(id).is_empty() && pw >= 264. {
            panel = panel.child(super::drama::idea_button(s).absolute(
                side + 30.,
                if large {
                    16.
                } else if compact {
                    6.
                } else {
                    12.
                },
            ));
        }
    }

    let prompt_y = if lower_refs && !linked && (n.kind == Kind::Text || !large) {
        tone::space::MD
    } else if n.kind == Kind::Audio {
        14.
    } else if drama && large {
        86.
    } else if large {
        78.
    } else if compact {
        side + 10.
    } else {
        56.
    };
    let has_linked_text =
        matches!(n.kind, Kind::Image | Kind::Video) && !s.session.linked_texts(id).is_empty();
    let is_fl2v = n.kind == Kind::Video
        && s.draft
            .prefs_for(id)
            .is_some_and(|p| p.video_mode == render::VideoMode::FirstLastFrame);
    let placeholder = match n.kind {
        Kind::Text if drama => match n.role() {
            crate::canvas::AssetRole::Script => "描述故事设定、人物关系和这一场的剧情，@引用素材",
            crate::canvas::AssetRole::Storyboard => "描述镜头、景别与动作，@引用剧本或角色",
            crate::canvas::AssetRole::Dialogue => "描述说话人、语气和台词要求，@引用素材",
            crate::canvas::AssetRole::Note => "记录调度、表演和拍摄要求，@引用素材",
            _ => "描述你想创作的故事、场景或角色，例如：迷路的机器人在雨夜寻找回家的线索",
        },
        Kind::Text => "描述你想写什么。添加文字、图像、视频或音频节点作为参考。",
        Kind::Video if drama => "描述你想要生成的短片内容，@引用素材",
        Kind::Image if has_linked_text => "已连接文字参考，可直接生成，或补充画面描述…",
        Kind::Video if is_fl2v && has_linked_text => {
            "已连接文字参考，可直接生成，或补充首尾帧过渡描述…"
        }
        Kind::Video if is_fl2v => "结合首尾帧图片，描述画面过渡与镜头运动…",
        Kind::Video if has_linked_text => "已连接文字参考，可直接生成，或补充镜头描述…",
        Kind::Image if drama => match n.role() {
            crate::canvas::AssetRole::Character => "描述角色的外貌、神态和服饰，@引用素材",
            crate::canvas::AssetRole::Scene => "描述场景的空间、时间和光线，@引用素材",
            crate::canvas::AssetRole::Prop => "描述道具的造型、材质和细节，@引用素材",
            _ => "描述你想要生成的画面内容，@引用素材",
        },
        Kind::Image => "描述想要的画面，或添加一张参考图…",
        Kind::Video => "描述画面、人物和镜头运动…",
        Kind::Audio if drama => "根据文字生成对白、音效和配乐。",
        Kind::Audio => "描述想要的语音、音乐或音效…",
        Kind::Stage3D if drama => "描述想要搭建的场景，支持通过参考图创建",
        Kind::Stage3D => "3D 导演台场景描述…",
        Kind::Timeline => "剪辑说明…",
    };
    // Use all space between the reference strip and the footer. Only the
    // text viewport scrolls, never the node controls.
    let field_h = if drama_media {
        let room = ph - super::drama::gap(ph) - tone::metrics::HIT - prompt_y;
        // At 116pt there is exactly enough space between the thumbnails
        // and action row for two full lines. Only then use extra padding.
        room - (room - 2. * tone::metrics::MEDIA_PROMPT_LINE).clamp(0., tone::space::XS)
    } else if !drama
        && s.shell.work.stage == shell::Stage::Assets
        && !s.draft.expanded
        && n.kind != Kind::Audio
    {
        2. * tone::metrics::PROMPT_LINE
    } else {
        (ph - prompt_y - if large { 58. } else { 48. }).max(tone::metrics::PROMPT_LINE)
    };
    let field_w = pw
        - if n.kind == Kind::Audio || (lower_refs && !linked && !large) {
            86.
        } else if drama {
            46.
        } else {
            32.
        };
    let mut style = TextStyle::new(tone::font::CONTROL, tone::font::NORMAL);
    let field_h = if s.ordinary_media(n) {
        let line = tone::metrics::MEDIA_PROMPT_LINE;
        style = style.lh(line);
        // Only whole lines in the resting viewport. The last line and the
        // action row remain readable in compact editors.
        (field_h / line).floor().max(1.) * line
    } else {
        field_h
    };
    let media_prompt = s.ordinary_media(n);
    let mark_style = if media_prompt {
        let mut images = shot::image_ids(s, id);
        if n.image.is_some() {
            images.push(id);
        }
        let existing = |kind| {
            shot::selected(s, id, kind)
                .iter()
                .copied()
                .filter(|source| s.board.has_link(*source, id))
                .collect::<Vec<_>>()
        };
        images.retain(|&from| from == id || s.board.has_link(from, id));
        for (pid, _) in anchors::pack_assets(s, id) {
            if !images.contains(&pid) {
                images.push(pid);
            }
        }
        let (a_first, a_last) = anchors::resolve_reference_anchors(s, id);
        for aid in [a_first, a_last].into_iter().flatten() {
            if !images.contains(&aid) {
                images.push(aid);
            }
        }
        shot_ui::marker_style(&images, &existing(Kind::Video), &existing(Kind::Audio))
    } else {
        shot_ui::marker_style(&[], &[], &[])
    };
    let input = text_input(field, style)
        .on_edit(move |s: &mut Studio| {
            if separate {
                s.instruction_mut(id)
            } else {
                &mut s.draft.input
            }
        })
        .on_submit(|s: &mut Studio, _| {
            s.sync_text();
        })
        .label(if separate {
            "文本生成指令"
        } else {
            "节点描述"
        })
        .key("node-prompt")
        .on_focus_change(move |s: &mut Studio, focused, tx| {
            if drama && focused && s.draft.popover_open() {
                s.draft.close_popover();
                tx.instant();
            }
        })
        .pill_style(mark_style)
        .on_key_preview(move |s: &mut Studio, key, tx| {
            if media_prompt
                && !is_fl2v
                && !key.mods.ctrl
                && !key.mods.cmd
                && !s.draft.input.is_composing()
                && matches!(&key.key, Key::Text(v) if v == "@" || v == "＠")
                && !s.draft.popover_open()
            {
                let field = &s.draft.input;
                let start = field.anchor.min(field.focus);
                // Allow ordinary email addresses and handles inside words.
                if field
                    .text
                    .get(..start)
                    .is_some_and(|v| !v.ends_with(|c: char| c.is_ascii_alphanumeric()))
                {
                    s.draft.toggle_popover(NodePopover::RefPicker);
                    tx.instant();
                    return true;
                }
            }
            if separate
                && (key.mods.ctrl || key.mods.cmd)
                && key.key == Key::Enter
                && !s.instruction(id).is_composing()
                && !s.draft.popover_open()
            {
                s.submit_text_node(id, tx);
                return true;
            }
            false
        })
        .color(c(if drama { d::INK } else { tone::INK }))
        .placeholder(
            placeholder,
            c(if drama {
                d::PLACEHOLDER
            } else {
                tone::PLACEHOLDER
            }),
        )
        .caret(c(tone::BLUE), c(tone::SELECTION));
    panel = panel.child(
        paida_ui::paint::text_viewport(format!("node-prompt-scroll-{id}"), input, field_w, field_h)
            .absolute(
                if drama && n.kind != Kind::Audio {
                    23.
                } else {
                    tone::space::MD
                },
                prompt_y,
            ),
    );

    // Bottom control bar by node kind.
    let panel = match n.kind {
        Kind::Image | Kind::Video if drama_media => super::drama::footer(s, n, pw, ph, panel),
        Kind::Image | Kind::Video => media::bottom_bar(s, n, pw, ph, panel),
        Kind::Audio if drama => super::drama::audio_footer(s, n, pw, ph, panel),
        Kind::Audio => audio_bottom_bar(s, n, pw, ph, panel),
        Kind::Stage3D if drama => super::drama::stage_footer(s, n, pw, ph, panel),
        Kind::Text => super::writing::bottom(s, n, pw, ph, stop_in_panel, panel),
        Kind::Stage3D | Kind::Timeline => panel,
    };
    if with_sheet {
        el().key("edit-panel")
            .size(pw, outer_h)
            .absolute(px, outer_y)
            .child(super::drama::character_actions(id, pw))
            .child(panel)
    } else {
        panel
    }
}

fn bar_pill(
    key: &'static str,
    aria: &str,
    active: bool,
    disabled: bool,
    content: El,
    on_press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let base = row()
        .key(key)
        .button_role()
        .disabled(disabled)
        .label(aria)
        .items_center()
        .gap(5.)
        .h(tone::metrics::HIT)
        .px(tone::space::XS)
        .radius(tone::radius::ELEMENT)
        .a11y_selected(active)
        .fill(if active {
            c(tone::SELECTED)
        } else {
            rune::Color::TRANSPARENT
        })
        .child(content);
    let button = if disabled {
        base.layer_opacity(0.55)
    } else {
        base.cursor(Cursor::Pointer)
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .on_press(on_press)
    };
    paida_ui::hint::<Studio>(button, key, aria)
}

fn submit_circle(
    pending: bool,
    tip: String,
    on_press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let button = el()
        .key("generate")
        .button_role()
        .label(tip.clone())
        .size(tone::metrics::HIT, tone::metrics::HIT)
        .radius(tone::radius::TILE)
        .center()
        .fill(c(if pending { tone::SLOT } else { tone::INK }))
        .hover(c(if pending {
            tone::ROW.hover
        } else {
            tone::EMPHASIS_HOVER
        }))
        .cursor(Cursor::Pointer)
        .child(glyph(
            if pending { "close" } else { "send" },
            16.,
            if pending {
                tone::BLUE
            } else {
                tone::ON_PRIMARY
            },
        ))
        .press(c(tone::ROW.pressed))
        .on_press(on_press);
    paida_ui::hint::<Studio>(button, "generate", &tip)
}

fn audio_bottom_bar(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    let id = n.id;
    let resolved = resolve_audio(s, n);
    let audio_task = s.session.jobs.generating_audio(id);
    let pending = audio_task.is_some();
    let model_name = resolved
        .model
        .as_ref()
        .map(|m| m.display_name().to_owned())
        .filter(|v| !v.is_empty())
        .or_else(|| resolved.profile.map(|p| p.name.clone()))
        .unwrap_or_else(|| "选择音频模型".to_owned());

    let model_open = s.draft.popover == Some(NodePopover::Model);
    let params_open = s.draft.popover == Some(NodePopover::Params);
    let bar_y = ph - if ph >= 180. { 48. } else { 43. };

    let mut left_row = row()
        .items_center()
        .gap(6.)
        .absolute(tone::space::SM, bar_y);
    let budget = (pw - 150.).max(86.);
    let spec_w = (budget * 0.45).min(124.);
    let model_inner = row()
        .items_center()
        .gap(5.)
        .child(provider_mark(
            resolved.profile,
            resolved.model.as_ref().map(|m| m.id.as_str()),
            "wave",
            15.,
            tone::TAGS[0],
        ))
        .child(
            caption(
                model_name,
                tone::font::CAPTION,
                tone::font::MEDIUM,
                tone::INK,
            )
            .max_w((budget - spec_w).min(168.))
            .single_line()
            .truncate_fade(),
        )
        .child(glyph(
            if model_open { "up" } else { "drop" },
            11.,
            tone::LESS,
        ));
    left_row = left_row.child(bar_pill(
        "pick-provider",
        "切换音频模型",
        model_open,
        pending,
        model_inner,
        |s, tx| {
            s.draft.toggle_popover(NodePopover::Model);
            tx.instant();
        },
    ));

    let spec = match resolved.cap {
        AudioCapabilityKind::Speech => match resolved.voice.as_deref() {
            Some(v) => format!("人声 · {v}"),
            None => "人声合成".to_owned(),
        },
        AudioCapabilityKind::Music => match resolved.seconds {
            Some(sec) => format!("配乐 · {sec}s"),
            None => "背景音乐".to_owned(),
        },
        AudioCapabilityKind::SoundEffect => match resolved.seconds {
            Some(sec) => format!("音效 · {sec}s"),
            None => "音效".to_owned(),
        },
    };
    let params_inner = row()
        .items_center()
        .gap(4.)
        .child(
            caption(
                spec,
                tone::font::CAPTION,
                tone::font::NORMAL,
                tone::SECONDARY,
            )
            .max_w(spec_w)
            .single_line()
            .truncate_fade(),
        )
        .child(glyph(
            if params_open { "up" } else { "drop" },
            11.,
            tone::LESS,
        ));
    left_row = left_row.child(bar_pill(
        "node-params-trigger",
        "切换音频类型与参数",
        params_open,
        pending,
        params_inner,
        |s, tx| {
            s.draft.toggle_popover(NodePopover::Params);
            tx.instant();
        },
    ));

    let tip = if pending {
        "停止生成音频".to_owned()
    } else {
        "生成音频".to_owned()
    };
    panel.child(left_row).child(
        submit_circle(pending, tip, move |s: &mut Studio, tx: &mut Tx| {
            if s.current() == Some(id) && s.session.jobs.generating_audio(id) == audio_task {
                if pending {
                    s.stop_audio_generation(id);
                } else {
                    s.generate_audio_now(id);
                }
            }
            tx.instant();
        })
        .absolute(pw - tone::space::SM - tone::metrics::HIT, bar_y),
    )
}
