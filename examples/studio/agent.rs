//! A conversation belongs to a document. The request keeps its explicit target when the director moves on.
use super::*;
use rune::Phase;

pub fn chat(s: &Desk, w: f32, h: f32) -> El {
    let ww = (w - 88.).min(795.);
    let x = (w - ww) * 0.5;
    let thread = &s.state().thread;
    let mut body = el()
        .size(w, h)
        .fill(c(0x0f0f0f))
        .child(
            hit("back-home", "返回首页", 43., 43., |s| {
                s.visit(Page::Home)
            })
            .center()
            .child(mark(26.))
            .absolute(13., 10.),
        )
        .child(txt(
            trim(&s.tab_name(s.tabs.active), 16),
            14.,
            INK,
            69.,
            22.,
        ))
        .child(
            tool("chat-create", "newchat", "新建对话", 36., 36., |s| {
                s.new_chat("")
            })
            .absolute(w - 203., 13.),
        )
        .child(lobby::utility_bar(s).absolute(w - 116., 13.));
    if thread.response {
        body = body
            .child(reply(s, ww, 330.).absolute(x, (h - 520.).max(72.) * 0.55 + 36.))
            .child(composer(s, ww, 141.).absolute(x, h - 186.));
    } else {
        let top = (h - 350.) * 0.43 + 20.;
        body = body
            .child(box_at(x, top, ww, 48.).center().child(caption(
                "从一个想法开始",
                26.,
                570.,
                INK,
            )))
            .child(composer(s, ww, 158.).absolute(x, top + 84.))
            .child(lobby::skill_row(ww, top + 263., false).absolute(
                x + (ww - if ww < 760. { 520. } else { 592. }) / 2.,
                top + 263.,
            ));
    }
    body.child(center("本机设计预览，助手使用示例回复", 11., MUTED, w, 20.).absolute(0., h - 35.))
}

pub fn sidebar(s: &Desk, w: f32, h: f32) -> El {
    let p = s.tabs.active;
    let heading = if let Page::Canvas(_) = p {
        &s.board().title
    } else {
        &s.book().title
    };
    let outer = el()
        .size(w, h)
        .key("assistant")
        .radius(20.)
        .fill(c(SURF))
        .border(1., c(EDGE))
        .child(
            hit("list-conversations", "最近会话", w - 185., 37., |s| {
                s.shelf(4)
            })
            .radius(7.)
            .hover(c(PAPER))
            .child(txt(trim(heading, 8), 14., INK, 8., 8.))
            .child(
                icon("drop", 14., LESS)
                    .absolute(16. + (heading.chars().count().min(8) as f32 * 14.), 11.),
            )
            .absolute(14., 11.),
        )
        .child(
            tool(
                "add-thread",
                "newchat",
                "新建对话创作",
                31.,
                31.,
                |s| s.new_chat(""),
            )
            .absolute(w - 157., 13.),
        )
        .child(
            tool("agent-settings", "sliders", "创作偏好", 31., 31., |s| {
                s.dialog = Dialog::Settings(2)
            })
            .absolute(w - 120., 13.),
        )
        .child(
            tool(
                "agent-width",
                "expand",
                "切换面板宽度",
                31.,
                31.,
                |s| s.agent_w = if s.agent_w < 480. { 560. } else { 389. },
            )
            .absolute(w - 83., 13.),
        )
        .child(
            tool("agent-close", "right", "收起对话", 31., 31., |s| {
                s.active().agent = false;
                s.active().drawer = false
            })
            .absolute(w - 46., 13.),
        )
        .child(
            box_at(-4., 20., 8., h - 40.)
                .key("splitter")
                .help("拖动调整对话宽度")
                .hover(c(BLUE).alpha(0.35))
                .on_drag(|s: &mut Desk, d, tx| {
                    if d.phase == Phase::Down {
                        d.data = s.agent_w;
                    }
                    s.agent_w = if d.cancelled() {
                        d.data
                    } else {
                        (d.data - d.dx).clamp(320., 620.)
                    };
                    tx.instant();
                }),
        );
    let input_h = if h < 620. { 114. } else { 164. };
    let pos = h - input_h - 25.;
    let content = if s.state().thread.response {
        let bh = (pos - 76.).min(378.);
        reply(s, w - 42., bh).absolute(21., pos - bh - 16.)
    } else {
        welcome(s, w - 42., (pos - 84.).min(288.)).absolute(21., (pos - 305.).max(60.))
    };
    outer
        .child(content)
        .child(composer(s, w - 12., input_h).absolute(6., pos))
        .child(center("设计预览，使用本机样片", 10., 0x828285, w, 19.).absolute(0., h - 23.))
}
fn welcome(s: &Desk, w: f32, h: f32) -> El {
    let (subject, suggestions) = match (s.tabs.active, s.stage()) {
        (Page::Canvas(_), _) | (_, Stage::Graph) => (
            "画布创作",
            ["换一套人物造型", "用参考图生成视频", "优化这一组的构图"],
        ),
        (_, Stage::Script) => ("剧本创作", ["继续写下一场", "拆成分镜", "提取角色和场景"]),
        (_, Stage::Assets) => (
            "资产制作",
            ["补一版角色造型", "统一场景风格", "整理分镜参考"],
        ),
        (_, Stage::Cut) => (
            "本集剪辑",
            ["检查剪辑节奏", "保留对白，调整画面", "检查前后衔接"],
        ),
        _ => (
            "分镜创作",
            ["优化本段运镜", "试两种近景，保留对白", "检查镜头衔接"],
        ),
    };
    let compact = h < 243.;
    let context = match s.current_target() {
        Target::Shot(_, _, _) => format!("片段 {:02} · {}", s.sequence().active + 1, s.shot().name),
        Target::Node(_, i) => s
            .board()
            .nodes
            .get(i)
            .map_or("画布".into(), |n| n.name.clone()),
        _ => {
            if subject == "画布创作" {
                s.board().title.clone()
            } else {
                s.book().title.clone()
            }
        }
    };
    let mut empty = el()
        .size(w, h)
        .child(icon("sparkle", 24., BLUE).absolute(0., 0.))
        .child(title(format!("一起完成{subject}"), 19., 0., 34.))
        .child(txt(trim(&context, 21), 12., MUTED, 0., 66.));
    for (i, label) in suggestions.into_iter().enumerate() {
        let hh = if compact { 33. } else { 49. };
        empty = empty.child(
            hit(format!("suggestion-{i}"), label, w, hh, move |s| {
                s.set_draft(label);
                match s.current_target() {
                    Target::Node(_, i) => s.quote(s.board().nodes[i].art),
                    Target::Shot(_, _, _) => s.quote(s.shot().sample()),
                    _ => {}
                }
            })
            .radius(11.)
            .fill(c(0x262628))
            .hover(c(0x303035))
            .child(txt(label, 13., 0xd6d6d9, 15., (hh - 19.) / 2.))
            .child(icon("arrow", 15., MUTED).absolute(w - 32., (hh - 15.) / 2.))
            .absolute(0., 99. + (hh + 9.) * i as f32),
        );
    }
    empty
}
fn composer(s: &Desk, w: f32, h: f32) -> El {
    let thread = &s.state().thread;
    let ready = !thread.input.text.trim().is_empty();
    let mut shell = el().size(w, h).radius(20.).fill(c(0x141416)).border(
        1.,
        c(if thread.input.focused {
            0x45454b
        } else {
            0x242426
        }),
    );
    let y = if let Some(pic) = thread.quoted {
        shell = shell.child(
            hit("unquote", "移除引用", 165., 29., |s| {
                s.active().thread.quoted = None;
                s.active().thread.bound = None;
            })
            .radius(7.)
            .fill(c(PAPER))
            .hover(c(0x363639))
            .child(s.img(pic, 3., 3., 31., 23., 5.))
            .child(txt(trim(s.display_name(pic), 8), 12., INK, 41., 6.))
            .child(icon("close", 12., MUTED).absolute(143., 8.))
            .absolute(15., 10.),
        );
        45.
    } else {
        17.
    };
    shell = shell.child(
        edit(
            "ask",
            &thread.input,
            |s| &mut s.active().thread.input,
            "输入想法、剧本或上传参考，/ 使用技能，@ 添加素材",
            w - 32.,
            (h - y - 48.).max(24.),
            14.,
        )
        .on_submit(|s: &mut Desk, tx| {
            s.send();
            tx.instant()
        })
        .absolute(16., y),
    );
    for (i, (ic, n, x)) in [
        ("add", "添加参考", 14.),
        ("prompt", "技能", 49.),
        ("cube", "模型", 116.),
        ("at", "引用素材", 183.),
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = tool(format!("composer-{i}"), ic, n, 28., 30., move |s| {
            s.dialog = match i {
                1 => Dialog::Skills,
                2 => Dialog::Settings(0),
                _ => Dialog::ChatReference,
            }
        });
        if i == 1 || i == 2 {
            b = hit(format!("composer-text-{i}"), n, 63., 30., move |s| {
                s.dialog = if i == 1 {
                    Dialog::Skills
                } else {
                    Dialog::Settings(0)
                }
            })
            .radius(7.)
            .hover(c(PAPER))
            .child(icon(ic, 16., INK).absolute(6., 7.))
            .child(txt(n, 12., INK, 27., 6.));
        }
        shell = shell.child(b.absolute(x, h - 46.))
    }
    shell.child(
        hit("submit-chat", "发送", 33., 33., |s| s.send())
            .center()
            .fill(c(if ready { INK } else { 0x333336 }))
            .radius(17.)
            .hover(c(if ready { 0xdddddd } else { 0x444446 }))
            .child(icon("send", 18., if ready { BLACK } else { MUTED }))
            .absolute(w - 48., h - 48.),
    )
}
fn reply(s: &Desk, w: f32, h: f32) -> El {
    let msg = &s.state().thread;
    let target = msg.target;
    let shooting = target != Target::Chat;
    let mut body = el().size(w, h);
    let iw = (msg.sent.chars().count() as f32 * 14.
        + if msg.sent_ref.is_some() { 72. } else { 36. })
    .min(w - 4.);
    let mut question = rect(w - iw, 0., iw, 45., 12., 0x303033);
    if let Some(pic) = msg.sent_ref {
        question = question.child(s.img(pic, 7., 7., 34., 31., 6.));
    }
    let x = if msg.sent_ref.is_some() { 50. } else { 15. };
    question = question.child(txt(
        trim(&msg.sent, ((iw - x - 8.) / 14.) as usize),
        14.,
        INK,
        x,
        12.,
    ));
    body = body
        .child(question)
        .child(icon("sparkle", 21., BLUE).absolute(0., 69.))
        .child(title("导演助手", 14., 30., 69.));
    let (a, b, copy, cta) = match target {
        Target::Node(_, _) => (
            "暖色侧光",
            "冷色倒影",
            "保留人物与原始素材，先比较两种光线。",
            "检查试拍内容",
        ),
        Target::Shot(_, _, _) => (
            "固定近景",
            "缓慢前推",
            "保留对白与原时长，两个候选会回到原片段。",
            "检查试拍内容",
        ),
        Target::Chat => (
            "从动作开始",
            "用声音开场",
            "从人物动作或画外音切入，选一个方向继续。",
            "带到短剧工作室",
        ),
    };
    let top = h - 66.;
    body = body.child(label(copy, 13., LESS).w(w).wrap().absolute(0., 105.));
    if top >= 195. {
        let thumb = ((w - 10.) / 2.).min(221.);
        let ph = (top - 146.).min(104.);
        for (i, txt) in [a, b].into_iter().enumerate() {
            let art = if shooting { TAKES[i] } else { [0, 1][i] };
            body = body.child(
                hit(format!("proposal-{i}"), txt, thumb, ph, move |s| {
                    s.dialog = Dialog::Asset(art)
                })
                .child(s.img(art, 0., 0., thumb, ph, 9.))
                .child(
                    box_at(0., 0., thumb, ph)
                        .radius(9.)
                        .gradient(Color::TRANSPARENT, c(BLACK).alpha(0.85)),
                )
                .child(title(txt, 12., 10., ph - 26.))
                .absolute(i as f32 * (thumb + 10.), 136.),
            );
        }
    }
    body.child(
        btn("check-proposal", cta, w.min(452.), 39., true, move |s| {
            if shooting {
                s.dialog = Dialog::Plan(target)
            } else {
                let msg = s.state().thread.sent.clone();
                s.section(Section::Studio);
                s.home.writing = 1;
                s.home.script = TextEdit::new(msg);
            }
        })
        .absolute(0., top.max(151.)),
    )
}
