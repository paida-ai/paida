use super::*;
use crate::studio::Studio;
use paida_ui::{controls, paint::*, tokens::*};
use rune::{El, Tx, col, row};

const HEIGHT: f32 = 30.;

fn button(
    key: impl Into<String>,
    title: impl Into<String>,
    width: f32,
    on: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let title = title.into();
    controls::action(key.into(), &title, width, HEIGHT, act)
        .shrink_by(0.)
        .a11y_selected(on)
        .radius(radius::ELEMENT)
        .fill(c(if on { ACCENT_SOFT } else { SLOT }))
        .hover_fill(c(if on { ACCENT_ACTIVE } else { ROW.hover }))
        .press_fill(c(ROW.pressed))
        .center()
        .child(label(title, font::CAPTION, if on { BLUE } else { INK }).truncate())
}

fn section(title: impl Into<String>, w: f32) -> El {
    row()
        .size(w, 23.)
        .shrink_by(0.)
        .items_center()
        .child(caption(title.into(), font::DETAIL, font::MEDIUM, LESS).truncate())
}

fn output_header(key: &'static str, text: String, width: f32) -> El {
    section(text.clone(), width)
        .key(key)
        .role("text")
        .label(text)
}

/// Every editor passes the same sparse fields. Choosing a single field leaves
/// the others unset so a subsequent model adjustment still applies to them.
#[allow(clippy::too_many_arguments)]
pub(in crate::studio) fn panel(
    profile: &Profile,
    model: &str,
    cap: Capability,
    counts: Counts,
    current: ShotParameters,
    w: f32,
    h: f32,
    settings_link: bool,
    set: impl Fn(&mut Studio, ShotParameters) + Copy + 'static,
) -> El {
    panel_with_continuity(
        profile,
        model,
        cap,
        counts,
        current,
        w,
        h,
        settings_link,
        None,
        set,
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::studio) fn panel_with_continuity(
    profile: &Profile,
    model: &str,
    cap: Capability,
    counts: Counts,
    current: ShotParameters,
    w: f32,
    h: f32,
    settings_link: bool,
    continuity_ctx: Option<ContinuityContext>,
    set: impl Fn(&mut Studio, ShotParameters) + Copy + 'static,
) -> El {
    let mut list = col()
        .key("shot-parameters-list")
        .size(w, h)
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);
    let title = match cap {
        Capability::ImageToVideo => "首帧 · 引导第 0 帧",
        Capability::FirstLastFrame => "首尾帧 · 引导首帧和末帧",
        Capability::ReferenceToVideo | Capability::Video => cap.label(),
        Capability::Edit => "图生图",
        _ => "镜头参数",
    };
    let mut header = row()
        .size(w, HEIGHT)
        .shrink_by(0.)
        .items_center()
        .child(section(title, w - if settings_link { 96. } else { 0. }));
    if settings_link {
        let sid = profile.id.clone();
        let mid = model.to_string();
        header = header.child(button(
            "shot-model-settings",
            "设置当前模型",
            96.,
            false,
            move |s, _| {
                s.gen_ui.creation.popover = None;
                s.draft.close_popover();
                s.open_media_model_settings(Some(sid.clone()), Some(mid.clone()));
            },
        ));
    }
    list = list.child(header);
    let Some(spec) = counts.spec(profile, model, cap) else {
        let warning = profile
            .check_workflow_options(model)
            .err()
            .unwrap_or_else(|| "当前模型不支持这组输入，请调整参考素材或更换模型。".into());
        return list.child(
            label(warning, font::DETAIL, WARNING)
                .w(w)
                .wrap()
                .shrink_by(0.),
        );
    };
    list = list.child(section(limits(&spec), w));
    let conflict = conflict(&current, &spec);
    if let Some(reason) = conflict {
        list = list
            .child(
                label(reason, font::DETAIL, WARNING)
                    .key("shot-conflict")
                    .w(w)
                    .shrink_by(0.),
            )
            .child(button(
                "shot-defaults",
                "恢复模型默认",
                w,
                false,
                move |s, _| set(s, ShotParameters::default()),
            ));
    }
    let display = effective(&current, &spec);
    for (key, title, active) in [
        ("aspect_ratio", "画幅", display.aspect_ratio.as_deref()),
        ("resolution", "分辨率", display.resolution.as_deref()),
    ] {
        if spec.formats.is_empty() {
            continue;
        }
        let is_ratio = key == "aspect_ratio";
        let mut choices = Vec::new();
        for row in &spec.formats {
            let value = if is_ratio {
                &row.ratio
            } else {
                &row.resolution
            };
            if choices.contains(&value) {
                continue;
            }
            let (ratio, resolution) = if is_ratio {
                (Some(value.as_str()), current.resolution.as_deref())
            } else {
                (current.aspect_ratio.as_deref(), Some(value.as_str()))
            };
            if spec.choose_format(ratio, resolution).is_some() {
                choices.push(value);
            }
        }
        let label = if is_ratio {
            title.to_owned()
        } else {
            output_size(&spec, &display)
                .map(|pixels| format!("{title} · {pixels}"))
                .unwrap_or_else(|| title.to_owned())
        };
        let heading = |text: String| {
            if is_ratio {
                section(text, w)
            } else {
                output_header("shot-output-size", text, w)
            }
        };
        if !editable(&spec, key) || choices.len() <= 1 {
            let active = choices.first().map(|v| v.as_str()).or(active);
            list = list.child(heading(format!("{label} · {}", active.unwrap_or("随模型"))));
            continue;
        }
        list = list.child(heading(label));
        let prefix = if is_ratio { "ratio" } else { "resolution" };
        let cols = if w >= 300. { 4 } else { 3 };
        let width = (w - space::XS * (cols - 1) as f32) / cols as f32;
        for chunk in choices.chunks(cols) {
            let mut options = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
            for &value in chunk {
                let mut next = current.clone();
                if is_ratio {
                    next.aspect_ratio = Some(value.clone());
                } else {
                    next.resolution = Some(value.clone());
                }
                let on = active == Some(value.as_str());
                options = options.child(button(
                    format!("shot-{prefix}-{value}"),
                    value,
                    width,
                    on,
                    move |s, _| {
                        if !on {
                            set(s, next.clone())
                        }
                    },
                ));
            }
            list = list.child(options);
        }
    }
    if spec.formats.is_empty()
        && let Some(dim) = spec.dimensions
    {
        list = list.child(output_header(
            "shot-output-size",
            format!("尺寸 · {} × {}", dim.width, dim.height),
            w,
        ));
    }
    let timing = |title: &str| {
        let text = output_timing(&spec, &display)
            .map(|t| format!("{title} · {t}"))
            .unwrap_or_else(|| title.to_owned());
        output_header("shot-output-timing", text, w)
    };
    if editable(&spec, "seconds") && spec.durations.len() > 1 {
        list = list.child(timing("目标时长"));
        for chunk in spec.durations.chunks(4) {
            let mut options = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
            let width = (w - space::XS * (chunk.len() - 1) as f32) / chunk.len() as f32;
            for seconds in chunk {
                let mut next = current.clone();
                next.seconds = Some(*seconds);
                let on = display.seconds == Some(*seconds);
                options = options.child(button(
                    format!("shot-seconds-{seconds}"),
                    format!("{seconds}s"),
                    width,
                    on,
                    move |s, _| {
                        if !on {
                            set(s, next.clone())
                        }
                    },
                ));
            }
            list = list.child(options);
        }
    } else if let Some(seconds) = spec.seconds_default().or(display.seconds) {
        list = list.child(timing(&format!("目标时长 · {seconds} 秒")));
    }
    if cap.video() {
        if spec.audio == AudioControl::Toggle && editable(&spec, "generate_audio") {
            list = list.child(section("成片声音 · 与参考音频分开设置", w));
            let mut options = row().size(w, HEIGHT).gap(space::XS).shrink_by(0.);
            for (enabled, title) in [(true, "有声"), (false, "静音")] {
                let mut next = current.clone();
                next.generate_audio = Some(enabled);
                let on = display.generate_audio == Some(enabled);
                options = options.child(button(
                    format!("shot-audio-{enabled}"),
                    title,
                    (w - space::XS) * 0.5,
                    on,
                    move |s, _| {
                        if !on {
                            set(s, next.clone())
                        }
                    },
                ));
            }
            list = list.child(options);
        } else {
            list = list.child(section(audio_label(&spec, display.generate_audio), w));
        }
    }
    if conflict.is_some() {
        return list;
    }
    if let Some(ctx) = &continuity_ctx {
        for block in continuity::sections(Some(&spec), ctx, &current, w, set) {
            list = list.child(block);
        }
        for block in dialogue::sections(Some(&spec), ctx, &current, w, set) {
            list = list.child(block);
        }
    }
    if current != ShotParameters::default() {
        list = list.child(button(
            "shot-defaults",
            "恢复模型默认",
            w,
            false,
            move |s, _| set(s, ShotParameters::default()),
        ));
    } else {
        list = list.child(section("使用模型默认值", w));
    }
    list
}
