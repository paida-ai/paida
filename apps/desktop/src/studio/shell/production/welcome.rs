//! The first screen of a short drama. All thumbnails are 05 illustrations,
//! not example nodes. A preset only creates an editable draft.
use super::*;
use AssetRole::{Character, Dialogue, Prop, Scene, Script, Storyboard};

#[derive(Clone, Copy)]
enum Start {
    Draft(AssetRole, &'static str),
    Reference,
    Stage(Stage),
    New(Kind),
}
type Link = (&'static str, &'static str, Start);
const PEOPLE: [Link; 4] = [
    ("新建角色节点", "add", Start::Draft(Character, "")),
    (
        "角色设定卡",
        "person",
        Start::Draft(
            Character,
            "同一角色的正面、侧面与背面定妆照。保持面部特征、发型、服装和身材比例一致，背景简洁。\n角色描述：",
        ),
    ),
    (
        "角色服化道",
        "layers",
        Start::Draft(
            Character,
            "为同一角色设计服装、发型、妆容与随身物品，保留脸部特征和年龄。\n角色和场合：",
        ),
    ),
    ("参考图建角色", "image", Start::Reference),
];
const PLACES: [Link; 4] = [
    ("新建场景节点", "add", Start::Draft(Scene, "")),
    (
        "场景设定板",
        "panels",
        Start::Draft(
            Scene,
            "同一场景的全景、入口和反打视图。保持建筑、家具位置和光源方向一致。\n空间描述：",
        ),
    ),
    (
        "昼夜天气变体",
        "palette",
        Start::Draft(
            Scene,
            "保留场景的机位、空间布局和主要物件，改变时间、天气与照明。\n时间与天气：",
        ),
    ),
    (
        "无人物空镜",
        "frame",
        Start::Draft(
            Scene,
            "拍摄无人空镜，保留现场陈设、景深与环境光线。\n场景描述：",
        ),
    ),
];
const STEPS: [Link; 7] = [
    ("创作剧本", "book", Start::Stage(Stage::Script)),
    ("分镜故事板", "board", Start::Stage(Stage::Shots)),
    ("新建道具", "cube", Start::Draft(Prop, "")),
    ("剪辑工作台", "filmstrip", Start::Stage(Stage::Edit)),
    ("生成图片", "image", Start::New(Kind::Image)),
    ("生成视频", "video", Start::New(Kind::Video)),
    (
        "对白与声音",
        "microphone",
        Start::Draft(Dialogue, "人物\n\n对白\n\n声音参考\n"),
    ),
];

type Example = (&'static str, &'static str, usize, AssetRole, &'static str);
const EXAMPLES: [Example; 6] = [
    (
        "角色造型拆解",
        "分开设计服饰和配件",
        4,
        Character,
        "拆解这套造型的上装、下装、鞋履与配件，保留材质和配色。\n人物设定：",
    ),
    (
        "景别拓展",
        "从全景到近景",
        0,
        Scene,
        "同一场景，保持透视和光线，分别设计远景、全景、中景与近景。\n场景：",
    ),
    (
        "连续分镜设计",
        "安排相邻镜头的动作",
        7,
        Storyboard,
        "镜头一　交代人物与环境\n镜头二　动作细节\n镜头三　对方的反应\n衔接与声音：",
    ),
    (
        "对白设计",
        "按人物整理台词",
        2,
        Dialogue,
        "出镜人物：\n发声人物：\n对白：\n停顿与情绪：",
    ),
    (
        "道具细节",
        "同一道具的不同角度",
        1,
        Prop,
        "同一道具的多角度细节图，保持造型、纹理与磨损痕迹一致。\n道具：",
    ),
    (
        "场景调度",
        "记录机位与行动路线",
        3,
        Script,
        "场次与时间：\n出镜人物：\n机位和朝向：\n人物走位：\n画外音：",
    ),
];

impl Studio {
    fn start_production(&mut self, action: Start, tx: &mut Tx) {
        match action {
            Start::Draft(role, prompt) => self.add_asset(role, None, prompt),
            Start::Stage(stage) => self.enter_stage(stage),
            Start::New(kind) => self.add_drama_media(kind),
            Start::Reference => {
                let root = self.session.root.clone();
                tx.open_files(
                    rune::FileDialogOptions {
                        title: "选择角色参考图".into(),
                        filters: vec![(
                            "图片".into(),
                            ["png", "jpg", "jpeg", "webp"]
                                .into_iter()
                                .map(str::to_owned)
                                .collect(),
                        )],
                        ..Default::default()
                    },
                    move |s: &mut Studio, result, tx| {
                        if s.session.root != root
                            || s.project_transition_pending()
                            || s.shell.home_visible
                            || s.shell.work.stage != Stage::Assets
                        {
                            return;
                        }
                        match result {
                            Ok(Some(paths)) if paths.len() == 1 => {
                                s.attach_intake(paths[0].clone(), Some(hub::Arrival::Character))
                            }
                            Ok(Some(_)) => s.session.jobs.note("请选择一张角色参考图"),
                            Ok(None) => return,
                            Err(e) => s.session.jobs.note(format!("读取角色参考图失败，{e}")),
                        }
                        tx.instant();
                    },
                );
            }
        }
    }
}
fn link(link: Link, key: String, w: f32, h: f32, outer: bool) -> El {
    let (name, glyph, action) = link;
    let pad = if w < 188. { space::XS } else { space::MD };
    let mut btn = controls::action(key.clone(), name, w, h, move |s: &mut Studio, tx| {
        s.start_production(action, tx)
    })
    .radius(if outer { radius::TILE } else { radius::ELEMENT })
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .press_scale(duration::PRESS_SCALE)
    .child(icon(glyph, font::SECTION, INK).absolute(pad, (h - font::SECTION) * 0.5));
    if outer {
        btn = btn.fill(c(PANEL));
    }
    if w < 128. {
        return paida_ui::hint::<Studio>(
            btn.child(txt(name, font::MICRO, INK, 28., (h - 16.) * 0.5)),
            &key,
            name,
        );
    }
    btn.child(txt(name, font::BODY, INK, pad + space::XL, (h - 19.) * 0.5))
}

fn panel(s: &Studio, index: usize, w: f32, h: f32) -> El {
    let compact = h < 290.;
    let heading_h = if compact { 36. } else { 50. };
    let pad = if w < 190. { space::SM } else { space::LG };
    let t = s.shell.cards[index].read(s.shell.hot == Some(index));
    let mut card = el()
        .size(w, h)
        .key(format!("production-start-{index}"))
        .fill(c(PANEL.mix(CARD, t * 0.25)))
        .radius(radius::TILE)
        .clip_rounded(radius::TILE)
        .border(space::HAIR, c(EDGE_SOFT).alpha(appearance::dim(0.7, 0.18)))
        .on_hover_change(move |s: &mut Studio, over, tx| {
            if over {
                s.shell.hot = Some(index);
            } else if s.shell.hot == Some(index) {
                s.shell.hot = None;
            }
            tx.instant();
        })
        .child(txt(
            if index == 0 {
                "创建角色"
            } else {
                "创建场景"
            },
            font::BODY,
            LESS,
            pad,
            if compact { 11. } else { 21. },
        ));
    let pitch = if compact {
        ((h - heading_h - 8.) / 4.).clamp(27., 34.)
    } else {
        40.
    };
    let links = if index == 0 { PEOPLE } else { PLACES };
    for (j, item) in links.into_iter().enumerate() {
        card = card.child(
            link(
                item,
                format!("start-asset-{index}-{j}"),
                w - space::MD,
                pitch - 2.,
                false,
            )
            .absolute(space::XS, heading_h + j as f32 * pitch),
        );
    }
    let free = h - heading_h - 4. * pitch;
    if free >= 38. {
        let scale = (free / 124.).min(1.).min(w / 218.);
        let photos: &[(usize, f32, f32, f32, f32, f32)] = if index == 0 {
            &[
                (7, 166., 49., 73., 94., -0.38),
                (2, 134., 79., 77., 96., -0.25),
                (4, 96., 96., 78., 100., 0.07),
            ]
        } else {
            &[
                (8, 182., 65., 112., 73., -0.23),
                (3, 142., 86., 117., 72., 0.12),
            ]
        };
        for (i, &(img, dx, dy, pw, ph, angle)) in photos.iter().enumerate() {
            let spread = (i as f32 - 1.) * t;
            card = card.child(
                s.poster_art(img, pw * scale, ph * scale, radius::CONTROL)
                    .rotate(angle + 0.084 * spread)
                    .absolute(w - (dx - 6. * spread) * scale, h - (dy + 11. * t) * scale),
            );
        }
    }
    card
}

pub(in crate::studio::shell) fn start(s: &Studio, w: f32, h: f32) -> El {
    let left = s.shell.left(w);
    let available = w - left;
    let width = (available - space::XL * 2.).min(metrics::PRODUCTION_START);
    let stacked = width < 552.;
    let cw = if stacked {
        (width - space::SM) / 2.
    } else {
        (width - 2. * space::SM) / 3.
    };
    let tall = h >= 770.;
    let show_examples = h >= 650.;
    let top = if tall {
        (132. + (h - 932.) * 0.35).max(122.)
    } else {
        117.
    };
    let bottom = h - 68.;
    let start_y = if tall { 66. } else { 44. };
    let examples_h = if !show_examples {
        0.
    } else if tall {
        174.
    } else {
        124.
    };
    let extra = if stacked { 92. } else { 0. };
    let ch = (bottom - top - start_y - examples_h - extra - if tall { 98. } else { 12. })
        .clamp(162., 394.);
    let mut main = box_at(left + (available - width) / 2., top, width, bottom - top)
        .key("production-welcome")
        .child(center(
            "选择起点，开启短剧创作",
            if tall { font::PAGE } else { font::BRAND },
            INK,
            width,
            34.,
        ))
        .child(panel(s, 0, cw, ch).absolute(0., start_y))
        .child(panel(s, 1, cw, ch).absolute(cw + space::SM, start_y));
    for (i, item) in STEPS.into_iter().enumerate() {
        let (x, y, bw, bh) = if stacked {
            let cols = if i < 4 { 4. } else { 3. };
            let num = if i < 4 { i } else { i - 4 };
            let span = (width - (cols - 1.) * 6.) / cols;
            (
                num as f32 * (span + 6.),
                start_y + ch + 8. + if i < 4 { 0. } else { 39. },
                span,
                34.,
            )
        } else {
            let gap = ((ch - 224.) / 12.).clamp(4., 12.);
            let height = (ch - 6. * gap) / 7.;
            (
                2. * (cw + space::SM),
                start_y + i as f32 * (height + gap),
                cw,
                height,
            )
        };
        main = main.child(link(item, format!("production-step-{i}"), bw, bh, true).absolute(x, y));
    }
    let end = start_y + ch + extra;
    if show_examples {
        main =
            main.child(examples(s, width, tall).absolute(0., end + if tall { 40. } else { 16. }));
    }
    if bottom - top - end - examples_h >= 46. {
        let (_, cursor) = s
            .shell
            .art
            .get_or_init(|| (paida_ui::welcome::dot_field(), paida_ui::welcome::pointer()));
        let y = bottom - top - 40.;
        main = main
            .child(
                paida_ui::welcome::mouse(
                    cursor,
                    if s.shell.reduce { 0. } else { s.shell.elapsed },
                    16.,
                )
                .absolute(width / 2. - 120., y - 15.),
            )
            .child(txt(
                "你也可以双击画布，直接创建节点",
                font::CAPTION,
                MUTED,
                width / 2. - 78.,
                y - 2.,
            ));
    }
    main
}

fn examples(s: &Studio, w: f32, tall: bool) -> El {
    let step = s.shell.work.production.tools;
    let pitch = (w + space::SM) / 3.;
    let mut strip = el()
        .size(w, 140.)
        .child(txt("试试这些工具", font::CONTROL, LESS, 0., 6.));
    for i in 0..2 {
        let prev = i == 0;
        strip = strip.child(
            controls::tool(
                if prev {
                    "production-prev"
                } else {
                    "production-next"
                },
                if prev { "left" } else { "right" },
                if prev {
                    "上一页工具"
                } else {
                    "下一页工具"
                },
                metrics::HIT,
                metrics::HIT,
                if step == i {
                    Style::Disabled
                } else {
                    Style::Plain
                },
                move |s: &mut Studio, _| s.shell.work.production.tools = 1 - i,
            )
            .absolute(w - (2 - i) as f32 * 36., 0.),
        );
        strip = strip.child(rect(
            w / 2. - 11. + i as f32 * 16.,
            if tall { 132. } else { 102. },
            6.,
            6.,
            3.,
            if step == i { INK } else { SLOT },
        ));
    }
    for i in 0..3 {
        let (name, desc, img, role, prompt) = EXAMPLES[i + step * 3];
        let mut card = controls::action(
            format!("production-example-{i}"),
            name,
            pitch - space::SM,
            56.,
            move |s: &mut Studio, _| s.add_asset(role, None, prompt),
        )
        .radius(radius::CONTROL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed));
        let x = if pitch >= 208. {
            card = card.child(
                s.poster_art(img, 64., 36., radius::SMALL)
                    .absolute(10., 10.),
            );
            86.
        } else {
            space::XS
        };
        card = card.child(txt(name, font::BODY, INK, x, 6.)).child(
            txt(desc, font::CAPTION, MUTED, x, 30.)
                .max_w(pitch - x - 18.)
                .single_line()
                .truncate_fade(),
        );
        strip = strip.child(card.absolute(i as f32 * pitch, if tall { 48. } else { 36. }));
    }
    strip
}
