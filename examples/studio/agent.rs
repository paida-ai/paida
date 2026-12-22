//! A conversation belongs to a document. The request keeps its explicit target when the director moves on.
use super::*;

pub fn chat(s: &Desk, w: f32, h: f32) -> El {
    let ww = (w - 88.).min(795.);
    let x = (w - ww) * 0.5;
    let thread = &s.state().thread;
    let mut body = el()
        .size(w, h)
        .fill(c(CANVAS))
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
    body.child(
        center("本机设计预览，助手使用示例回复", font::MICRO, MUTED, w, 20.).absolute(0., h - 35.),
    )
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
        .radius(radius::PANEL)
        .fill(c(PANEL))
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
        );
    let input_h = if h < 620. { 114. } else { 164. };
    let pos = h - input_h - 25.;
    let content = if s.state().thread.response {
        let bh = (pos - 76.).min(378.);
        reply(s, w - 42., bh).absolute(21., pos - bh - 16.)
    } else {
        welcome(s, w - 42., (pos - 84.).min(256.)).absolute(21., ((pos - 218.) * 0.53).max(62.))
    };
    outer
        .child(content)
        .child(composer(s, w - 12., input_h).absolute(6., pos))
        .child(
            center("设计预览，使用本机样片", font::DETAIL, PLACEHOLDER, w, 19.)
                .absolute(0., h - 23.),
        )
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
    let mut empty = el().size(w, h);
    let chosen = s.current_target() != Target::Chat;
    let heading = if chosen {
        format!("一起完成{subject}")
    } else {
        "让导演助手为你工作".into()
    };
    empty = empty.child(box_at(0., 0., w, 35.).center().child(caption(
        heading,
        19.,
        font::MEDIUM,
        DARK_TEXT,
    )));
    if chosen {
        empty =
            empty.child(center(trim(&context, 21), font::CAPTION, MUTED, w, 23.).absolute(0., 34.))
    }
    for (i, name) in suggestions.into_iter().enumerate() {
        let hh = if compact { 33. } else { 36. };
        let width = ((name.chars().count() as f32 * 13. + 70.).max(191.) + 16.).min(w - 8.);
        empty = empty.child(
            hit(format!("suggestion-{i}"), name, width, hh, move |s| {
                s.set_draft(name);
                match s.current_target() {
                    Target::Node(_, j) => s.quote(s.board().nodes[j].art),
                    Target::Shot(_, _, _) => s.quote(s.shot().sample()),
                    _ => {}
                }
            })
            .radius(hh / 2.)
            .fill(c(INPUT.mix(LAYER, 0.46)))
            .border(space::HAIR, c(EDGE))
            .hover(c(ROW.hover))
            .press_scale(duration::PRESS_SCALE)
            .child(
                icon(["person", "filmstrip", "sparkle"][i], 16., INK).absolute(
                    (width - name.chars().count() as f32 * 13. - 26.) / 2.,
                    (hh - 16.) / 2.,
                ),
            )
            .child(center(name, font::BODY, INK, width - 25., hh).absolute(24., 0.))
            .absolute(
                (w - width) * 0.5,
                if chosen { 71. } else { 56. } + (hh + space::XS) * i as f32,
            ),
        );
    }
    empty
}
pub fn permission(s: &Desk, w: f32) -> El {
    let mut body = el().size(w, 210.);
    for (i, (ic, title, desc)) in [
        (
            "hand",
            "请求批准",
            "先查看试拍对象、参考素材和用量，再手动确认。",
        ),
        (
            "bubble",
            "仅讨论",
            "可以讨论创意和镜头，隐藏助手提交试拍的入口。",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = s.observe_only == (i == 1);
        body = body.child(
            hit(format!("approval-mode-{i}"), title, w, 76., move |s| {
                s.observe_only = i == 1;
                s.dismiss()
            })
            .role("radio")
            .checked(selected)
            .fill(c(if selected { ACCENT_SOFT } else { CARD }))
            .border(space::HAIR, c(if selected { FIELD.focus } else { EDGE }))
            .radius(radius::MENU)
            .hover(c(ROW.hover))
            .child(icon(ic, 19., INK).absolute(14., 16.))
            .child(caption(title, font::CONTROL, font::MEDIUM, INK).absolute(44., 14.))
            .child(txt(desc, font::CAPTION, LESS, 44., 41.))
            .child(
                icon(
                    if selected { "done" } else { "circle" },
                    16.,
                    if selected { BLUE } else { MUTED },
                )
                .absolute(w - 33., 16.),
            )
            .absolute(0., i as f32 * 85.),
        );
    }
    body.child(txt(
        "不会更改系统权限或授予助手配置模型的权限。",
        font::CAPTION,
        MUTED,
        0.,
        184.,
    ))
}
fn composer(s: &Desk, w: f32, h: f32) -> El {
    let thread = &s.state().thread;
    let ready = !thread.input.text.trim().is_empty();
    let mut shell = el()
        .size(w, h)
        .radius(radius::PANEL)
        .fill(c(INPUT))
        .elevation(BUTTON_SHADOW)
        .border(
            1.,
            c(if thread.input.focused {
                EDGE_STRONG
            } else {
                LAYER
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
            .hover(c(HOVER))
            .child(s.img(pic, 3., 3., 31., 23., 5.))
            .child(txt(trim(s.display_name(pic), 8), 12., INK, 41., 6.))
            .child(icon("close", 12., MUTED).absolute(143., 8.))
            .absolute(15., 10.),
        );
        45.
    } else {
        17.
    };
    let input = text_input(&thread.input, TextStyle::new(font::CONTROL, font::NORMAL))
        .key("ask")
        .label("对话输入")
        .on_edit(|s: &mut Desk| &mut s.active().thread.input)
        .placeholder(
            "输入想法、剧本或上传参考，支持“/”使用技能，@ 添加主体，和导演助手一起创作",
            c(PLACEHOLDER),
        )
        .caret(c(BLUE), c(SELECTION))
        .color(c(INK))
        .on_key_preview(|s: &mut Desk, k, tx| {
            let draft = &s.state().thread.input;
            if draft.is_composing() {
                return false;
            }
            if let Key::Text(ch) = &k.key
                && !k.mods.ctrl
                && !k.mods.cmd
            {
                if ch == "@" || ch == "＠" {
                    s.dialog = Dialog::ChatReference;
                    tx.instant();
                    return true;
                }
                if ch == "/" && draft.text.trim().is_empty() {
                    s.dialog = Dialog::Skills;
                    tx.instant();
                    return true;
                }
            }
            false
        })
        .on_submit(|s: &mut Desk, tx| {
            s.send();
            tx.instant()
        });
    shell = shell.child(
        text_viewport("chat-viewport", input, w - 32., (h - y - 48.).max(24.)).absolute(16., y),
    );
    let bar = h - 49.;
    let permission = if s.observe_only {
        "仅讨论"
    } else {
        "请求批准"
    };
    for (i, (glyph, name)) in [
        ("add", "添加参考素材"),
        ("sliders", "创作设置"),
        ("hand", permission),
    ]
    .into_iter()
    .enumerate()
    {
        shell = shell.child(
            tool(
                format!("composer-{i}"),
                glyph,
                name,
                metrics::HIT,
                metrics::HIT,
                move |s| {
                    s.dialog = match i {
                        0 => Dialog::ChatReference,
                        1 => Dialog::Settings(2),
                        _ => Dialog::Approval,
                    };
                },
            )
            .absolute(space::MD + 36. * i as f32, bar),
        );
    }
    if w > 357. {
        shell = shell.child(
            tool(
                "composer-skills",
                "prompt",
                "选择创作技能",
                metrics::HIT,
                metrics::HIT,
                |s| s.dialog = Dialog::Skills,
            )
            .absolute(124., bar),
        );
    }
    let pos = if w > 357. { (w - 204.).max(160.) } else { 128. };
    let width = (w - 86. - pos).clamp(74., 123.);
    let model = hit(
        "composer-model",
        "选择生成服务",
        width,
        metrics::HIT,
        |s| s.dialog = Dialog::Settings(0),
    )
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .child(caption("生成服务", font::BODY, font::MEDIUM, INK).absolute(9., 6.))
    .child(icon("drop", 14., LESS).absolute(width - 23., 9.));
    shell = shell.child(motion::hint(model, "composer-model", "选择生成服务").absolute(pos, bar));
    shell = shell.child(
        tool(
            "composer-3",
            "at",
            "引用主体与资产",
            metrics::HIT,
            metrics::HIT,
            |s| s.dialog = Dialog::ChatReference,
        )
        .absolute(w - 83., bar),
    );
    shell.child(
        hit("submit-chat", "发送", 33., 33., |s| s.send())
            .center()
            .fill(c(if ready { INK } else { SLOT }))
            .radius(17.)
            .hover(c(if ready { EMPHASIS_HOVER } else { PRESSED }))
            .child(icon("send", 18., if ready { ON_PRIMARY } else { MUTED }))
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
    let mut question = rect(w - iw, 0., iw, 45., 12., SLOT);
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
        .child(title("导演助手", font::CONTROL, 30., 69.));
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
        Target::Chat | Target::Generation(_, _) => (
            "从动作开始",
            "用声音开场",
            "从人物动作或画外音切入，选一个方向继续。",
            "带到短剧工作室",
        ),
    };
    let top = h - 66.;
    body = body.child(label(copy, font::BODY, LESS).w(w).wrap().absolute(0., 105.));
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
                        .gradient(Color::TRANSPARENT, c(MEDIA).alpha(0.85)),
                )
                .child(caption(txt, font::CAPTION, font::BOLD, ON_MEDIA).absolute(10., ph - 26.))
                .absolute(i as f32 * (thumb + 10.), 136.),
            );
        }
    }
    if shooting && s.observe_only {
        return body.child(txt(
            "仅讨论模式 · 不会提交试拍",
            font::BODY,
            LESS,
            0.,
            top.max(151.),
        ));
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
