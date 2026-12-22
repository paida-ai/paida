//! Separate generation documents. Desktop history stays put while the prompt
//! dock changes height and the tab retains its own pending and completed work.
use super::*;
use creation::{Entry, OptionList};
use transport::Source;

const STILLS: [(usize, &str, &str); 6] = [
    (
        13,
        "质感人像摄影",
        "用一束侧光照亮人物轮廓，保留衣服的纹理和皮肤的质感。",
    ),
    (
        17,
        "手绘夏日场景",
        "海边灯塔和蜿蜒的公路，午后的云投下大片阴影，手绘水彩。",
    ),
    (
        10,
        "超现实构图",
        "在如镜的湖面立起一道发光的门，用很小的人影表现空间尺度。",
    ),
    (
        4,
        "电影人物定妆",
        "深夜电车上的短发乘客，玻璃上映出沿街的暖色霓虹。",
    ),
    (
        8,
        "晨雾与水面",
        "清晨河岸被薄雾笼罩，高处远眺，低饱和的青蓝色调。",
    ),
    (
        16,
        "太空美术设定",
        "环形舷窗外是橙红色行星，宇航员望向远方，硬朗的逆光。",
    ),
];
const MOVIES: [(usize, &str, &str); 6] = [
    (
        18,
        "镜头缓慢前推",
        "从车窗外缓慢推近。车厢里的人物转头，暖光掠过脸颊。",
    ),
    (
        19,
        "表演细节",
        "镜头保持平稳，人物短暂垂下眼睛，犹豫片刻又抬头。",
    ),
    (
        20,
        "城市雨夜",
        "沿着电车轨道向前移动，霓虹倒影随雨水慢慢散开。",
    ),
    (
        0,
        "街头跟拍",
        "电车驶过潮湿的街道，镜头从街角跟随车厢向前移动。",
    ),
    (
        3,
        "光影变化",
        "窗外的招牌一闪而过，空车厢的椅背被暖光依次照亮。",
    ),
    (
        6,
        "环境空镜",
        "缓慢横摇经过候车站台，把远处的电车留在画面中心。",
    ),
];
pub fn view(s: &Desk, mode: Mode, w: f32, h: f32) -> El {
    let g = s.generator(mode);
    let fade = s.motion.history.read(s.motion.tucked);
    let wide = if w < 1072. { 212. } else { metrics::HOME_RAIL };
    let rail = wide - (wide - 64.) * fade;
    let room = w - rail;
    let cw = (room - 50.).min(800.);
    let x = rail + (room - cw) / 2.;
    let dock_h = if g.expanded {
        (h * 0.52).min(381.)
    } else if h < 654. {
        132.
    } else {
        158.
    };
    let y = h - dock_h - if h < 670. { 14. } else { 24. };
    let mut body = el()
        .key(mode.scene())
        .size(w, h)
        .fill(c(CANVAS))
        .clip_rounded(0.)
        .child(history(s, mode, rail, h))
        .child(
            tool(
                "generation-lib",
                "folder",
                "引用资产库素材",
                38.,
                metrics::ROW,
                |s| s.dialog = Dialog::Reference,
            )
            .fill(c(PANEL))
            .border(space::HAIR, c(EDGE))
            .absolute(w - 163., 20.),
        )
        .child(lobby::utility_bar(s).absolute(w - 116., 20.));
    let area = if let Some(entry) = g.entry() {
        results(s, mode, entry, cw, y)
    } else {
        examples(s, mode, cw, y)
    };
    body = body
        .child(area.absolute(x, 0.))
        .child(creation_input::view(s, mode, cw, dock_h).absolute(x, y));
    if let Some((picker, left)) = g.popup
        && s.dialog == Dialog::None
    {
        body = body.child(creation_input::options(
            s,
            mode,
            picker,
            [x + left, y + dock_h - 57.],
            [w, h],
        ));
    }
    body
}
fn history(s: &Desk, mode: Mode, w: f32, h: f32) -> El {
    let g = s.generator(mode);
    let small = w < 125.;
    let fade = ((w - 89.) / 109.).clamp(0., 1.);
    let mut side = box_at(0., 0., w, h).clip_rounded(0.);
    let brand = hit(
        "maker-home",
        "返回首页",
        if small { 40. } else { 118. },
        40.,
        |s| s.visit(Page::Home),
    )
    .child(mark(25.).absolute(7., 7.));
    side = side.child(
        if small {
            brand
        } else {
            brand.child(
                caption("拍嗒 AI", 19., 650., INK)
                    .layer_opacity(fade)
                    .absolute(40., 6.),
            )
        }
        .absolute(12., 14.),
    );
    let t = s.motion.history.read(s.motion.tucked);
    side = side.child(
        tool(
            "maker-side",
            "side",
            if s.motion.tucked {
                "展开历史"
            } else {
                "收起历史"
            },
            metrics::HIT,
            metrics::HIT,
            |s| {
                s.motion.tucked = !s.motion.tucked;
            },
        )
        .absolute(w - 49., 21. + 40. * t),
    );
    for (i, (name, ic)) in [("新建创作", "newchat"), ("默认创作", "bubble")]
        .into_iter()
        .enumerate()
    {
        let mut item = hit(
            format!("creation-fresh-{i}"),
            name,
            w - 24.,
            metrics::ROW,
            move |s| {
                s.stop_media();
                let g = s.generator_mut(mode);
                if i == 0 {
                    g.reset(mode);
                } else {
                    g.current = None;
                    g.popup = None;
                }
            },
        )
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .child(
            rect(6., 6., 24., 24., radius::SMALL, LAYER)
                .center()
                .child(icon(ic, 16., if i == 0 { INK } else { MUTED })),
        );
        if !small {
            item = item.child(txt(name, font::BODY, LESS, 39., 9.).layer_opacity(fade));
        } else {
            item = motion::hint(item, &format!("creation-fresh-{i}"), name);
        }
        side = side.child(item.absolute(12., 78. + i as f32 * 40. + 21. * t));
    }
    let top = 173. + 21. * t;
    if g.history.is_empty() && !small {
        side = side.child(txt("暂无历史创作", font::CAPTION, SUBTLE, 20., top).layer_opacity(fade));
    }
    let vh = h - top - space::MD;
    let limit = (g.history.len() as f32 * 61. - vh).max(0.);
    let dy = g.scroll.clamp(0., limit);
    let mut list = box_at(0., top, w, vh)
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.generator_mut(mode).scroll = (dy - e.dy).clamp(0., limit);
            tx.instant();
            true
        });
    for (idx, entry) in g.history.iter().enumerate().rev() {
        let slot = g.history.len() - 1 - idx;
        let y = slot as f32 * 61. - dy;
        if y < -56. || y > vh {
            continue;
        }
        let on = g.current == Some(idx);
        let mut cell = hit(
            format!("creation-entry-{idx}"),
            &entry.request.prompt,
            w - 24.,
            56.,
            move |s| s.restore_generation(mode, idx, false),
        )
        .radius(radius::CONTROL)
        .fill(if on { c(LAYER) } else { Color::TRANSPARENT })
        .hover(c(ROW.hover));
        if let Some(&art) = entry.results.get(entry.selected) {
            cell = cell.child(s.img(art, 5., 11., 32., 34., 6.));
        } else {
            cell = cell.child(icon("clock", 16., MUTED).absolute(13., 19.));
        }
        if !small {
            let done = entry.results.len() == entry.request.preset.count;
            cell = cell
                .child(
                    label(&entry.request.prompt, font::BODY, INK)
                        .single_line()
                        .max_w(w - 84.)
                        .truncate_fade()
                        .absolute(46., 7.),
                )
                .child(txt(
                    if done {
                        mode.count(entry.results.len())
                    } else {
                        "正在生成…".into()
                    },
                    font::MICRO,
                    MUTED,
                    46.,
                    30.,
                ));
        }
        list = list.child(cell.absolute(12., y));
    }
    side.child(list)
}
fn examples(s: &Desk, mode: Mode, w: f32, h: f32) -> El {
    let g = s.generator(mode);
    let mut body = box_at(0., 0., w, h).clip_rounded(0.);
    if h < 258. {
        return body
            .child(center("你好，想创作什么？", font::TITLE, INK, w, 39.).absolute(0., h * 0.50));
    }
    let data = if mode.video() { MOVIES } else { STILLS };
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
        let j = (g.offset + i) % data.len();
        let (art, name, prompt) = data[j];
        let tint = artwork::PLATES[if mode.video() { 3 + j % 3 } else { j }];
        let mut picture = s.img(art, 0., 0., cw, img_h, 0.);
        if mode.video() && TAKES.contains(&art) {
            picture = picture.child(
                rect(12., 10., 30., 30., 15., MEDIA)
                    .fill(c(MEDIA).alpha(0.51))
                    .center()
                    .child(icon("play", 16., ON_MEDIA)),
            );
        }
        let button = hit(format!("idea-try-{i}"), "试一试", 54., 28., move |s| {
            let g = s.generator_mut(mode);
            g.set_prompt(prompt);
            g.preset.style = if j == 1 && !mode.video() { 4 } else { 1 };
        })
        .radius(radius::ELEMENT)
        .fill(c(MEDIA).alpha(0.1))
        .hover(c(MEDIA).alpha(0.27))
        .border(1., c(ON_MEDIA).alpha(0.63))
        .center()
        .child(label("试一试", font::CAPTION, ON_MEDIA));
        let line_w = cw - 22.;
        let desc = label(
            prompt,
            if cw < 202. {
                font::MICRO
            } else {
                font::CAPTION
            },
            LESS,
        )
        .w(line_w)
        .wrap()
        .absolute(11., img_h + 10.);
        let face = hit(format!("creation-idea-{i}"), name, cw, full, move |s| {
            if mode.video() && TAKES.contains(&art) {
                s.dialog = Dialog::Asset(art)
            } else {
                s.generator_mut(mode).set_prompt(prompt);
            }
        })
        .radius(radius::MENU)
        .fill(c(PANEL))
        .clip_rounded(radius::MENU)
        .hover_scale(if s.motion.slow { 1. } else { 1.012 })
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
            .max_w(cw - 85.)
            .truncate_fade()
            .absolute(12., img_h - 37.),
        )
        .child(button.absolute(cw - 66., img_h - 42.))
        .child(desc);
        body = body.child(face.absolute(i as f32 * (cw + gap), start_y));
    }
    let y = start_y + full + 11.;
    if y + 26. < h {
        for (i, ic) in ["left", "right"].into_iter().enumerate() {
            body = body.child(
                tool(
                    format!("ideas-{i}"),
                    ic,
                    if i == 0 { "上一组" } else { "下一组" },
                    27.,
                    26.,
                    move |s| {
                        let g = s.generator_mut(mode);
                        g.offset = (g.offset + if i == 0 { 5 } else { 1 }) % 6;
                    },
                )
                .absolute(w / 2. - 44. + 61. * i as f32, y),
            );
        }
        for i in 0..2 {
            body = body.child(rect(
                w / 2. - 8. + 10. * i as f32,
                y + 11.,
                5.,
                5.,
                2.5,
                if g.offset / 3 == i { LESS } else { EDGE_STRONG },
            ));
        }
    }
    body
}
fn results(s: &Desk, mode: Mode, e: &Entry, w: f32, h: f32) -> El {
    let mut body = box_at(0., 0., w, h).clip_rounded(0.);
    if h < 265. {
        return body.child(
            center("收起输入区可查看候选", font::BODY, LESS, w, 34.).absolute(0., h * 0.49),
        );
    }
    let height = ((h - 210.) * 0.96).clamp(92., 410.).min(w * 0.5625);
    let top = ((h - height - 144.) / 2.).max(51.);
    let request = &e.request;
    body = body
        .child(
            caption(
                trim(&request.prompt, (w / 16.) as usize),
                font::CONTROL,
                font::MEDIUM,
                INK,
            )
            .absolute(0., top),
        )
        .child(txt(
            trim(
                &format!("{}   ·   {}", request.provider, request.summary()),
                (w / 13.) as usize,
            ),
            font::CAPTION,
            LESS,
            0.,
            top + 27.,
        ));
    let y = top + 54.;
    if let Some(&art) = e.results.get(e.selected) {
        let width = (height * 16. / 9.).min(w);
        let x = (w - width) / 2.;
        let mut image = transport::screen(s, Source::Preview, art, width, height, radius::MENU);
        if mode.video() {
            let playing = s.tv.place == Some(Source::Preview) && s.tv.running;
            image = image.child(
                hit(
                    "play-creation",
                    "播放或暂停",
                    width,
                    height,
                    move |s| s.open_player(Source::Preview, art, 0., duration(art), false),
                )
                .center()
                .child(
                    rect(
                        (width - 42.) * 0.5,
                        (height - 42.) * 0.5,
                        42.,
                        42.,
                        21.,
                        MEDIA,
                    )
                    .key("creation-play-overlay")
                    .fill(c(MEDIA).alpha(if playing { 0. } else { 0.51 }))
                    .center()
                    .child(
                        icon(if playing { "pause" } else { "play" }, 20., ON_MEDIA)
                            .layer_opacity(if playing { 0. } else { 1. }),
                    ),
                ),
            );
        }
        body = body.child(image.absolute(x, y));
        let footer = y + height + 14.;
        for (i, &a) in e.results.iter().enumerate() {
            let on = i == e.selected;
            body = body.child(
                hit(
                    format!("creation-take-{i}"),
                    format!("预览候选 {}", i + 1),
                    60.,
                    39.,
                    move |s| {
                        s.stop_media();
                        let g = s.generator_mut(mode);
                        if let Some(active) = g.current {
                            g.history[active].selected = i
                        }
                    },
                )
                .radius(radius::ELEMENT)
                .border(1.5, c(if on { BLUE } else { EDGE }))
                .child(s.img(a, 3., 3., 54., 33., 6.))
                .absolute(65. * i as f32, footer),
            );
        }
        body = body
            .child(
                btn(
                    "reuse-generation",
                    "复用参数",
                    91.,
                    metrics::ROW,
                    false,
                    move |s| {
                        if let Some(i) = s.generator(mode).current {
                            s.restore_generation(mode, i, true)
                        }
                    },
                )
                .absolute(w - 230., footer + 1.),
            )
            .child(
                btn(
                    "creation-to-board",
                    "添加到画布",
                    126.,
                    metrics::ROW,
                    true,
                    move |s| {
                        s.generator_mut(mode).pick(OptionList::Target, w - 127.);
                    },
                )
                .absolute(w - 126., footer + 1.),
            );
    } else {
        body = body.child(
            rect(0., y, w, height, radius::MENU, PANEL)
                .center()
                .child(label("正在准备示例候选，可继续创作", font::BODY, MUTED)),
        );
    }
    body
}
pub fn review(s: &Desk, w: f32, h: f32) -> El {
    let Some(p) = &s.pending_creation else {
        return el();
    };
    let mut pane = el()
        .size(w, h)
        .child(label(trim(&p.prompt, 62), font::CONTROL, INK).w(w).wrap());
    for (i, (name, content)) in [
        ("服务", format!("{} · {}", p.provider, p.model)),
        ("输出", p.summary()),
        ("参考", format!("{} 张图片", p.reference.len())),
        ("费用", "演示试拍，不发送素材、不产生费用".to_owned()),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 68. + 42. * i as f32;
        pane = pane
            .child(border(0., y - 8., w, 1.))
            .child(txt(name, font::BODY, MUTED, 0., y + 4.))
            .child(txt(trim(&content, 29), font::BODY, INK, 83., y + 4.));
    }
    pane.child(
        btn(
            "trial-service",
            "返回调整",
            102.,
            metrics::ROW,
            false,
            |s| s.dismiss(),
        )
        .absolute(0., h - 39.),
    )
    .child(
        btn(
            "trial-confirm",
            "确认演示生成",
            133.,
            metrics::ROW,
            true,
            |s| s.confirm_creation(),
        )
        .absolute(w - 133., h - 39.),
    )
}
