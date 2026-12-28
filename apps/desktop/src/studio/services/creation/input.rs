//! Bottom floating creation dock restoring the 05 prototype with 09 capabilities.
use super::super::CreateMode;
use super::super::media_options::{MediaConstraints, format_quote_badge};
use super::{CreatePopover, RefKind, popovers, references, resolve_selection, shot_ui};
use crate::studio::Studio;
use paida_generation::{AudioControl, Driver};
use paida_ui::{appearance::Elevation, controls, glyph::icon, paint::*, tokens::*};
use rune::{Color, El, Key, TextStyle, Tx, el, row, text_input};

pub(super) struct Anchors {
    pub mode: f32,
    pub model: f32,
    pub ratio: f32,
    pub count: f32,
    pub duration: f32,
    pub refs: f32,
    pub video_mode: f32,
}

pub(super) fn dock(
    s: &Studio,
    dx: f32,
    dy: f32,
    dock_w: f32,
    dock_h: f32,
    win_w: f32,
    win_h: f32,
) -> El {
    let cs = &s.gen_ui.creation;
    let expanded = cs.expanded_input;
    let mode = cs.mode;
    let busy = cs.active_job.is_some();
    let ready = !cs.prompt.text.trim().is_empty()
        && cs.loading_reference.is_none()
        && cs.missing.is_none()
        && !cs.prompt.is_composing();
    let wide = dock_w >= 741.;
    let bar_y = dock_h - 48.;

    let selected = resolve_selection(s);
    let model_full = selected
        .as_ref()
        .map(|(_, m)| m.display_name().to_owned())
        .unwrap_or_else(|| "未配置模型".into());
    let active_constraints = selected.as_ref().map(|(prof, m)| {
        let cap = if m.capabilities.contains(&cs.active_capability()) {
            cs.active_capability()
        } else {
            m.capabilities
                .first()
                .copied()
                .unwrap_or_else(|| cs.active_capability())
        };
        let dyn_lim = cs.dynamic_cache.get(prof, &m.id, cap);
        MediaConstraints::build(prof, m, cap, dyn_lim)
    });
    let supports_audio_toggle = active_constraints
        .as_ref()
        .map(|c| c.supports_audio_toggle)
        .unwrap_or_else(|| {
            selected
                .as_ref()
                .is_some_and(|(_, m)| m.audio_control == AudioControl::Toggle)
        });
    let typed = selected
        .as_ref()
        .is_some_and(|(p, m)| shot_ui::typed(p, &m.id))
        || cs.model_managed;
    let spec = selected.as_ref().and_then(|(p, m)| cs.spec(p, &m.id));
    let compact = cs.mode == CreateMode::Video && !wide;
    let mut shell = rect(0., 0., dock_w, dock_h, radius::WINDOW, PANEL)
        .key("creation-input-dock")
        .elevation(POPOVER_SHADOW)
        .border(
            space::HAIR,
            c(if cs.prompt.focused {
                FIELD.active
            } else {
                FIELD.normal
            }),
        );

    let content_top = if expanded {
        let count = cs.refs.len() + usize::from(cs.last_frame.is_some());
        let mut strip = row()
            .size(dock_w - 64., 28.)
            .absolute(16., 11.)
            .gap(6.)
            .items_center();
        for (fi, label_text) in [
            (0usize, format!("全部 {count}")),
            (1, "图片".into()),
            (2, "视频".into()),
            (3, "音频".into()),
        ] {
            let active = cs.ref_filter == fi;
            strip = strip.child(
                controls::action(
                    format!("create-ref-filter-{fi}"),
                    &label_text,
                    60.,
                    24.,
                    move |s: &mut Studio, _| s.gen_ui.creation.ref_filter = fi,
                )
                .radius(radius::SMALL)
                .fill(c(if active { ACCENT_SOFT } else { SLOT }))
                .hover_fill(c(if active { ACCENT_ACTIVE } else { ROW.hover }))
                .center()
                .child(label(
                    label_text,
                    font::MICRO,
                    if active { BLUE } else { LESS },
                )),
            );
        }
        strip = strip.child(
            controls::action(
                "create-clear-refs",
                "清空全部素材",
                92.,
                24.,
                |s: &mut Studio, _| {
                    s.gen_ui.creation.clear_recovered_inputs();
                    s.gen_ui.creation.loading_reference = None;
                    s.gen_ui.creation.refs.clear();
                    s.gen_ui.creation.last_frame = None;
                    s.on_creation_refs_changed();
                },
            )
            .radius(radius::SMALL)
            .fill(c(LAYER))
            .hover_fill(c(ROW.hover))
            .center()
            .child(label("清空全部素材", font::MICRO, LESS)),
        );
        shell = shell
            .child(strip)
            .child(
                controls::tool(
                    "create-prompt-preview",
                    "eye",
                    "查看完整提示词",
                    30.,
                    30.,
                    if ready {
                        controls::Style::Plain
                    } else {
                        controls::Style::Disabled
                    },
                    |s: &mut Studio, tx| match s.creation_wire_prompt() {
                        Ok(_) => {
                            let cs = &mut s.gen_ui.creation;
                            cs.stop_preview();
                            cs.popover = None;
                            cs.wire_open = true;
                            tx.focus("create-wire-back", true);
                        }
                        Err(error) => {
                            s.gen_ui.creation.error = Some(error);
                            s.gen_ui.creation.error_kind =
                                Some(paida_generation::ErrorKind::Rejected);
                        }
                    },
                )
                .absolute(dock_w - 80., 10.),
            )
            .child(
                controls::tool(
                    "create-expand-toggle",
                    "collapse",
                    "收起输入区",
                    30.,
                    30.,
                    controls::Style::Plain,
                    |s: &mut Studio, _| s.gen_ui.creation.expanded_input = false,
                )
                .absolute(dock_w - 46., 10.),
            )
            .child(border(16., 45., dock_w - 32., space::HAIR));
        54.
    } else {
        shell = shell.child(
            controls::tool(
                "create-expand-toggle",
                "expand",
                "展开输入区",
                30.,
                30.,
                controls::Style::Plain,
                |s: &mut Studio, _| {
                    s.gen_ui.creation.stop_preview();
                    s.gen_ui.creation.expanded_input = true;
                },
            )
            .absolute(dock_w - 46., 15.),
        );
        19.
    };

    let ref_anchor = 21.;
    let (mut shell, left) = references::strip(s, shell, content_top, dock_w);
    // Borderless prompt input placed straight beside the ref slot (no floating @ chip).
    let markers = |kind| {
        cs.refs
            .iter()
            .filter(|r| r.kind == kind)
            .map(|r| r.id)
            .collect::<Vec<_>>()
    };
    let brief = text_input(&cs.prompt, TextStyle::new(font::CONTROL, font::NORMAL))
        .key("create-prompt")
        .pill_style(shot_ui::marker_style(
            &markers(RefKind::Image),
            &markers(RefKind::Video),
            &markers(RefKind::Audio),
        ))
        .label(if cs.mode == CreateMode::Video {
            "视频提示词"
        } else {
            "图片提示词"
        })
        .wrap()
        .return_inserts_newline(true)
        .caret(c(BLUE), c(SELECTION))
        .color(c(INK))
        .placeholder(
            if cs.keyframes() {
                "描述从首帧到尾帧的动作和镜头变化。"
            } else if typed && cs.mode == CreateMode::Video {
                "描述短片内容，输入 @ 引用素材。"
            } else if cs.mode == CreateMode::Video {
                "上传参考图，描述人物动作、镜头运动和场景变化。"
            } else {
                "上传参考图，输入文字或 @ 主体，描述你想生成的图片。"
            },
            c(PLACEHOLDER),
        )
        .on_edit(|s: &mut Studio| {
            s.gen_ui.creation.wire_open = false;
            &mut s.gen_ui.creation.prompt
        })
        .on_key_preview(move |s: &mut Studio, k, tx| {
            if s.gen_ui.creation.prompt.is_composing() {
                return false;
            }
            if matches!(&k.key, Key::Text(v) if v == "@" || v == "＠")
                && !k.mods.ctrl
                && !k.mods.cmd
            {
                if s.gen_ui.creation.keyframes() {
                    return false;
                }
                s.gen_ui.creation.popover = Some(if typed {
                    CreatePopover::Mentions
                } else {
                    CreatePopover::CanvasRef
                });
                tx.instant();
                return true;
            }
            if (k.mods.ctrl || k.mods.cmd) && k.key == Key::Enter {
                if !tx.key_repeat() && s.gen_ui.creation.popover.is_none() {
                    s.submit_creation(mode, tx);
                }
                return true;
            }
            false
        });
    let vp_w = (dock_w - left - 65.).max(140.);
    let vp_h = (dock_h - content_top - 56.).max(40.);
    shell = shell.child(
        text_viewport("create-prompt-viewport", brief, vp_w, vp_h).absolute(left + 6., content_top),
    );

    // Bottom borderless toolbar row matching 05 day-gimg.png.
    let mut bx = space::MD;
    let mode_x = bx;
    let mode_w = if compact {
        66.
    } else if wide {
        112.
    } else {
        104.
    };
    let mode_text = match cs.mode {
        CreateMode::Image => "图片生成",
        CreateMode::Video if compact => "视频",
        CreateMode::Video => "视频生成",
    };
    shell = shell.child(
        toolbar_item(
            "create-mode-btn",
            if compact {
                ""
            } else if cs.mode == CreateMode::Video {
                "video"
            } else {
                "image"
            },
            mode_text,
            mode_w,
            BRAND,
            cs.popover == Some(CreatePopover::Mode),
            true,
            |s| toggle_popover(s, CreatePopover::Mode),
        )
        .absolute(bx, bar_y),
    );
    bx += mode_w + space::XXS;

    let model_x = bx;
    let model_icon = if compact { "" } else { "model" };
    let model_chrome = if compact { 16. } else { 37. };
    let reserved = if cs.mode == CreateMode::Image {
        if typed {
            170. + space::XXS
        } else {
            116. + 72. + 2. * space::XXS
        }
    } else if typed {
        if compact {
            131. + 85. + 57. + 3. * space::XXS
        } else {
            170. + 98. + 94. + 3. * space::XXS
        }
    } else if compact {
        82. + 50. + 52. + 58. + 85. + 5. * space::XXS
    } else {
        116. + 72. + 60. + 64. + 98. + 5. * space::XXS
    };
    let max_model = (dock_w - bx - space::XXS - reserved - 55.).max(68.);
    let model_w = (paida_ui::tabs::measure(&model_full) + model_chrome + 5.)
        .max(if compact { 97. } else { 138. })
        .min(max_model)
        .min(272.);
    let model_short = shot_ui::model_caption(&model_full, (model_w - model_chrome).max(42.));
    let model_btn = toolbar_item(
        "create-model-btn",
        model_icon,
        &model_short,
        model_w,
        INK,
        cs.popover == Some(CreatePopover::Model),
        false,
        |s| toggle_popover(s, CreatePopover::Model),
    )
    .label(&model_full);
    shell = shell.child(
        paida_ui::hint::<Studio>(model_btn, "create-model-btn", &model_full).absolute(bx, bar_y),
    );
    bx += model_w + space::XXS;

    let ratio_x = bx;
    let count_x;
    let dur_x;
    if typed {
        let label = spec
            .as_ref()
            .map(|f| shot_ui::compact(&cs.values(), f))
            .unwrap_or_else(|| "检查素材".into());
        let width = if compact { 131. } else { 170. };
        shell = shell.child(
            toolbar_item(
                "create-ratio-btn",
                if compact { "" } else { "fit" },
                &label,
                width,
                INK,
                cs.popover == Some(CreatePopover::Parameters),
                true,
                |s| toggle_popover(s, CreatePopover::Parameters),
            )
            .label(format!("{label} · 镜头参数"))
            .absolute(bx, bar_y),
        );
        bx += width + space::XXS;
        count_x = ratio_x;
        dur_x = ratio_x;
    } else {
        let ratio_text = format!(
            "{}{}",
            cs.params.aspect_ratio.as_deref().unwrap_or("智能"),
            cs.params
                .resolution
                .as_deref()
                .map(|r| format!(" · {r}"))
                .unwrap_or_default()
        );
        let ratio_w = if compact {
            82.
        } else if cs.params.resolution.is_some() {
            if wide { 116. } else { 104. }
        } else if wide {
            86.
        } else {
            76.
        };
        shell = shell.child(
            toolbar_item(
                "create-ratio-btn",
                "fit",
                &ratio_text,
                ratio_w,
                INK,
                cs.popover == Some(CreatePopover::Ratio),
                false,
                |s| toggle_popover(s, CreatePopover::Ratio),
            )
            .absolute(bx, bar_y),
        );
        bx += ratio_w + space::XXS;

        count_x = bx;
        let count_text = if cs.mode == CreateMode::Video {
            format!("{} 条", cs.params.count)
        } else {
            format!("{} 张", cs.params.count)
        };
        let count_w = if wide {
            72.
        } else if compact {
            50.
        } else {
            60.
        };
        shell = shell.child(
            toolbar_item(
                "create-count-btn",
                "layers",
                &count_text,
                count_w,
                INK,
                cs.popover == Some(CreatePopover::Count),
                false,
                |s| toggle_popover(s, CreatePopover::Count),
            )
            .absolute(bx, bar_y),
        );
        bx += count_w + space::XXS;

        dur_x = bx;
        if cs.mode == CreateMode::Video {
            let hide_dur = selected.as_ref().is_some_and(|(prof, _)| {
                prof.driver == Driver::Plugin
                    && active_constraints
                        .as_ref()
                        .is_some_and(|c| c.legal_durations().is_empty())
            });
            if !hide_dur {
                let secs = cs
                    .params
                    .seconds
                    .or_else(|| selected.as_ref().and_then(|(p, _)| p.seconds))
                    .unwrap_or(5);
                let dur_w = if wide { 60. } else { 52. };
                shell = shell.child(
                    toolbar_item(
                        "create-duration-btn",
                        "clock",
                        &format!("{secs}s"),
                        dur_w,
                        INK,
                        cs.popover == Some(CreatePopover::Duration),
                        false,
                        |s| toggle_popover(s, CreatePopover::Duration),
                    )
                    .absolute(bx, bar_y),
                );
                bx += dur_w + space::XXS;
            }

            if supports_audio_toggle {
                let on = cs.params.generate_audio.unwrap_or(false);
                let audio_w = if compact { 58. } else { 64. };
                shell = shell.child(
                    toolbar_item(
                        "create-audio-toggle",
                        if on { "volume" } else { "mute" },
                        if on { "有声" } else { "静音" },
                        audio_w,
                        if on { BLUE } else { INK },
                        on,
                        false,
                        |s| s.toggle_creation_audio(),
                    )
                    .absolute(bx, bar_y),
                );
                bx += audio_w + space::XXS;
            }
        }
    }
    let video_mode_x = bx;
    if cs.mode == CreateMode::Video {
        let mode_w = if compact { 85. } else { 98. };
        shell = shell.child(
            toolbar_item(
                "create-video-mode-btn",
                "",
                cs.video_mode.label(),
                mode_w,
                INK,
                cs.popover == Some(CreatePopover::VideoMode),
                true,
                |s| toggle_popover(s, CreatePopover::VideoMode),
            )
            .absolute(bx, bar_y),
        );
        bx += mode_w + space::XXS;
        if let Some(f) = spec.as_ref()
            && f.audio != AudioControl::Unknown
        {
            let effective = shot_ui::effective(&cs.values(), f);
            let on = effective.generate_audio.unwrap_or(false);
            let toggle = f.audio == AudioControl::Toggle && shot_ui::editable(f, "generate_audio");
            let title = shot_ui::audio_label(f, effective.generate_audio);
            let width = if compact { 57. } else { 94. };
            let item = toolbar_item(
                "create-audio-toggle",
                if on { "volume" } else { "mute" },
                if compact {
                    if on { "有声" } else { "静音" }
                } else {
                    title
                },
                width,
                if on { BLUE } else { LESS },
                on,
                false,
                move |s| {
                    if toggle {
                        let mut values = s.gen_ui.creation.values();
                        values.generate_audio = Some(!on);
                        s.set_creation_values(values);
                    }
                },
            );
            shell = shell.child(
                paida_ui::hint::<Studio>(
                    item.label(title).disabled(!toggle),
                    "create-audio-toggle",
                    title,
                )
                .absolute(bx, bar_y),
            );
            bx += width + space::XXS;
        }
    }
    let footer_tag = if let Some((prof, ref m)) = selected
        && prof.driver == Driver::Plugin
    {
        let cap = if m.capabilities.contains(&cs.active_capability()) {
            cs.active_capability()
        } else {
            m.capabilities
                .first()
                .copied()
                .unwrap_or_else(|| cs.active_capability())
        };
        let img_count = cs.refs.len() + usize::from(cs.last_frame.is_some());
        let cached = cs.cached_quote_for(prof, &m.id, cap, img_count);
        format_quote_badge(cached, cs.params.count, false)
    } else {
        "费用未知".to_owned()
    };
    if dock_w - bx > 125. {
        let fw = footer_tag
            .chars()
            .fold(8.0_f32, |a, ch| a + if ch.is_ascii() { 6.2 } else { 11. })
            .clamp(54., 112.)
            .min(dock_w - bx - 56.);
        shell = shell.child(
            box_at(dock_w - 56. - fw, bar_y, fw, metrics::HIT)
                .center_y()
                .child(label(footer_tag.clone(), font::MICRO, MUTED).truncate()),
        );
    }

    let send_bg = if busy {
        DANGER_BG
    } else if ready {
        ACTION.normal
    } else {
        ACTION.disabled
    };
    let send_hover = if busy {
        DANGER_BG
    } else if ready {
        ACTION.hover
    } else {
        PRESSED
    };
    let send_fg = if busy {
        DANGER
    } else if ready {
        ON_PRIMARY
    } else {
        MUTED
    };
    let send_label = if busy {
        "停止接收"
    } else if cs.loading_reference.is_some() {
        "正在处理参考素材"
    } else if cs.prompt.is_composing() {
        "请先完成输入"
    } else if cs.missing.is_some() {
        "请补齐原镜头素材"
    } else if !ready {
        "请先输入提示词"
    } else if mode == CreateMode::Video {
        "生成视频"
    } else {
        "生成图片"
    };
    let hint = if !busy && let Some(note) = cs.recovery_hint() {
        note
    } else if ready && !busy {
        format!("{send_label} · {footer_tag}")
    } else {
        send_label.to_owned()
    };
    let send_btn = controls::action(
        "create-send-btn",
        send_label,
        34.,
        34.,
        move |s: &mut Studio, tx: &mut Tx| {
            if busy {
                s.stop_creation_job();
            } else {
                s.submit_creation(mode, tx);
            }
            tx.instant();
        },
    )
    .disabled(!ready && !busy)
    .radius(17.)
    .center()
    .fill(c(send_bg))
    .hover_fill(c(send_hover))
    .press_scale(duration::PRESS_SCALE)
    .child(icon(if busy { "close" } else { "send" }, 17., send_fg));
    shell = shell.child(
        paida_ui::hint::<Studio>(send_btn, "create-send-btn", &hint)
            .absolute(dock_w - 48., bar_y - 1.),
    );

    let mut wrapper = el()
        .size(win_w, win_h)
        .absolute(0., 0.)
        .child(shell.absolute(dx, dy));
    if let Some(pop) = cs.popover {
        let anchors = Anchors {
            mode: mode_x,
            model: model_x,
            ratio: ratio_x,
            count: count_x,
            duration: dur_x,
            refs: ref_anchor,
            video_mode: video_mode_x,
        };
        wrapper = wrapper.child(popovers::popover_layer(
            s, pop, dx, dy, dock_w, win_w, win_h, anchors,
        ));
    }
    wrapper
}

fn toggle_popover(s: &mut Studio, target: CreatePopover) {
    let cs = &mut s.gen_ui.creation;
    cs.popover = if cs.popover == Some(target) {
        None
    } else {
        Some(target)
    };
}

#[allow(clippy::too_many_arguments)]
fn toolbar_item(
    key: &str,
    ic: &str,
    text: &str,
    w: f32,
    tone: Swatch,
    open: bool,
    chevron: bool,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut inner = row().size(w, metrics::HIT).px(7.).gap(4.).items_center();
    if !ic.is_empty() {
        inner = inner.child(icon(ic, 16., tone));
    }
    inner = inner.child(
        caption(text, font::CAPTION, font::MEDIUM, tone)
            .single_line()
            .truncate_fade(),
    );
    if chevron {
        inner = inner.child(el().grow(1.)).child(icon("drop", 13., tone));
    }
    controls::action(key, text, w, metrics::HIT, move |s: &mut Studio, _| act(s))
        .radius(radius::ELEMENT)
        .fill(if open { c(LAYER) } else { Color::TRANSPARENT })
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(inner)
}
