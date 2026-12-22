//! Pinned generation dock. The local review prepares requests and never sends them.
use super::*;
use OptionList::*;
use creation::{LENGTHS, OptionList, RATIOS, STYLES};

pub fn view(s: &Desk, mode: Mode, w: f32, h: f32) -> El {
    let g = s.generator(mode);
    let wide = w >= 741.;
    let ready = !g.prompt.text.trim().is_empty();
    let y = h - 48.;
    let mut shell = rect(0., 0., w, h, radius::WINDOW, PANEL)
        .key("generation-dock")
        .elevation(POPOVER_SHADOW)
        .border(
            space::HAIR,
            c(if g.prompt.focused {
                FIELD.active
            } else {
                FIELD.normal
            }),
        );
    let mut left = 21.;
    for (i, &art) in g.references.iter().enumerate() {
        shell = shell.child(
            hit(
                format!("drop-material-{i}"),
                "移除参考",
                47.,
                61.,
                move |s| {
                    s.generator_mut(mode).references.remove(i);
                },
            )
            .radius(radius::SMALL)
            .child(s.img(art, 0., 0., 47., 61., 6.))
            .child(
                rect(29., 3., 15., 15., 7.5, MEDIA)
                    .fill(c(MEDIA).alpha(0.67))
                    .center()
                    .child(icon("close", 10., ON_MEDIA)),
            )
            .absolute(left, 20.),
        );
        left += 55.;
    }
    let limit = s.providers.list[s.provider_for(mode)]
        .saved
        .reference_limit()
        .min(5);
    if g.references.len() < limit {
        let empty = g.references.is_empty();
        let btn = hit(
            "generation-reference",
            "添加参考图",
            48.,
            64.,
            move |s| s.generator_mut(mode).pick(Material, left),
        )
        .radius(radius::CHIP)
        .center()
        .fill(c(LAYER))
        .hover(c(ROW.hover))
        .border(1., c(EDGE))
        .rotate(if empty { -0.136 } else { 0. })
        .hover_scale(if s.motion.slow { 1. } else { 1.06 })
        .child(icon("add", 17., MUTED));
        shell = shell.child(
            motion::hint(btn, "generation-reference", "添加参考图").absolute(left + 3., 19.),
        );
        left += 66.;
    }
    let brief = text_input(&g.prompt, TextStyle::new(font::CONTROL, font::NORMAL))
        .key("creation-brief")
        .label(if mode.video() {
            "视频提示词"
        } else {
            "图片提示词"
        })
        .wrap()
        .return_inserts_newline(true)
        .caret(c(BLUE), c(SELECTION))
        .color(c(INK))
        .placeholder(
            if mode.video() {
                "上传参考图，描述人物动作、镜头运动和场景变化。"
            } else {
                "上传参考图，输入文字或 @ 主体，描述你想生成的图片。"
            },
            c(PLACEHOLDER),
        )
        .on_edit(move |s: &mut Desk| &mut s.generator_mut(mode).prompt)
        .on_key_preview(move |s: &mut Desk, k, tx| {
            if s.generator(mode).prompt.is_composing() {
                return false;
            }
            if matches!(&k.key,Key::Text(v) if v=="@"||v=="＠") && !k.mods.ctrl && !k.mods.cmd {
                s.dialog = Dialog::Reference;
                tx.instant();
                return true;
            }
            if (k.mods.ctrl || k.mods.cmd) && k.key == Key::Enter {
                s.plan_creation(mode);
                tx.instant();
                return true;
            }
            false
        });
    let area = text_viewport("brief-viewport", brief, w - left - 65., (h - 75.).max(40.));
    shell = shell.child(area.absolute(left + 6., 19.)).child(
        tool(
            "expand-creation",
            if g.expanded { "collapse" } else { "expand" },
            if g.expanded {
                "收起输入区"
            } else {
                "展开输入区"
            },
            30.,
            30.,
            move |s| {
                let g = s.generator_mut(mode);
                g.expanded = !g.expanded;
            },
        )
        .absolute(w - 46., 15.),
    );
    let p = g.preset;
    let name = s.providers.name(s.provider_for(mode));
    let mut x = space::MD;
    let style = if p.style == 0 {
        "效果预设"
    } else {
        STYLES[p.style]
    };
    let quantity = mode.count(p.count);
    let size = p.format(mode);
    let len = format!("{}s", LENGTHS[p.length]);
    let compact_name = trim(name, 8);
    let mut pieces = vec![
        (
            Kind,
            mode.icon(),
            mode.title(),
            if wide { 102. } else { 93. },
        ),
        (
            Model,
            "settings",
            &compact_name,
            if wide { 142. } else { 128. },
        ),
        (Size, "fit", &size, if wide { 134. } else { 119. }),
        (Count, "layers", &quantity, if wide { 74. } else { 61. }),
    ];
    if mode.video() {
        pieces.push((Length, "clock", &len, if wide { 61. } else { 51. }));
    }
    pieces.push((Style, "palette", style, if wide { 102. } else { 79. }));
    for (kind, ic, title, width) in pieces {
        let open = g.popup.is_some_and(|(p, _)| p == kind);
        let tone = if kind == Kind { BRAND } else { INK };
        let anchor = x;
        let mut pill = hit(
            format!("creation-{kind:?}"),
            title,
            width,
            metrics::HIT,
            move |s| s.generator_mut(mode).pick(kind, anchor),
        )
        .radius(radius::ELEMENT)
        .fill(if open { c(LAYER) } else { Color::TRANSPARENT })
        .hover(c(ROW.hover))
        .child(icon(ic, 16., tone).absolute(6., 8.))
        .child(
            caption(title, font::CAPTION, font::MEDIUM, tone)
                .max_w(width - if kind == Kind { 42. } else { 26. })
                .single_line()
                .truncate_fade()
                .absolute(26., 7.),
        );
        if kind == Kind {
            pill = pill.child(icon("drop", 13., tone).absolute(width - 18., 10.));
        }
        if kind == Model {
            pill = motion::hint(pill, "creation-Model", name);
        }
        shell = shell.child(pill.absolute(x, y));
        x += width + space::XXS;
    }
    if w - x > 125. {
        shell = shell.child(txt("本机预览", font::MICRO, MUTED, w - 111., y + 8.));
    }
    shell.child(
        hit(
            "creation-send",
            if ready {
                "检查生成内容"
            } else {
                "请先输入提示词"
            },
            metrics::HIT,
            metrics::HIT,
            move |s| s.plan_creation(mode),
        )
        .radius(radius::TILE)
        .center()
        .fill(c(if ready {
            ACTION.normal
        } else {
            ACTION.disabled
        }))
        .hover(c(if ready { ACTION.hover } else { PRESSED }))
        .press_scale(duration::PRESS_SCALE)
        .child(icon("send", 17., if ready { ON_PRIMARY } else { MUTED }))
        .absolute(w - 48., y),
    )
}

struct Choice {
    code: usize,
    label: String,
    on: bool,
}
impl Choice {
    fn item(id: usize, name: String, active: bool) -> Self {
        Self {
            code: id,
            label: name,
            on: active,
        }
    }
}
fn choices(s: &Desk, mode: Mode, select: OptionList) -> Vec<Choice> {
    let g = s.generator(mode);
    let p = g.preset;
    let item = Choice::item;
    match select {
        Kind => [Mode::Image, Mode::Video]
            .into_iter()
            .map(|m| item(m.id(), m.title().into(), m == mode))
            .collect(),
        Model => s
            .providers
            .capable(mode.video())
            .map(|i| item(i, s.providers.name(i).to_owned(), s.provider_for(mode) == i))
            .chain([item(usize::MAX, "管理模型供应商".into(), false)])
            .collect(),
        Count => (1..=if mode.video() { 3 } else { 4 })
            .map(|i| item(i, mode.count(i), p.count == i))
            .collect(),
        Length => LENGTHS
            .iter()
            .enumerate()
            .map(|(i, d)| item(i, format!("{d} 秒"), p.length == i))
            .collect(),
        Style => STYLES
            .iter()
            .enumerate()
            .map(|(i, t)| item(i, (*t).into(), i == p.style))
            .collect(),
        Material => vec![
            item(0, "从资产库选择".into(), false),
            item(1, "选择本机图片".into(), false),
        ],
        Target => std::iter::once(item(usize::MAX, "新建画布".into(), false))
            .chain(
                s.boards
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, b)| item(i, b.title.clone(), false)),
            )
            .collect(),
        Size => vec![],
    }
}
fn apply(s: &mut Desk, mode: Mode, picker: OptionList, i: usize, tx: &mut Tx) {
    let g = s.generator_mut(mode);
    g.popup = None;
    match picker {
        Kind => s.open_creation(if i == 0 { Mode::Image } else { Mode::Video }),
        Model if i == usize::MAX => s.dialog = Dialog::Settings(0),
        Model => g.preset.supplier = Some(i),
        Count => g.preset.count = i,
        Length => g.preset.length = i,
        Style => g.preset.style = i,
        Material if i == 0 => s.dialog = Dialog::Reference,
        Material => local::choose(tx, s.linked_folder().cloned()),
        Target => s.place_creation(mode, (i != usize::MAX).then_some(i)),
        Size => {}
    }
}
pub fn options(s: &Desk, mode: Mode, picker: OptionList, at: [f32; 2], size: [f32; 2]) -> El {
    let items = choices(s, mode, picker);
    let (tw, th) = if picker == Size {
        (370., 189.)
    } else {
        let width = if matches!(picker, Target | Model) {
            232.
        } else {
            183.
        };
        (width, (items.len() as f32 * 36. + 12.).min(at[1] - 20.))
    };
    let [x, y] = [at[0].clamp(9., size[0] - tw - 9.), (at[1] - th).max(10.)];
    let mut content = overlay::popup(x, y, tw, th)
        .fill(c(MENU))
        .key("creation-choices")
        .role("dialog")
        .modal(true, move |s: &mut Desk| s.generator_mut(mode).popup = None);
    if picker == Size {
        let opts = s.generator(mode).preset;
        for (j, name) in ["画面比例", "清晰度"].into_iter().enumerate() {
            let y = 13. + 85. * j as f32;
            content = content.child(txt(name, font::CAPTION, LESS, space::MD, y));
            let labels: Vec<_> = if j == 0 {
                RATIOS.into_iter().collect()
            } else {
                mode.qualities().into_iter().collect()
            };
            let width = (tw - 32. + 6.) / labels.len() as f32 - 6.;
            for (i, tag) in labels.into_iter().enumerate() {
                let on = (if j == 0 { opts.ratio } else { opts.quality }) == i;
                content = content.child(
                    hit(format!("format-{j}-{i}"), tag, width, 34., move |s| {
                        let g = s.generator_mut(mode);
                        if j == 0 {
                            g.preset.ratio = i;
                        } else {
                            g.preset.quality = i;
                        }
                    })
                    .center()
                    .fill(c(if on { ACCENT_SOFT } else { SLOT }))
                    .hover(c(ROW.hover))
                    .border(space::HAIR, c(if on { BLUE } else { EDGE }))
                    .radius(radius::ELEMENT)
                    .child(label(tag, font::CAPTION, if on { INK } else { LESS }))
                    .absolute(space::MD + (width + 6.) * i as f32, y + 26.),
                );
            }
        }
        return content;
    }
    let max = (items.len() as f32 * 36. + 12. - th).max(0.);
    let offset = s.generator(mode).options_scroll.min(max);
    let mut list = box_at(6., 6., tw - 12., th - 12.)
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.generator_mut(mode).options_scroll = (offset - e.dy).clamp(0., max);
            tx.instant();
            true
        });
    for (index, item) in items.into_iter().enumerate() {
        let top = index as f32 * metrics::ROW - offset;
        if top < -36. || top > th - 12. {
            continue;
        }
        let id = item.code;
        let mut row = action(
            format!("entry-{picker:?}-{id}"),
            &item.label,
            tw - 12.,
            34.,
            move |s, tx| apply(s, mode, picker, id, tx),
        )
        .radius(radius::ELEMENT)
        .hover(c(SUBMENU.hover))
        .child(
            label(item.label, font::BODY, INK)
                .single_line()
                .max_w(tw - 56.)
                .truncate_fade()
                .absolute(11., 8.),
        );
        if item.on {
            row = row.child(icon("check", 16., BLUE).absolute(tw - 43., 9.));
        }
        list = list.child(row.absolute(0., top));
    }
    content.child(list)
}
