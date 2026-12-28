//! Keep the same tab strip, form controls and read-only treatment as other
//! media model dialogs. Switching tabs is always local to the model draft.
use super::super::{
    model_dialog::checkbox_chip,
    model_dialog_media::{modal_input, seg_btn},
    workflow::purpose_name,
};
use super::{AudioControl, Capability, Editor, ModelModalState, Studio, Tab, TelaModel, formats};
use crate::studio::services::Form;
use paida_ui::{controls, glyph::icon, paint::*, tokens::*};
use rune::{El, TextEdit, col, el, row};

pub(in crate::studio::services::settings) const TABS_H: f32 = metrics::HIT + space::SM;

fn modal(s: &mut Studio) -> Option<&mut ModelModalState> {
    s.gen_ui.editor.as_mut()?.model_modal.as_mut()
}

pub(super) fn edit(s: &mut Studio) -> Option<&mut Editor> {
    if s.session.services.managed || s.session.services.issue.is_some() {
        return None;
    }
    let m = modal(s)?;
    m.error = None;
    m.active_tela_mut()
}

pub(super) fn column(w: f32) -> El {
    col().w(w).shrink_by(0.).gap(space::SM)
}

pub(super) fn line(w: f32) -> El {
    row().w(w).items_center().shrink_by(0.).gap(space::XS)
}

pub(super) fn cell(w: f32, n: usize) -> f32 {
    (w + space::XS) / n as f32 - space::XS
}

pub(super) fn note(value: impl Into<String>, w: f32) -> El {
    label(value, font::CAPTION, LESS).w(w).shrink_by(0.).wrap()
}

pub(super) fn heading(value: &'static str) -> El {
    caption(value, font::BODY, font::MEDIUM, INK)
        .h(space::LG)
        .shrink_by(0.)
}

pub(super) fn divider(w: f32) -> El {
    el().size(w, space::HAIR).shrink_by(0.).fill(c(HAIRLINE))
}

pub(super) fn input(
    key: impl Into<String>,
    field: &TextEdit,
    title: &str,
    placeholder: &str,
    w: f32,
    managed: bool,
    access: impl Fn(&mut Editor) -> Option<&mut TextEdit> + 'static,
) -> El {
    modal_input(
        key.into(),
        field,
        title,
        placeholder,
        w,
        false,
        managed,
        move |s| access(edit(s)?),
    )
}

pub(super) fn duration(seconds: u32) -> String {
    let frames = TelaModel::frames(seconds);
    let fps = TelaModel::FPS;
    let actual = frames as f64 / fps as f64;
    let exact = format!("{actual:.3}");
    let display = exact.trim_end_matches('0').trim_end_matches('.');
    format!("{seconds} 秒 → {frames} 帧 · {fps} fps · 约 {display} 秒")
}

pub(in crate::studio::services::settings) fn tabs(e: &Editor, w: f32, pad: f32) -> El {
    let mut bar = line(w).px(pad).h(TABS_H);
    let width = cell(w - pad * 2., 3);
    for (tab, id, title, brief) in [
        (Tab::Basic, "basic", "基础信息", "基础"),
        (Tab::Spec, "spec", "画幅与时长", "规格"),
        (Tab::Refs, "refs", "参考与声音", "参考"),
    ] {
        let active = tab == e.tab;
        let button = controls::action::<Studio>(
            format!("cfg-tela-tab-{id}"),
            title,
            width,
            metrics::HIT,
            move |s, tx| {
                if let Some(v) = modal(s).and_then(ModelModalState::active_tela_mut) {
                    v.tab = tab;
                    tx.blur();
                }
            },
        )
        .a11y_selected(active)
        .radius(radius::ELEMENT)
        .fill(c(if active { SELECTED } else { MENU }))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .center()
        .child(caption(
            if width < 85. { brief } else { title },
            font::BODY,
            if active { font::MEDIUM } else { font::NORMAL },
            if active { INK } else { LESS },
        ));
        bar = bar.child(button);
    }
    bar
}

pub(in crate::studio::services::settings) fn picker(enabled: bool, w: f32, managed: bool) -> El {
    let mut options = line(w);
    for (active, key, title, tip) in [
        (false, "generic", "通用", "按通用模型能力与规格提交"),
        (
            true,
            "h3",
            "H3 转换",
            "为这个模型启用 H3 的首尾帧、全能参考和规格转换",
        ),
    ] {
        options = options.child(seg_btn(
            format!("cfg-tela-{key}"),
            title,
            active == enabled,
            cell(w, 2),
            managed,
            tip,
            move |s, tx| {
                if s.session.services.managed || s.session.services.issue.is_some() {
                    return;
                }
                if let Some(m) = modal(s)
                    && let Some(editor) = m.tela.as_deref_mut()
                {
                    editor.enabled = active;
                    editor.tab = Tab::Basic;
                    m.error = None;
                    tx.blur();
                }
            },
        ));
    }
    let mut controls = column(w)
        .gap(space::XXS)
        .child(note("模型参数转换", w))
        .child(options);
    if !enabled && !managed {
        controls = controls.child(note(
            "使用 H3 时，可在这里配置首尾帧、全能参考和实际输出尺寸。",
            w,
        ));
    }
    controls
}

fn fact(key: &str, glyph: &str, name: &str, value: String, w: f32) -> El {
    let head = line(92.)
        .child(icon(glyph, metrics::LABEL_ICON, LESS))
        .child(caption(name, font::BODY, font::MEDIUM, LESS));
    let narrow = w < 380.;
    let text = label(value, font::BODY, INK)
        .key(format!("cfg-tela-summary-{key}"))
        .w(if narrow { w } else { w - 92. - space::XS })
        .shrink_by(0.)
        .wrap();
    if narrow {
        column(w).gap(space::XXS).child(head).child(text)
    } else {
        line(w).child(head).child(text)
    }
}

pub(in crate::studio::services::settings) fn basic(f: &Form, e: &Editor, w: f32) -> El {
    let mut body = column(w).key("cfg-tela-overview");
    body = body.child(note(
        "保存后仅此模型使用 H3 规格。画布仍选择画幅、分辨率和秒数。",
        w,
    ));
    let blocked = e
        .model_entry(&f.profile.id, "")
        .ok()
        .map(|entry| super::unavailable(&entry, super::connection_limit(f)))
        .unwrap_or_default();
    let labels: Vec<_> = e
        .capabilities()
        .iter()
        .copied()
        .filter(|cap| !blocked.contains(cap))
        .map(purpose_name)
        .collect();
    if !blocked.is_empty() {
        let muted = blocked
            .iter()
            .copied()
            .map(purpose_name)
            .collect::<Vec<_>>()
            .join("、");
        body = body.child(
            label(
                format!("受原模型规格或素材上限限制，{muted} 暂不可用。"),
                font::CAPTION,
                WARNING,
            )
            .w(w)
            .wrap()
            .key("cfg-tela-summary-restricted"),
        );
    }
    let available = if labels.is_empty() {
        "请调整限制或恢复默认".into()
    } else {
        labels.join("  ·  ")
    };
    body = body.child(fact("modes", "layers", "模型能力", available, w));
    let default = e.formats.get(e.primary).and_then(|row| row.parse().ok());
    let size = default.map_or_else(
        || "请检查默认画幅".into(),
        |p| {
            format!(
                "{} · {} → {} × {} 像素，另有 {} 个可选规格",
                p.ratio,
                p.resolution,
                p.dimensions.width,
                p.dimensions.height,
                e.formats.len().saturating_sub(1)
            )
        },
    );
    body = body.child(fact("size", "image", "默认画幅", size, w));
    if e.model.supports_video() {
        let timing = e
            .default_seconds()
            .map(duration)
            .unwrap_or_else(|message| message);
        body = body.child(fact("timing", "clock", "默认时长", timing, w));
    }
    if e.capabilities().contains(&Capability::ReferenceToVideo) {
        body = body.child(fact(
            "references",
            "layers",
            "全能参考",
            limit_text(f, e),
            w,
        ));
    }
    if e.model.supports_video() {
        let sound = match e.model.audio_control {
            AudioControl::Unsupported => "固定静音",
            AudioControl::AlwaysOn => "固定有声",
            _ if e.generate_audio => "画布可选，默认有声",
            _ => "画布可选，默认静音",
        };
        body = body.child(fact("sound", "wave", "成片声音", sound.into(), w));
    }
    body = body.child(fact(
        "consistency",
        "lock",
        "一致性引导",
        e.consistency_summary(),
        w,
    ));
    body
}

fn limit_text(f: &Form, e: &Editor) -> String {
    let parse = |field: &TextEdit, max, fallback| -> Option<usize> {
        let raw = field.text.trim();
        if raw.is_empty() {
            return fallback;
        }
        raw.parse::<usize>().ok().filter(|n| *n <= max)
    };
    let (Some(pics), Some(videos), Some(audios)) = (
        parse(&e.images, 16, Some(9)),
        parse(&e.videos, 3, Some(3)),
        parse(&e.audios, 3, None),
    ) else {
        return "请检查参考素材上限".into();
    };
    let pics = pics.min(super::connection_limit(f).unwrap_or(16));
    let audio = if e.model.audio_control == AudioControl::Unsupported {
        0
    } else if e.force_reference_audio {
        audios.min(1)
    } else {
        audios
    };
    let kind = if e.force_reference_audio && audio > 0 {
        " · 沿用原声"
    } else {
        ""
    };
    format!("图片 {pics} 张 · 视频 {videos} 段 · 音频 {audio} 段{kind}")
}

fn modes(e: &Editor, w: f32, managed: bool) -> El {
    let mut fields = column(w).gap(space::XS).child(heading("允许的生成方式"));
    let options = [
        (Capability::Image, "image", "文生图"),
        (Capability::Video, "video", "文生视频"),
        (Capability::ImageToVideo, "start", "首帧引导"),
        (Capability::FirstLastFrame, "pair", "首尾帧"),
        (Capability::ReferenceToVideo, "refs", "全能参考"),
    ];
    let cols = if w < 380. {
        2
    } else if w < 570. {
        3
    } else {
        5
    };
    for chunk in options.chunks(cols) {
        let mut group = line(w);
        for &(cap, id, title) in chunk {
            group = group.child(checkbox_chip(
                format!("cfg-tela-cap-{id}"),
                title,
                e.capabilities().contains(&cap),
                cell(w, cols),
                managed,
                title,
                move |s, _| {
                    if let Some(editor) = edit(s) {
                        editor.toggle_capability(cap);
                    }
                },
            ));
        }
        fields = fields.child(group);
    }
    fields
}

fn refs(f: &Form, e: &Editor, w: f32, managed: bool) -> El {
    let mut body = column(w).gap(space::XS).child(modes(e, w, managed));
    if !e.model.supports_video() {
        return body;
    }
    let caps = e.capabilities();
    if caps.contains(&Capability::ImageToVideo) || caps.contains(&Capability::FirstLastFrame) {
        let desc = match (
            caps.contains(&Capability::ImageToVideo),
            caps.contains(&Capability::FirstLastFrame),
        ) {
            (true, true) => "首帧引导指定起幅图。首尾帧分别指定起始和结束画面。",
            (true, false) => "首帧引导使用一张起幅图。",
            _ => "首尾帧需分别选择一张起幅图与一张结束图。",
        };
        body = body.child(note(desc, w).key("cfg-tela-anchors"));
    }
    if caps.contains(&Capability::ReferenceToVideo) {
        body = body
            .child(divider(w))
            .child(heading("全能参考 · 可选素材上限"));
        let size = cell(w, 3);
        body = body.child(
            line(w)
                .child(input(
                    "cfg-tela-images",
                    &e.images,
                    "图片（张）",
                    "9",
                    size,
                    managed,
                    |e| Some(&mut e.images),
                ))
                .child(input(
                    "cfg-tela-videos",
                    &e.videos,
                    "视频（段）",
                    "3",
                    size,
                    managed,
                    |e| Some(&mut e.videos),
                ))
                .child(input(
                    "cfg-tela-audios",
                    &e.audios,
                    "音频（段）",
                    "0–3",
                    size,
                    managed,
                    |e| Some(&mut e.audios),
                )),
        );
        let limits = limit_text(f, e);
        let note_text = if e.model.audio_control == AudioControl::Unsupported {
            format!("{limits}。固定静音时不使用参考音频。")
        } else if e.force_reference_audio && e.audios.text.trim() != "0" {
            format!("{limits}。沿用原声时最多选一段音频。")
        } else {
            format!("{limits}。填 0 可关闭该类参考。视频只取画面，声音需单独引用。")
        };
        body = body.child(note(note_text, w).key("cfg-tela-limits"));
        if e.audios.text.trim() != "0" && e.model.audio_control != AudioControl::Unsupported {
            let cw = option_width(w);
            let mut group = line(cw);
            for (force, id, title) in [(false, "guide", "引导生成"), (true, "forced", "沿用原声")]
            {
                group = group.child(seg_btn(
                    format!("cfg-tela-reference-{id}"),
                    title,
                    e.force_reference_audio == force,
                    cell(cw, 2),
                    managed,
                    "选择参考音频的用途",
                    move |s, _| {
                        if let Some(e) = edit(s) {
                            e.force_reference_audio = force;
                        }
                    },
                ));
            }
            body = body.child(option_row("参考音频用途", w, group)).child(
                note(
                    "镜头在画布选择口型同步、音色引导或闭嘴聆听时，优先按镜头意图自动映射音频协议。",
                    w,
                )
                .key("cfg-tela-dialogue-note"),
            );
        }
    }
    body.child(divider(w))
        .child(output_sound(e, w, managed))
        .child(divider(w))
        .child(consistency_controls(e, w, managed))
}

fn consistency_controls(e: &Editor, w: f32, managed: bool) -> El {
    let mut section = column(w)
        .key("cfg-tela-consistency")
        .gap(space::XS)
        .child(heading("一致性与负向引导"));
    let cw = option_width(w);
    let mut cfg_bar = line(cw);
    for (enabled, id, title, tip) in [
        (
            false,
            "off",
            "关闭（默认速度）",
            "保持默认推理速度，依靠洁净提示词防线保护",
        ),
        (
            true,
            "on",
            "开启（耗时 ×2）",
            "启用 CFG 负向引导，耗时约翻倍且与 dwd-adapter / window-frames 互斥",
        ),
    ] {
        cfg_bar = cfg_bar.child(seg_btn(
            format!("cfg-tela-cfg-{id}"),
            title,
            e.cfg_enabled == enabled,
            cell(cw, 2),
            managed,
            tip,
            move |s, _| {
                if let Some(ed) = edit(s) {
                    ed.cfg_enabled = enabled;
                    if enabled && ed.cfg_value.text.trim().is_empty() {
                        ed.cfg_value = TextEdit::new("2.0");
                    }
                }
            },
        ));
    }
    section = section.child(option_row("负向引导 CFG", w, cfg_bar));
    if e.cfg_enabled {
        section = section
            .child(input(
                "cfg-tela-cfg-value",
                &e.cfg_value,
                "CFG 数值（1.0–5.0）",
                "2.0",
                w.min(220.),
                managed,
                |e| Some(&mut e.cfg_value),
            ))
            .child(
                label(
                    "开启 CFG > 1.0 会使推理耗时约翻倍，且与扩展参数中的 dwd-adapter / window-frames 互斥；留空负向词时自动补默认防伪影词。",
                    font::CAPTION,
                    WARNING,
                )
                .key("cfg-tela-cfg-warning")
                .w(w)
                .shrink_by(0.)
                .wrap(),
            );
    }
    section = section.child(input(
        "cfg-tela-neg-prompt",
        &e.default_negative_prompt,
        "默认负向词（prompt_neg）",
        "如 subtitles, watermark, logo",
        w,
        managed,
        |e| Some(&mut e.default_negative_prompt),
    ));
    let narrow = w < 420.;
    let item = cell(w, if narrow { 1 } else { 3 });
    let balanced = input(
        "cfg-tela-anchor-balanced",
        &e.anchor_balanced_until,
        "自然起幅力度",
        "0.72",
        item,
        managed,
        |e| Some(&mut e.anchor_balanced_until),
    );
    let loose = input(
        "cfg-tela-anchor-loose",
        &e.anchor_loose_until,
        "宽松起幅力度",
        "0.45",
        item,
        managed,
        |e| Some(&mut e.anchor_loose_until),
    );
    let guide = input(
        "cfg-tela-guide-mp",
        &e.guide_megapixels_balanced,
        "3D 动作引导像素 (MP)",
        "0.23",
        item,
        managed,
        |e| Some(&mut e.guide_megapixels_balanced),
    );
    section = if narrow {
        section.child(balanced).child(loose).child(guide)
    } else {
        section.child(line(w).child(balanced).child(loose).child(guide))
    };
    section.child(note(
        "自然/宽松起幅力度对应 keyframe_until（0.1–1.0），3D 动作引导像素默认 0.23 MP（0.08–2.0）。",
        w,
    ))
}

fn option_width(w: f32) -> f32 {
    if w < 460. { w } else { w - 92. - space::XS }
}

fn option_row(title: &str, w: f32, control: El) -> El {
    if w < 460. {
        column(w)
            .gap(space::XXS)
            .child(note(title, w))
            .child(control)
    } else {
        line(w)
            .child(label(title, font::BODY, LESS).w(92.))
            .child(control)
    }
}

fn output_sound(e: &Editor, w: f32, managed: bool) -> El {
    let cw = option_width(w);
    let mut audio = line(cw);
    for (id, kind, title) in [
        ("toggle", AudioControl::Toggle, "画布可选"),
        ("on", AudioControl::AlwaysOn, "固定有声"),
        ("off", AudioControl::Unsupported, "固定静音"),
    ] {
        audio = audio.child(seg_btn(
            format!("cfg-tela-output-{id}"),
            title,
            e.model.audio_control == kind,
            cell(cw, 3),
            managed,
            "成片的音轨设置，与输入素材分开配置",
            move |s, _| {
                if let Some(e) = edit(s) {
                    e.model.audio_control = kind;
                }
            },
        ));
    }
    let mut body = column(w)
        .gap(space::XS)
        .child(option_row("成片声音", w, audio));
    if e.model.audio_control == AudioControl::Toggle {
        let mut defaults = line(cw);
        for (enabled, id, title) in [(true, "on", "默认有声"), (false, "off", "默认静音")] {
            defaults = defaults.child(seg_btn(
                format!("cfg-tela-default-{id}"),
                title,
                e.generate_audio == enabled,
                cell(cw, 2),
                managed,
                "新镜头的默认声音设置",
                move |s, _| {
                    if let Some(e) = edit(s) {
                        e.generate_audio = enabled;
                    }
                },
            ));
        }
        body = body.child(option_row("新镜头默认", w, defaults));
        if !e.generate_audio && e.capabilities().contains(&Capability::ReferenceToVideo) {
            body = body
                .child(note("引用音频时，请在画布开启成片声音。", w).key("cfg-tela-silent-note"));
        }
    }
    body
}

pub(in crate::studio::services::settings) fn page(
    f: &Form,
    e: &Editor,
    w: f32,
    managed: bool,
) -> El {
    match e.tab {
        Tab::Basic => basic(f, e, w),
        Tab::Spec => formats::render(e, w, managed),
        Tab::Refs => refs(f, e, w, managed),
    }
}
