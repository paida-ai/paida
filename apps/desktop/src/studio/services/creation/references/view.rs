use super::*;
use paida_ui::{controls, glyph::icon, paint::*, tokens::*};
use rune::{El, Key, KeyEvent, SurfaceFit, col, el, row};

fn item_button(
    key: &str,
    name: &str,
    w: f32,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    controls::action(key, name, w, metrics::HIT, act)
        .disabled(!enabled)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(if enabled { SLOT } else { LAYER }))
        .hover_fill(c(if enabled { ROW.hover } else { LAYER }))
        .press_fill(c(if enabled { ROW.pressed } else { LAYER }))
        .center()
        .child(label(name, font::CAPTION, if enabled { INK } else { DISABLED }).truncate())
}

fn visual(s: &Studio, item: &RefItem, w: f32, h: f32) -> El {
    let tile = el()
        .size(w, h)
        .clip_rounded(radius::SMALL)
        .fill(c(LAYER))
        .center();
    if item.kind == RefKind::Image {
        let mut pinned = s.gen_ui.creation.previews.borrow_mut();
        let handle = pinned.entry(item.id).or_insert_with(|| {
            s.pictures
                .load_resized(item.bytes.clone(), [118., 90.], 1., SurfaceFit::Fill)
        });
        if s.snapshot {
            let _ = handle.wait();
        }
        tile.pixels_fit(handle.pixels(), SurfaceFit::Fill)
    } else if let Some(path) = &item.preview {
        let handle = s
            .pictures
            .file_resized(path, [w * 2., h * 2.], 1., SurfaceFit::Fill);
        if s.snapshot {
            let _ = handle.wait();
        }
        tile.pixels_fit(handle.pixels(), SurfaceFit::Fill)
    } else {
        let name = match item.kind {
            RefKind::Image => "image",
            RefKind::Video => "video",
            RefKind::Audio => "volume",
        };
        tile.child(icon(name, 17., LESS))
    }
}

fn remove_button(key: &str, title: &str, id: u64) -> El {
    controls::action(key, title, 18., 18., move |s: &mut Studio, _| {
        let cs = &mut s.gen_ui.creation;
        if cs.last_frame.as_ref().is_some_and(|r| r.id == id) {
            cs.last_frame = None;
        } else {
            cs.refs.retain(|r| r.id != id);
        }
        s.on_creation_refs_changed();
    })
    .radius(9.)
    .fill(c(MEDIA).alpha(0.72))
    .hover_fill(c(MEDIA))
    .press_fill(c(MEDIA))
    .center()
    .child(icon("close", 11., ON_MEDIA))
}

fn frame_slot(s: &Studio, role: CreatePopover, item: Option<&RefItem>) -> El {
    let first = role == CreatePopover::First;
    let key = if first {
        "create-first-frame"
    } else {
        "create-last-frame"
    };
    let title = if first { "首帧" } else { "尾帧" };
    let enabled = available(s, role, RefKind::Image) > 0;
    let hint = if !enabled {
        format!("此模型不支持{title}")
    } else if let Some(r) = item {
        format!("替换{title} · {}", r.label)
    } else {
        format!("选择{title}")
    };
    let mut slot = controls::action(key, &hint, 56., 62., move |s: &mut Studio, _| {
        s.gen_ui.creation.popover = Some(role);
    })
    .disabled(!enabled)
    .radius(radius::CHIP)
    .fill(c(LAYER))
    .hover_fill(c(if enabled { ROW.hover } else { LAYER }))
    .press_fill(c(ROW.pressed));
    if let Some(item) = item {
        slot = slot.child(visual(s, item, 54., 42.).absolute(1., 1.));
    } else {
        slot =
            slot.child(icon("add", 15., if enabled { LESS } else { DISABLED }).absolute(20., 15.));
    }
    slot = slot.child(
        center(
            title,
            font::DETAIL,
            if enabled { INK } else { DISABLED },
            56.,
            18.,
        )
        .absolute(0., 42.),
    );
    let mut wrapper = el()
        .size(56., 62.)
        .child(paida_ui::hint::<Studio>(slot, key, &hint));
    if let Some(r) = item {
        wrapper = wrapper.child(
            remove_button(&format!("{key}-remove"), &format!("移除{title}"), r.id)
                .absolute(37., 1.),
        );
    }
    wrapper
}

fn numbered(cs: &CreationState, i: usize) -> String {
    let kind = cs.refs[i].kind;
    let number = cs.refs[..=i].iter().filter(|r| r.kind == kind).count();
    format!("{}{number}", kind.label())
}

pub(in crate::studio::services::creation) fn strip(
    s: &Studio,
    mut shell: El,
    top: f32,
    w: f32,
) -> (El, f32) {
    let cs = &s.gen_ui.creation;
    let mut left = 21.;
    if cs.keyframes() {
        shell =
            shell.child(frame_slot(s, CreatePopover::First, cs.refs.first()).absolute(left, top));
        let both = !cs.refs.is_empty() && cs.last_frame.is_some();
        shell = shell.child(
            controls::scaled_tool(
                "create-swap-frames",
                "swap",
                if both {
                    "交换首尾帧"
                } else {
                    "选择两张图片后可交换首尾帧"
                },
                [28.; 2],
                metrics::LABEL_ICON,
                if both {
                    controls::Style::Plain
                } else {
                    controls::Style::Disabled
                },
                |s: &mut Studio, _| {
                    s.gen_ui.creation.swap_frames();
                    s.on_creation_refs_changed();
                },
            )
            .absolute(left + 60., top + 14.),
        );
        shell = shell.child(
            frame_slot(s, CreatePopover::Last, cs.last_frame.as_ref()).absolute(left + 92., top),
        );
        return (shell, left + 158.);
    }
    let filter = if cs.expanded_input { cs.ref_filter } else { 0 };
    let shown = cs
        .refs
        .iter()
        .enumerate()
        .filter(|(_, r)| match filter {
            1 => r.kind == RefKind::Image,
            2 => r.kind == RefKind::Video,
            3 => r.kind == RefKind::Audio,
            _ => true,
        })
        .collect::<Vec<_>>();
    let cap = (((w - 320.) / 54.).floor() as usize).clamp(1, 6);
    let typed = resolve_selection(s).is_some_and(|(p, m)| shot_ui::typed(p, &m.id));
    for &(i, item) in shown.iter().take(cap) {
        let label = numbered(cs, i);
        let hint = format!("{} · {} · Shift + 方向键排序", label, item.label);
        let id = item.id;
        let key = format!("create-insert-{id}");
        let chip = controls::action(&key, &hint, 48., 62., move |s: &mut Studio, tx| {
            let cs = &mut s.gen_ui.creation;
            if typed && let Some(item) = cs.refs.iter().find(|r| r.id == id).cloned() {
                cs.insert_mention(&item);
                tx.focus("create-prompt", false);
            } else {
                cs.popover = Some(CreatePopover::CanvasRef);
            }
        })
        .radius(radius::SMALL)
        .fill(c(LAYER))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(visual(s, item, 46., 41.).absolute(1., 1.))
        .child(center(label, font::DETAIL, LESS, 48., 18.).absolute(0., 42.));
        shell = shell
            .child(paida_ui::hint::<Studio>(chip, &key, &hint).absolute(left, top))
            .child(
                remove_button(
                    &format!("create-ref-remove-{i}"),
                    &format!("移除 {}", item.label),
                    id,
                )
                .absolute(left + 30., top + 1.),
            );
        left += 54.;
    }
    let extra = shown.len().saturating_sub(cap);
    let empty = cs.refs.is_empty();
    let add = controls::action(
        "create-ref-slot",
        "添加或管理参考素材",
        48.,
        62.,
        |s: &mut Studio, _| {
            s.gen_ui.creation.popover = Some(CreatePopover::CanvasRef);
        },
    )
    .radius(radius::CHIP)
    .fill(c(LAYER))
    .hover_fill(c(ROW.hover))
    .press_fill(c(ROW.pressed))
    .rotate(if empty && !cs.expanded_input {
        -0.136
    } else {
        0.
    })
    .hover_scale(if s.shell.reduce_motion() { 1. } else { 1.06 })
    .border(space::HAIR, c(EDGE_SOFT))
    .center()
    .child(if extra > 0 {
        label(format!("+{extra}"), font::CAPTION, LESS)
    } else {
        icon("add", 17., MUTED)
    });
    shell = shell.child(
        paida_ui::hint::<Studio>(add, "create-ref-slot", "添加或管理参考素材")
            .absolute(left + 2., top),
    );
    (shell, left + 58.)
}

fn choose_file(kind: RefKind, role: CreatePopover, s: &mut Studio, tx: &mut Tx) {
    let title = format!("选择参考{}", kind.label());
    s.gen_ui.creation.popover = None;
    tx.open_files(
        rune::FileDialogOptions {
            title,
            ..Default::default()
        },
        move |s: &mut Studio, result, tx| match result {
            Ok(Some(paths)) => load(
                s,
                role,
                paths.iter().map(|path| Source::local(path, kind)).collect(),
                tx,
            ),
            Ok(None) => {}
            Err(_) => s.gen_ui.creation.error = Some("无法打开本机素材选择器".into()),
        },
    );
}

fn management(s: &Studio, mut list: El, w: f32, typed: bool) -> El {
    let cs = &s.gen_ui.creation;
    if cs.refs.is_empty() {
        return list;
    }
    list = list.child(label(
        if typed {
            "点名称插入 @ 与用途词 · Shift + 方向键排序"
        } else {
            "当前参考 · 同类顺序"
        },
        font::DETAIL,
        LESS,
    ));
    for (i, r) in cs.refs.iter().enumerate() {
        let id = r.id;
        let name = format!("{} · {}", numbered(cs, i), r.label);
        let mut entry = row()
            .size(w, metrics::HIT)
            .shrink_by(0.)
            .gap(space::XXS)
            .items_center()
            .child(item_button(
                &format!("create-mention-{id}"),
                &name,
                w - if typed { 157. } else { 100. },
                typed,
                move |s, tx| {
                    let cs = &mut s.gen_ui.creation;
                    if let Some(r) = cs.refs.iter().find(|r| r.id == id).cloned() {
                        cs.insert_mention(&r);
                        cs.popover = None;
                        tx.focus("create-prompt", false);
                    }
                },
            ));
        if typed {
            let hint = r.hint.unwrap_or("用途");
            let key = format!("create-purpose-{id}");
            let purpose = item_button(&key, hint, 52., true, move |s, _| {
                if let Some(item) = s.gen_ui.creation.refs.iter_mut().find(|item| item.id == id) {
                    let labels = item.kind.hints();
                    let next = item
                        .hint
                        .and_then(|hint| labels.iter().position(|v| *v == hint))
                        .map_or(0, |i| i + 1);
                    item.hint = labels.get(next).copied();
                }
            });
            entry = entry.child(paida_ui::hint::<Studio>(
                purpose,
                &key,
                "选择插入时附带的用途提示词",
            ));
        }
        for (forward, text, side, enabled) in [
            (
                false,
                "left",
                "前移",
                cs.refs[..i].iter().any(|x| x.kind == r.kind),
            ),
            (
                true,
                "right",
                "后移",
                cs.refs[i + 1..].iter().any(|x| x.kind == r.kind),
            ),
        ] {
            entry = entry.child(controls::scaled_tool(
                &format!("create-move-{id}-{forward}"),
                text,
                &format!("{}{}", side, numbered(cs, i)),
                [30.; 2],
                metrics::LABEL_ICON,
                if enabled {
                    controls::Style::Plain
                } else {
                    controls::Style::Disabled
                },
                move |s: &mut Studio, _| s.gen_ui.creation.reorder(id, forward),
            ));
        }
        entry = entry.child(remove_button(
            &format!("create-remove-item-{id}"),
            &format!("移除 {name}"),
            id,
        ));
        list = list.child(entry);
    }
    list
}

pub(in crate::studio::services::creation) fn picker(
    s: &Studio,
    role: CreatePopover,
    w: f32,
    h: f32,
) -> El {
    let cs = &s.gen_ui.creation;
    let typed = resolve_selection(s).is_some_and(|(p, m)| shot_ui::typed(p, &m.id));
    let mut list = col()
        .key("create-materials")
        .size(w, h)
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);
    let name = match role {
        CreatePopover::First => "指定首帧 · 图片",
        CreatePopover::Last => "指定尾帧 · 图片",
        CreatePopover::Mentions => "插入素材引用",
        _ => "添加素材",
    };
    list = list.child(caption(name, font::BODY, font::MEDIUM, INK));
    if !cs.keyframes() && role == CreatePopover::Mentions {
        list = management(s, list, w, typed);
    }
    let kinds = if cs.keyframes() || cs.mode == CreateMode::Image || !typed {
        vec![RefKind::Image]
    } else {
        vec![RefKind::Image, RefKind::Video, RefKind::Audio]
    };
    let mut local = row().size(w, metrics::HIT).shrink_by(0.).gap(space::XS);
    let breadth = (w - (kinds.len() - 1) as f32 * space::XS) / kinds.len() as f32;
    for kind in kinds {
        let n = available(s, role, kind);
        let title = if n > 0 {
            format!("本机{} +{n}", kind.label())
        } else {
            format!("{}无空槽", kind.label())
        };
        let key = match kind {
            RefKind::Image => "create-pick-local",
            RefKind::Video => "create-pick-video",
            RefKind::Audio => "create-pick-audio",
        };
        local = local.child(item_button(key, &title, breadth, n > 0, move |s, tx| {
            choose_file(kind, role, s, tx)
        }));
    }
    list = list.child(local);
    if typed && !cs.keyframes() && cs.mode == CreateMode::Video {
        list = list.child(label(
            "参考视频仅发送画面，声音请单独添加",
            font::DETAIL,
            LESS,
        ));
    }
    if !cs.keyframes() && role != CreatePopover::Mentions {
        list = management(s, list, w, typed);
    }
    let mut count = 0;
    for (key, src) in
        cs.history
            .iter()
            .filter_map(|item| {
                Some((
                    format!("create-pick-history-{}", item.id),
                    Source::history(item)?,
                ))
            })
            .chain(
                s.session.board.nodes.values().filter_map(|n| {
                    Some((format!("create-pick-ref-{}", n.id), Source::canvas(s, n)?))
                }),
            )
    {
        if available(s, role, src.kind) == 0 {
            continue;
        }
        if count == 0 {
            list = list.child(label(
                "生成历史与当前画布 · 含已导出的 3D 机位",
                font::DETAIL,
                LESS,
            ));
        }
        let name = format!("{} · {}", src.kind.label(), src.label);
        list = list.child(item_button(&key, &name, w, true, move |s, tx| {
            load(s, role, vec![src.clone()], tx)
        }));
        count += 1;
    }
    if count == 0 {
        list = list.child(label(
            "当前画布和历史中暂无可添加的素材",
            font::DETAIL,
            MUTED,
        ));
    }
    if let Some((p, m)) = resolve_selection(s)
        && typed
    {
        let sid = p.id.clone();
        let mid = m.id;
        list = list.child(item_button(
            "create-pick-config",
            "设置当前模型",
            w,
            true,
            move |s, _| {
                s.gen_ui.creation.popover = None;
                s.open_media_model_settings(Some(sid.clone()), Some(mid.clone()));
            },
        ));
    }
    list
}

impl CreationState {
    pub(in crate::studio::services) fn handle_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if self.confirm_open
            || !e.mods.shift
            || self.keyframes()
            || !matches!(e.key, Key::Left | Key::Right | Key::Up | Key::Down)
        {
            return false;
        }
        let Some(focused) = tx.focused() else {
            return false;
        };
        let Some(id) = focused
            .strip_prefix("create-insert-")
            .or_else(|| focused.strip_prefix("create-mention-"))
            .and_then(|id| id.parse::<u64>().ok())
        else {
            return false;
        };
        self.reorder(id, matches!(e.key, Key::Right | Key::Down));
        tx.instant();
        true
    }
}
