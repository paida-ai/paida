//! Media-specific and collapsible advanced fields for the Add/Edit Model dialog.
//! Keeps `model_dialog.rs` concise while preserving video profile row editing.
use super::super::Studio;
use super::hints;
use super::state::ModelModalState;
use paida_generation::{AudioControl, ModelModality, VideoProfile};
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextEdit, Tx, col, el, row, text_input};

pub(super) const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";

pub(super) fn modal_input(
    key: String,
    edit: &TextEdit,
    caption_text: &str,
    placeholder: &str,
    w: f32,
    mono: bool,
    managed: bool,
    getter: impl Fn(&mut Studio) -> Option<&mut TextEdit> + 'static,
) -> El {
    if managed {
        return hints::readonly_field_box(
            key,
            caption_text,
            &edit.text,
            placeholder,
            w,
            32.,
            READONLY_TIP,
        );
    }
    let style = if mono {
        rune::TextStyle::new(font::BODY, font::NORMAL).mono()
    } else {
        rune::TextStyle::new(font::BODY, font::NORMAL)
    };
    let border_tone = if edit.focused { EDGE_STRONG } else { EDGE };
    col()
        .w(w)
        .shrink_by(0.)
        .gap(4.)
        .child(label(caption_text, font::CAPTION, LESS).h(16.))
        .child(
            row()
                .size(w, 32.)
                .shrink_by(0.)
                .px(11.)
                .items_center()
                .radius(radius::ELEMENT)
                .fill(c(PANEL))
                .border(space::HAIR, c(border_tone))
                .child(
                    text_input(edit, style)
                        .key(key)
                        .label(caption_text.to_owned())
                        .on_edit_opt(getter)
                        .single_line()
                        .color(c(INK))
                        .placeholder(placeholder.to_owned(), c(PLACEHOLDER))
                        .caret(c(BLUE), c(SELECTION))
                        .size((w - 22.).max(40.), 19.),
                ),
        )
}

pub(super) fn seg_btn(
    key: String,
    text_val: &'static str,
    selected: bool,
    w: f32,
    managed: bool,
    tip: &'static str,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let base = if managed {
        el().key(key.clone())
            .label(format!("{text_val}（只读）"))
            .disabled(true)
            .a11y_selected(selected)
            .size(w, 32.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(c(if selected { SELECTED } else { PANEL }))
            .border(space::HAIR, c(if selected { EDGE_STRONG } else { EDGE_SOFT }))
            .center()
            .child(
                caption(
                    text_val,
                    font::BODY,
                    if selected { font::MEDIUM } else { font::NORMAL },
                    if selected { MUTED } else { DISABLED },
                )
                .truncate(),
            )
    } else {
        el().key(key.clone())
            .label(text_val)
            .button_role()
            .a11y_selected(selected)
            .size(w, 32.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(c(if selected { SELECTED } else { PANEL }))
            .border(space::HAIR, c(if selected { EDGE_STRONG } else { EDGE }))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(
                caption(
                    text_val,
                    font::BODY,
                    if selected { font::MEDIUM } else { font::NORMAL },
                    if selected { INK } else { LESS },
                )
                .truncate(),
            )
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                act(s, tx);
                tx.instant();
            })
    };
    paida_ui::hint::<Studio>(base, &key, if managed { READONLY_TIP } else { tip })
}

fn video_profile_row(vi: usize, vp: &VideoProfile, w: f32, managed: bool) -> El {
    let ratios = if vp.aspect_ratios.is_empty() {
        "沿用默认比例".to_owned()
    } else {
        vp.aspect_ratios.join(", ")
    };
    let mut r = row()
        .key(format!("cfg-vp-row-{vi}"))
        .w(w)
        .h(28.)
        .shrink_by(0.)
        .px(10.)
        .gap(8.)
        .items_center()
        .radius(radius::ELEMENT)
        .fill(c(if managed { INPUT } else { PANEL }))
        .border(space::HAIR, c(EDGE_SOFT))
        .child(
            caption(
                format!("{}s · {} → {ratios}", vp.seconds, vp.resolution),
                font::CAPTION,
                font::NORMAL,
                if managed { MUTED } else { INK },
            )
            // Account for 20px horizontal padding, both 8px gaps around grow(1.), and 22px remove button.
            .size((w - if managed { 28. } else { 60. }).max(40.), 16.)
            .truncate(),
        )
        .child(el().grow(1.));
    if !managed {
        let del_key = format!("cfg-vp-del-{vi}");
        let del_btn = el()
            .key(del_key.clone())
            .label("移除此视频规格组合")
            .button_role()
            .size(22., 22.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(DANGER_BG))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(icon("close", 12., MUTED))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut()) {
                    m.remove_video_profile(vi);
                }
                tx.instant();
            });
        r = r.child(paida_ui::hint::<Studio>(del_btn, &del_key, "移除组合"));
    }
    r
}

fn video_profile_add_row(modal: &ModelModalState, w: f32) -> El {
    let gap = 6.;
    let btn_w = 56.;
    let fields_w = (w - btn_w - gap * 3.).max(120.);
    let sec_w = (fields_w * 0.22).floor().max(40.);
    let res_w = (fields_w * 0.30).floor().max(52.);
    let rat_w = (fields_w - sec_w - res_w).max(60.);
    row()
        .key("cfg-vp-add-row")
        .w(w)
        .shrink_by(0.)
        .gap(gap)
        .items_end()
        .child(modal_input(
            "cfg-vp-sec".into(),
            &modal.vp_seconds_edit,
            "组合秒",
            "5",
            sec_w,
            false,
            false,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.vp_seconds_edit)
            },
        ))
        .child(modal_input(
            "cfg-vp-res".into(),
            &modal.vp_resolution_edit,
            "分辨率",
            "1080p",
            res_w,
            false,
            false,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.vp_resolution_edit)
            },
        ))
        .child(modal_input(
            "cfg-vp-ratios".into(),
            &modal.vp_ratios_edit,
            "允许比例",
            "16:9, 9:16",
            rat_w,
            false,
            false,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.vp_ratios_edit)
            },
        ))
        .child(
            el().key("cfg-vp-add")
                .label("添加视频规格组合")
                .button_role()
                .size(btn_w, 32.)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(CARD))
                .border(space::HAIR, c(EDGE))
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption("添加", font::CAPTION, font::MEDIUM, INK))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut())
                        && let Err(err) = m.add_video_profile()
                    {
                        m.error = Some(err);
                    }
                    tx.instant();
                }),
        )
}

pub(super) fn render_advanced_section(modal: &ModelModalState, w: f32, managed: bool) -> El {
    let toggle_icon = if modal.show_advanced { "drop" } else { "right" };
    let toggle = row()
        .key("cfg-model-adv-toggle")
        .label("高级配置")
        .button_role()
        .a11y_selected(modal.show_advanced)
        .w(w)
        .h(32.)
        .shrink_by(0.)
        .px(8.)
        .gap(6.)
        .items_center()
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .child(icon(toggle_icon, 13., LESS))
        .child(caption("高级配置", font::BODY, font::MEDIUM, LESS))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut()) {
                m.show_advanced = !m.show_advanced;
            }
            tx.instant();
        });

    let mut section = col().w(w).shrink_by(0.).gap(4.).child(toggle);
    if !modal.show_advanced {
        return section;
    }

    let mut body = col()
        .key("cfg-model-adv-body")
        .w(w)
        .shrink_by(0.)
        .gap(10.)
        .pt(4.)
        .child(modal_input(
            "cfg-model-ratios".into(),
            &modal.aspect_ratios_edit,
            "画幅比例（逗号分隔）",
            "如 16:9, 9:16, 1:1",
            w,
            false,
            managed,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.aspect_ratios_edit)
            },
        ))
        .child(modal_input(
            "cfg-model-resolutions".into(),
            &modal.resolutions_edit,
            "清晰度（逗号分隔）",
            "如 720p, 1080p",
            w,
            false,
            managed,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.resolutions_edit)
            },
        ))
        .child(modal_input(
            "cfg-model-max-images".into(),
            &modal.max_images_edit,
            "最多参考图张数",
            "如 4",
            w,
            false,
            managed,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.max_images_edit)
            },
        ));

    if modal.modality == ModelModality::Video {
        let half = ((w - 12.) * 0.5).max(80.);
        body = body.child(
            row()
                .w(w)
                .shrink_by(0.)
                .gap(12.)
                .child(modal_input(
                    "cfg-model-durations".into(),
                    &modal.durations_edit,
                    "时长秒数（逗号分隔）",
                    "如 5, 10",
                    half,
                    false,
                    managed,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .and_then(|e| e.model_modal.as_mut())
                            .map(|m| &mut m.durations_edit)
                    },
                ))
                .child(modal_input(
                    "cfg-model-max-videos".into(),
                    &modal.max_videos_edit,
                    "最多参考视频数",
                    "如 1",
                    half,
                    false,
                    managed,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .and_then(|e| e.model_modal.as_mut())
                            .map(|m| &mut m.max_videos_edit)
                    },
                )),
        );

        let seg_w = ((w - 24.) / 4.).max(52.);
        let mut audio_row = row().w(w).shrink_by(0.).gap(8.);
        for (ai, (ctrl, name)) in [
            (AudioControl::Toggle, "可切换音频"),
            (AudioControl::AlwaysOn, "始终带音频"),
            (AudioControl::Unsupported, "不支持音频"),
            (AudioControl::Unknown, "未知"),
        ]
        .into_iter()
        .enumerate()
        {
            audio_row = audio_row.child(seg_btn(
                format!("cfg-model-audio-{ai}"),
                name,
                modal.audio_control == ctrl,
                seg_w,
                managed,
                "视频原生音轨支持方式",
                move |s, _| {
                    if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut()) {
                        m.audio_control = ctrl;
                    }
                },
            ));
        }
        body = body.child(
            col()
                .w(w)
                .shrink_by(0.)
                .gap(4.)
                .child(label("音频选项", font::CAPTION, LESS).h(16.))
                .child(audio_row),
        );

        if !modal.video_profiles.is_empty() || !managed {
            let mut vp_sec = col()
                .w(w)
                .shrink_by(0.)
                .gap(6.)
                .child(label("视频规格组合", font::CAPTION, LESS).h(16.));
            for (vi, vp) in modal.video_profiles.iter().enumerate() {
                vp_sec = vp_sec.child(video_profile_row(vi, vp, w, managed));
            }
            if !managed {
                vp_sec = vp_sec.child(video_profile_add_row(modal, w));
            }
            body = body.child(vp_sec);
        }
    }

    section = section.child(body);
    section
}
