//! The single-shot and tiled editors share the same linked videos. Every
//! measurement is in board units until the last step, including hit targets.
use super::*;
use rune::{TextStyle, text_input};

#[derive(Clone)]
struct Slot {
    id: Option<Id>,
    label: String,
    action: Action,
}

// Only display the ordered inputs that the video review will pick. Connections
// to an unselected source stay visible as wires, not as promised uploads.
fn slots(s: &Studio, n: &Node) -> Vec<Slot> {
    use crate::studio::panel::composer;
    use paida_core::render::VideoMode;
    let prefs = s.draft.prefs_for(n.id);
    let mut slots = Vec::new();
    if prefs.is_some_and(|p| p.video_mode == VideoMode::FirstLastFrame) {
        let (start, end) = composer::keyframes::resolve_keyframes(s, n.id);
        for (id, label, first) in [(start, "首帧", true), (end, "尾帧", false)] {
            slots.push(Slot {
                id,
                label: label.into(),
                action: Action::Frame(first),
            });
        }
    } else {
        let images = composer::image_inputs(s, n).1;
        let videos = prefs.map_or(&[][..], |p| p.video_reference_ids.as_slice());
        let audio = prefs.map_or(&[][..], |p| p.audio_reference_ids.as_slice());
        for (kind, ids) in [("图", images.as_slice()), ("视频", videos), ("音频", audio)] {
            for (i, &id) in ids.iter().enumerate() {
                if s.board.has_link(id, n.id) {
                    slots.push(Slot {
                        id: Some(id),
                        label: format!("{kind} {}", i + 1),
                        action: Action::Reference,
                    });
                }
            }
        }
    }
    let mut text = s.session.ordered_text_inputs(n.id);
    s.draft.order_director_sources(n.id, &mut text);
    for (i, id) in text.into_iter().enumerate() {
        slots.push(Slot {
            id: Some(id),
            label: format!("文 {}", i + 1),
            action: Action::Video,
        });
    }
    slots
}

#[derive(Clone, Copy)]
struct Shot {
    story: Id,
    video: Id,
    scale: f32,
    index: usize,
}

impl Shot {
    fn button(self, key: &str, title: &str, area: [f32; 4], action: Action) -> El {
        let [x, y, w, h] = area.map(|d| d * self.scale);
        let key = format!("story-{key}-{}-{}", self.story, self.video);
        let button = controls::action(key.clone(), title, w, h, move |s: &mut Studio, tx| {
            s.run_story(self.story, self.video, action, tx)
        })
        .radius(radius::SMALL * self.scale)
        .hover(c(drama::ACTION.hover))
        .press(c(drama::ACTION.pressed));
        paida_ui::hint::<Studio>(button, &key, title).absolute(x, y)
    }

    fn prompt(self, s: &Studio, node: &Node, [x, y, w, h]: [f32; 4]) -> El {
        let state = &s.shell.work.production.stories;
        let z = self.scale;
        let placeholder = "描述你想要生成的短片内容，@引用素材";
        if state.editing(self.story, self.video) {
            let field = text_input(
                &state.input,
                TextStyle::new(font::CONTROL * z, font::NORMAL),
            )
            .key("story-prompt")
            .label("分镜片段提示词")
            .placeholder(placeholder, c(drama::PLACEHOLDER))
            .color(c(drama::INK))
            .caret(c(BLUE), c(SELECTION))
            .on_edit(|s: &mut Studio| &mut s.shell.work.production.stories.input)
            .on_focus_change(|s: &mut Studio, focus, tx| {
                if !focus && !s.shell.work.production.stories.input.is_composing() {
                    s.finish_story_edit(tx);
                }
            });
            return text_viewport("story-prompt-area", field, w * z, h * z).absolute(x * z, y * z);
        }
        let (text, tone) = if node.prompt.is_empty() {
            (placeholder, drama::PLACEHOLDER)
        } else {
            (node.prompt.as_str(), drama::INK)
        };
        self.button("edit", "编辑片段提示词", [x, y, w, h], Action::Edit)
            .clip_rounded(radius::SMALL * z)
            .child(label(text, font::CONTROL * z, tone).max_w(w * z).wrap())
    }

    fn plate(self, s: &Studio, n: &Node, area: [f32; 4]) -> El {
        let z = self.scale;
        let [_, _, w, h] = area;
        let loaded = n.roll.main().is_some();
        let mut plate = self
            .button(
                "preview",
                if loaded {
                    "预览当前片段"
                } else {
                    "打开关联视频"
                },
                area,
                Action::Play,
            )
            .fill(c(drama::STORY_PREVIEW))
            .clip_rounded(radius::ELEMENT * z)
            .center();
        if loaded {
            let width = w * z;
            let height = (width * 9. / 16.).min(h * z);
            plate = plate.child(assets::node_thumb(
                s,
                &s.session.root,
                true,
                n,
                width,
                height,
            ));
        } else {
            plate = plate.child(label("当前分镜暂无视频", font::BODY * z, drama::MUTED));
        }
        plate
    }

    fn add_refs(self, s: &Studio, n: &Node, area: [f32; 4]) -> El {
        let z = self.scale;
        let [x, y, w, b] = area;
        let mut row = box_at(x * z, y * z, w * z, b * z);
        let mut cursor = 0.;
        let refs = slots(s, n);
        let capacity = ((w + space::XS) / (b + space::XS)).floor().max(2.) as usize - 1;
        let visible = if refs.len() > capacity {
            capacity.saturating_sub(1)
        } else {
            capacity
        };
        for slot in refs.iter().take(visible) {
            let source = slot.id.and_then(|key| s.board.get(key));
            let help = source.map_or_else(
                || format!("选择{}", slot.label),
                |n| format!("{} · {}", slot.label, n.title),
            );
            let key = match slot.id {
                Some(id) => format!("ref-{id}"),
                None => format!(
                    "slot-{}",
                    if slot.action == Action::Frame(true) {
                        "first"
                    } else {
                        "last"
                    }
                ),
            };
            let mut ref_button = self
                .button(&key, &help, [cursor, 0., b, b], slot.action)
                .clip_rounded(radius::ELEMENT * z);
            if let Some(node) = source {
                let caption = center(&slot.label, font::MICRO * z, ON_MEDIA, b * z, 16. * z)
                    .fill(c(MEDIA).alpha(0.72))
                    .absolute(0., (b - 16.) * z);
                ref_button = ref_button
                    .child(assets::node_thumb(
                        s,
                        &s.session.root,
                        true,
                        node,
                        b * z,
                        b * z,
                    ))
                    .child(caption);
            } else {
                ref_button = ref_button.center().fill(c(drama::CONTROL)).child(label(
                    &slot.label,
                    font::CAPTION * z,
                    drama::MUTED,
                ));
            }
            row = row.child(ref_button);
            cursor += b + space::XS;
        }
        if refs.len() > visible {
            let count = refs.len() - visible;
            row = row.child(
                self.button(
                    "overflow",
                    &format!("还有 {count} 个参考素材"),
                    [cursor, 0., b, b],
                    Action::Reference,
                )
                .center()
                .fill(c(drama::CONTROL))
                .child(label(format!("+{count}"), font::BODY * z, drama::INK)),
            );
            cursor += b + space::XS;
        }
        row.child(
            self.button(
                "refs",
                "为本片段添加参考素材",
                [cursor, 0., b, b],
                Action::Reference,
            )
            .fill(c(drama::STORY_PREVIEW))
            .border(space::HAIR, c(drama::BAR_EDGE))
            .center()
            .child(glyph("plus", font::SECTION * z, drama::MUTED)),
        )
    }

    fn toolbar(self, s: &Studio, n: &Node, area: [f32; 3], compact: bool) -> El {
        let [x, y, w] = area;
        let z = self.scale;
        let mut root = box_at(x * z, y * z, w * z, metrics::HIT * z);
        let mut start = 0.;
        let spec = s.story_video_spec(n);
        let name = s.story_video_model_name(n);
        let style = s.drama_style().unwrap_or("风格");
        let mode = s
            .draft
            .prefs_for(n.id)
            .map(|p| p.video_mode)
            .unwrap_or_default()
            .label();
        let mut slots = vec![
            ("at", "at", "", "引用素材", 32., Action::Reference),
            (
                "style",
                "",
                style,
                "切换风格",
                if style == "风格" { 56. } else { 96. },
                Action::Style,
            ),
        ];
        if compact {
            slots.extend([
                ("model", "cube", "", "切换模型", metrics::HIT, Action::Model),
                (
                    "spec",
                    "sliders",
                    "",
                    "视频参数",
                    metrics::HIT,
                    Action::Options,
                ),
                ("mode", "more", "", "参考模式", metrics::HIT, Action::Modes),
            ]);
        } else {
            slots.extend([
                ("model", "", name.as_str(), "切换模型", 128., Action::Model),
                ("spec", "", spec.as_str(), "视频参数", 162., Action::Options),
                ("mode", "", mode, "参考模式", 90., Action::Modes),
                ("sound", "volume", "音频", "设置音频", 66., Action::Sound),
                ("motion", "camera", "", "运镜", metrics::HIT, Action::Motion),
                (
                    "video",
                    "keyboard",
                    "",
                    "打开片段编辑器",
                    metrics::HIT,
                    Action::Video,
                ),
                (
                    "write",
                    "pencil",
                    "",
                    "编辑片段提示词",
                    metrics::HIT,
                    Action::Edit,
                ),
            ]);
        }
        for (key, ic, title, help, width, action) in slots {
            if start + width > w - 120. {
                continue;
            }
            let mut cell = rune::row()
                .size(width * z, metrics::HIT * z)
                .gap(space::XXS * z)
                .center();
            if !ic.is_empty() {
                cell = cell.child(glyph(ic, font::SECTION * z, drama::INK));
            }
            if !title.is_empty() {
                cell = cell.child(
                    label(title, font::BODY * z, drama::INK)
                        .max_w((width - 18.) * z)
                        .single_line()
                        .truncate_fade(),
                );
            }
            if ic.is_empty() {
                cell = cell.child(glyph("down", font::CAPTION * z, drama::MUTED));
            }
            root = root.child(
                self.button(key, help, [start, 0., width, metrics::HIT], action)
                    .child(cell),
            );
            start += width + space::XXS;
        }
        root.child(
            self.button(
                "review",
                "打开片段费用预检",
                [w - 115., 0., 76., metrics::HIT],
                Action::Review,
            )
            .child(center(
                "费用预检",
                font::BODY * z,
                drama::INK,
                76. * z,
                metrics::HIT * z,
            )),
        )
        .child(
            self.button(
                "generate",
                "查看生成提案，点「生成」即可提交",
                [w - 32., 0., 32., metrics::HIT],
                Action::Review,
            )
            .radius(radius::PANEL * z)
            .fill(c(drama::SEND_DISABLED))
            .center()
            .child(glyph("send", font::SECTION * z, drama::INK)),
        )
    }

    fn heading(self) -> String {
        format!("片段 {:02}", self.index + 1)
    }

    fn single(self, s: &Studio, n: &Node) -> El {
        let z = self.scale;
        let width = 934.;
        let body = 886.;
        el().size(1200. * z, 506. * z)
            .child(
                caption(self.heading(), font::LEAD * z, font::MEDIUM, drama::INK)
                    .absolute(space::XL * z, space::XL * z),
            )
            .child(self.add_refs(s, n, [24., 58., body, 48.]))
            .child(rect(
                24. * z,
                126. * z,
                body * z,
                space::HAIR * z,
                0.,
                drama::BAR_EDGE,
            ))
            .child(self.prompt(s, n, [24., 146., body, 280.]))
            .child(self.toolbar(s, n, [24., 454., body], false))
            .child(rect(
                width * z,
                0.,
                space::HAIR * z,
                506. * z,
                0.,
                drama::STORY_RULE,
            ))
            .child(self.plate(s, n, [954., 20., 226., 468.]))
    }

    fn tile(self, s: &Studio, n: &Node, selected: bool) -> El {
        let z = self.scale;
        let mut card = el()
            .size(500. * z, 640. * z)
            .fill(c(drama::STORY))
            .radius(radius::MENU * z)
            .child(txt(
                self.heading(),
                font::BODY * z,
                drama::INK,
                20. * z,
                20. * z,
            ))
            .child(
                self.button(
                    "open",
                    "在画布中打开片段",
                    [449., 10., 36., 36.],
                    Action::Video,
                )
                .center()
                .child(glyph("more", font::SECTION * z, drama::INK)),
            )
            .child(self.plate(s, n, [20., 56., 460., 259.]))
            .child(self.add_refs(s, n, [40., 350., 420., 40.]))
            .child(rect(
                40. * z,
                410. * z,
                420. * z,
                space::HAIR * z,
                0.,
                drama::BAR_EDGE,
            ))
            .child(self.prompt(s, n, [40., 426., 420., 120.]))
            .child(self.toolbar(s, n, [40., 565., 420.], true));
        if selected {
            card = card.border(space::HAIR, c(drama::CARD_EDGE));
        }
        card
    }
}

fn clip_label(s: &Studio, n: &Node, index: usize) -> String {
    let time = if let Some(take) = n.roll.main() {
        Some(format!("{:.1}s", take.duration))
    } else {
        s.story_video_spec(n)
            .split('·')
            .map(str::trim)
            .find(|p| {
                p.ends_with('s')
                    && p.strip_suffix('s')
                        .is_some_and(|t| t.parse::<u32>().is_ok())
            })
            .map(str::to_owned)
    };
    let mut title = format!("片段 {:02}", index + 1);
    if let Some(time) = time {
        title.push_str(&format!(" · {time}"));
    }
    title
}

fn clip_button(s: &Studio, shot: Shot, n: &Node, on: bool) -> El {
    let z = shot.scale;
    let [w, h] = drama::STORY_CLIP.map(|v| v * z);
    let mut tile = el()
        .size(w, h)
        .radius(radius::ELEMENT * z)
        .clip_rounded(radius::ELEMENT * z)
        .fill(c(drama::STORY_PREVIEW));
    if n.roll.main().is_some() {
        tile = tile.child(assets::node_thumb(s, &s.session.root, true, n, w, h));
    } else {
        tile = tile
            .center()
            .child(glyph("play", font::TITLE * z, drama::PLACEHOLDER));
    }
    let name = clip_label(s, n, shot.index);
    let content = controls::action(
        format!("story-clip-{}-{}", shot.story, shot.video),
        &name,
        w,
        h + 32. * z,
        move |s: &mut Studio, tx| s.pick_clip(shot.story, shot.video, false, tx),
    )
    .a11y_selected(on)
    .radius(radius::ELEMENT * z)
    .hover(c(drama::ACTION.hover))
    .press(c(drama::ACTION.pressed))
    .child(tile)
    .child(txt(
        name,
        font::BODY * z,
        drama::INK,
        space::XXS * z,
        h + space::XS * z,
    ));
    if on {
        content.child(
            box_at(-2. * z, -2. * z, w + 4. * z, h + 4. * z)
                .border(space::HAIR, c(drama::INK))
                .radius(radius::MENU * z),
        )
    } else {
        content
    }
}

fn filmstrip(s: &Studio, shot: Shot, nodes: &[&Node], screen: bool) -> El {
    let z = shot.scale;
    let mode = if screen {
        "退出全屏"
    } else {
        "全屏编辑"
    };
    let mut panel = box_at(0., 506. * z, 1200. * z, 174. * z)
        .child(rect(
            0.,
            0.,
            1200. * z,
            space::HAIR * z,
            0.,
            drama::STORY_RULE,
        ))
        .child(
            shot.button(
                "batch",
                "批量查看和编辑片段",
                [22., 12., 68., 32.],
                Action::Batch,
            )
            .child(story_label("list", "批量", 68., z)),
        )
        .child(
            shot.button("expand", mode, [1080., 12., 96., 32.], Action::Screen)
                .child(story_label(
                    if screen { "float-hide" } else { "float-expand" },
                    mode,
                    96.,
                    z,
                )),
        );
    let start = shot.index / 8 * 8;
    for (k, n) in nodes.iter().enumerate().skip(start).take(8) {
        let clip = Shot {
            index: k,
            video: n.id,
            ..shot
        };
        panel = panel.child(
            clip_button(s, clip, n, k == shot.index)
                .absolute((24. + (k - start) as f32 * 132.) * z, 60. * z),
        );
    }
    let offset = (nodes.len() - start).min(8) as f32;
    panel.child(
        shot.button(
            "add",
            "新增片段与关联视频",
            [24. + offset * 132., 60., 87., 67.],
            Action::Add,
        )
        .center()
        .child(glyph("plus", font::SECTION * z, drama::MUTED)),
    )
}

fn skip_button(shot: Shot, video: Id, is_next: bool, x: f32, y: f32) -> El {
    let z = shot.scale;
    let (key, name, g) = if is_next {
        ("next", "下一页片段", "right")
    } else {
        ("prev", "上一页片段", "left")
    };
    let key = format!("story-{key}-{}", shot.story);
    let button = controls::action(
        key.clone(),
        name,
        metrics::ROW * z,
        metrics::ROW * z,
        move |s: &mut Studio, tx| s.pick_clip(shot.story, video, false, tx),
    )
    .radius(radius::ELEMENT * z)
    .hover(c(drama::ACTION.hover))
    .press(c(drama::ACTION.pressed))
    .center()
    .child(glyph(g, font::SECTION * z, drama::INK));
    paida_ui::hint::<Studio>(button, &key, name).absolute(x * z, y * z)
}

pub(super) fn content(s: &Studio, n: &Node, card: El, [w, h]: [f32; 2], screen: bool) -> El {
    let z = (w / 1200.).min(h / 680.);
    if z < 0.12 {
        return card;
    }
    let state = &s.shell.work.production.stories;
    let nodes = clips(s, n.id);
    let index = active(s, n.id, &nodes);
    let shot = Shot {
        story: n.id,
        video: nodes.get(index).map_or(0, |v| v.id),
        scale: z,
        index,
    };
    let Some(node) = nodes.get(index) else {
        let text = if n.prompt.trim().is_empty() {
            "尚未关联视频片段"
        } else {
            &n.prompt
        };
        return card
            .child(
                shot.button(
                    "notes",
                    "查看分镜脚本",
                    [24., 36., 1152., 388.],
                    Action::Notes,
                )
                .clip_rounded(radius::ELEMENT * z)
                .child(
                    label(text, font::LEAD * z, drama::INK)
                        .max_w(1140. * z)
                        .wrap(),
                ),
            )
            .child(
                shot.button("add", "添加首个片段", [500., 440., 200., 50.], Action::Add)
                    .fill(c(drama::CONTROL))
                    .child(story_label("plus", "添加首个片段", 200., z)),
            );
    };
    let mut page = el().size(1200. * z, 680. * z);
    let tiled = state.tiled.contains(&n.id);
    let count = if tiled { 2 } else { 8 };
    let start = index / count * count;
    if tiled {
        let shift = if nodes.len() - start == 1 { 350. } else { 82. };
        for (k, item) in nodes.iter().enumerate().skip(start).take(count) {
            let tile = Shot {
                video: item.id,
                index: k,
                ..shot
            };
            page = page.child(
                tile.tile(s, item, k == index)
                    .absolute((shift + (k - start) as f32 * 536.) * z, 20. * z),
            );
        }
        page = page.child(
            shot.button("add", "新增片段", [1144., 320., 40., 40.], Action::Add)
                .center()
                .child(glyph("plus", font::SECTION * z, drama::INK)),
        );
    } else {
        page = page
            .child(shot.single(s, node).absolute(0., 0.))
            .child(filmstrip(s, shot, &nodes, screen));
    }
    if start > 0 {
        page = page.child(skip_button(
            shot,
            nodes[start - 1].id,
            false,
            if tiled { 16. } else { 986. },
            if tiled { 250. } else { 516. },
        ));
    }
    if start + count < nodes.len() {
        page = page.child(skip_button(
            shot,
            nodes[start + count].id,
            true,
            if tiled { 1148. } else { 1030. },
            if tiled { 250. } else { 516. },
        ));
    }
    card.child(page.absolute((w - 1200. * z) * 0.5, (h - 680. * z) * 0.5))
}
