//! Bottom floating creation dock restoring the 05 prototype with 09 capabilities.
use super::super::CreateMode;
use super::super::media_options::{MediaConstraints, format_quote_badge};
use super::{CreatePopover, popovers, resolve_selection};
use crate::studio::Studio;
use paida_generation::{AudioControl, Capability, Driver};
use paida_ui::{appearance::Elevation, controls, glyph::icon, paint::*, tokens::*};
use rune::{Color, El, Key, TextStyle, Tx, el, row, text_input};

pub(super) struct Anchors {
    pub mode: f32,
    pub model: f32,
    pub ratio: f32,
    pub count: f32,
    pub duration: f32,
    pub refs: f32,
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
    let busy = cs.active_job.is_some();
    let ready = !cs.prompt.text.trim().is_empty();
    let wide = dock_w >= 741.;
    let bar_y = dock_h - 48.;

    let selected = resolve_selection(s);
    let model_full = selected
        .as_ref()
        .map(|(_, m)| m.display_name().to_owned())
        .unwrap_or_else(|| "未配置模型".into());
    let model_short = trim(&model_full, 10);
    let active_constraints = selected.as_ref().map(|(prof, m)| {
        let cap = if m.capabilities.contains(&cs.active_capability()) {
            cs.active_capability()
        } else {
            m.capabilities[0]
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
    let supports_first_last = selected
        .as_ref()
        .is_some_and(|(_, m)| m.capabilities.contains(&Capability::FirstLastFrame));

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
                |s: &mut Studio, _| s.gen_ui.creation.expanded_input = true,
            )
            .absolute(dock_w - 46., 15.),
        );
        19.
    };

    // Left reference thumbnails & tilted `+` slot matching 05 day-gimg.png.
    let mut left = 21.;
    let ref_anchor = left;
    for (i, item) in cs.refs.iter().take(4).enumerate() {
        let chip = controls::action(
            format!("create-ref-remove-{i}"),
            format!("移除 {}", item.label),
            47.,
            61.,
            move |s: &mut Studio, _| {
                if i < s.gen_ui.creation.refs.len() {
                    s.gen_ui.creation.refs.remove(i);
                    s.on_creation_refs_changed();
                }
            },
        )
        .radius(radius::SMALL)
        .fill(c(LAYER))
        .border(space::HAIR, c(EDGE))
        .hover_fill(c(ROW.hover))
        .child(icon("image", 18., LESS).absolute(14.5, 16.))
        .child(center(format!("图 {}", i + 1), font::DETAIL, MUTED, 47., 16.).absolute(0., 38.))
        .child(
            rect(29., 3., 15., 15., 7.5, MEDIA)
                .fill(c(MEDIA).alpha(0.67))
                .center()
                .child(icon("close", 10., ON_MEDIA)),
        );
        shell = shell.child(chip.absolute(left, content_top + 1.));
        left += 55.;
    }

    if cs.refs.len() < 4 {
        let empty = cs.refs.is_empty();
        let slot = controls::action(
            "create-ref-slot",
            "添加参考图",
            48.,
            64.,
            |s: &mut Studio, _| toggle_popover(s, CreatePopover::CanvasRef),
        )
        .radius(radius::CHIP)
        .center()
        .fill(c(LAYER))
        .hover_fill(c(ROW.hover))
        .border(1., c(EDGE))
        .rotate(if empty && !expanded { -0.136 } else { 0. })
        .hover_scale(if s.shell.reduce_motion() { 1. } else { 1.06 })
        .child(icon("add", 17., MUTED));
        shell = shell.child(
            paida_ui::hint::<Studio>(slot, "create-ref-slot", "添加参考图")
                .absolute(left + 3., content_top),
        );
        left += 66.;
    }

    if cs.mode == CreateMode::Video && supports_first_last {
        let has_last = cs.last_frame.is_some();
        let can_toggle_last = has_last || !cs.refs.is_empty();
        let mut last_slot = controls::action(
            "create-last-frame",
            "尾帧参考",
            48.,
            64.,
            |s: &mut Studio, _| {
                if s.gen_ui.creation.last_frame.is_some() {
                    s.gen_ui.creation.last_frame = None;
                    s.on_creation_refs_changed();
                } else if let Some(first) = s.gen_ui.creation.refs.first().cloned() {
                    s.gen_ui.creation.last_frame = Some(first);
                    s.on_creation_refs_changed();
                }
            },
        )
        .radius(radius::CHIP)
        .center()
        .fill(c(if has_last { ACCENT_SOFT } else { LAYER }))
        .hover_fill(c(if !can_toggle_last {
            LAYER
        } else if has_last {
            ACCENT_ACTIVE
        } else {
            ROW.hover
        }))
        .border(1., c(if has_last { BLUE } else { EDGE }))
        .child(label(
            if has_last { "尾帧✓" } else { "+ 尾帧" },
            font::DETAIL,
            if !can_toggle_last {
                DISABLED
            } else if has_last {
                BLUE
            } else {
                MUTED
            },
        ));
        if !can_toggle_last {
            last_slot = last_slot.disabled(true);
        }
        shell = shell.child(last_slot.absolute(left, content_top));
        left += 58.;
    }

    // Borderless prompt input placed straight beside the ref slot (no floating @ chip).
    let brief = text_input(&cs.prompt, TextStyle::new(font::CONTROL, font::NORMAL))
        .key("create-prompt")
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
            if cs.mode == CreateMode::Video {
                "上传参考图，描述人物动作、镜头运动和场景变化。"
            } else {
                "上传参考图，输入文字或 @ 主体，描述你想生成的图片。"
            },
            c(PLACEHOLDER),
        )
        .on_edit(|s: &mut Studio| {
            s.gen_ui.creation.frozen_review = None;
            &mut s.gen_ui.creation.prompt
        })
        .on_key_preview(|s: &mut Studio, k, tx| {
            if s.gen_ui.creation.prompt.is_composing() {
                return false;
            }
            if matches!(&k.key, Key::Text(v) if v == "@" || v == "＠")
                && !k.mods.ctrl
                && !k.mods.cmd
            {
                s.gen_ui.creation.popover = Some(CreatePopover::CanvasRef);
                tx.instant();
                return true;
            }
            if (k.mods.ctrl || k.mods.cmd) && k.key == Key::Enter {
                s.begin_creation_review();
                tx.instant();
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
    let mode_w = if wide { 112. } else { 104. };
    let mode_text = match cs.mode {
        CreateMode::Image => "图片生成",
        CreateMode::Video => "视频生成",
    };
    shell = shell.child(
        toolbar_item(
            "create-mode-btn",
            if cs.mode == CreateMode::Video {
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
    let model_w = if wide { 138. } else { 120. };
    let model_btn = toolbar_item(
        "create-model-btn",
        "model",
        &model_short,
        model_w,
        INK,
        cs.popover == Some(CreatePopover::Model),
        false,
        |s| toggle_popover(s, CreatePopover::Model),
    );
    shell = shell.child(
        paida_ui::hint::<Studio>(model_btn, "create-model-btn", &model_full).absolute(bx, bar_y),
    );
    bx += model_w + space::XXS;

    let ratio_x = bx;
    let ratio_text = format!(
        "{}{}",
        cs.params.aspect_ratio.as_deref().unwrap_or("智能"),
        cs.params
            .resolution
            .as_deref()
            .map(|r| format!(" · {r}"))
            .unwrap_or_default()
    );
    let ratio_w = if cs.params.resolution.is_some() {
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

    let count_x = bx;
    let count_text = if cs.mode == CreateMode::Video {
        format!("{} 条", cs.params.count)
    } else {
        format!("{} 张", cs.params.count)
    };
    let count_w = if wide { 72. } else { 60. };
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

    let dur_x = bx;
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
            let audio_w = 64.;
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

    if dock_w - bx > 125. {
        let footer_tag = if let Some((prof, ref m)) = selected
            && prof.driver == Driver::Plugin
        {
            let cap = if m.capabilities.contains(&cs.active_capability()) {
                cs.active_capability()
            } else {
                m.capabilities[0]
            };
            let img_count = cs.refs.len() + usize::from(cs.last_frame.is_some());
            let cached = cs.cached_quote_for(prof, &m.id, cap, img_count);
            format_quote_badge(cached, cs.params.count, false)
        } else {
            "本机预检".to_owned()
        };
        let fw = footer_tag
            .chars()
            .fold(8.0_f32, |a, ch| a + if ch.is_ascii() { 6.2 } else { 11. })
            .clamp(54., 112.);
        shell = shell.child(
            box_at(dock_w - 56. - fw, bar_y, fw, metrics::HIT)
                .center_y()
                .child(label(footer_tag, font::MICRO, MUTED).truncate()),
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
    let send_btn = controls::action(
        "create-send-btn",
        if busy {
            "停止接收"
        } else if ready {
            "预检并生成"
        } else {
            "请先输入提示词"
        },
        34.,
        34.,
        move |s: &mut Studio, tx: &mut Tx| {
            if busy {
                s.stop_creation_job();
            } else {
                s.begin_creation_review();
            }
            tx.instant();
        },
    )
    .radius(17.)
    .center()
    .fill(c(send_bg))
    .hover_fill(c(send_hover))
    .press_scale(duration::PRESS_SCALE)
    .child(icon(if busy { "close" } else { "send" }, 17., send_fg));
    shell = shell.child(send_btn.absolute(dock_w - 48., bar_y - 1.));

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
    let mut inner = row()
        .size(w, metrics::HIT)
        .px(7.)
        .gap(4.)
        .items_center()
        .child(icon(ic, 16., tone))
        .child(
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
