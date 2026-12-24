//! Jimeng-style node bottom composer card (`edit-panel`) for Image (empty or
//! populated), Video, Audio, and Text nodes with inline model/param triggers.
use super::NodePopover;
use crate::canvas::{Kind, Node};
use crate::studio::controls::{glyph, icon, shell};
use crate::studio::services::{MediaConstraints, MediaTuple};
use crate::studio::*;
use paida_core::{audio::AudioCapability, render};
use paida_feature_audio::AudioCapabilityKind;
use paida_generation::{Capability, ModelEntry, Profile};
use paida_ui::{
    paint::caption,
    provider_logo::{ProviderBrand, logo as provider_logo},
};
use rune::{Cursor, FileDialogOptions, TextStyle, row, text_input};

pub(super) struct ResolvedMedia<'a> {
    pub cap: Capability,
    pub profile: Option<&'a Profile>,
    pub model: Option<ModelEntry>,
    pub constraints: Option<MediaConstraints>,
    pub tuple: MediaTuple,
    pub count: u32,
}

pub(super) struct ResolvedAudio<'a> {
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

pub(super) fn node_media_capability(s: &Studio, n: &Node) -> Capability {
    let has_refs = !s.session.linked_images(n.id).is_empty() || n.image.is_some();
    render::capability(n.kind, has_refs).unwrap_or(Capability::Image)
}

pub(super) fn resolve_media<'a>(s: &'a Studio, n: &Node) -> ResolvedMedia<'a> {
    let cap = node_media_capability(s, n);
    let prefs = s.draft.prefs_for(n.id).cloned().unwrap_or_default();
    let profile = s
        .session
        .services
        .resolve(cap, prefs.service_id.as_deref())
        .ok()
        .or_else(|| s.session.services.resolve(cap, None).ok());
    let model = profile.and_then(|p| {
        if let Some(mid) = prefs.model_id.as_deref()
            && let Ok(m) = p.select_model(cap, Some(mid))
        {
            return Some(m);
        }
        p.select_model(cap, None)
            .ok()
            .or_else(|| p.models_for(cap).into_iter().next())
    });
    let constraints = profile.zip(model.as_ref()).map(|(p, m)| {
        MediaConstraints::build(p, m, cap, None)
    });
    let raw = MediaTuple {
        seconds: prefs.seconds,
        resolution: prefs.resolution.clone(),
        aspect_ratio: prefs.aspect_ratio.clone(),
        generate_audio: prefs.generate_audio,
    };
    let tuple = match (profile, constraints.as_ref()) {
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
    }
}

pub(super) fn to_gen_audio_cap(cap: AudioCapabilityKind) -> Capability {
    match cap {
        AudioCapabilityKind::Speech => Capability::Speech,
        AudioCapabilityKind::Music => Capability::Music,
        AudioCapabilityKind::SoundEffect => Capability::SoundEffect,
    }
}

fn to_feat_audio_cap(cap: AudioCapability) -> AudioCapabilityKind {
    match cap {
        AudioCapability::Speech => AudioCapabilityKind::Speech,
        AudioCapability::Music => AudioCapabilityKind::Music,
        AudioCapability::SoundEffect => AudioCapabilityKind::SoundEffect,
    }
}

pub(super) fn resolve_audio<'a>(s: &'a Studio, n: &Node) -> ResolvedAudio<'a> {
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
        prefs.audio_seconds.or_else(|| profile.and_then(|p| p.seconds))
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
    px: f32,
    py: f32,
    pw: f32,
    ph: f32,
    compact: bool,
) -> El {
    let id = n.id;
    let mut panel = shell()
        .key("edit-panel")
        .size(pw, ph)
        .absolute(px, py)
        .hit();

    // Top-right Copy Prompt button (matching Jimeng's prompt card action).
    let has_prompt = !s.draft.input.text.trim().is_empty();
    if has_prompt {
        let copy_text = s.draft.input.text.clone();
        panel = panel.child(
            icon("node-copy-prompt", "copy", "复制提示词", false, move |studio, tx| {
                tx.copy(copy_text.clone());
                studio.session.jobs.note("已复制提示词");
                tx.instant();
            })
            .size(28., 28.)
            .absolute(pw - 38., if compact { 6. } else { 10. }),
        );
    }

    // Reference strip for Image & Video nodes (`[+]` first on left, matching Jimeng Screenshot 1).
    if matches!(n.kind, Kind::Image | Kind::Video) {
        let mut refs = row()
            .gap(8.)
            .items_center()
            .absolute(14., if compact { 6. } else { 12. });
        let add_btn = icon(
            "add-ref",
            "plus",
            "添加参考素材",
            false,
            move |studio, tx| {
                let source = studio.session.root.clone();
                tx.open_files(
                    FileDialogOptions {
                        title: "添加参考素材并连接到节点".into(),
                        ..Default::default()
                    },
                    move |s: &mut Studio, result, tx| {
                        if !s.accepts_picker(&source) {
                            return;
                        }
                        match result {
                            Ok(Some(files)) => {
                                for file in files {
                                    if let Err(err) = s.import_reference(id, file) {
                                        s.session.jobs.note(err);
                                        break;
                                    }
                                }
                            }
                            Err(e) => s.session.jobs.note(format!("选择文件失败 · {e}")),
                            Ok(None) => (),
                        }
                        tx.wake_after(Duration::from_millis(50));
                    },
                )
            },
        )
        .size(38., 36.)
        .radius(tone::radius::ELEMENT)
        .fill(c(tone::CARD))
        .border(1., c(tone::EDGE_SOFT));
        refs = refs.child(add_btn);

        for from in s.session.board.inputs(id).into_iter().take(5) {
            let Some(r) = s.session.board.get(from) else {
                continue;
            };
            let mut thumb = el()
                .key(format!("ref-{from}"))
                .button_role()
                .label(format!("定位 {}", r.title))
                .size(38., 36.)
                .radius(tone::radius::ELEMENT)
                .clip_rounded(tone::radius::ELEMENT)
                .fill(c(tone::PAPER))
                .border(1., c(tone::EDGE_SOFT))
                .center()
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    tx.instant();
                    s.session.selected = vec![from];
                    s.sync_text();
                });
            if let Some(path) = r.image.as_ref() {
                thumb = thumb.fill(c(tone::MEDIA_TILE)).child(
                    el().size(38., 36.)
                        .pixels_fit(&s.still_card(from, path, 360.), SurfaceFit::Fill),
                );
            } else if let Some(clip) = r.roll.main() {
                if let Some(image) = s.video_poster(clip) {
                    thumb = thumb.pixels_fit(&image, SurfaceFit::Fill);
                }
            } else if r.kind == Kind::Audio {
                thumb = thumb.child(glyph("wave", 16., tone::TAGS[0]));
            } else {
                thumb = thumb.child(glyph("text", 16., tone::SECONDARY));
            }
            refs = refs.child(thumb);
        }
        panel = panel.child(refs);
    }

    // Prompt multi-line input field.
    let prompt_y = if matches!(n.kind, Kind::Text | Kind::Audio) {
        13.
    } else if compact {
        46.
    } else {
        56.
    };
    let placeholder = match n.kind {
        Kind::Text => "写下灵感、剧本或一段对白…",
        Kind::Image => "描述想要的画面，或添加一张参考图…",
        Kind::Video => "描述画面、人物和镜头运动…",
        Kind::Audio => "描述想要的语音、音乐或音效…",
    };
    let field_h = if n.kind == Kind::Audio && !compact {
        tone::metrics::PROMPT_LINE * 3.
    } else {
        tone::metrics::PROMPT_LINE * 2.
    };
    let field_w = pw - if has_prompt { 56. } else { 32. };
    let input = text_input(
        &s.draft.input,
        TextStyle::new(tone::font::CONTROL, tone::font::NORMAL),
    )
    .on_edit(|s: &mut Studio| &mut s.draft.input)
    .on_submit(|s: &mut Studio, _| {
        s.sync_text();
    })
    .label("节点描述")
    .key("node-prompt")
    .color(c(tone::INK))
    .placeholder(placeholder, c(tone::PLACEHOLDER))
    .caret(c(tone::BLUE), c(tone::SELECTION));
    panel = panel.child(
        paida_ui::paint::text_viewport(format!("node-prompt-scroll-{id}"), input, field_w, field_h)
            .absolute(15., prompt_y),
    );

    // Bottom control bar by node kind.
    match n.kind {
        Kind::Image | Kind::Video => media_bottom_bar(s, n, pw, ph, panel),
        Kind::Audio => audio_bottom_bar(s, n, pw, ph, panel),
        Kind::Text => text_bottom_bar(s, n, pw, ph, panel),
    }
}

fn bar_pill(
    key: &'static str,
    aria: &'static str,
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
        .h(30.)
        .px(8.)
        .radius(tone::radius::ELEMENT)
        .fill(c(if active {
            tone::SELECTED
        } else {
            tone::CARD
        }))
        .border(
            1.,
            c(if active {
                tone::EDGE_STRONG
            } else {
                tone::EDGE_SOFT
            }),
        )
        .child(content);
    if disabled {
        base
    } else {
        base.cursor(Cursor::Pointer)
            .hover(c(tone::ROW.hover))
            .on_press(on_press)
    }
}

fn submit_circle(
    pending: bool,
    tip: String,
    on_press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key("generate")
        .button_role()
        .label(tip)
        .size(34., 34.)
        .radius(17.)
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
        .on_press(on_press)
}

fn media_bottom_bar(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    let id = n.id;
    let resolved = resolve_media(s, n);
    let pending_n = s.session.jobs.generating_all(id).len();
    let pending = if n.kind == Kind::Video {
        pending_n >= 4
    } else {
        pending_n > 0
    };
    let model_name = resolved
        .model
        .as_ref()
        .map(|m| m.display_name().to_owned())
        .filter(|v| !v.is_empty())
        .or_else(|| resolved.profile.map(|p| p.name.clone()))
        .unwrap_or_else(|| "选择模型".to_owned());

    let model_open = s.draft.popover == Some(NodePopover::Model);
    let params_open = s.draft.popover == Some(NodePopover::Params);
    let dur_open = s.draft.popover == Some(NodePopover::Duration);
    let ref_open = s.draft.popover == Some(NodePopover::RefPicker);

    let bar_y = ph - 43.;
    let legal_durs = resolved
        .constraints
        .as_ref()
        .map(MediaConstraints::legal_durations)
        .unwrap_or_default();
    let show_dur = n.kind == Kind::Video && (!legal_durs.is_empty() || resolved.tuple.seconds.is_some());
    let show_audio = n.kind == Kind::Video
        && resolved
            .constraints
            .as_ref()
            .is_some_and(|c| c.supports_audio_toggle);
    let extra_w = if show_dur { 56. } else { 0. } + if show_audio { 36. } else { 0. };
    let show_ref = pw >= 440. + extra_w;
    let right_reserved = 64. + extra_w + if show_ref { 36. } else { 0. };
    let avail = (pw - 12. - right_reserved - 86.).max(110.);
    let model_max_w = (avail * 0.56).clamp(56., 168.);
    let params_max_w = (avail * 0.44).clamp(56., 136.);

    let mut left_row = row()
        .items_center()
        .gap(6.)
        .max_w((pw - 64.).max(160.))
        .absolute(12., bar_y);

    // 1. Model trigger (`Seedream 5.0 Pro ∨` style)
    let model_inner = row()
        .items_center()
        .gap(5.)
        .child(provider_mark(
            resolved.profile,
            resolved.model.as_ref().map(|m| m.id.as_str()),
            "star",
            15.,
            tone::BLUE,
        ))
        .child(
            caption(model_name, tone::font::CAPTION, tone::font::MEDIUM, tone::INK)
                .max_w(model_max_w)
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
        "切换生成模型",
        model_open,
        pending,
        model_inner,
        |s, tx| {
            s.draft.toggle_popover(NodePopover::Model);
            tx.instant();
        },
    ));

    // 2. Params pill (`16:9 · 4K · 1张 ∨` / `16:9 · 720P · 1个 ∨`)
    let ratio_txt = resolved
        .tuple
        .aspect_ratio
        .as_deref()
        .unwrap_or("智能");
    let res_txt = resolved.tuple.resolution.as_deref();
    let count_unit = if n.kind == Kind::Video { "个" } else { "张" };
    let params_text = match res_txt {
        Some(res) => format!("{ratio_txt} · {res} · {}{count_unit}", resolved.count),
        None => format!("{ratio_txt} · {}{count_unit}", resolved.count),
    };
    let params_inner = row()
        .items_center()
        .gap(4.)
        .child(
            caption(params_text, tone::font::CAPTION, tone::font::NORMAL, tone::SECONDARY)
                .max_w(params_max_w)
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
        "调整画面比例、分辨率与数量",
        params_open,
        pending,
        params_inner,
        |s, tx| {
            s.draft.toggle_popover(NodePopover::Params);
            tx.instant();
        },
    ));

    // 3. Video duration trigger (`5s ∨`) when video node has durations or seconds
    if show_dur {
        let secs = resolved
            .tuple
            .seconds
            .or_else(|| legal_durs.first().copied())
            .unwrap_or(5);
        let dur_inner = row()
            .items_center()
            .gap(3.)
            .child(caption(
                format!("{secs}s"),
                tone::font::CAPTION,
                tone::font::NORMAL,
                tone::SECONDARY,
            ))
            .child(glyph(
                if dur_open { "up" } else { "drop" },
                11.,
                tone::LESS,
            ));
        left_row = left_row.child(bar_pill(
            "node-duration-trigger",
            "选择视频时长",
            dur_open,
            pending,
            dur_inner,
            |s, tx| {
                s.draft.toggle_popover(NodePopover::Duration);
                tx.instant();
            },
        ));
    }

    // 4. Video audio toggle when model supports it
    if show_audio {
        let on = resolved.tuple.generate_audio.unwrap_or(false);
        left_row = left_row.child(
            icon(
                "node-audio-toggle",
                if on { "volume" } else { "mute" },
                if on { "生成音频：开" } else { "生成音频：关" },
                on,
                move |s, tx| {
                    let prefs = s.draft.prefs_mut(id);
                    prefs.generate_audio = Some(!on);
                    tx.instant();
                },
            )
            .size(30., 30.),
        );
    }

    // 5. `@` quick canvas reference picker when room permits
    if show_ref {
        left_row = left_row.child(
            icon(
                "node-ref-mention",
                "at",
                "引用画布中的图片节点",
                ref_open,
                |s, tx| {
                    s.draft.toggle_popover(NodePopover::RefPicker);
                    tx.instant();
                },
            )
            .size(30., 30.),
        );
    }

    let submit_tip = if n.kind != Kind::Video && pending {
        "停止生成".to_owned()
    } else if n.kind == Kind::Image {
        "确认并生成图片".to_owned()
    } else if pending_n > 0 {
        format!("再生成一版（进行中 {pending_n}/4）")
    } else {
        "确认并生成视频".to_owned()
    };

    panel
        .child(left_row)
        .child(
            submit_circle(pending, submit_tip, move |s: &mut Studio, tx: &mut Tx| {
                s.open_generation(id);
                tx.instant();
            })
            .absolute(pw - 46., bar_y - 2.),
        )
}

fn audio_bottom_bar(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    let id = n.id;
    let resolved = resolve_audio(s, n);
    let pending = s.session.jobs.generating(id).is_some();
    let model_name = resolved
        .model
        .as_ref()
        .map(|m| m.display_name().to_owned())
        .filter(|v| !v.is_empty())
        .or_else(|| resolved.profile.map(|p| p.name.clone()))
        .unwrap_or_else(|| "选择音频模型".to_owned());

    let model_open = s.draft.popover == Some(NodePopover::Model);
    let params_open = s.draft.popover == Some(NodePopover::Params);
    let bar_y = ph - 43.;

    let mut left_row = row().items_center().gap(6.).absolute(12., bar_y);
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
            caption(model_name, tone::font::CAPTION, tone::font::MEDIUM, tone::INK)
                .max_w((pw - 240.).clamp(76., 168.))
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
            caption(spec, tone::font::CAPTION, tone::font::NORMAL, tone::SECONDARY)
                .max_w(124.)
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
        "确认并生成音频".to_owned()
    };
    panel
        .child(left_row)
        .child(
            submit_circle(pending, tip, move |s: &mut Studio, tx: &mut Tx| {
                s.open_audio_generation(id);
                tx.instant();
            })
            .absolute(pw - 46., bar_y - 2.),
        )
}

fn text_bottom_bar(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    let id = n.id;
    let chars = s.draft.input.text.chars().count();
    let bar_y = ph - 36.;
    panel
        .child(
            caption(
                format!("{chars} 字"),
                tone::font::DETAIL,
                tone::font::NORMAL,
                tone::MUTED,
            )
            .absolute(15., bar_y + 7.),
        )
        .child(
            row()
                .key("node-to-director")
                .button_role()
                .label("引用此文本并打开导演助手")
                .items_center()
                .gap(5.)
                .h(26.)
                .px(10.)
                .radius(tone::radius::ELEMENT)
                .fill(c(tone::CARD))
                .border(1., c(tone::EDGE_SOFT))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(glyph("assistant", 13., tone::BRAND))
                .child(caption(
                    "交给导演助手",
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::INK,
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.show_director(Some(id));
                    tx.instant();
                })
                .absolute(pw - 118., bar_y),
        )
}
