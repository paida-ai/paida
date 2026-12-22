//! The desktop landing screen belongs to the pinned tab only.
use super::*;

pub fn view(s: &Desk, w: f32, h: f32) -> El {
    let narrow = s.home.collapsed;
    let rail = if narrow {
        64.
    } else if w < 1080. {
        210.
    } else {
        260.
    };
    let rw = w - rail;
    let side = if rw < 920. { 26. } else { 40. };
    let inner = (rw - side * 2.).min(1430.);
    let x = (rw - inner) / 2.;
    let (area, bottom) = match s.home.section {
        Section::Create => creative(s, inner, h),
        Section::Studio => catalog::drama(s, inner, h),
        _ => catalog::browser(s, inner, h),
    };
    let limit = (bottom - h + 26.).max(0.);
    let body = rect(rail, 0., rw, h, 9., BG)
        .corners([9., 9., 0., 0.])
        .clip_rounded(8.)
        .key("home-view")
        .on_wheel(move |s: &mut Desk, e, tx| {
            if limit <= 0. {
                return false;
            }
            s.home.scroll = (s.home.scroll - e.dy).clamp(0., limit);
            tx.instant();
            true
        })
        .child(area.absolute(x, -s.home.scroll.min(limit)))
        .child(utilities(s, rw))
        .child(
            tool("help", "headset", "帮助与快捷键", 36., 36., |s| {
                s.dialog = Dialog::Help
            })
            .fill(c(0x222224))
            .border(1., c(EDGE))
            .absolute(rw - 39., h - 47.),
        );
    rect(0., BAR, w, h, 0., NAV)
        .child(nav(s, rail, h, narrow))
        .child(body)
}
fn nav(s: &Desk, w: f32, h: f32, small: bool) -> El {
    let mut rail = rect(0., 0., w, h, 0., NAV);
    let mark_btn = hit(
        "brand-home",
        "返回创作首页",
        if small { 40. } else { 125. },
        40.,
        |s| s.section(Section::Create),
    )
    .child(mark(27.).absolute(7., 8.));
    rail = rail.child(
        if small {
            mark_btn
        } else {
            mark_btn.child(caption("拍嗒 AI", 19., 690., INK).absolute(42., 7.))
        }
        .absolute(12., 14.),
    );
    rail = rail.child(
        tool(
            "side-toggle",
            "side",
            "收起或展开侧边栏",
            30.,
            30.,
            |s| s.home.collapsed = !s.home.collapsed,
        )
        .absolute(
            if small { 17. } else { w - 41. },
            if small { 67. } else { 22. },
        ),
    );
    if !small {
        rail = rail.child(
            hit("personal", "个人空间", w - 24., 32., |s| {
                s.dialog = Dialog::Project
            })
            .radius(8.)
            .border(1., c(0x2e2e30))
            .hover(c(0x232325))
            .child(
                rect(10., 6., 20., 20., 5., 0x7356f6)
                    .gradient(c(0xa592fd), c(0x6548eb))
                    .center()
                    .child(label("我", 11., INK)),
            )
            .child(txt("个人空间", 13.5, INK, 40., 6.))
            .child(icon("swap", 15., MUTED).absolute(w - 51., 9.))
            .absolute(12., 70.),
        );
    }
    let links = [
        ("home", "创作", Section::Create, 112.),
        ("compass", "探索", Section::Explore, 148.),
        ("toolkit", "AI 工具", Section::Tools, 184.),
        ("folder", "资产和主体", Section::Shelf, 220.),
        ("clip", "短剧工作室", Section::Studio, 362.),
        ("cut", "剪辑工作台", Section::Edit, 398.),
    ];
    for (ic, name, page, y) in links {
        let active = s.home.section == page;
        let mut entry = hit(format!("nav-{page:?}"), name, w - 24., 32., move |s| {
            s.section(page)
        })
        .fill(c(if active { 0x282829 } else { NAV }))
        .hover(c(0x29292a))
        .radius(9.)
        .child(
            icon(if active && ic == "home" { "homeOn" } else { ic }, 20., INK).absolute(10., 6.),
        );
        if small {
            entry = entry.help(name)
        } else {
            entry = entry.child(
                caption(name, 13.5, if active { 610. } else { 475. }, INK).absolute(40., 6.),
            );
        }
        rail = rail.child(entry.absolute(12., y));
    }
    for y in [262., 351.] {
        rail = rail.child(border(20., y, w - 40., 1.));
    }
    for (k, ic, name) in [(0, "image", "图片生成"), (1, "sound", "视频生成")] {
        let mut cell = hit(format!("quick-{k}"), name, w - 24., 32., move |s| {
            s.dialog = Dialog::Work(k)
        })
        .hover(c(0x232425))
        .radius(8.)
        .child(icon(ic, 20., 0x8ccefb).absolute(10., 6.));
        if !small {
            cell = cell
                .child(caption(name, 13.5, 540., 0xd5ecff).absolute(40., 6.))
                .child(icon("right", 13., 0x77787a).absolute(w - 51., 9.));
        } else {
            cell = cell.help(name)
        }
        rail = rail.child(cell.absolute(12., 273. + 36. * k as f32));
    }
    if h > 520. {
        rail = rail.child(
            tool("nav-config", "settings", "偏好设置", 36., 36., |s| {
                s.dialog = Dialog::Settings(0)
            })
            .absolute(if small { 14. } else { w - 51. }, h - 49.),
        );
        if !small {
            rail = rail.child(
                hit("service", "生成服务", 116., 36., |s| {
                    s.dialog = Dialog::Settings(0)
                })
                .child(icon("sliders", 16., LESS).absolute(10., 10.))
                .child(txt("生成服务", 13., LESS, 37., 9.))
                .hover(c(PAPER))
                .radius(8.)
                .absolute(12., h - 49.),
            );
        }
    }
    rail
}
fn utilities(s: &Desk, w: f32) -> El {
    let short = s.home.section == Section::Shelf || w < 850.;
    let width = if short { 134. } else { 249. };
    let mut top = box_at(w - width - 20., 20., width, 36.);
    if !short {
        top = top.child(
            hit("home-open", "打开项目", 104., 36., |s| {
                s.dialog = Dialog::Project
            })
            .radius(8.)
            .border(1., c(EDGE))
            .hover(c(PAPER))
            .child(icon("folder", 17., INK).absolute(12., 9.))
            .child(txt("打开项目", 13., INK, 38., 8.))
            .absolute(0., 0.),
        );
    }
    top.child(utility_bar(s).absolute(width - 134., 0.))
}
pub fn utility_bar(s: &Desk) -> El {
    let mut group = el()
        .size(134., 36.)
        .radius(8.)
        .fill(c(0x171718).alpha(0.9))
        .border(1., c(EDGE));
    for (i, (name, ic)) in [
        ("查找项目与素材", "search"),
        ("任务中心", "clock"),
        ("偏好设置", "settings"),
    ]
    .into_iter()
    .enumerate()
    {
        group = group.child(
            tool(format!("quick-action-{i}"), ic, name, 30., 30., move |s| {
                s.dialog = match i {
                    0 => Dialog::Search,
                    1 => Dialog::Tasks,
                    _ => Dialog::Settings(0),
                }
            })
            .absolute(3. + i as f32 * 29., 3.),
        );
    }
    if s.jobs.iter().any(|j| !j.finished) {
        group = group.child(rect(52., 6., 6., 6., 3., BLUE));
    }
    group.child(border(94., 10., 1., 16.)).child(
        hit("profile", "个人空间", 33., 33., |s| {
            s.dialog = Dialog::Project
        })
        .center()
        .child(avatar(24.))
        .absolute(97., 1.5),
    )
}
fn creative(s: &Desk, w: f32, h: f32) -> (El, f32) {
    let scale = ((h - 645.) / 243.).clamp(0., 1.);
    let y = 102. + 44. * scale;
    let ph = 152. + 60. * scale;
    let pw = (w * 0.578).clamp(530., 750.).min(w - 68.);
    let fx = (w - pw) * 0.5;
    let prompt_w = pw * 0.79;
    let skills_y = y + ph + 12. + 22. * scale;
    let tools_y = skills_y + 51. + 17. * scale;
    let th = 144. + 52. * scale;
    let history_y = tools_y + th + 13. + 27. * scale;
    let rows = if s.home.recents == 0 {
        s.boards.len() + s.projects.len()
    } else {
        s.chat_no + 2
    };
    let columns = cards_per_row(w);
    let bottom =
        history_y + 56. + rows.div_ceil(columns) as f32 * (w / columns as f32 * 0.56 + 36.);
    let mut body = el().size(w, bottom);
    let sides = [
        (4, fx - 190., y - 35., 136., 77.),
        (0, fx + pw - 50., y - 60., 137., 77.),
        (21, fx + pw - 30., y + ph - 96., 146., 82.),
    ];
    for (i, (a, x, top, ww, hh)) in sides.into_iter().enumerate() {
        let opacity = if i == 0 { 0.06 } else { 0.42 };
        body = body.child(s.img(a, x, top, ww, hh, 5.).layer_opacity(opacity));
    }
    body = body
        .child(audio_hint(fx - 200., y + 59.))
        .child(box_at(0., y - 120., w, ph + 150.).linear_gradient(
            std::f32::consts::PI,
            [
                (0., c(BG)),
                (0.27, c(BG).alpha(0.18)),
                (0.67, c(BG).alpha(0.23)),
                (1., c(BG)),
            ],
        ))
        .child(box_at(0., y - 67., w, 38.).center().child(caption(
            "你好，今天想拍点什么？",
            24.,
            555.,
            INK,
        )));
    let panel = box_at(fx, y, pw, ph)
        .radius(16.)
        .clip_rounded(16.)
        .gradient(c(0x212121), c(BG))
        .child(
            s.pics
                .dots(pw, ph, 19.)
                .absolute(0., 0.)
                .layer_opacity(0.73),
        )
        .child(
            box_at(0., 0., pw, ph)
                .radius(16.)
                .border_gradient(1., c(0x39393a), c(BG))
                .gradient(Color::TRANSPARENT, c(BG)),
        )
        .child(rect(13., 13., 5., 5., 2.5, 0x929292))
        .child(rect(23., 13., 5., 5., 2.5, 0x929292))
        .child(rect(33., 13., 5., 5., 2.5, 0x929292))
        .child(
            hit("new-board", "新建画布", 136., 52., |s| s.start())
                .radius(26.)
                .fill(c(0x242425))
                .border(1., c(0x373739))
                .hover(c(0x333337))
                .child(
                    rect(15., 14., 24., 24., 12., INK)
                        .center()
                        .child(icon("add", 16., BLACK)),
                )
                .child(title("新建画布", 16., 49., 14.))
                .absolute((pw - 136.) / 2., 38. + 38. * scale),
        )
        .child(composer(s, prompt_w).absolute((pw - prompt_w) / 2., ph - 56.));
    body = body
        .child(panel)
        .child(skill_row(w, skills_y, false))
        .child(quick_tools(s, w, th).absolute(0., tools_y))
        .child(history(s, w).absolute(0., history_y));
    (body, bottom)
}
fn audio_hint(x: f32, y: f32) -> El {
    let mut sound = rect(x, y, 143., 45., 5., SURF).layer_opacity(0.24);
    for i in 0..41 {
        let a = i as f32;
        let h = (a * 0.39).cos().abs() * (a * 1.31).sin().abs() * 21. + 3.;
        sound = sound.child(rect(9. + a * 3., 22. - h * 0.5, 1.5, h, 1., 0x75899b))
    }
    sound
}
fn composer(s: &Desk, w: f32) -> El {
    let ready = !s.home.idea.text.trim().is_empty();
    let mut field = el()
        .size(w, 52.)
        .fill(c(0x1c1c1d))
        .border(
            1.,
            c(if s.home.idea.focused {
                0x525256
            } else {
                0x2a2a2b
            }),
        )
        .radius(16.);
    let x = if let Some(pic) = s.home.reference {
        field = field.child(
            hit("remove-idea", "移除参考", 36., 30., |s| {
                s.home.reference = None
            })
            .child(s.pics.photo(pic, 36., 30., 5.))
            .absolute(9., 11.),
        );
        56.
    } else {
        16.
    };
    field
        .child(
            edit(
                "idea",
                &s.home.idea,
                |s| &mut s.home.idea,
                "输入想法、剧本，和导演助手一起创作",
                w - 95. - x,
                30.,
                14.,
            )
            .on_submit(|s: &mut Desk, tx| {
                s.kick_off();
                tx.instant()
            })
            .absolute(x, 16.),
        )
        .child(
            tool("ref-home", "at", "引用素材", 30., 30., |s| {
                s.dialog = Dialog::Reference
            })
            .absolute(w - 85., 11.),
        )
        .child(
            hit("send-idea", "发送创作想法", 29., 29., |s| {
                s.kick_off()
            })
            .center()
            .radius(15.)
            .fill(c(if ready { INK } else { 0x3c3c3e }))
            .hover(c(if ready { 0xdddddd } else { 0x414143 }))
            .child(icon("send", 18., if ready { BLACK } else { 0x767679 }))
            .absolute(w - 42., 11.),
        )
}
pub fn skill_row(w: f32, y: f32, drama: bool) -> El {
    let xs: [usize; 4] = if drama { [0, 2, 1, 4] } else { [0, 1, 2, 3] };
    let width = if w < 760. { 94. } else { 112. };
    let ww = width * 4. + 144.;
    let mut bar = box_at((w - ww) / 2., y, ww, 36.);
    let mut x = 0.;
    for index in xs {
        let name = SKILLS[index];
        let iw = width + if index == 1 { 20. } else { 0. };
        bar = bar.child(
            hit(format!("home-skill-{index}"), name, iw, 36., move |s| {
                s.set_draft(&format!("/ {name}  "))
            })
            .radius(18.)
            .border(1., c(0x252527))
            .fill(c(NAV))
            .hover(c(PAPER))
            .center()
            .child(label(format!("/  {name}"), 12.5, INK))
            .absolute(x, 0.),
        );
        x += iw + 8.;
    }
    bar.child(
        hit("skills-all", "更多技能", 92., 36., |s| {
            s.dialog = Dialog::Skills
        })
        .radius(18.)
        .border(1., c(0x252527))
        .fill(c(NAV))
        .hover(c(PAPER))
        .center()
        .child(label("更多技能  〉", 12.5, INK))
        .absolute(x, 0.),
    )
}
fn folder_illustration() -> El {
    let mut ill = el().size(71., 62.);
    for i in (0..3).rev() {
        let path = Shape::new().fill_svg(
            "M7 9Q8 4 12 4H21L26 10H47Q51 10 50 14L44 45Q43 48 40 48H5Q0 48 1 44Z",
            c(if i == 0 { 0x66bfff } else { 0x80c7ff }),
        );
        ill = ill.child(
            canvas(path.view_box(51., 50.))
                .size(51., 50.)
                .absolute(i as f32 * 8., i as f32 * 5.)
                .layer_opacity(if i == 0 { 0.93 } else { 0.54 }),
        );
    }
    ill.child(
        box_at(4., 18., 42., 29.)
            .gradient(c(0xa6e8ff).alpha(0.08), c(0xd9fbff).alpha(0.77))
            .radius(5.),
    )
}
fn quick_tools(s: &Desk, w: f32, h: f32) -> El {
    let side = h.min(w * 0.21);
    let mut strip = el().size(w, h);
    let folder = hit("local-folder", "关联本地文件夹", side, h, |s| {
        s.dialog = Dialog::Folder
    })
    .gradient(c(BG), c(0x222223))
    .hover(c(0x212124))
    .child(
        s.pics
            .dots(side, h, 15.)
            .absolute(0., 0.)
            .layer_opacity(0.65),
    )
    .border(1., c(0x292a2b))
    .child(
        center(
            if s.home.folders.is_empty() {
                "关联本地文件夹"
            } else {
                "本地素材文件夹"
            },
            15.,
            INK,
            side,
            24.,
        )
        .absolute(0., h * 0.10),
    )
    .child(
        center(
            if side > 175. {
                "直连文件夹、素材随取即用"
            } else {
                "素材随取即用"
            },
            12.,
            LESS,
            side,
            20.,
        )
        .absolute(0., h * 0.24),
    )
    .child(folder_illustration().absolute((side - 71.) / 2., h * 0.53));
    strip = strip.child(folder.absolute(0., 0.));
    for x in [0., side] {
        for y in [0., h] {
            strip = strip.child(rect(x - 1.8, y - 1.8, 3.6, 3.6, 2., 0xababaf));
        }
    }
    let gap = if w < 900. { 12. } else { 20. };
    let cw = (w - side - gap - 24.) / 3.;
    let ch = (h - 12.) / 2.;
    for (i, (ic, name, hint)) in TOOLS.into_iter().enumerate() {
        let badge_size = (ch - 44.).clamp(22., 32.);
        let badge_y = (ch * 0.14).clamp(7., 12.);
        let baseline = if ch > 78. { ch - 35. } else { ch - 30. };
        let prefix = 20. + 14. * name.chars().count() as f32;
        let mut card = hit(format!("work-{i}"), name, cw, ch, move |s| {
            s.dialog = Dialog::Work(i)
        })
        .radius(16.)
        .fill(c(0x1a1a1b))
        .hover(c(0x222225))
        .child(
            rect(14., badge_y, badge_size, badge_size, 7., 0x242426)
                .center()
                .child(icon(ic, 18., 0xc3c3c6)),
        )
        .child(caption(name, 14., 555., INK).absolute(14., baseline));
        if cw >= prefix + hint.chars().count() as f32 * 13. + 10. {
            card = card.child(txt(hint, 13., 0x868689, prefix, baseline + 1.));
        }
        strip = strip.child(card.absolute(
            side + gap + (i % 3) as f32 * (cw + 12.),
            (i / 3) as f32 * (ch + 12.),
        ));
    }
    strip
}
fn cards_per_row(w: f32) -> usize {
    ((w + 18.) / 184.).floor().clamp(3., 7.) as usize
}
pub fn history(s: &Desk, w: f32) -> El {
    let show = s.home.recents;
    let mut block = el()
        .size(w, 650.)
        .child(
            select(
                "recent-projects",
                "最近项目",
                80.,
                36.,
                show == 0,
                |s| s.home.recents = 0,
            )
            .absolute(0., 0.),
        )
        .child(
            select("recent-chats", "最近会话", 80., 36., show == 1, |s| {
                s.home.recents = 1
            })
            .absolute(88., 0.),
        )
        .child(
            hit("all-recent", "查看全部", 69., 36., move |s| {
                s.shelf(if show == 0 { 1 } else { 4 })
            })
            .center()
            .radius(8.)
            .hover(c(PAPER))
            .child(label("查看全部", 13., LESS))
            .absolute(w - 62., 0.),
        );
    let cols = cards_per_row(w);
    let cw = (w - (cols - 1) as f32 * 16.) / (cols as f32);
    let ch = cw * 0.5625;
    let entries = s.recents(show == 1);
    if entries.is_empty() {
        return block.child(
            btn("first-chat", "开始新对话", 125., 37., false, |s| {
                s.new_chat("")
            })
            .absolute(0., 58.),
        );
    }
    for (i, (pic, name, page)) in entries.into_iter().enumerate() {
        let cell = hit(
            format!("recent-{i}"),
            name.clone(),
            cw,
            ch + 34.,
            move |s| s.visit(page),
        )
        .radius(9.)
        .hover(c(0x202023))
        .child(s.img(pic, 0., 0., cw, ch, 8.))
        .child(
            icon(
                match page {
                    Page::Drama(_) => "clip",
                    Page::Canvas(_) => "frame",
                    _ => "sparkle",
                },
                14.,
                LESS,
            )
            .absolute(6., ch + 10.),
        )
        .child(txt(
            trim(&name, ((cw - 27.) / 12.) as usize),
            12.,
            LESS,
            26.,
            ch + 9.,
        ));
        block = block.child(cell.absolute(
            (i % cols) as f32 * (cw + 16.),
            52. + (i / cols) as f32 * (ch + 42.),
        ));
    }
    block
}

impl Desk {
    pub fn recents(&self, chats: bool) -> Vec<(usize, String, Page)> {
        if chats {
            return (0..self.chat_no)
                .rev()
                .map(|i| {
                    let key = Page::Chat(i);
                    let chat = &self.work[&key].thread;
                    (chat.sent_ref.unwrap_or(4), self.tab_name(key), key)
                })
                .collect();
        }
        let mut list = vec![];
        for (i, b) in self.boards.iter().enumerate().rev() {
            list.push((
                [4, 18, 2, 3].get(i).copied().unwrap_or(10),
                b.title.clone(),
                Page::Canvas(i),
            ));
        }
        list.reverse();
        for (i, b) in self.projects.iter().enumerate() {
            list.insert(
                if i == 0 { 1 } else { 0 },
                (if i == 0 { 0 } else { 12 }, b.title.clone(), Page::Drama(i)),
            );
        }
        let seen = self.tabs.recent_pages().collect::<Vec<_>>();
        list.sort_by_key(|(_, _, page)| seen.iter().position(|p| p == page).unwrap_or(usize::MAX));
        list
    }
}
