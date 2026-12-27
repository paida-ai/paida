//! All launcher subviews share the same focus trap and reversible transition.
use super::*;
use paida_ui::dialog::Dialog as Modal;

pub(in crate::studio::shell) fn overlay(s: &Studio, body: El, w: f32, h: f32) -> El {
    let hub = &s.shell.hub;
    let Some(which) = hub.last else { return body };
    let (heading, width, height) = match which {
        Dialog::More => ("更多工具", 452., 294.),
        Dialog::Help => ("帮助与快捷键", 505., 454.),
        Dialog::DramaGuide => ("短剧创作指南", 500., 430.),
        Dialog::ProjectMemory => ("项目记忆", 552., 466.),
        Dialog::Inspiration => ("灵感库", 688., 494.),
        Dialog::ShootingIdeas => ("创作建议", 480., 416.),
        Dialog::Skills(_) => ("创作技能", 480., 443.),
        Dialog::Files(_) => ("本地素材", 704., 538.),
        Dialog::Pick(Source::Director) => ("引用画布节点", 510., 484.),
        Dialog::Pick(_) => ("添加参考素材", 468., 222.),
        Dialog::Images(Scene) => ("图片转场景", 498., 378.),
        Dialog::Images(_) => ("局部修改", 498., 378.),
        Dialog::Style => ("画面风格", 428., 380.),
        Dialog::Aspect => ("画面比例", 428., 333.),
        Dialog::Subject => ("主体", 452., 294.),
        Dialog::Projects(_) => ("选择项目", 486., 441.),
    };
    let active = hub.dialog.is_some();
    let modal = Modal::new([w, h], [width, height], hub.transition.read(active));
    let f = modal.width;
    let g = modal.height;
    let window = modal
        .surface("intake-dialog", heading)
        .child(title(heading, font::TITLE, space::XL, space::XL))
        .child(
            controls::tool(
                "dismiss-hub",
                "close",
                "关闭",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, _| s.dismiss_hub(),
            )
            .absolute(f - 51., 19.),
        );
    let window = match which {
        Dialog::Help => help(window, f),
        Dialog::DramaGuide => drama_usage(window, f),
        Dialog::ProjectMemory => project::memory(s, window, f, g),
        Dialog::Inspiration => project::ideas(s, window, f, g),
        Dialog::ShootingIdeas => project::suggestions(s, window, f, g),
        Dialog::Files(source) => media_list(s, window, f, g, source),
        Dialog::Skills(source) => {
            let mut panel = window.child(txt(
                "选择后插入输入框，保存时不会发起生成。",
                font::CAPTION,
                LESS,
                24.,
                57.,
            ));
            for (i, name) in SKILLS.iter().enumerate() {
                panel = panel.child(
                    option(
                        format!("skill-{i}"),
                        name,
                        "prompt",
                        f - 48.,
                        move |s, tx| s.prompt_skill(source, i, tx),
                    )
                    .absolute(24., 85. + 48. * i as f32),
                );
            }
            panel
        }
        Dialog::Aspect | Dialog::Style => {
            let ratio = which == Dialog::Aspect;
            let selected = if ratio { hub.aspect } else { hub.style };
            let names: &[&str] = if ratio {
                &drama::ASPECTS
            } else {
                &drama::STYLES
            };
            let mut panel = window.child(txt(
                "在文末附上拍摄要求，保留原剧本。",
                font::CAPTION,
                LESS,
                24.,
                57.,
            ));
            for (i, name) in names.iter().enumerate() {
                panel = panel.child(
                    controls::select(
                        format!("intent-opt-{i}"),
                        name,
                        f - 48.,
                        41.,
                        selected == i,
                        move |s: &mut Studio, _| {
                            if ratio {
                                s.shell.hub.aspect = i;
                            } else {
                                s.shell.hub.style = i;
                            }
                            s.dismiss_hub();
                        },
                    )
                    .absolute(24., 89. + 48. * i as f32),
                );
            }
            panel
        }
        Dialog::Pick(source) => {
            let panel = window
                .child(
                    option(
                        "ref-file",
                        "从本机选择",
                        "import",
                        f - 48.,
                        move |s, tx| s.request_file(source, None, tx),
                    )
                    .absolute(24., 76.),
                )
                .child(
                    option(
                        "ref-folder",
                        "浏览素材文件夹",
                        "folder",
                        f - 48.,
                        move |s, tx| s.link_folder(source, tx),
                    )
                    .absolute(24., 132.),
                );
            if source == Source::Director {
                panel.child(node_rows(s, f - 48., g - 216., None).absolute(24., 196.))
            } else {
                panel
            }
        }
        Dialog::Images(tool) => {
            let info = if s.shell.home_visible {
                "导入图片后，在新画布上继续。"
            } else {
                "从当前画布选择图片，或导入一张新图。"
            };
            let panel = window
                .child(txt(info, font::BODY, LESS, space::XL, 61.))
                .child(
                    option(
                        "intake-image",
                        "选择本机图片",
                        "import",
                        f - 48.,
                        move |s, tx| s.request_file(Source::Canvas, Some(tool), tx),
                    )
                    .absolute(24., 98.),
                );
            if s.shell.home_visible {
                panel.child(
                    projects(s, f - 48., g - 195., Stage::Canvas, Some(tool)).absolute(24., 162.),
                )
            } else {
                panel.child(node_rows(s, f - 48., g - 185., Some(tool)).absolute(24., 162.))
            }
        }
        Dialog::More => {
            let mut panel = window;
            for (i, (name, ic)) in [
                ("局部修改", "brush"),
                ("从模板开始", "template"),
                ("添加导演手记", "prompt"),
            ]
            .into_iter()
            .enumerate()
            {
                panel = panel.child(
                    option(format!("extra-{i}"), name, ic, f - 48., move |s, tx| {
                        s.dismiss_hub();
                        match i {
                            0 => s.choose_tool(Retouch, tx),
                            1 => s.open_templates(),
                            _ => s.show_director(None),
                        }
                    })
                    .absolute(24., 84. + 54. * i as f32),
                );
            }
            panel
        }
        Dialog::Subject => {
            let mut panel = window;
            for (i, (tool, name, glyph)) in [
                (Role, "创建角色", "person"),
                (Place, "新建场景", "image"),
                (Template, "从模板开始", "template"),
            ]
            .into_iter()
            .enumerate()
            {
                panel = panel.child(
                    option(
                        format!("subject-{i}"),
                        name,
                        glyph,
                        f - 48.,
                        move |s, tx| s.choose_tool(tool, tx),
                    )
                    .absolute(24., 84. + 54. * i as f32),
                );
            }
            panel
        }
        Dialog::Projects(stage) => window
            .child(
                option("stage-new", "新建项目", "add", f - 48., move |s, _| {
                    s.launch(None, Intent::Go(stage))
                })
                .absolute(24., 72.),
            )
            .child(projects(s, f - 48., g - 158., stage, None).absolute(24., 132.)),
    };
    modal.show(body, window, active, Studio::dismiss_hub)
}

fn rows(w: f32, h: f32) -> El {
    rune::col()
        .key("intake-list")
        .size(w, h)
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::CONTROL)
}
fn option(
    key: impl Into<String>,
    name: &str,
    ic: &str,
    w: f32,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    controls::action(key, name, w, 43., run)
        .fill(c(CARD))
        .radius(radius::CONTROL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(icon(ic, metrics::TOOL_ICON, LESS).absolute(14., 12.))
        .child(txt(
            trim(name, ((w - 86.) / font::BODY) as usize),
            font::BODY,
            INK,
            46.,
            12.,
        ))
        .child(icon("right", 15., MUTED).absolute(w - 30., 14.))
}
fn projects(s: &Studio, w: f32, h: f32, stage: Stage, tool: Option<Tool>) -> El {
    let mut body = rows(w, h);
    let drama = s.shell.home_visible && s.shell.hub.section == Section::Drama;
    let mut recent = s.recent_indices(drama).take(40).peekable();
    if recent.peek().is_none() {
        return body.child(center("暂无最近项目", font::BODY, MUTED, w, 78.));
    }
    for i in recent {
        let path = &s.shell.recent[i];
        let target = path.clone();
        let title = s.title_for(path);
        body = body.child(option(
            format!("intake-project-{i}"),
            &title,
            "folder",
            w,
            move |s, _| {
                let intent = tool.map(Intent::PickImage).unwrap_or(Intent::Go(stage));
                s.launch(Some(target.clone()), intent);
            },
        ));
    }
    body
}
fn node_rows(s: &Studio, w: f32, h: f32, tool: Option<Tool>) -> El {
    let mut body = rows(w, h);
    let mut count = 0;
    for n in s
        .board
        .nodes
        .values()
        .rev()
        .filter(|n| tool.is_none() || n.image.is_some())
    {
        let id = n.id;
        let ic = match n.kind {
            Kind::Text => "text",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Audio => "wave",
            Kind::Stage3D => "stage3d",
            Kind::Timeline => "filmstrip",
        };
        let linked = s.shell.work.refs.contains(&id) && tool.is_none();
        let is_audio_pick = tool.is_none() && n.kind == Kind::Audio;
        let row_label = if is_audio_pick {
            format!("{}（音频 · 仅文字信息）", n.title)
        } else {
            n.title.clone()
        };
        let mut row = if is_audio_pick {
            controls::action(
                format!("mention-{id}"),
                row_label,
                w,
                43.,
                move |s: &mut Studio, tx| {
                    if linked {
                        s.shell.work.refs.retain(|v| *v != id);
                    } else {
                        s.add_reference(id);
                    }
                    s.dismiss_hub();
                    tx.focus("director-input", false);
                },
            )
            .fill(c(CARD))
            .radius(radius::CONTROL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(
                icon(if linked { "check" } else { ic }, metrics::TOOL_ICON, LESS)
                    .absolute(14., 12.),
            )
            .child(txt(
                trim(&n.title, ((w - 186.) / font::BODY).max(8.) as usize),
                font::BODY,
                INK,
                46.,
                12.,
            ))
            .child(
                caption("音频 · 仅文字信息", font::DETAIL, font::NORMAL, MUTED)
                    .max_w(104.)
                    .single_line()
                    .absolute(w - 134., 14.),
            )
            .child(icon("right", 15., MUTED).absolute(w - 30., 14.))
        } else {
            option(
                format!("mention-{id}"),
                &n.title,
                if linked { "check" } else { ic },
                w,
                move |s, tx| {
                    if let Some(tool) = tool {
                        s.edit_image(id, tool);
                    } else {
                        if linked {
                            s.shell.work.refs.retain(|v| *v != id);
                        } else {
                            s.add_reference(id);
                        }
                        s.dismiss_hub();
                        tx.focus("director-input", false);
                    }
                },
            )
        };
        if is_audio_pick {
            row = paida_ui::hint::<Studio>(
                row,
                &format!("mention-{id}"),
                "仅发送文字信息，不附带音频文件或路径",
            );
        }
        body = body.child(row);
        count += 1;
    }
    if count == 0 {
        body = body.child(center(
            if tool.is_some() {
                "当前画布还没有图片"
            } else {
                "当前画布还没有节点"
            },
            font::BODY,
            MUTED,
            w,
            79.,
        ));
    }
    body
}

fn media_list(s: &Studio, mut panel: El, w: f32, h: f32, source: Source) -> El {
    let files = &s.shell.hub.files;
    let folder = files
        .root
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|v| v.to_string_lossy().to_string())
        .unwrap_or_default();
    let note = if files.limited {
        format!("{folder} · 仅列出前 {} 项", files.paths.len())
    } else {
        format!("{folder} · {} 项", files.paths.len())
    };
    panel = panel
        .child(txt(trim(&note, 35), font::CAPTION, LESS, 24., 65.))
        .child(
            controls::button(
                "intake-change",
                "更换文件夹",
                109.,
                32.,
                false,
                true,
                move |s: &mut Studio, tx| s.choose_media_folder(source, tx),
            )
            .absolute(w - 133., 55.),
        );
    if files.loading() || files.message.is_some() || files.paths.is_empty() {
        let status = if files.loading() {
            "正在读取…"
        } else {
            files
                .message
                .as_deref()
                .unwrap_or("文件夹中没有可导入的图片或视频")
        };
        return panel.child(center(status, font::CONTROL, LESS, w, 64.).absolute(0., h / 2. - 32.));
    }
    let tw = (w - 48. - 3. * space::SM) / 4.;
    let th = (h - 176.) / 3.;
    for (i, path) in files
        .paths
        .iter()
        .skip(files.first)
        .take(files::PAGE)
        .enumerate()
    {
        let file = path.clone();
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let pic = Attachment { path: file.clone() };
        let control = controls::action(
            format!("media-{i}"),
            name.clone(),
            tw,
            th,
            move |s: &mut Studio, _| s.use_file(file.clone(), source, None),
        )
        .radius(radius::CONTROL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(
            pic.preview(s, tw, th - 31., radius::CONTROL)
                .absolute(0., 0.),
        )
        .child(txt(
            trim(&name, ((tw - 10.) / font::CAPTION) as usize),
            font::CAPTION,
            INK,
            4.,
            th - 25.,
        ));
        panel = panel.child(control.absolute(
            24. + (i % 4) as f32 * (tw + space::SM),
            103. + (i / 4) as f32 * (th + space::XXS),
        ));
    }
    let next = files.first + files::PAGE < files.paths.len();
    let previous = files.first > 0;
    panel
        .child(
            controls::button(
                "previous-files",
                "上一页",
                72.,
                32.,
                false,
                previous,
                |s: &mut Studio, _| {
                    let first = &mut s.shell.hub.files.first;
                    *first = first.saturating_sub(files::PAGE);
                },
            )
            .absolute(w - 184., h - 50.),
        )
        .child(
            controls::button(
                "next-files",
                "下一页",
                72.,
                32.,
                false,
                next,
                |s: &mut Studio, _| {
                    s.shell.hub.files.first += files::PAGE;
                },
            )
            .absolute(w - 102., h - 50.),
        )
        .child(txt(
            match source {
                Source::Canvas => "选择一项放入画布",
                Source::Director => "选择一项导入并引用",
                _ => "选择一项作为参考",
            },
            font::BODY,
            LESS,
            24.,
            h - 43.,
        ))
}

fn help(mut panel: El, w: f32) -> El {
    let command = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    for (i, (name, binding)) in [
        ("新建画布", format!("{command} N")),
        ("打开项目", format!("{command} ⇧ O")),
        ("保存项目", format!("{command} S")),
        ("创建节点", "双击画布空白处".into()),
        ("框选节点", "在空白处左键拖动".into()),
        ("移动画布", "右键或按住空格拖动".into()),
        (
            "指针处缩放",
            if cfg!(target_os = "macos") {
                "Ctrl 或 ⌘ + 滚轮".into()
            } else {
                "Ctrl + 滚轮".into()
            },
        ),
        ("撤销", format!("{command} Z")),
        ("关闭浮层", "Esc".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 72. + 40. * i as f32;
        panel = panel
            .child(txt(name, font::CONTROL, INK, space::XL, y))
            .child(
                center(binding, font::CAPTION, LESS, 146., 30.)
                    .fill(c(CARD))
                    .radius(radius::ELEMENT)
                    .absolute(w - 170., y - 4.),
            );
    }
    panel
}

fn drama_usage(mut panel: El, w: f32) -> El {
    for (index, (glyph, title, details)) in [
        (
            "book",
            "准备剧本与分镜",
            "点击底部加号，放置剧本和分镜故事板。在左侧查看分镜。",
        ),
        (
            "assets",
            "制作角色与场景",
            "在角色、场景节点导入图片，或选择媒体模型生成候选。",
        ),
        (
            "stage3d",
            "排演和拍摄",
            "进入 3D 导演台摆放角色、安排机位，拍照或导出预演。",
        ),
        (
            "video",
            "选择创作模式",
            "指定首尾帧，或按类型引用图片、无声画面与声音。确认后再发送。",
        ),
        (
            "filmstrip",
            "选片与剪辑",
            "设置主候选，在多轨剪辑器添加素材。剪辑顺序与项目同步。",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 70. + index as f32 * 66.;
        panel = panel
            .child(
                rect(24., y, 38., 38., radius::ELEMENT, ROW.hover)
                    .center()
                    .child(icon(glyph, 19., INK)),
            )
            .child(txt(title, font::NAV, INK, 76., y))
            .child(txt(details, font::CAPTION, LESS, 76., y + 20.).max_w((w - 98.).max(150.)));
    }
    panel
}
