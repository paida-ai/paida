//! Quick start is a layer in the native canvas, never a node or part of the project.
use super::*;
use graph::{Eye, Kind};

pub fn dot_field() -> Pixels {
    const W: usize = 1368;
    const H: usize = 1224;
    let mut bytes = vec![0; W * H * 4];
    for cy in (18..H).step_by(36) {
        for cx in (18..W).step_by(36) {
            let x = cx as f32 / W as f32 * 2. - 1.;
            let y = cy as f32 / H as f32 * 2. - 1.;
            let r = (x * x + y * y).sqrt();
            let light = (1. - r).max(0.);
            if light == 0. {
                continue;
            }
            let a = ((-x * 0.82 - y * 1.44) - 0.26).clamp(0., 1.);
            let b = (x * 0.99 - y * 0.36 + 0.34).clamp(0., 1.);
            let base = [
                (23. + 227. * a) as u8,
                (162. + 54. * a - 38. * b) as u8,
                (185. - 172. * a + 66. * b) as u8,
            ];
            let radius = 0.7 + 1.65 * light;
            for dy in -3..=3i32 {
                for dx in -3..=3i32 {
                    let d = (dx as f32 + 0.5).hypot(dy as f32 + 0.5);
                    let alpha = (radius + 0.54 - d).clamp(0., 1.) * light.sqrt() * 208.;
                    let offset = 4 * ((cy as i32 + dy) as usize * W + (cx as i32 + dx) as usize);
                    bytes[offset..offset + 4].copy_from_slice(&[
                        base[0],
                        base[1],
                        base[2],
                        alpha as u8,
                    ]);
                }
            }
        }
    }
    Pixels::from_rgba(W as u32, H as u32, bytes)
}
pub fn pointer() -> Pixels {
    // Analytic signed distance to a four-sided pointer, with a rounded white rim.
    let corners = [[4., 3.7], [24.5, 15.5], [14.7, 16.4], [8.2, 25.5]];
    let mut rgba = Vec::with_capacity(112 * 112 * 4);
    for y in 0..112 {
        for x in 0..112 {
            let p = x as f32 / 4.;
            let q = y as f32 / 4.;
            let mut inside = false;
            let mut distance = f32::MAX;
            for k in 0..4 {
                let [a, b] = corners[k];
                let [u, v] = corners[(k + 1) % 4];
                let dx = u - a;
                let dy = v - b;
                let t = (((p - a) * dx + (q - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                distance = distance.min((p - a - t * dx).hypot(q - b - t * dy));
                if (q > b) != (q > v) && p < a + (q - b) * dx / dy {
                    inside = !inside
                }
            }
            if inside {
                distance = -distance
            }
            let alpha = ((1.95 - distance) * 4.).clamp(0., 1.) * 255.;
            let hot = (1. - (p - 4.).hypot(q - 3.) / 13.).clamp(0., 1.);
            let green = (1. - (p - 6.).hypot(q - 10.) / 10.).clamp(0., 1.);
            let amount = ((0.25 - distance) * 4.).clamp(0., 1.);
            let channels = [
                45. + 410. * hot,
                91. + 150. * green + 43. * hot,
                255. - 310. * hot,
            ];
            for channel in channels {
                rgba.push((255. + (channel.clamp(0., 255.) - 255.) * amount) as u8)
            }
            rgba.push(alpha as u8)
        }
    }
    Pixels::from_rgba(112, 112, rgba)
}
fn folder(s: &Desk, t: f32) -> El {
    let outline = Shape::new().fill_svg("M2 7Q2 4 5 4H14L18 8H30Q33 8 33 11V30H2Z", c(art::FOLDER));
    el().size(35., 35.)
        .child(
            canvas(outline.view_box(35., 35.))
                .size(35., 35.)
                .absolute(0., 0.),
        )
        .child(
            s.img(15, 5. - 5. * t, 9. - 6. * t, 19., 19., 2.)
                .rotate(-0.15 - 0.19 * t)
                .border(0.55, c(ON_MEDIA)),
        )
        .child(
            s.img(17, 11. + 4. * t, 11. - 4. * t, 20., 19., 2.)
                .rotate(0.10 + 0.16 * t)
                .border(0.55, c(ON_MEDIA)),
        )
        .child(
            rect(
                1.5 - 0.8 * t,
                24. - t,
                32. + 1.6 * t,
                8. + t,
                2.,
                art::FOLDER_EDGE,
            )
            .gradient(c(art::FOLDER_LIGHT), c(art::FOLDER_DARK)),
        )
}
fn links(s: &Desk, t: f32) -> El {
    let curve = Shape::new().stroke_svg(
        "M10 18H15C20 18 17 8 24 8M10 18H15C20 18 17 28 24 28",
        0.9,
        LineCap::Round,
        c(art::CONNECTOR),
    );
    el().size(36., 36.)
        .child(
            canvas(curve.view_box(36., 36.))
                .size(36., 36.)
                .absolute(0., 0.),
        )
        .child(
            s.img(8, -3. * t, 7. - 1.8 * t, 14., 21., 3.)
                .rotate(0.06 * t)
                .border(0.7, c(ON_MEDIA)),
        )
        .child(
            s.img(17, 21. + t, 1. - 3. * t, 14., 15., 3.)
                .rotate(-0.17 * t)
                .border(0.7, c(ON_MEDIA)),
        )
        .child(
            s.img(10, 21. + 2. * t, 20. + t, 14., 15., 3.)
                .rotate(0.11 * t)
                .border(0.7, c(ON_MEDIA)),
        )
}
fn mouse(s: &Desk, size: f32) -> El {
    let t = s.intro as f32;
    let dx = if t == 0. {
        0.
    } else {
        (1. - (t * 3.6).min(1.)).powi(2) * 11.
    };
    let mut pointer = el().size(50., 50.).key("double-click-cue");
    if t > 0. {
        for (j, begin) in [0.27, 0.51].into_iter().enumerate() {
            let q = (t - begin) / 0.69;
            if !(0.0..1.0).contains(&q) {
                continue;
            }
            let d = 9. + q * 32.;
            pointer = pointer.child(
                box_at(19. - d / 2., 18. - d / 2., d, d)
                    .key(format!("cue-{j}"))
                    .border(1.5, c(INK).alpha((1. - q) * 0.52))
                    .radius(d / 2.),
            );
        }
    }
    pointer
        .child(box_at(16. + dx, 14. + dx, size, size).pixels_fit(&s.pics.pointer, SurfaceFit::Fit))
}
pub fn view(s: &Desk, eye: Eye, plain: bool) -> El {
    if !plain {
        return production(s, eye);
    }
    let [w, h] = eye.size;
    let [cx, cy] = eye.centre;
    let mut pane = el().size(w, h).key("empty-canvas").absolute(0., 0.);
    let gap = 12. + 12. * ((w - 735.) / 145.).clamp(0., 1.);
    let cw = 220f32.min((w - 116. - 2. * gap) / 3.);
    let ch = if cw < 174. { 119. } else { 128. };
    let start = cx - 1.5 * cw - gap;
    let y = cy - ch * 0.5;
    let dark = INK;
    let faint = MUTED;
    let field_x = ((cx - 342.) / 18.).round() * 18. - 9.;
    let field_y = ((cy - 306.) / 18.).round() * 18. - 9.;
    pane = pane
        .child(
            box_at(field_x, field_y, 684., 612.)
                .pixels(&s.pics.glow)
                .key("field-glow"),
        )
        .child(txt("双击画布", 16., LESS, cx - 106., y - 81.))
        .child(mouse(s, 27.).absolute(cx - 25., y - 91.))
        .child(txt("创建节点", 16., LESS, cx + 43., y - 81.));
    for (i, (name, note)) in [
        ("连接本地文件夹", "直连文件夹，素材随取即用"),
        ("从模板开始", "挑选心仪的模板，自由编辑"),
        ("创建角色", "从角色开始画布创作"),
    ]
    .into_iter()
    .enumerate()
    {
        let linked = s.linked_folder().filter(|_| i == 0);
        let t = s.motion.cards[i].at();
        let face = match i {
            0 => folder(s, t),
            1 => links(s, t),
            _ => glyph::portrait(t),
        }
        .scale(1. + 0.115 * t);
        let left = if cw > 195. { 24. } else { 15. };
        let title = if linked.is_some() {
            "从文件夹选图"
        } else {
            name
        };
        let foot = if let Some(path) = linked {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else if cw < 182. && i == 0 {
            "直接选取本机素材".into()
        } else if cw < 182. && i == 1 {
            "选择模板，自由编辑".into()
        } else {
            note.into()
        };
        let tile = action(format!("start-{i}"), title, cw, ch, move |s, tx| match i {
            0 if s.linked_folder().is_some() => local::choose(tx, s.linked_folder().cloned()),
            0 => s.connect_folder(tx),
            1 => s.dialog = Dialog::Templates,
            _ => s.make_node(Kind::Actor, tx),
        })
        .on_hover_change(move |s: &mut Desk, on, tx| {
            if on {
                s.motion.hot_card = Some(i);
            } else if s.motion.hot_card == Some(i) {
                s.motion.hot_card = None;
            }
            tx.instant();
        })
        .radius(radius::TILE)
        .border(1., c(TILE_EDGE.mix(OUTLINE, t)))
        .fill(c(TILE.normal))
        .radial_gradient(
            [0.91, 0.5],
            [cw * 0.61, ch * 0.96],
            [
                (0., c([BLUE, art::SHIMMER, VIOLET][i]).alpha(t * 0.082)),
                (1., Color::TRANSPARENT),
            ],
        )
        .scale(1. + 0.032 * t)
        .press_scale(0.978)
        .child(
            face.key(format!("tile-art-{i}"))
                .absolute(left - 1. - 1.2 * t, 17. - 2.7 * t),
        )
        .child(caption(title, font::CONTROL, 535., dark).absolute(left, ch - 61.))
        .child(txt(
            trim(&foot, ((cw - 2. * left) / 12.) as usize),
            12.,
            faint,
            left,
            ch - 37.,
        ));
        pane = pane.child(tile.absolute(start + (cw + gap) * i as f32, y));
    }
    pane
}
fn production(s: &Desk, eye: Eye) -> El {
    let [w, h] = eye.size;
    let span = (w - 64.).min(744.);
    let x = (w - span) / 2.;
    let col = (span - 24.) / 3.;
    let short = h < 720.;
    let top = if short {
        107.
    } else {
        (h - 580.).clamp(145., 190.)
    };
    let deck = (h - top - if short { 115. } else { 279. }).clamp(255., 394.);
    let mut pane = el().size(w, h).key("empty-canvas").absolute(0., 0.).child(
        box_at(0., top - if short { 45. } else { 74. }, w, 39.)
            .center()
            .child(caption(
                "选择起点，开启短剧创作",
                if short { 20. } else { 24. },
                545.,
                INK,
            )),
    );
    for (j, name) in ["创建角色", "创建场景"].into_iter().enumerate() {
        let labels = if j == 0 {
            ["新建角色节点", "角色设定卡", "角色服化道", "参考图建角色"]
        } else {
            ["新建场景节点", "场景设定板", "昼夜天气变体", "无人物空镜"]
        };
        let kind = if j == 0 { Kind::Actor } else { Kind::Place };
        let mut card = rect(x + (col + 12.) * j as f32, top, col, deck, 16., PANEL)
            .border(1., c(EDGE))
            .clip_rounded(radius::TILE)
            .child(txt(name, font::BODY, LESS, 19., 19.));
        for (k, t) in labels.into_iter().enumerate() {
            let row = action(format!("start-{j}-{k}"), t, col - 22., 34., move |s, tx| {
                s.make_node(kind, tx);
                let i = s.state().selected.unwrap();
                if k > 0 {
                    s.board_mut().nodes[i].prompt = TextEdit::new(format!("{t}，"))
                }
                if j == 0 && k == 3 {
                    s.choose_reference(i)
                }
            })
            .radius(7.)
            .hover(c(PAPER))
            .child(icon(["add", "person", "palette", "image"][k], 15., INK).absolute(7., 9.))
            .child(txt(t, font::BODY, INK, 34., 7.));
            card = card.child(row.absolute(11., 50. + k as f32 * 37.));
        }
        for i in 0..3 {
            let art = if j == 0 { [2, 4, 13][i] } else { [0, 8, 3][i] };
            let pw = col * 0.37;
            card = card.child(
                s.img(
                    art,
                    0.20 * col + i as f32 * 0.17 * col,
                    deck - pw * 0.94 - i as f32 * 7.,
                    pw,
                    pw * 1.26,
                    9.,
                )
                .rotate(-0.3 + i as f32 * 0.2),
            );
        }
        pane = pane.child(card)
    }
    let bt = (deck - 48.) / 7.;
    for (i, (ic, name)) in [
        ("book", "创作剧本"),
        ("board", "分镜故事板"),
        ("cube", "全景取景"),
        ("tracks", "整集剪辑"),
        ("image", "生成图片"),
        ("video", "生成视频"),
        ("sound", "生成音频"),
    ]
    .into_iter()
    .enumerate()
    {
        let b = action(
            format!("production-start-{i}"),
            name,
            col,
            bt,
            move |s, tx| match i {
                0 => s.change_stage(Stage::Script),
                1 => s.change_stage(Stage::Episodes),
                2 => s.dialog = Dialog::Panorama,
                3 => s.change_stage(Stage::Cut),
                _ => s.make_node([Kind::Image, Kind::Video, Kind::Audio][i - 4], tx),
            },
        )
        .radius(radius::MENU)
        .border(1., c(EDGE))
        .fill(c(BG))
        .hover(c(LAYER))
        .child(icon(ic, 16., LESS).absolute(15., (bt - 16.) / 2.))
        .child(txt(name, font::BODY, INK, 41., (bt - 20.) / 2.));
        pane = pane.child(b.absolute(x + (col + 12.) * 2., top + i as f32 * (bt + 8.)));
    }
    if !short {
        let y = top + deck + 36.;
        pane = pane
            .child(title("试试这些工具", font::CONTROL, x, y))
            .child(
                tool("earlier-tools", "left", "上一组", 29., 28., |s| {
                    s.edit_ui().tools_page = 0
                })
                .absolute(x + span - 60., y - 4.),
            )
            .child(
                tool("later-tools", "right", "下一组", 29., 28., |s| {
                    s.edit_ui().tools_page = 1
                })
                .absolute(x + span - 28., y - 4.),
            );
        let offset = s.stage_ui().tools_page * 3;
        for i in 0..3 {
            let index = offset + i;
            let (pic, name, hint) = [
                (13, "角色造型拆解", "从服饰和轮廓开始"),
                (0, "景别拓展", "同一场景的不同视角"),
                (12, "连续分镜设计", "延展画面里的动作"),
                (4, "角色定妆", "保留角色特征"),
                (10, "场景氛围", "探索光线和色彩"),
                (8, "空镜设计", "为转场留出时间"),
            ][index];
            let tool = action(
                format!("template-suggestion-{i}"),
                name,
                col,
                62.,
                move |s, tx| {
                    s.make_node(if index == 2 { Kind::Video } else { Kind::Image }, tx);
                    let id = s.state().selected.unwrap();
                    s.board_mut().nodes[id].prompt = TextEdit::new(format!("{name}，{hint}"));
                },
            )
            .hover(c(PAPER))
            .radius(radius::MENU)
            .child(s.img(pic, 7., 12., 54., 37., 8.))
            .child(txt(name, font::CAPTION, INK, 70., 10.))
            .child(txt(
                trim(hint, ((col - 74.) / 11.) as usize),
                11.,
                MUTED,
                70.,
                33.,
            ));
            pane = pane.child(tool.absolute(x + (col + 12.) * i as f32, y + 35.));
        }
        for i in 0..2 {
            pane = pane.child(rect(
                w / 2. - 12. + i as f32 * 18.,
                y + 108.,
                6.,
                6.,
                3.,
                if i == s.stage_ui().tools_page {
                    INK
                } else {
                    EDGE
                },
            ))
        }
    }
    pane.child(mouse(s, 16.).absolute(w / 2. - 134., h - 123.))
        .child(
            center("你也可以双击画布，直接创建节点", font::BODY, MUTED, w, 32.)
                .absolute(12., h - 116.),
        )
}
pub fn templates(s: &Desk, w: f32, h: f32) -> El {
    let cw = ((w - 150.) / 5.).min(150.);
    let gap = 18.;
    let span = 5. * cw + gap * 4.;
    let mut deck = box_at(
        (w - span - 40.) / 2. + 9.,
        (h - cw) / 2. + BAR / 2. - 38.,
        span + 40.,
        cw + 93.,
    );
    for (j, (art, title)) in [
        (4, "电影关键帧设计"),
        (7, "导演风格短片"),
        (13, "角色定妆"),
        (0, "场景光线研究"),
        (12, "连续分镜"),
    ]
    .into_iter()
    .enumerate()
    {
        let over = s.stage_ui().hover_template == Some(j);
        let card = hit(format!("use-template-{j}"), title, cw, cw, move |s| {
            s.apply_template(j)
        })
        .on_hover_change(move |s: &mut Desk, inward, tx| {
            if inward {
                s.edit_ui().hover_template = Some(j)
            } else if s.stage_ui().hover_template == Some(j) {
                s.edit_ui().hover_template = None
            }
            tx.animated()
        })
        .radius(13.)
        .clip_rounded(13.)
        .child(s.img(art, 0., 0., cw, cw, 13.))
        .child(
            box_at(0., cw * 0.44, cw, cw * 0.56).gradient(Color::TRANSPARENT, c(MEDIA).alpha(0.87)),
        )
        .child(center(title, font::BODY, ON_MEDIA, cw, 30.).absolute(0., cw - 39.))
        .border(1., c(if over { INK } else { EDGE }))
        .hover_scale(1.035)
        .press_scale(0.98)
        .rotate(if over {
            0.
        } else if j % 2 == 0 {
            0.068
        } else {
            -0.065
        });
        deck = deck.child(card.absolute(
            20. + (cw + gap) * j as f32,
            38. - if over { 8. } else { 0. },
        ));
    }
    deck.child(
        tool("dismiss-modal", "close", "关闭模板", 29., 29., |s| {
            s.dismiss()
        })
        .absolute(span + 9., 0.),
    )
    .child(
        center(
            "选择后放入当前画布，可以撤销",
            font::CAPTION,
            LESS,
            span,
            29.,
        )
        .absolute(20., cw + 58.),
    )
}
impl Desk {
    pub fn apply_template(&mut self, k: usize) {
        let (pics, label, kind) = match k {
            0 => ([4, 3, 18], "电影关键帧", Kind::Image),
            1 => ([7, 0, 19], "导演风格短片", Kind::Video),
            2 => ([13, 21, 4], "角色定妆", Kind::Actor),
            3 => ([8, 0, 3], "场景光线", Kind::Place),
            _ => ([1, 5, 18], "连续分镜", Kind::Video),
        };
        let eye = self.current_eye();
        let mid = self
            .edit_ui()
            .placement
            .take()
            .unwrap_or_else(|| eye.world(eye.centre));
        self.dismiss();
        self.freeze();
        let b = self.board_id();
        let board = &mut self.boards[b];
        let i = board.nodes.len();
        for (j, &art) in pics.iter().enumerate() {
            let [dx, dy, ww] = [[-385., -201., 251.], [-385., -3., 251.], [24., -160., 350.]][j];
            let mut node = graph::Node::new(art, mid[0] + dx, mid[1] + dy, ww, None);
            if j == 2 {
                node.name = label.to_string();
                node.kind = if TAKES.contains(&art) {
                    Kind::Video
                } else {
                    kind
                };
                node.prompt = TextEdit::new(format!("参考两张图的构图和色彩，制作{label}。"));
            }
            board.append(node);
        }
        board.wires.extend([(i, i + 2), (i + 1, i + 2)]);
        board
            .history
            .record(editing::Change::Visible(vec![i, i + 1, i + 2]));
        self.sync_assets(b);
        self.focus_node(i + 2);
    }
}
