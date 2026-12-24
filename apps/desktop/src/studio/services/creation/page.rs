//! Main layout for the standalone Image/Video generation page.
//! 1:1 restoration of the 05 prototype with real `paida-generation` preflight and handoff.
use super::super::media_options::format_quote_for_count;
use super::super::{CreateMode, SettingsSection, widgets};
use super::{CreatePopover, HistoryEntry, HistoryStatus, history, input, resolve_selection};
use crate::studio::Studio;
use paida_generation::ErrorKind;
use paida_ui::{appearance::Elevation, controls, glyph::icon, paint::*, tokens::*};
use rune::{El, SurfaceFit, el, row};

const STILLS: [(&str, &str); 6] = [
    (
        "质感人像摄影",
        "用一束侧光照亮人物轮廓，保留衣服的纹理和皮肤的质感。",
    ),
    (
        "手绘夏日场景",
        "海边灯塔和蜿蜒的公路，午后的云投下大片阴影，手绘水彩。",
    ),
    (
        "超现实构图",
        "在如镜的湖面立起一道发光的门，用很小的人影表现空间尺度。",
    ),
    (
        "电影人物定妆",
        "深夜电车上的短发乘客，玻璃上映出沿街的暖色霓虹。",
    ),
    (
        "晨雾与水面",
        "清晨河岸被薄雾笼罩，高处远眺，低饱和的青蓝色调。",
    ),
    (
        "太空美术设定",
        "环形舷窗外是橙红色行星，宇航员望向远方，硬朗的逆光。",
    ),
];

const MOVIES: [(&str, &str); 6] = [
    (
        "镜头缓慢前推",
        "从车窗外缓慢推近。车厢里的人物转头，暖光掠过脸颊。",
    ),
    (
        "表演细节",
        "镜头保持平稳，人物短暂垂下眼睛，犹豫片刻又抬头。",
    ),
    ("城市雨夜", "沿着电车轨道向前移动，霓虹倒影随雨水慢慢散开。"),
    (
        "街头跟拍",
        "电车驶过潮湿的街道，镜头从街角跟随车厢向前移动。",
    ),
    (
        "光影变化",
        "窗外的招牌一闪而过，空车厢的椅背被暖光依次照亮。",
    ),
    (
        "环境空镜",
        "缓慢横摇经过候车站台，把远处的电车留在画面中心。",
    ),
];

pub(super) fn render(s: &Studio, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let top_bar = metrics::TITLE_BAR;
    let fade = s.shell.history_rail.read(s.shell.history_collapsed);
    let wide = if w < 1072. { 212. } else { metrics::HOME_RAIL };
    let rail_w = wide - (wide - 64.) * fade;
    let room = (w - rail_w).max(400.);
    let cw = (room - 50.).min(800.);
    let x = rail_w + (room - cw) * 0.5;
    let usable_h = (h - top_bar).max(200.);
    let dock_h = if cs.expanded_input {
        (usable_h * 0.50).clamp(240., 360.)
    } else if usable_h < 654. {
        132.
    } else {
        158.
    };
    let dock_y = h - dock_h - if usable_h < 670. { 14. } else { 24. };
    let area_h = (dock_y - top_bar).max(120.);

    let mut page = el()
        .key("creation-page")
        .size(w, h)
        .fill(c(CANVAS))
        .clip_rounded(0.)
        .child(history::render(s, rail_w, h, top_bar));

    let selected_job = cs
        .active_job
        .as_ref()
        .filter(|j| cs.selected_history == Some(j.id));
    let selected_entry = cs
        .selected_history
        .and_then(|id| cs.history.iter().find(|e| e.id == id));

    let stage = if let Some(job) = selected_job {
        active_job_stage(job, cw, area_h)
    } else if let Some(entry) = selected_entry {
        results(s, entry, cw, area_h)
    } else {
        examples(s, cs.mode == CreateMode::Video, cw, area_h)
    };

    let viewport = el()
        .key("creation-viewport")
        .size(room, area_h)
        .absolute(rail_w, top_bar)
        .clip_rounded(0.)
        .child(stage.absolute(x - rail_w, 0.));
    page = page.child(viewport);

    // Top-right utility buttons matching 05 day-gimg.png (no top-left mode pill bar).
    page = page
        .child(
            controls::tool(
                "create-lib-ref",
                "folder",
                "引用画布或本机素材",
                38.,
                metrics::ROW,
                controls::Style::Plain,
                |s: &mut Studio, _| {
                    let next = if s.gen_ui.creation.popover == Some(CreatePopover::CanvasRef) {
                        None
                    } else {
                        Some(CreatePopover::CanvasRef)
                    };
                    s.gen_ui.creation.popover = next;
                },
            )
            .fill(c(PANEL))
            .border(space::HAIR, c(EDGE))
            .hover_fill(c(ROW.hover))
            .absolute(w - 108., top_bar + 18.),
        )
        .child(
            controls::tool(
                "create-settings-btn",
                "settings",
                "模型设置",
                38.,
                metrics::ROW,
                controls::Style::Plain,
                |s: &mut Studio, _| s.open_settings(SettingsSection::MediaModels),
            )
            .fill(c(PANEL))
            .border(space::HAIR, c(EDGE))
            .hover_fill(c(ROW.hover))
            .absolute(w - 62., top_bar + 18.),
        );

    // Subtle floating pill toast matching 05 day-gvidDone.png.
    let toast = if let Some(err) = &cs.error {
        let (fg, bg) = if cs.error_kind == Some(ErrorKind::Rejected) {
            (WARNING, WARNING_BG)
        } else {
            (DANGER, DANGER_BG)
        };
        Some((err.as_str(), fg, bg, true))
    } else {
        cs.handoff_note
            .as_deref()
            .map(|note| (note, INK, PANEL, false))
    };
    if let Some((msg, fg, bg, is_err)) = toast {
        let max_tw = (room - 260.).clamp(180., 380.);
        let tw = (msg.chars().count() as f32 * 13.5 + 56.).clamp(160., max_tw);
        let tx = rail_w + (room - tw) * 0.5;
        let pill = row()
            .key("create-toast")
            .size(tw, metrics::ROW)
            .absolute(tx, top_bar + 18.)
            .radius(18.)
            .fill(c(bg))
            .border(space::HAIR, c(EDGE))
            .elevation(BUTTON_SHADOW)
            .px(14.)
            .gap(6.)
            .items_center()
            .child(
                label(msg, font::CAPTION, fg)
                    .single_line()
                    .max_w((tw - 48.).max(60.))
                    .truncate_fade(),
            )
            .child(
                controls::tool(
                    "create-toast-close",
                    "close",
                    "关闭提示",
                    20.,
                    20.,
                    controls::Style::Plain,
                    move |s: &mut Studio, _| {
                        if is_err {
                            s.gen_ui.creation.error = None;
                            s.gen_ui.creation.error_kind = None;
                        } else {
                            s.gen_ui.creation.handoff_note = None;
                        }
                    },
                )
                .absolute(tw - 26., 8.),
            );
        page = page.child(pill);
    }

    page = page.child(input::dock(s, x, dock_y, cw, dock_h, w, h));

    if cs.confirm_open {
        page = page.child(confirm_modal(s, w, h));
    }
    page
}

fn examples(s: &Studio, video: bool, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let mut body = box_at(0., 0., w, h).clip_rounded(0.);
    if h < 258. {
        return body
            .child(center("你好，想创作什么？", font::TITLE, INK, w, 39.).absolute(0., h * 0.44));
    }
    let data = if video { MOVIES } else { STILLS };
    let gap = space::XS;
    let cw = (w - gap * 2.) / 3.;
    let text_h = if h < 405. { 57. } else { 68. };
    let img_h = (cw * 0.723).min((h - 151. - text_h).max(82.));
    let pad = if h < 406. { 13. } else { 38. };
    let title_h = if h < 406. { 31. } else { 39. };
    let full = img_h + text_h;
    let top = ((h - full - pad - title_h) * 0.47).max(60.);
    let start_y = top + title_h + pad;

    body = body.child(box_at(0., top, w, title_h).center().child(caption(
        "你好，想创作什么？",
        if h < 406. { 20. } else { font::PAGE },
        font::MEDIUM,
        INK,
    )));

    for i in 0..3 {
        let j = (cs.guide_offset + i) % data.len();
        let (name, prompt) = data[j];
        let tint = artwork::PLATES[if video { 3 + j % 3 } else { j }];
        let mut picture = paida_ui::scenes::inspiration(video, j, cw, img_h);
        if video {
            picture = picture.child(
                rect(12., 10., 30., 30., 15., MEDIA)
                    .fill(c(MEDIA).alpha(0.51))
                    .center()
                    .child(icon("play", 16., ON_MEDIA)),
            );
        }
        let try_btn = controls::action(
            format!("idea-try-{i}"),
            "试一试",
            54.,
            28.,
            move |s: &mut Studio, _| {
                s.gen_ui.creation.prompt = rune::TextEdit::new(prompt);
            },
        )
        .radius(radius::ELEMENT)
        .fill(c(MEDIA).alpha(0.1))
        .hover_fill(c(MEDIA).alpha(0.27))
        .border(1., c(ON_MEDIA).alpha(0.63))
        .center()
        .child(label("试一试", font::CAPTION, ON_MEDIA));

        let desc = label(
            prompt,
            if cw < 202. {
                font::MICRO
            } else {
                font::CAPTION
            },
            LESS,
        )
        .w((cw - 22.).max(40.))
        .wrap()
        .absolute(11., img_h + 10.);

        let card = controls::action(
            format!("create-guide-{i}"),
            name,
            cw,
            full,
            move |s: &mut Studio, _| {
                s.gen_ui.creation.prompt = rune::TextEdit::new(prompt);
            },
        )
        .radius(radius::MENU)
        .fill(c(PANEL))
        .clip_rounded(radius::MENU)
        .hover_scale(if s.shell.reduce_motion() { 1. } else { 1.012 })
        .child(picture)
        .child(box_at(0., img_h * 0.51, cw, img_h * 0.49).linear_gradient(
            std::f32::consts::PI,
            [
                (0., c(tint).alpha(0.)),
                (0.62, c(tint).alpha(0.9)),
                (1., c(tint)),
            ],
        ))
        .child(
            caption(
                name,
                if cw < 206. {
                    font::CAPTION
                } else {
                    font::CONTROL
                },
                font::BOLD,
                ON_MEDIA,
            )
            .single_line()
            .max_w((cw - 85.).max(40.))
            .truncate_fade()
            .absolute(12., img_h - 37.),
        )
        .child(try_btn.absolute(cw - 66., img_h - 42.))
        .child(desc);
        body = body.child(card.absolute(i as f32 * (cw + gap), start_y));
    }

    let py = start_y + full + 11.;
    if py + 26. < h {
        for (i, (key, ic, tip, delta)) in [
            ("guide-prev", "left", "上一组", 5usize),
            ("guide-next", "right", "下一组", 1usize),
        ]
        .into_iter()
        .enumerate()
        {
            body = body.child(
                controls::tool(
                    key,
                    ic,
                    tip,
                    27.,
                    26.,
                    controls::Style::Plain,
                    move |s: &mut Studio, _| {
                        s.gen_ui.creation.guide_offset =
                            (s.gen_ui.creation.guide_offset + delta) % 6;
                    },
                )
                .absolute(w * 0.5 - 44. + 61. * i as f32, py),
            );
        }
        for i in 0..2 {
            body = body.child(rect(
                w * 0.5 - 8. + 10. * i as f32,
                py + 11.,
                5.,
                5.,
                2.5,
                if cs.guide_offset / 3 == i {
                    LESS
                } else {
                    EDGE_STRONG
                },
            ));
        }
    }
    body
}

fn active_job_stage(job: &super::ActiveJob, w: f32, h: f32) -> El {
    let mut body = box_at(0., 0., w, h).clip_rounded(0.);
    if h < 240. {
        return body.child(
            center("正在生成，收起输入区可查看进度", font::BODY, LESS, w, 34.)
                .absolute(0., h * 0.45),
        );
    }
    let stage_h = ((h - 210.) * 0.96).clamp(112., 410.).min(w * 0.5625);
    let stage_w = (stage_h * 16. / 9.).min(w);
    let top = ((h - stage_h - 110.) * 0.5).max(58.);
    let sx = (w - stage_w) * 0.5;
    let prog = job.percent.map(|p| format!(" {p}%")).unwrap_or_default();
    let meta = format!(
        "{}  ·  {}  ·  {}",
        job.model_id,
        job.params.aspect_ratio.as_deref().unwrap_or("默认"),
        if job.mode == CreateMode::Video {
            format!("{}s", job.params.seconds.unwrap_or(5))
        } else {
            format!("{} 张", job.params.count)
        }
    );

    body = body
        .child(
            caption(&job.prompt, font::CONTROL, font::MEDIUM, INK)
                .single_line()
                .max_w(w)
                .truncate_fade()
                .absolute(0., top),
        )
        .child(
            txt(meta, font::CAPTION, LESS, 0., top + 27.)
                .max_w(w)
                .single_line()
                .truncate_fade(),
        );

    let card = el()
        .key("create-active-job")
        .size(stage_w, stage_h)
        .absolute(sx, top + 54.)
        .radius(radius::MENU)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE))
        .center()
        .child(
            rune::col()
                .items_center()
                .gap(space::SM)
                .child(widgets::status_dot(10., BLUE))
                .child(caption(
                    format!("{}{}", job.stage, prog),
                    font::CONTROL,
                    font::MEDIUM,
                    INK,
                ))
                .child(label(
                    "正在等待外部服务响应，不会自动重发",
                    font::CAPTION,
                    MUTED,
                ))
                .child(widgets::secondary(
                    "create-stop-job",
                    "停止接收",
                    98.,
                    metrics::HIT,
                    |s, _| s.stop_creation_job(),
                )),
        );
    body.child(card)
}

fn results(s: &Studio, entry: &HistoryEntry, w: f32, h: f32) -> El {
    let mut body = box_at(0., 0., w, h).clip_rounded(0.);
    if h < 265. {
        return body.child(
            center("收起输入区可查看候选", font::BODY, LESS, w, 34.).absolute(0., h * 0.49),
        );
    }
    let stage_h = ((h - 210.) * 0.96).clamp(92., 410.).min(w * 0.5625);
    let top = ((h - stage_h - 144.) * 0.5).max(58.);
    let stage_w = (stage_h * 16. / 9.).min(w);
    let sx = (w - stage_w) * 0.5;
    let svc_name = s
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == entry.service_id)
        .map(|p| p.name.as_str())
        .unwrap_or("外部服务");
    let ratio = entry.params.aspect_ratio.as_deref().unwrap_or("默认比例");
    let res = entry
        .params
        .resolution
        .as_deref()
        .map(|r| format!(" · {r}"))
        .unwrap_or_default();
    let tail = if entry.mode == CreateMode::Video {
        format!(" · {} 秒", entry.params.seconds.unwrap_or(5))
    } else {
        format!(" · {} 张", entry.params.count)
    };
    let meta = format!("{svc_name}  ·  {}  ·  {ratio}{res}{tail}", entry.model_id);

    body = body
        .child(
            caption(&entry.prompt, font::CONTROL, font::MEDIUM, INK)
                .single_line()
                .max_w(w)
                .truncate_fade()
                .absolute(0., top),
        )
        .child(
            txt(meta, font::CAPTION, LESS, 0., top + 27.)
                .single_line()
                .max_w(w)
                .truncate_fade(),
        );

    let y = top + 54.;
    let eid = entry.id;
    let stage = match entry.status {
        HistoryStatus::Succeeded if entry.mode == CreateMode::Image => {
            let mut box_el = el()
                .key(format!("create-result-{eid}"))
                .size(stage_w, stage_h)
                .absolute(sx, y)
                .radius(radius::MENU)
                .clip_rounded(radius::MENU)
                .fill(c(MEDIA));
            if let Some(path) = &entry.temp_path {
                let handle = s.pictures.file_resized(
                    path,
                    [
                        (stage_w * 2.).clamp(128., 1536.),
                        (stage_h * 2.).clamp(128., 864.),
                    ],
                    1.,
                    SurfaceFit::Fill,
                );
                if s.snapshot {
                    let _ = handle.wait();
                }
                box_el = box_el.pixels_fit(handle.pixels(), SurfaceFit::Fill);
            }
            box_el
        }
        HistoryStatus::Succeeded => {
            let kb = (entry.byte_len as f32 / 1024.).max(0.1);
            let mut box_el = el()
                .key(format!("create-result-{eid}"))
                .size(stage_w, stage_h)
                .absolute(sx, y)
                .radius(radius::MENU)
                .clip_rounded(radius::MENU)
                .fill(c(MEDIA));
            if let Some(poster) = &entry.poster_path
                && poster.is_file()
            {
                let handle = s.pictures.file_resized(
                    poster,
                    [
                        (stage_w * 2.).clamp(128., 1536.),
                        (stage_h * 2.).clamp(128., 864.),
                    ],
                    1.,
                    SurfaceFit::Fill,
                );
                if s.snapshot {
                    let _ = handle.wait();
                }
                box_el = box_el.pixels_fit(handle.pixels(), SurfaceFit::Fill);
            } else {
                box_el = box_el.child(
                    paida_ui::scenes::inspiration(true, 1, stage_w, stage_h).layer_opacity(0.65),
                );
            }
            box_el
                .child(
                    box_at(0., stage_h * 0.68, stage_w, stage_h * 0.32).linear_gradient(
                        std::f32::consts::PI,
                        [(0., c(MEDIA).alpha(0.)), (1., c(MEDIA).alpha(0.62))],
                    ),
                )
                .child(
                    rect(
                        (stage_w - 42.) * 0.5,
                        (stage_h - 42.) * 0.5,
                        42.,
                        42.,
                        21.,
                        MEDIA,
                    )
                    .fill(c(MEDIA).alpha(0.55))
                    .center()
                    .child(icon("play", 20., ON_MEDIA)),
                )
                .child(
                    label(
                        format!(
                            "{kb:.1} KiB · {} · 已暂存临时目录",
                            entry.extension.to_ascii_uppercase()
                        ),
                        font::MICRO,
                        ON_MEDIA_SECONDARY,
                    )
                    .absolute(14., stage_h - 28.),
                )
        }
        HistoryStatus::Failed | HistoryStatus::Cancelled => {
            let rejected = entry.error_kind == Some(ErrorKind::Rejected);
            let (badge, fg, bg) = match entry.status {
                HistoryStatus::Cancelled => ("已停止等待", WARNING, WARNING_BG),
                HistoryStatus::Failed if rejected => ("请求被拒绝 · 可重试", WARNING, WARNING_BG),
                _ => ("状态不明 · 请核对勿重发", DANGER, DANGER_BG),
            };
            let detail = entry
                .error
                .clone()
                .unwrap_or_else(|| "外部服务未返回有效结果".into());
            el().key(format!("create-result-{eid}"))
                .size(stage_w, stage_h)
                .absolute(sx, y)
                .radius(radius::MENU)
                .fill(c(PANEL))
                .border(space::HAIR, c(EDGE))
                .center()
                .child(
                    rune::col()
                        .items_center()
                        .gap(space::SM)
                        .child(widgets::badge_chip(badge, fg, bg))
                        .child(
                            label(detail, font::BODY, INK)
                                .max_w((stage_w - 64.).max(120.))
                                .wrap(),
                        )
                        .child(label(
                            "超时、断网或服务异常不会自动重发",
                            font::CAPTION,
                            MUTED,
                        )),
                )
        }
    };
    body = body.child(stage);

    let footer = y + stage_h + 14.;
    let thumb_tile = controls::action(
        "creation-take-0",
        "当前候选",
        60.,
        39.,
        move |_: &mut Studio, _| {},
    )
    .radius(radius::ELEMENT)
    .border(1.5, c(BLUE))
    .clip_rounded(radius::ELEMENT)
    .child(match entry.status {
        HistoryStatus::Succeeded if entry.mode == CreateMode::Image => {
            if let Some(path) = &entry.temp_path {
                let handle = s
                    .pictures
                    .file_resized(path, [120., 78.], 1., SurfaceFit::Fill);
                if s.snapshot {
                    let _ = handle.wait();
                }
                el().size(54., 33.)
                    .absolute(3., 3.)
                    .radius(6.)
                    .clip_rounded(6.)
                    .pixels_fit(handle.pixels(), SurfaceFit::Fill)
            } else {
                rect(3., 3., 54., 33., 6., LAYER)
            }
        }
        HistoryStatus::Succeeded => {
            if let Some(poster) = &entry.poster_path
                && poster.is_file()
            {
                let handle = s
                    .pictures
                    .file_resized(poster, [120., 78.], 1., SurfaceFit::Fill);
                if s.snapshot {
                    let _ = handle.wait();
                }
                el().size(54., 33.)
                    .absolute(3., 3.)
                    .radius(6.)
                    .clip_rounded(6.)
                    .fill(c(MEDIA))
                    .pixels_fit(handle.pixels(), SurfaceFit::Fill)
            } else {
                rect(3., 3., 54., 33., 6., MEDIA)
                    .center()
                    .child(icon("play", 14., ON_MEDIA))
            }
        }
        _ => rect(3., 3., 54., 33., 6., LAYER)
            .center()
            .child(icon("warning", 14., MUTED)),
    });
    body = body.child(thumb_tile.absolute(sx, footer));

    let reuse = controls::button(
        "reuse-generation",
        "复用参数",
        91.,
        metrics::ROW,
        false,
        true,
        move |s: &mut Studio, _| {
            if let Some(item) = s
                .gen_ui
                .creation
                .history
                .iter()
                .find(|e| e.id == eid)
                .cloned()
            {
                s.gen_ui.creation.restore_entry(&item);
                s.refresh_creation_quote();
            }
        },
    );
    let right_edge = sx + stage_w;
    if entry.status == HistoryStatus::Succeeded {
        let already = entry.handed_off_node.is_some();
        body = body
            .child(reuse.absolute(right_edge - 230., footer + 1.))
            .child(
                controls::button(
                    format!("create-to-canvas-{eid}"),
                    if already {
                        "再次添加"
                    } else {
                        "添加到画布"
                    },
                    126.,
                    metrics::ROW,
                    true,
                    true,
                    move |s: &mut Studio, _| s.send_creation_to_canvas(eid),
                )
                .absolute(right_edge - 126., footer + 1.),
            );
    } else {
        body = body.child(reuse.absolute(right_edge - 91., footer + 1.));
    }
    body
}

fn confirm_modal(s: &Studio, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let frozen = cs.frozen_review.as_ref();
    let (svc_name, model_id) = if let Some(fr) = frozen {
        (fr.service_name.clone(), fr.model_id.clone())
    } else {
        resolve_selection(s)
            .map(|(p, m)| (p.name.clone(), m.id))
            .unwrap_or_else(|| ("未配置".into(), "未知".into()))
    };
    let params = frozen.map(|fr| &fr.params).unwrap_or(&cs.params);
    let quote = frozen.map(|fr| &fr.quote).unwrap_or(&cs.quote);
    let prompt_text = frozen
        .map(|fr| fr.prompt.as_str())
        .unwrap_or(cs.prompt.text.as_str());
    let ref_count = frozen.map(|fr| fr.ref_count).unwrap_or(cs.refs.len());
    let has_last_frame = frozen
        .map(|fr| fr.has_last_frame)
        .unwrap_or(cs.last_frame.is_some());
    let mw = 480_f32.min(w - 40.);
    let mh = 342_f32.min(h - 40.);
    let output_summary = if cs.mode == CreateMode::Video {
        let mut parts = vec![
            params.aspect_ratio.as_deref().unwrap_or("默认").to_owned(),
            params
                .resolution
                .as_deref()
                .unwrap_or("默认清晰度")
                .to_owned(),
            format!("{} 秒", params.seconds.unwrap_or(5)),
        ];
        if let Some(on) = params.generate_audio {
            parts.push(if on { "有声" } else { "静音" }.to_owned());
        }
        parts.join(" · ")
    } else {
        format!(
            "{} · {} · {} 张",
            params.aspect_ratio.as_deref().unwrap_or("默认"),
            params.resolution.as_deref().unwrap_or("默认清晰度"),
            params.count,
        )
    };
    let ref_summary = if has_last_frame {
        format!("{ref_count} 张参考图 + 尾帧")
    } else {
        format!("{ref_count} 张图片")
    };
    let mut dialog = el()
        .key("create-confirm-dialog")
        .role("dialog")
        .label("确认发送生成请求")
        .size(mw, mh)
        .radius(radius::PANEL)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(WINDOW_SHADOW)
        .child(title("确认发送生成请求", font::TITLE, 24., 22.))
        .child(
            controls::tool(
                "create-confirm-close",
                "close",
                "取消",
                metrics::HIT,
                metrics::HIT,
                controls::Style::Plain,
                |s: &mut Studio, _| {
                    s.gen_ui.creation.confirm_open = false;
                    s.gen_ui.creation.frozen_review = None;
                },
            )
            .absolute(mw - 48., 16.),
        )
        .child(
            label(prompt_text, font::CONTROL, INK)
                .w(mw - 48.)
                .wrap()
                .single_line()
                .truncate_fade()
                .absolute(24., 62.),
        );

    let quote_text = format!(
        "{}；异常不会自动重发",
        format_quote_for_count(quote, params.count, false)
    );
    for (i, (k, v)) in [
        ("服务", format!("{svc_name} · {model_id}")),
        ("输出", output_summary),
        ("参考", ref_summary),
        ("费用", quote_text),
    ]
    .into_iter()
    .enumerate()
    {
        let ry = 104. + 42. * i as f32;
        dialog = dialog
            .child(border(24., ry - 8., mw - 48., space::HAIR))
            .child(txt(k, font::BODY, MUTED, 24., ry + 4.))
            .child(
                txt(v, font::BODY, INK, 98., ry + 4.)
                    .max_w(mw - 122.)
                    .single_line()
                    .truncate_fade(),
            );
    }

    dialog = dialog
        .child(
            controls::button(
                "create-confirm-cancel",
                "返回调整",
                102.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, _| {
                    s.gen_ui.creation.confirm_open = false;
                    s.gen_ui.creation.frozen_review = None;
                },
            )
            .absolute(24., mh - 56.),
        )
        .child(
            controls::button(
                "create-confirm-send",
                "确认发送",
                133.,
                metrics::ROW,
                true,
                true,
                |s: &mut Studio, tx| s.confirm_creation_submit(tx),
            )
            .absolute(mw - 157., mh - 56.),
        );

    el().size(w, h)
        .absolute(0., 0.)
        .fill(c(SCRIM).alpha(0.55))
        .center()
        .child(dialog)
}
