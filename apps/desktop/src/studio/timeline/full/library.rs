//! All choices come from the live project. A local import populates the
//! asset list, where the user can decide which clip belongs in the cut.
use super::*;

const MEDIA: &[&str] = &[
    "mp4", "m4v", "mov", "webm", "mkv", "wav", "mp3", "m4a", "ogg", "flac", "aac",
];

pub(super) fn drop_zone(s: &Studio, root: El) -> El {
    if s.timeline.export.open || s.timeline.screen.menu.is_some() {
        return root;
    }
    root.accepts_extensions(MEDIA)
        .on_drop_files(import)
        .on_drop_rejected(|s: &mut Studio, _, tx| {
            s.session
                .jobs
                .note("剪辑器支持拖入本地视频或声音，图片请先放入画布");
            tx.instant();
        })
}

fn import(s: &mut Studio, files: &[PathBuf], tx: &mut Tx) {
    if !expanded(s) || s.timeline.export.open || s.timeline.screen.menu.is_some() {
        return;
    }
    let mut tab = None;
    for file in files {
        let extension = file
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !MEDIA.contains(&extension.as_str()) {
            s.session
                .jobs
                .note("请选择视频或声音文件，图片请先放入画布");
            return;
        }
        tab.get_or_insert(if paida_core::audio::is_audio_extension(&extension) {
            Choice::Audio
        } else {
            Choice::Video
        });
    }
    if let Some(tab) = tab {
        s.timeline.screen.switch(tab);
        s.import_paths(None, files);
        tx.wake_after(std::time::Duration::from_millis(40));
    }
}

pub(super) fn upload(s: &mut Studio, id: Id, tx: &mut Tx) {
    let root = s.root.clone();
    let page = s.board.active_canvas_id();
    let options = rune::FileDialogOptions {
        title: "导入项目视频或声音".into(),
        ..Default::default()
    };
    tx.open_files(options, move |s: &mut Studio, result, tx| {
        if s.root != root
            || s.board.active_canvas_id() != page
            || !expanded(s)
            || s.timeline.owner != Some(id)
        {
            return;
        }
        match result {
            Ok(Some(files)) => import(s, &files, tx),
            Ok(None) => {}
            Err(_) => s.session.jobs.note("无法打开本地文件选择器"),
        }
    });
}

fn section(id: Id, key: &str, title: &str, action: Option<Action>, active: bool, x: f32) -> El {
    let label_color = if active {
        ink::INK
    } else if action.is_some() {
        ink::MUTED
    } else {
        ink::PLACEHOLDER
    };
    let tip = if action.is_none() {
        "字幕制作尚未接入"
    } else {
        title
    };
    let mut control =
        box_at(x, 8., 70., 38.)
            .radius(7.)
            .center()
            .child(label(title, 14., label_color));
    if active {
        control = control.child(rect(22., 36., 26., 2., 1., ink::INK));
    }
    card::button(id, key, tip, action, control)
}

fn search(s: &Studio, id: Id, w: f32) -> El {
    let query = &s.timeline.screen.query;
    let input = controls::edit(
        "timeline-search",
        query,
        |s: &mut Studio| {
            s.timeline.screen.page = 0;
            &mut s.timeline.screen.query
        },
        "搜索项目素材",
        w - 62.,
        22.,
        13.,
    );
    let mut field = box_at(16., 59., w, 34.)
        .radius(9.)
        .fill(c(ink::CONTROL))
        .border(
            1.,
            c(if query.focused {
                ink::ACTION.focus
            } else {
                ink::TRACK
            }),
        )
        .child(icon("search", 14., ink::MUTED).absolute(10., 10.))
        .child(input.single_line().absolute(30., 6.));
    if !query.text.is_empty() {
        field = field.child(card::button(
            id,
            "search-clear",
            "清空搜索",
            Some(Action::Full(Command::ClearSearch)),
            box_at(w - 30., 3., 28., 28.)
                .center()
                .radius(6.)
                .child(icon("close", 13., ink::MUTED)),
        ));
    }
    field
}

pub(super) fn panel(s: &Studio, id: Id, w: f32, h: f32) -> El {
    let editor = &s.timeline.screen;
    let tab = editor.tab;
    let sound = tab == Choice::Audio;
    let replace = matches!(tab, Choice::Replace(_));
    let collapse = editor.collapsed;
    let mut body = el()
        .size(w, h)
        .radius(14.)
        .clip_rounded(14.)
        .fill(c(ink::CARD))
        .key(format!("timeline-library-{id}"))
        .child(card::button(
            id,
            "library-toggle",
            if collapse {
                "展开资产库"
            } else {
                "收起资产库"
            },
            Some(Action::Full(Command::ToggleLibrary)),
            box_at(if collapse { 7. } else { w - 44. }, 11., 32., 32.)
                .radius(8.)
                .center()
                .child(icon(
                    if collapse { "right" } else { "left" },
                    15.,
                    ink::MUTED,
                )),
        ));
    if collapse {
        return body;
    }
    let filter = editor.available_only;
    let search_w = w - 118.;
    body = body
        .child(section(
            id,
            "picker-video",
            "资产库",
            Some(Action::Add(Choice::Video)),
            !sound,
            10.,
        ))
        .child(section(id, "captions", "字幕", None, false, 84.))
        .child(section(
            id,
            "picker-audio",
            "音乐库",
            Some(Action::Add(Choice::Audio)),
            sound,
            158.,
        ))
        .child(search(s, id, search_w))
        .child(card::button(
            id,
            "upload",
            "从本地上传视频或声音",
            Some(Action::Full(Command::Upload)),
            box_at(w - 92., 59., 76., 34.)
                .radius(9.)
                .center()
                .fill(c(ink::SELECTED))
                .child(label("＋ 上传", 13., ink::INK)),
        ))
        .child(card::button(
            id,
            "filter",
            if filter {
                "显示全部素材"
            } else {
                "只看可加入的素材"
            },
            Some(Action::Full(Command::ToggleFilter)),
            box_at(13., 103., 88., 30.).radius(7.).center().child(label(
                if filter {
                    "仅可添加 ✓"
                } else {
                    "全部素材"
                },
                13.,
                ink::MUTED,
            )),
        ))
        .child(
            label(
                if replace {
                    "替换当前片段"
                } else if sound {
                    "本画布声音 · 最多两轨"
                } else {
                    "项目视频"
                },
                12.,
                ink::MUTED,
            )
            .single_line()
            .absolute(w - if sound { 142. } else { 112. }, 110.),
        );
    let query = editor.query.text.trim().to_lowercase();
    let matches = picker::sources(s, tab)
        .into_iter()
        .filter(|item| {
            (!filter || item.blocked.is_none())
                && (query.is_empty() || item.node.title.to_lowercase().contains(&query))
        })
        .collect::<Vec<_>>();
    let per_page = (((h - 191.) / 60.).floor() as usize).max(1);
    let pages = matches.len().div_ceil(per_page).max(1);
    let page = editor.page.min(pages - 1);
    if matches.is_empty() {
        let message = if !query.is_empty() {
            "未找到匹配的素材"
        } else if filter {
            "没有更多可添加的素材"
        } else if sound {
            "暂无项目声音"
        } else {
            "暂无项目视频"
        };
        return body.child(box_at(0., (h + 110.) * 0.5, w, 34.).center().child(label(
            message,
            14.,
            ink::MUTED,
        )));
    }
    for (i, item) in matches
        .iter()
        .skip(page * per_page)
        .take(per_page)
        .enumerate()
    {
        body = body.child(picker::row(
            s,
            id,
            item,
            140. + 60. * i as f32,
            w - 32.,
            replace,
        ));
    }
    if pages > 1 {
        body = body
            .child(card::button(
                id,
                "picker-prev",
                "上一页",
                page.checked_sub(1).map(Action::Page),
                box_at(w / 2. - 75., h - 42., 32., 32.)
                    .radius(7.)
                    .center()
                    .child(icon("left", 15., ink::MUTED)),
            ))
            .child(
                box_at(w / 2. - 39., h - 42., 78., 32.)
                    .center()
                    .child(label(format!("{} / {pages}", page + 1), 12., ink::MUTED)),
            )
            .child(card::button(
                id,
                "picker-next",
                "下一页",
                (page + 1 < pages).then_some(Action::Page(page + 1)),
                box_at(w / 2. + 43., h - 42., 32., 32.)
                    .radius(7.)
                    .center()
                    .child(icon("right", 15., ink::MUTED)),
            ));
    }
    body
}
