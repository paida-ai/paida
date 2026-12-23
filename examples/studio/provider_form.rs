//! A provider list and a separate parameter form. Both can scroll at small sizes.
use super::*;
use paida_generation::Driver;
use providers::{DEFAULTS, Entry, Picker};

pub fn view(s: &Desk, w: f32, h: f32) -> El {
    let width = if w < 805. { 204. } else { 242. };
    let mut split = el()
        .size(w, h)
        .child(nav(s, width, h))
        .child(form(s, w - width, h).absolute(width, 0.));
    if let Some(sheet) = s.providers.sheet {
        split = split.child(picker(s, sheet, width, h))
    }
    split
}
fn badge(entry: &Entry, size: f32) -> El {
    let (ic, ink) = match entry.saved.driver {
        Driver::Comfyui => ("canvas", SUCCESS),
        Driver::Tela => ("wave", VIOLET),
        Driver::Openai if entry.supports(true) => ("video", LINK),
        Driver::Openai => ("image", BLUE),
        Driver::Custom | Driver::Plugin => ("service", WARNING),
    };
    el().size(size, size)
        .radius(size * 0.27)
        .fill(c(ink).alpha(0.115))
        .border(space::HAIR, c(ink).alpha(0.14))
        .center()
        .child(icon(ic, size * 0.62, ink))
}
fn nav(s: &Desk, w: f32, h: f32) -> El {
    let m = &s.providers;
    let entries = m
        .list
        .iter()
        .enumerate()
        .filter(|(_, e)| m.matches(e))
        .collect::<Vec<_>>();
    let limit = (entries.len() as f32 * 48. - (h - 198.)).max(0.);
    let scroll = m.scroll.clamp(0., limit);
    let mut side = rect(0., 0., w, h, 0., PANEL)
        .child(border(w - 1., 0., 1., h))
        .child(title("模型供应商", font::SECTION, space::MD, space::LG))
        .child(
            preferences::search(
                "provider-search",
                "搜索供应商...",
                &m.search,
                |s| &mut s.providers.search,
                w - 65.,
            )
            .absolute(space::SM, 63.),
        )
        .child(
            tool("provider-filter", "filter", "筛选服务", 34., 34., |s| {
                s.providers.sheet = Some(Picker::Filter)
            })
            .fill(c(if m.filter > 0 { ACCENT_SOFT } else { LAYER }))
            .absolute(w - 46., 63.),
        );
    let header = ["全部供应商", "支持图片", "支持视频", "已启用"][m.filter];
    side = side.child(txt(
        format!("{header}  ·  {}", entries.len()),
        font::CAPTION,
        MUTED,
        space::MD,
        111.,
    ));
    let view = h - 198.;
    let mut list = box_at(0., 141., w - 1., view)
        .clip_rounded(0.)
        .key("provider-list")
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.providers.scroll = (scroll - e.dy).clamp(0., limit);
            tx.instant();
            true
        });
    for (slot, (i, e)) in entries.iter().enumerate() {
        let y = slot as f32 * 48. - scroll;
        if y > view || y < -48. {
            continue;
        }
        let on = m.current == *i;
        let index = *i;
        let name = &e.saved.name;
        let width = w - 18.;
        let row = hit(format!("choose-provider-{i}"), name, width, 44., move |s| {
            s.providers.open(index)
        })
        .role("tab")
        .a11y_selected(on)
        .radius(radius::ELEMENT)
        .fill(if on {
            c(ROW.active)
        } else {
            Color::TRANSPARENT
        })
        .hover(c(ROW.hover))
        .child(badge(e, 26.).absolute(space::XS, 9.))
        .child(
            caption(
                name,
                font::BODY,
                if on { font::MEDIUM } else { font::NORMAL },
                if on { INK } else { SECONDARY },
            )
            .single_line()
            .max_w(w - 86.)
            .truncate_fade()
            .absolute(43., 12.),
        )
        .child(rect(
            width - 19.,
            19.,
            6.,
            6.,
            3.,
            if e.fresh {
                WARNING
            } else if e.saved.enabled {
                SUCCESS
            } else {
                DIM
            },
        ));
        list = list.child(row.absolute(9., y));
    }
    if entries.is_empty() {
        list = list.child(center("没有匹配的服务", font::CAPTION, MUTED, w, 40.));
    }
    side.child(list)
        .child(border(space::SM, h - 59., w - 24., 1.))
        .child(
            hit(
                "add-provider",
                "添加供应商",
                w - 24.,
                metrics::ROW,
                |s| s.providers.sheet = Some(Picker::New),
            )
            .radius(radius::CONTROL)
            .fill(c(LAYER))
            .hover(c(HOVER))
            .press_scale(duration::PRESS_SCALE)
            .child(icon("add", 17., INK).absolute(w / 2. - 62., 9.))
            .child(txt("添加供应商", font::BODY, INK, w / 2. - 38., 9.))
            .absolute(space::SM, h - 47.),
        )
}
fn picker(s: &Desk, mode: Picker, w: f32, h: f32) -> El {
    let options = if mode == Picker::Filter {
        vec!["全部供应商", "支持图片", "支持视频", "已启用"]
    } else {
        DEFAULTS.iter().map(|e| e.1).collect()
    };
    let count = options.len();
    let height = 40. + metrics::ROW * count as f32;
    let mut boxy = overlay::popup(
        10.,
        if mode == Picker::Filter {
            101.
        } else {
            h - height - 53.
        },
        w - 20.,
        height,
    )
    .fill(c(MENU))
    .role("dialog")
    .key("provider-picker")
    .modal(true, |s: &mut Desk| s.providers.sheet = None)
    .child(txt(
        if mode == Picker::New {
            "选择接入类型"
        } else {
            "筛选服务"
        },
        font::CAPTION,
        MUTED,
        13.,
        10.,
    ));
    for (i, name) in options.iter().enumerate() {
        let mut row = hit(format!("profile-pick-{i}"), *name, w - 30., 34., move |s| {
            if mode == Picker::New {
                s.providers.add(i)
            } else {
                s.providers.filter = i;
                s.providers.scroll = 0.;
                s.providers.sheet = None;
            }
        })
        .radius(radius::ELEMENT)
        .hover(c(SUBMENU.hover))
        .child(txt(*name, font::BODY, INK, 11., 7.));
        if mode == Picker::Filter && i == s.providers.filter {
            row = row.child(icon("check", 16., INK).absolute(w - 57., 9.));
        }
        boxy = boxy.child(row.absolute(5., 34. + i as f32 * metrics::ROW));
    }
    boxy
}
type GetField = fn(&mut Desk) -> &mut TextEdit;
fn field(key: &'static str, name: &'static str, value: &TextEdit, get: GetField, w: f32) -> El {
    let focused = value.focused;
    let frame = rect(0., 25., w, 39., radius::ELEMENT, INPUT)
        .border(
            space::HAIR,
            c(if focused { FIELD.focus } else { FIELD.normal }),
        )
        .child(
            edit(key, value, get, name, w - 22., 24., font::BODY)
                .single_line()
                .absolute(11., 10.),
        );
    box_at(0., 0., w, 64.)
        .child(txt(name, font::CAPTION, LESS, 1., 1.))
        .child(frame)
}
fn form(s: &Desk, w: f32, h: f32) -> El {
    let m = &s.providers;
    let e = m.entry();
    let p = &e.saved;
    let pad = if w < 569. { space::LG } else { space::XXL };
    let room = w - 2. * pad;
    let small = room < 510.;
    let top = if small { 103. } else { 87. };
    let vh = h - top - 61.;
    let mut form = el()
        .size(w, h)
        .fill(c(SURF))
        .child(badge(e, 42.).absolute(pad, 21.))
        .child(
            caption(&p.name, font::TITLE, font::BOLD, INK)
                .max_w(w - pad - 201.)
                .single_line()
                .truncate_fade()
                .absolute(pad + 54., 18.),
        )
        .child(txt(p.driver.label(), font::CAPTION, MUTED, pad + 54., 46.))
        .child(border(pad, top - 1., room, 1.));
    let on = e.enabled;
    let state = if e.fresh {
        "草稿"
    } else if on {
        "启用"
    } else {
        "停用"
    };
    let ink = if e.fresh {
        WARNING
    } else if on {
        SUCCESS
    } else {
        MUTED
    };
    let indicator = hit("provider-enabled", "启用此服务", 73., 29., move |s| {
        let entry = s.providers.edit();
        entry.enabled = !entry.enabled;
        entry.feedback = None;
    })
    .role("switch")
    .checked(on)
    .radius(radius::ELEMENT)
    .fill(c(ink).alpha(0.1))
    .hover(c(ink).alpha(0.17))
    .child(rect(9., 11., 7., 7., 3.5, ink))
    .child(txt(state, font::CAPTION, ink, 21., 5.))
    .child(icon("swap", 12., ink).absolute(52., 8.));
    form = form.child(indicator.absolute(w - 137., 22.));
    let types = p.capabilities.iter().map(|c| c.label()).collect::<Vec<_>>();
    let cols = if small { 3 } else { 5 };
    let cap_h = if types.len() > cols { 88. } else { 55. };
    let mapping_y = 252. + cap_h;
    let total = mapping_y + if m.advanced { 404. } else { 122. };
    let max = (total - vh).max(0.);
    let dy = m.form_scroll.clamp(0., max);
    let json_region = m.advanced.then_some(mapping_y + 181. - dy);
    let mut viewport = box_at(0., top, w, vh)
        .key("provider-form")
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Desk, e, tx| {
            if let Some(y) = json_region
                && (y..y + 131.).contains(&e.y)
                && (pad + 11. ..w - pad - 11.).contains(&e.x)
            {
                return false;
            }
            s.providers.form_scroll = (dy - e.dy).clamp(0., max);
            tx.instant();
            true
        });
    let field_w = (room - space::MD) * 0.5;
    let mut doc = box_at(pad, -dy, room, total)
        .child(
            field(
                "provider-name",
                "显示名称",
                &e.name,
                |s| &mut s.providers.edit().name,
                field_w,
            )
            .absolute(0., 21.),
        )
        .child(
            field(
                "provider-model",
                "模型标识",
                &e.model,
                |s| &mut s.providers.edit().model,
                field_w,
            )
            .absolute(field_w + space::MD, 21.),
        )
        .child(
            field(
                "provider-address",
                "服务地址",
                &e.address,
                |s| &mut s.providers.edit().address,
                room,
            )
            .absolute(0., 102.),
        )
        .child(
            field(
                "provider-key",
                "密钥环境变量名（可选）",
                &e.key_ref,
                |s| &mut s.providers.edit().key_ref,
                room,
            )
            .absolute(0., 184.),
        )
        .child(txt(
            "仅填写变量名，预览不读取密钥",
            font::MICRO,
            MUTED,
            (room - 180.).max(168.),
            185.,
        ));
    for (i, t) in types.iter().enumerate() {
        let tw = if small {
            87.
        } else {
            (room / 5. - 5.).min(99.)
        };
        doc = doc.child(
            box_at(
                (i % cols) as f32 * (tw + 5.),
                264. + (i / cols) as f32 * 31.,
                tw,
                25.,
            )
            .radius(radius::SMALL)
            .fill(c(LAYER))
            .center()
            .child(label(*t, font::CAPTION, SECONDARY)),
        );
    }
    let adv = match p.driver {
        Driver::Comfyui => "API 工作流与输入绑定",
        Driver::Custom => "请求与回片映射",
        _ => "扩展参数与请求超时",
    };
    let mut section = hit("provider-extra", adv, room, 48., |s| {
        let m = &mut s.providers;
        m.advanced = !m.advanced;
        m.form_scroll = if m.advanced {
            (m.form_scroll + 192.).max(235.)
        } else {
            0.
        };
    })
    .fill(c(PANEL_QUIET))
    .radius(radius::CONTROL)
    .hover(c(ROW.hover))
    .child(icon("sliders", 17., LESS).absolute(13., 15.))
    .child(txt(adv, font::BODY, INK, 41., 14.))
    .child(txt(
        if m.advanced { "收起" } else { "展开" },
        font::CAPTION,
        LESS,
        room - 67.,
        15.,
    ))
    .child(icon(if m.advanced { "up" } else { "drop" }, 14., LESS).absolute(room - 31., 17.));
    section = section.absolute(0., mapping_y);
    doc = doc.child(section);
    if m.advanced {
        doc = doc
            .child(
                field(
                    "provider-timeout",
                    "请求超时（秒）",
                    &e.timeout,
                    |s| &mut s.providers.edit().timeout,
                    field_w,
                )
                .absolute(0., mapping_y + 66.),
            )
            .child(
                field(
                    "provider-interval",
                    "查询间隔（毫秒）",
                    &e.interval,
                    |s| &mut s.providers.edit().interval,
                    field_w,
                )
                .absolute(field_w + space::MD, mapping_y + 66.),
            )
            .child(txt("JSON 配置", font::CAPTION, MUTED, 0., mapping_y + 147.))
            .child(
                rect(0., mapping_y + 171., room, 151., radius::CONTROL, INPUT)
                    .border(
                        space::HAIR,
                        c(if e.definition.focused {
                            FIELD.focus
                        } else {
                            EDGE
                        }),
                    )
                    .clip_rounded(radius::CONTROL)
                    .child(
                        text_viewport(
                            format!("json-viewport-{}", m.current),
                            text_input(&e.definition, TextStyle::new(font::CAPTION, font::NORMAL))
                                .key("provider-json")
                                .label("输入 JSON 配置")
                                .on_edit(|s: &mut Desk| &mut s.providers.edit().definition)
                                .color(c(INK))
                                .caret(c(BLUE), c(SELECTION))
                                .return_inserts_newline(true),
                            room - 22.,
                            131.,
                        )
                        .absolute(11., 10.),
                    ),
            );
    }
    let mut dx = 0.;
    for (i, title) in ["默认生图", "默认视频"].into_iter().enumerate() {
        if !e.supports(i == 1) {
            continue;
        }
        let selected = m.defaults[i] == m.current;
        let col = if selected { BLUE } else { LESS };
        let item = hit(
            format!("provider-default-{i}"),
            title,
            124.,
            34.,
            move |s| s.providers.pick_default(i == 1),
        )
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .child(icon(if selected { "done" } else { "circle" }, 16., col).absolute(8., 9.))
        .child(txt(
            if selected {
                title
            } else if i == 0 {
                "设为默认生图"
            } else {
                "设为默认视频"
            },
            font::CAPTION,
            col,
            30.,
            8.,
        ));
        doc = doc.child(item.absolute(dx, total - 56.));
        dx += 131.;
    }
    viewport = viewport.child(doc);
    if max > 0. {
        let track = vh - 20.;
        let thumb = (track * vh / total).max(24.);
        viewport = viewport.child(rect(
            w - 8.,
            10. + (track - thumb) * dy / max,
            4.,
            thumb,
            2.,
            EDGE_STRONG,
        ));
    }
    form = form
        .child(viewport)
        .child(border(pad, h - 61., room, 1.))
        .child(
            btn(
                "provider-check",
                "检查格式",
                93.,
                metrics::ROW,
                false,
                |s| s.providers.check(false),
            )
            .absolute(w - pad - 201., h - 48.),
        )
        .child(
            btn(
                "provider-save",
                "保存配置",
                96.,
                metrics::ROW,
                true,
                |s| s.providers.check(true),
            )
            .absolute(w - pad - 96., h - 48.),
        );
    let (message, tone) = match e.feedback.as_ref() {
        Some(Ok(msg)) => (msg.as_str(), SUCCESS),
        Some(Err(msg)) => (msg.as_str(), DANGER),
        None => ("仅当前预览，不连接服务", MUTED),
    };
    let status = label(message, font::CAPTION, tone)
        .w(room - 212.)
        .wrap()
        .max_h(41.);
    form.child(status.absolute(
        pad,
        h - if message.chars().count() > 15 {
            47.
        } else {
            40.
        },
    ))
}
