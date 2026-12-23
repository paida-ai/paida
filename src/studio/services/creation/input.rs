//! Bottom floating creation input dock with all 8 Phase-09 polish items (#11).
use super::super::{CreateMode, widgets};
use super::{CreatePopover, popovers, resolve_selection};
use crate::studio::Studio;
use paida_generation::{AudioControl, Capability};
use paida_ui::{appearance::Elevation, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextStyle, Tx, el, row, text_input};

pub(super) fn dock(s: &Studio, area_x: f32, area_w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let dock_w = (area_w - 48.).clamp(480., 800.);
    let dock_h = if cs.expanded_input { 268. } else { 158. };
    let dx = area_x + (area_w - dock_w) * 0.5;
    let dy = h - dock_h - 24.;
    let expanded = cs.expanded_input;
    let busy = cs.active_job.is_some();

    let selected = resolve_selection(s);
    let model_label = selected
        .as_ref()
        .map(|(_, m)| m.display_name().to_owned())
        .unwrap_or_else(|| "未配置模型".into());
    let supports_audio_toggle = selected
        .as_ref()
        .is_some_and(|(_, m)| m.audio_control == AudioControl::Toggle);
    let supports_first_last = selected
        .as_ref()
        .is_some_and(|(_, m)| m.capabilities.contains(&Capability::FirstLastFrame));

    let mut card = el()
        .key("creation-input-dock")
        .size(dock_w, dock_h)
        .absolute(dx, dy)
        .radius(radius::PANEL)
        .fill(c(HOME_INPUT))
        .border(space::HAIR, c(OUTLINE))
        .elevation(POPOVER_SHADOW);

    // Tweak 7: Expanded input mode top strip
    let content_top = if expanded {
        let count = cs.refs.len() + usize::from(cs.last_frame.is_some());
        let mut strip = row()
            .size(dock_w - 28., 30.)
            .absolute(14., 10.)
            .gap(6.)
            .items_center();
        for (fi, label_text) in [
            (0usize, format!("全部 {count}")),
            (1, "图片".into()),
            (2, "视频".into()),
        ] {
            strip = strip.child(widgets::small_chip(
                &format!("create-ref-filter-{fi}"),
                &label_text,
                64.,
                24.,
                cs.ref_filter == fi,
                move |s| s.gen_ui.creation.ref_filter = fi,
            ));
        }
        strip = strip.child(widgets::small_chip(
            "create-clear-refs",
            "清空全部素材",
            96.,
            24.,
            false,
            |s| {
                s.gen_ui.creation.refs.clear();
                s.gen_ui.creation.last_frame = None;
            },
        ));
        card = card
            .child(strip)
            .child(
                widgets::icon_btn(
                    "create-expand-toggle",
                    "collapse",
                    "收起输入区",
                    false,
                    |s, _| s.gen_ui.creation.expanded_input = false,
                )
                .absolute(dock_w - 42., 9.),
            )
            .child(border(14., 44., dock_w - 28., space::HAIR));
        54.
    } else {
        card = card.child(
            widgets::icon_btn(
                "create-expand-toggle",
                "expand",
                "展开输入区",
                false,
                |s, _| s.gen_ui.creation.expanded_input = true,
            )
            .absolute(dock_w - 42., 10.),
        );
        14.
    };

    // Tweak 7: Tilted reference slot (~-7.8° = -0.136 rad), flattens to 0° when expanded!
    let slot_angle = if expanded { 0. } else { -0.136 };
    let ref_count = cs.refs.len();
    let ref_slot = el()
        .key("create-ref-slot")
        .label("添加参考图")
        .button_role()
        .size(56., 70.)
        .absolute(18., content_top + 6.)
        .radius(radius::CONTROL)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_STRONG))
        .hover(c(HOVER))
        .cursor(Cursor::Pointer)
        .rotate(slot_angle)
        .center()
        .child(
            el().size(48., 56.)
                .center()
                .child(icon("plus", 18., LESS).absolute(15., 8.))
                .child(
                    label(
                        if ref_count == 0 {
                            "参考图".into()
                        } else {
                            format!("{ref_count} 张")
                        },
                        font::DETAIL,
                        LESS,
                    )
                    .absolute(6., 32.),
                ),
        )
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            let next = if s.gen_ui.creation.popover == Some(CreatePopover::CanvasRef) {
                None
            } else {
                Some(CreatePopover::CanvasRef)
            };
            s.gen_ui.creation.popover = next;
            tx.instant();
        });
    card = card.child(ref_slot);

    let mut prompt_x = 90.;
    if cs.mode == CreateMode::Video && supports_first_last {
        let has_last = cs.last_frame.is_some();
        card = card.child(
            el().key("create-last-frame")
                .label("尾帧参考")
                .button_role()
                .size(52., 70.)
                .absolute(84., content_top + 6.)
                .radius(radius::CONTROL)
                .fill(c(if has_last { ACCENT_SOFT } else { CARD }))
                .border(space::HAIR, c(if has_last { BLUE } else { EDGE }))
                .hover(c(HOVER))
                .cursor(Cursor::Pointer)
                .center()
                .child(label(if has_last { "尾帧✓" } else { "+尾帧" }, font::DETAIL, LESS))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if s.gen_ui.creation.last_frame.is_some() {
                        s.gen_ui.creation.last_frame = None;
                    } else if let Some(first) = s.gen_ui.creation.refs.first().cloned() {
                        s.gen_ui.creation.last_frame = Some(first);
                    }
                    tx.instant();
                }),
        );
        prompt_x = 148.;
    }

    // Tweak 1: Inline `@` keycap badge next to prompt input
    let at_badge = el()
        .key("create-at-badge")
        .label("引用主体")
        .button_role()
        .size(64., 22.)
        .absolute(prompt_x, content_top + 6.)
        .radius(radius::CHIP)
        .fill(c(PAPER))
        .border(space::HAIR, c(EDGE_STRONG))
        .hover(c(HOVER))
        .cursor(Cursor::Pointer)
        .child(
            row()
                .size(64., 22.)
                .px(5.)
                .gap(3.)
                .items_center()
                .center()
                .child(icon("at", 12., BLUE))
                .child(caption("主体", font::DETAIL, font::MEDIUM, SECONDARY)),
        )
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.gen_ui.creation.popover = Some(CreatePopover::CanvasRef);
            tx.instant();
        });
    card = card.child(at_badge);

    let prompt_w = (dock_w - prompt_x - 54.).max(180.);
    let prompt_h = if expanded { 142. } else { 58. };
    card = card.child(
        text_input(&cs.prompt, TextStyle::new(font::CONTROL, font::NORMAL))
            .key("create-prompt")
            .label("创作提示词")
            .on_edit(|s: &mut Studio| &mut s.gen_ui.creation.prompt)
            .color(c(INK))
            .placeholder(
                match cs.mode {
                    CreateMode::Image => "描述画面主体、光影、构图与风格…",
                    CreateMode::Video => "描述镜头运动、场景变化与情绪节奏…",
                },
                c(PLACEHOLDER),
            )
            .caret(c(BLUE), c(SELECTION))
            .size(prompt_w, prompt_h)
            .wrap()
            .absolute(prompt_x, content_top + 32.),
    );

    // Bottom dynamic toolbar (Tweak 2 + Tweak 8: no dead buttons, no credit prices)
    let bar_y = dock_h - 48.;
    let mut bx = 16.;
    let mode_text = match cs.mode {
        CreateMode::Image => "图片生成",
        CreateMode::Video => "视频生成",
    };
    let mode_open = cs.popover == Some(CreatePopover::Mode);
    let mode_w = 106.;
    card = card.child(
        toolbar_chip(
            "create-mode-btn",
            if cs.mode == CreateMode::Video {
                "video"
            } else {
                "image"
            },
            mode_text,
            mode_w,
            mode_open,
            if mode_open { "up" } else { "drop" },
            |s| toggle_popover(s, CreatePopover::Mode),
        )
        .absolute(bx, bar_y),
    );
    bx += mode_w + 4.;

    // Tweak 2: Model button uses `"model"` cube icon (never `"settings"` gear!)
    let model_btn_w = (dock_w * 0.16).clamp(108., 128.);
    card = card.child(
        toolbar_chip(
            "create-model-btn",
            "model",
            &model_label,
            model_btn_w,
            cs.popover == Some(CreatePopover::Model),
            "drop",
            |s| toggle_popover(s, CreatePopover::Model),
        )
        .absolute(bx, bar_y),
    );
    bx += model_btn_w + 4.;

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
        112.
    } else {
        88.
    };
    card = card.child(
        toolbar_chip(
            "create-ratio-btn",
            "frame",
            &ratio_text,
            ratio_w,
            cs.popover == Some(CreatePopover::Ratio),
            "drop",
            |s| toggle_popover(s, CreatePopover::Ratio),
        )
        .absolute(bx, bar_y),
    );
    bx += ratio_w + 4.;

    if cs.mode == CreateMode::Video {
        let secs = cs.params.seconds.unwrap_or(5);
        let dur_w = 74.;
        card = card.child(
            toolbar_chip(
                "create-duration-btn",
                "clock",
                &format!("{secs}s"),
                dur_w,
                cs.popover == Some(CreatePopover::Duration),
                "drop",
                |s| toggle_popover(s, CreatePopover::Duration),
            )
            .absolute(bx, bar_y),
        );
        bx += dur_w + 4.;

        // Only render audio toggle when selected model declares `AudioControl::Toggle`!
        if supports_audio_toggle {
            let on = cs.params.generate_audio.unwrap_or(false);
            let audio_w = 66.;
            card = card.child(
                toolbar_chip(
                    "create-audio-toggle",
                    if on { "volume" } else { "mute" },
                    if on { "有声" } else { "静音" },
                    audio_w,
                    on,
                    "",
                    |s| {
                        let cur = s.gen_ui.creation.params.generate_audio.unwrap_or(false);
                        s.gen_ui.creation.params.generate_audio = Some(!cur);
                    },
                )
                .absolute(bx, bar_y),
            );
            bx += audio_w + 4.;
        }
    }

    let count_w = 78.;
    let hint_x = dock_w - 166.;
    let show_count = bx + count_w <= dock_w - 58.;
    let after_count = if show_count { bx + count_w } else { bx };
    if show_count {
        card = card.child(
            toolbar_chip(
                "create-count-btn",
                "layers",
                &format!("{} 张", cs.params.count),
                count_w,
                cs.popover == Some(CreatePopover::Count),
                "drop",
                |s| toggle_popover(s, CreatePopover::Count),
            )
            .absolute(bx, bar_y),
        );
    }

    // Honest local preview / preflight indicator (no credit prices)
    if dock_w >= 640. && after_count + 12. <= hint_x {
        card = card.child(
            label("本机预检 · 确认后外发", font::DETAIL, MUTED)
                .absolute(hint_x, bar_y + 11.),
        );
    }

    // Tweak 6: Circular ↑ send button (radius = 19. for 38x38)
    let send_btn = el()
        .key("create-send-btn")
        .label(if busy { "停止接收" } else { "预检并生成" })
        .button_role()
        .size(38., 38.)
        .absolute(dock_w - 50., bar_y - 2.)
        .radius(19.)
        .fill(c(if busy { DANGER_BG } else { ACTION.normal }))
        .hover(c(if busy { DANGER_BG } else { ACTION.hover }))
        .press(c(ACTION.pressed))
        .cursor(Cursor::Pointer)
        .center()
        .child(icon(
            if busy { "close" } else { "send" },
            18.,
            if busy { DANGER } else { ON_PRIMARY },
        ))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if busy {
                s.stop_creation_job();
            } else {
                s.begin_creation_review();
            }
            tx.instant();
        });
    card = card.child(send_btn);

    let mut wrapper = el().size(area_w, h).absolute(0., 0.).child(card);
    if let Some(pop) = cs.popover {
        wrapper = wrapper.child(popovers::popover_layer(s, pop, dx, dy, dock_w, area_w, h));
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

fn toolbar_chip(
    key: &str,
    ic: &str,
    text: &str,
    w: f32,
    active: bool,
    tail: &str,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut r = row()
        .key(key.to_owned())
        .label(text.to_owned())
        .button_role()
        .size(w, 34.)
        .px(8.)
        .gap(4.)
        .items_center()
        .radius(radius::CONTROL)
        .fill(c(if active { ACCENT_SOFT } else { CARD }))
        .border(space::HAIR, c(if active { BLUE } else { EDGE }))
        .hover(c(if active { ACCENT_ACTIVE } else { HOVER }))
        .cursor(Cursor::Pointer)
        .child(icon(ic, 14., if active { BLUE } else { SECONDARY }))
        .child(
            caption(
                text,
                font::CAPTION,
                if active { font::MEDIUM } else { font::NORMAL },
                if active { BLUE } else { INK },
            )
            .truncate()
            .max_w(w - if tail.is_empty() { 34. } else { 49. }),
        );
    if !tail.is_empty() {
        r = r.child(icon(tail, 11., LESS));
    }
    r.on_press(move |s: &mut Studio, tx: &mut Tx| {
        act(s);
        tx.instant();
    })
}

