//! Popovers for standalone Creation dock: mode, searchable 2-row models,
//! 3-section ratio/res/WxH, horizontal count bar, duration, and canvas refs.
//! Uses neutral `SLOT`/`LAYER` fills and reserves `ACCENT_SOFT`+`BLUE` for active states.
use super::super::media_options::MediaConstraints;
use super::super::{CreateMode, discovery, widgets};
use super::{CreatePopover, VideoMode, input::Anchors, references, resolve_selection, shot_ui};
use crate::studio::Studio;
use paida_feature_connect::{PickerModality, PickerState};
use paida_generation::Driver;
use paida_ui::{appearance::Elevation, controls, glyph::icon, paint::*, tokens::*};
use rune::{El, TextStyle, Tx, el, row, text_input};

const RATIOS: &[(&str, f32, f32)] = &[
    ("智能", 14., 14.),
    ("1:1", 14., 14.),
    ("3:4", 11., 14.),
    ("16:9", 16., 9.),
    ("4:3", 15., 11.),
    ("9:16", 9., 16.),
    ("2:3", 10., 15.),
    ("3:2", 15., 10.),
    ("21:9", 18., 8.),
];

fn soft_chip(
    key: &str,
    name: &str,
    w: f32,
    h: f32,
    active: bool,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    controls::action(key, name, w, h, move |s: &mut Studio, _| act(s))
        .radius(radius::ELEMENT)
        .fill(c(if active { ACCENT_SOFT } else { SLOT }))
        .hover_fill(c(if active { ACCENT_ACTIVE } else { ROW.hover }))
        .center()
        .child(
            caption(
                name,
                font::CAPTION,
                if active { font::MEDIUM } else { font::NORMAL },
                if active { BLUE } else { LESS },
            )
            .truncate(),
        )
}

fn soft_row(
    key: &str,
    name: &str,
    w: f32,
    h: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    controls::action(key, name, w, h, act)
        .radius(radius::ELEMENT)
        .fill(c(LAYER))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .center()
        .child(label(name, font::BODY, INK).truncate())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn popover_layer(
    s: &Studio,
    pop: CreatePopover,
    dx: f32,
    dy: f32,
    dock_w: f32,
    win_w: f32,
    win_h: f32,
    anchors: Anchors,
) -> El {
    let cs = &s.gen_ui.creation;
    let backdrop =
        el().size(win_w, win_h)
            .absolute(0., 0.)
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.gen_ui.creation.popover = None;
                tx.instant();
            });
    let clamp_x = |raw: f32, pw: f32| raw.clamp(12., (win_w - pw - 12.).max(12.));
    let panel = match pop {
        CreatePopover::Mode => {
            let pw = 164.;
            let mut p = pop_box(
                "create-popover-mode",
                clamp_x(dx + anchors.mode, pw),
                (dy - 94.).max(12.),
                pw,
                86.,
            );
            for (i, (m, name, ic)) in [
                (CreateMode::Image, "图片生成", "image"),
                (CreateMode::Video, "视频生成", "video"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = cs.mode == m;
                p = p.child(
                    controls::action(
                        format!("create-pick-mode-{i}"),
                        name,
                        148.,
                        34.,
                        move |s: &mut Studio, _| s.open_creation(m),
                    )
                    .radius(radius::ELEMENT)
                    .fill(c(if active { ACCENT_SOFT } else { MENU }))
                    .hover_fill(c(SUBMENU.hover))
                    .child(
                        row()
                            .size(148., 34.)
                            .px(10.)
                            .gap(8.)
                            .items_center()
                            .child(icon(ic, 15., if active { BLUE } else { INK }))
                            .child(label(name, font::BODY, if active { BLUE } else { INK })),
                    )
                    .absolute(8., 8. + i as f32 * 36.),
                );
            }
            p
        }
        CreatePopover::Model => {
            let pw = 340_f32.min(dock_w);
            let max_h = 320_f32.min(dy - 24.).max(140.);
            let picker_mod = match cs.mode {
                CreateMode::Image => PickerModality::Image,
                CreateMode::Video => PickerModality::Video,
            };
            let current = resolve_selection(s).map(|(pr, m)| (pr.id.clone(), m.id));
            let projected = discovery::project_providers(&s.session.services);
            let mut picker_state = PickerState::default();
            picker_state.set_query(cs.model_search.text.clone());
            let groups = picker_state.groups_for_modality(&projected, picker_mod);
            let count: usize = groups.iter().map(|g| g.models.len()).sum();
            let content_h = if count == 0 {
                142.
            } else {
                let rows_h: f32 = groups
                    .iter()
                    .map(|g| 20. + g.models.len() as f32 * 50. + 4.)
                    .sum();
                50. + rows_h + 48.
            };
            let ph = content_h.clamp(140., max_h);
            let mut p = pop_box(
                "create-popover-model",
                clamp_x(dx + anchors.model, pw),
                (dy - ph - 8.).max(12.),
                pw,
                ph,
            );
            p = p.child(
                row()
                    .size(pw - 20., 32.)
                    .absolute(10., 10.)
                    .px(10.)
                    .gap(6.)
                    .items_center()
                    .radius(radius::ELEMENT)
                    .fill(c(INPUT))
                    .border(
                        space::HAIR,
                        c(if cs.model_search.focused {
                            FIELD.focus
                        } else {
                            EDGE_SOFT
                        }),
                    )
                    .child(icon("search", 14., MUTED))
                    .child(
                        text_input(&cs.model_search, TextStyle::new(font::BODY, font::NORMAL))
                            .key("model-search")
                            .label("搜索模型")
                            .on_edit(|s: &mut Studio| &mut s.gen_ui.creation.model_search)
                            .single_line()
                            .color(c(INK))
                            .placeholder("搜索模型或供应商…", c(PLACEHOLDER))
                            .caret(c(BLUE), c(SELECTION))
                            .size((pw - 56.).max(40.), 16.),
                    ),
            );
            let mut list = rune::col()
                .size(pw, (ph - 93.).max(40.))
                .absolute(0., 50.)
                .gap(4.)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .clip_rounded(0.);
            let mut idx = 0usize;
            for group in groups {
                let profile = group.provider;
                list = list.child(
                    el().size(pw, 16.)
                        .shrink_by(0.)
                        .child(label(&profile.name, font::DETAIL, LESS).absolute(14., 0.)),
                );
                for model in group.models {
                    let sid = profile.id.clone();
                    let mid = model.id.clone();
                    let active = current
                        .as_ref()
                        .is_some_and(|(s_id, m_id)| s_id == &sid && m_id == &model.id);
                    let mut item = controls::action(
                        format!("create-model-opt-{idx}"),
                        model.display_name().to_owned(),
                        pw - 20.,
                        46.,
                        move |s: &mut Studio, _| {
                            s.select_creation_model(sid.clone(), mid.clone());
                        },
                    )
                    .radius(radius::ELEMENT)
                    .fill(c(if active { ACCENT_SOFT } else { MENU }))
                    .hover_fill(c(if active { ACCENT_ACTIVE } else { ROW.hover }))
                    .child(
                        el().size(28., 28.)
                            .absolute(8., 9.)
                            .radius(radius::SMALL)
                            .fill(c(if active { SLOT } else { LAYER }))
                            .center()
                            .child(icon("model", 15., if active { BLUE } else { LESS })),
                    )
                    .child(
                        caption(
                            model.display_name(),
                            font::BODY,
                            font::MEDIUM,
                            if active { BLUE } else { INK },
                        )
                        .size(pw - 96., 18.)
                        .absolute(44., 5.)
                        .truncate(),
                    );
                    let mut cx = 44.;
                    for tag in model.tags.iter().take(3) {
                        let tw = tag
                            .chars()
                            .fold(12.0_f32, |a, ch| a + if ch.is_ascii() { 6.2 } else { 10.6 })
                            .max(28.);
                        if cx + tw < pw - 50. {
                            item =
                                item.child(widgets::muted_tag(tag, LESS, SLOT).absolute(cx, 24.));
                            cx += tw + 4.;
                        }
                    }
                    if cx == 44. {
                        item = item.child(
                            label(&profile.driver_label, font::DETAIL, LESS).absolute(44., 25.),
                        );
                    }
                    if active {
                        item = item.child(icon("check", 15., BLUE).absolute(pw - 44., 15.));
                    }
                    list = list.child(
                        el().size(pw, 46.)
                            .shrink_by(0.)
                            .child(item.absolute(10., 0.)),
                    );
                    idx += 1;
                }
            }
            if count == 0 {
                p = p
                    .child(label("没有匹配的可用模型", font::BODY, LESS).absolute(14., 64.))
                    .child(
                        soft_row(
                            "create-open-providers",
                            "前往配置供应商",
                            pw - 24.,
                            32.,
                            |s, _| {
                                s.gen_ui.creation.popover = None;
                                s.open_settings(super::super::SettingsSection::MediaModels);
                            },
                        )
                        .absolute(12., 94.),
                    );
            } else {
                p = p.child(list).child(
                    soft_row(
                        "create-model-settings",
                        "设置媒体模型",
                        pw - 20.,
                        32.,
                        |s, _| {
                            s.open_creation_model_settings();
                        },
                    )
                    .absolute(10., ph - 40.),
                );
            }
            p
        }
        CreatePopover::Ratio => {
            let pw = 408_f32.min(dock_w);
            let mut p = pop_box(
                "create-popover-ratio",
                clamp_x(dx + anchors.ratio, pw),
                (dy - 214.).max(12.),
                pw,
                206.,
            );
            let selected_pair = resolve_selection(s);
            let constraints = selected_pair.as_ref().map(|(prof, m)| {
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
            let (allowed_ratios, ratios_constrained) = constraints
                .as_ref()
                .map(|c| c.legal_ratios(cs.params.seconds, cs.params.resolution.as_deref()))
                .unwrap_or_default();
            let shown_ratios: Vec<(&str, f32, f32)> = RATIOS
                .iter()
                .copied()
                .filter(|(ratio_name, _, _)| {
                    *ratio_name == "智能"
                        || !ratios_constrained
                        || allowed_ratios.iter().any(|r| r == ratio_name)
                })
                .collect();
            p = p.child(label("画面比例", font::DETAIL, LESS).absolute(14., 10.));
            let cell_w = (pw - 28.) / shown_ratios.len().max(1) as f32;
            for (i, (ratio_name, rw, rh)) in shown_ratios.iter().enumerate() {
                let active = (*ratio_name == "智能" && cs.params.aspect_ratio.is_none())
                    || cs.params.aspect_ratio.as_deref() == Some(*ratio_name);
                let next_ratio = (*ratio_name != "智能").then(|| (*ratio_name).to_owned());
                let btn = controls::action(
                    format!("create-ratio-{i}"),
                    (*ratio_name).to_owned(),
                    cell_w - 2.,
                    48.,
                    move |s: &mut Studio, _| {
                        s.apply_creation_ratio(next_ratio.clone());
                    },
                )
                .radius(radius::SMALL)
                .fill(c(if active { ACCENT_SOFT } else { SLOT }))
                .hover_fill(c(if active { ACCENT_ACTIVE } else { ROW.hover }))
                .child(
                    el().size(*rw, *rh)
                        .absolute((cell_w - 2. - rw) * 0.5, (24. - rh) * 0.5 + 4.)
                        .radius(2.)
                        .border(1.2, c(if active { BLUE } else { SECONDARY })),
                )
                .child(
                    center(
                        *ratio_name,
                        font::DETAIL,
                        if active { BLUE } else { SECONDARY },
                        cell_w - 2.,
                        18.,
                    )
                    .absolute(0., 28.),
                );
                p = p.child(btn.absolute(14. + i as f32 * cell_w, 28.));
            }
            p = p.child(label("清晰度档位", font::DETAIL, LESS).absolute(14., 86.));
            let res_opts: Vec<String> = constraints
                .as_ref()
                .map(|c| c.legal_resolutions(cs.params.seconds))
                .unwrap_or_default();
            let seg_n = res_opts.len() + 1;
            let sw = (pw - 28.) / seg_n as f32;
            for (i, res_name) in res_opts
                .into_iter()
                .chain(std::iter::once("自定义".into()))
                .enumerate()
            {
                let active = cs.params.resolution.as_deref() == Some(res_name.as_str())
                    || (res_name == "自定义" && cs.params.resolution.is_none());
                let next_res = (res_name != "自定义").then(|| res_name.clone());
                p = p.child(
                    soft_chip(
                        &format!("create-res-{i}"),
                        &res_name,
                        sw - 4.,
                        28.,
                        active,
                        move |s| {
                            s.apply_creation_resolution(next_res.clone());
                        },
                    )
                    .absolute(14. + i as f32 * sw, 104.),
                );
            }
            p = p
                .child(label("自定义尺寸（像素）", font::DETAIL, LESS).absolute(14., 142.))
                .child(label("W", font::CAPTION, LESS).absolute(14., 168.))
                .child(dim_box("create-dim-w", &cs.custom_w, 32., 160., 96., |s| {
                    &mut s.gen_ui.creation.custom_w
                }))
                .child(
                    controls::tool(
                        "create-dim-lock",
                        if cs.lock_aspect { "lock" } else { "unlock" },
                        if cs.lock_aspect {
                            "已锁定宽高比"
                        } else {
                            "未锁定宽高比"
                        },
                        metrics::HIT,
                        metrics::HIT,
                        if cs.lock_aspect {
                            controls::Style::Selected
                        } else {
                            controls::Style::Plain
                        },
                        |s: &mut Studio, _| {
                            s.gen_ui.creation.lock_aspect = !s.gen_ui.creation.lock_aspect;
                        },
                    )
                    .absolute(136., 160.),
                )
                .child(label("H", font::CAPTION, LESS).absolute(176., 168.))
                .child(dim_box(
                    "create-dim-h",
                    &cs.custom_h,
                    194.,
                    160.,
                    96.,
                    |s| &mut s.gen_ui.creation.custom_h,
                ))
                .child(label("PX", font::CAPTION, LESS).absolute(298., 168.))
                .child(
                    soft_chip("create-dim-apply", "应用", 64., 30., false, |s| {
                        s.gen_ui.creation.sync_custom_dims();
                        s.gen_ui.creation.invalidate_quote();
                        s.gen_ui.creation.popover = None;
                        s.refresh_creation_quote();
                    })
                    .absolute(pw - 78., 161.),
                );
            p
        }
        CreatePopover::Count => {
            let pw = 312.;
            let mut p = pop_box(
                "create-popover-count",
                clamp_x(dx + anchors.count - 40., pw),
                (dy - 56.).max(12.),
                pw,
                48.,
            );
            let bw = (pw - 16.) / 8.;
            for n in 1..=8u32 {
                let active = cs.params.count == n;
                p = p.child(
                    soft_chip(
                        &format!("create-count-{n}"),
                        &n.to_string(),
                        bw - 3.,
                        32.,
                        active,
                        move |s| {
                            s.gen_ui.creation.params.count = n;
                            s.gen_ui.creation.popover = None;
                        },
                    )
                    .absolute(8. + (n - 1) as f32 * bw, 8.),
                );
            }
            p
        }
        CreatePopover::Duration => {
            let selected_pair = resolve_selection(s);
            let durs: Vec<u32> = selected_pair
                .as_ref()
                .map(|(prof, m)| {
                    let cap = if m.capabilities.contains(&cs.active_capability()) {
                        cs.active_capability()
                    } else {
                        m.capabilities
                            .first()
                            .copied()
                            .unwrap_or_else(|| cs.active_capability())
                    };
                    let dyn_lim = cs.dynamic_cache.get(prof, &m.id, cap);
                    let constraints = MediaConstraints::build(prof, m, cap, dyn_lim);
                    let legal = constraints.legal_durations();
                    if !legal.is_empty() {
                        legal
                    } else if prof.driver != Driver::Plugin {
                        vec![4, 5, 8, 10]
                    } else {
                        vec![]
                    }
                })
                .unwrap_or_else(|| vec![4, 5, 8, 10]);
            let pw = (durs.len().max(1) as f32 * 56. + 16.).clamp(140., 360.);
            let mut p = pop_box(
                "create-popover-duration",
                clamp_x(dx + anchors.duration, pw),
                (dy - 56.).max(12.),
                pw,
                48.,
            );
            let bw = (pw - 16.) / durs.len().max(1) as f32;
            for (i, secs) in durs.into_iter().enumerate() {
                p = p.child(
                    soft_chip(
                        &format!("create-dur-{secs}"),
                        &format!("{secs}s"),
                        bw - 4.,
                        32.,
                        cs.params.seconds == Some(secs),
                        move |s| {
                            s.apply_creation_duration(secs);
                        },
                    )
                    .absolute(8. + i as f32 * bw, 8.),
                );
            }
            p
        }
        CreatePopover::CanvasRef
        | CreatePopover::First
        | CreatePopover::Last
        | CreatePopover::Mentions => {
            let pw = 350_f32.min(dock_w);
            let ph = 310_f32.min((dy - 22.).max(155.));
            let role = if cs.keyframes() && pop == CreatePopover::CanvasRef {
                CreatePopover::First
            } else {
                pop
            };
            pop_box(
                "create-popover-refs",
                clamp_x(dx + anchors.refs, pw),
                (dy - ph - 8.).max(12.),
                pw,
                ph,
            )
            .child(references::picker(s, role, pw - 24., ph - 22.).absolute(12., 10.))
        }
        CreatePopover::VideoMode => {
            let pw = 255.;
            let ph = 132.;
            let mut panel = pop_box(
                "create-popover-video-mode",
                clamp_x(dx + anchors.video_mode, pw),
                (dy - ph - 8.).max(12.),
                pw,
                ph,
            );
            let selected = resolve_selection(s);
            for (i, mode) in VideoMode::ALL.into_iter().enumerate() {
                let enabled = cs.has_draft(mode)
                    || selected
                        .as_ref()
                        .is_some_and(|(p, m)| shot_ui::mode_available(p, &m.id, mode));
                let text = if cs.has_draft(mode) {
                    format!("{} · 恢复草稿", mode.label())
                } else if enabled {
                    mode.label().to_owned()
                } else {
                    format!("{} · 当前模型不支持", mode.label())
                };
                let key = if mode == VideoMode::Reference {
                    "create-mode-reference"
                } else {
                    "create-mode-frames"
                };
                panel = panel.child(
                    soft_chip(key, &text, pw - 20., 32., cs.video_mode == mode, move |s| {
                        s.choose_video_mode(mode)
                    })
                    .disabled(!enabled)
                    .absolute(10., 10. + i as f32 * 39.),
                );
            }
            panel.child(
                soft_row(
                    "create-config-mode",
                    "设置当前模型",
                    pw - 20.,
                    32.,
                    |s, _| {
                        s.open_creation_model_settings();
                    },
                )
                .absolute(10., 88.),
            )
        }
        CreatePopover::Parameters => {
            let pw = 346_f32.min(dock_w);
            let ph = 408_f32.min((dy - 24.).max(164.));
            let panel = pop_box(
                "create-popover-parameters",
                clamp_x(dx + anchors.ratio, pw),
                (dy - ph - 8.).max(12.),
                pw,
                ph,
            );
            if let Some((p, m)) = resolve_selection(s) {
                let values = cs.values();
                let is_video = cs.mode == CreateMode::Video;
                let ctx = shot_ui::ContinuityContext::standalone(
                    is_video,
                    cs.keyframes() && !cs.refs.is_empty(),
                    cs.reference_count(super::RefKind::Video) > 0,
                );
                let content = shot_ui::panel_with_continuity(
                    p,
                    &m.id,
                    cs.branch(p, &m.id),
                    cs.counts(),
                    values,
                    pw - 24.,
                    ph - 24.,
                    true,
                    Some(ctx),
                    |s, v| s.set_creation_values(v),
                );
                panel.child(content.absolute(12., 12.))
            } else {
                panel.child(
                    soft_row(
                        "create-model-setup",
                        "模型不可用 · 去配置",
                        pw - 24.,
                        metrics::ROW,
                        |s, _| {
                            s.open_creation_model_settings();
                        },
                    )
                    .absolute(12., 12.),
                )
            }
        }
    };
    backdrop.child(panel)
}

fn pop_box(key: &str, x: f32, y: f32, w: f32, h: f32) -> El {
    el().key(key.to_owned())
        .size(w, h)
        .absolute(x, y)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
}

fn dim_box(
    key: &'static str,
    val: &rune::TextEdit,
    x: f32,
    y: f32,
    w: f32,
    get: fn(&mut Studio) -> &mut rune::TextEdit,
) -> El {
    row()
        .size(w, 32.)
        .absolute(x, y)
        .px(8.)
        .items_center()
        .radius(radius::SMALL)
        .fill(c(INPUT))
        .border(
            space::HAIR,
            c(if val.focused { FIELD.focus } else { EDGE_SOFT }),
        )
        .child(
            text_input(val, TextStyle::new(font::CAPTION, font::NORMAL))
                .key(key)
                .label(key)
                .on_edit(get)
                .single_line()
                .color(c(INK))
                .caret(c(BLUE), c(SELECTION))
                .size((w - 16.).max(20.), 17.),
        )
}
