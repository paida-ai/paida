//! A node and its project asset row expose the same five project labels.
use super::*;
use crate::canvas::NodeTag;
use paida_service::{Operation, operations::Text};
use paida_ui::{
    appearance::Elevation,
    controls as kit,
    glyph::scaled,
    paint::box_at,
    tokens::{font, metrics, radius, space},
};
use rune::{Align, Side, row};

pub(in crate::studio) const CHOICES: [(NodeTag, &str); 6] = [
    (NodeTag::Teal, "青绿"),
    (NodeTag::Indigo, "靛蓝"),
    (NodeTag::Purple, "紫色"),
    (NodeTag::Orange, "橙色"),
    (NodeTag::Yellow, "黄色"),
    (NodeTag::None, "无标签"),
];

#[derive(Clone, Copy)]
pub(in crate::studio) struct Picker {
    pub id: Id,
    pub library: bool,
}

impl Picker {
    fn open(self, s: &mut Studio, tx: &mut Tx) {
        s.sync_text();
        s.draft.close_popover();
        s.editor.tag_picker = Some(self);
        tx.blur();
    }

    fn trigger(self) -> String {
        if self.library {
            format!("library-tag-{}", self.id)
        } else {
            format!("node-tag-{}", self.id)
        }
    }

    fn choose(self, s: &mut Studio, i: usize, tx: &mut Tx) {
        s.editor.tag_picker = None;
        let tag = CHOICES[i].0;
        if s.board.get(self.id).is_some_and(|node| node.tag != tag) {
            s.edit(Operation::Text(Text {
                shot: None,
                node_id: self.id,
                title: None,
                prompt: None,
                asset_role: None,
                paper: None,
                tag: Some(tag),
                ..Default::default()
            }));
        }
        tx.focus(&self.trigger(), false);
        tx.instant();
    }

    pub(super) fn key(self, s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
        let current =
            (0..CHOICES.len()).position(|i| tx.focused() == Some(format!("tag-pick-{i}").as_str()));
        match e.key {
            Key::Escape => {
                s.editor.tag_picker = None;
                tx.focus(&self.trigger(), false);
            }
            Key::Left | Key::Right | Key::Tab | Key::Up | Key::Down => {
                let back =
                    matches!(e.key, Key::Left | Key::Up) || (e.key == Key::Tab && e.mods.shift);
                if let Some(i) = paida_ui::menu::advance(current, CHOICES.len(), back, |_| true) {
                    tx.focus(&format!("tag-pick-{i}"), false);
                }
            }
            Key::Enter => {
                if let Some(i) = current {
                    self.choose(s, i, tx);
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }

    pub(super) fn overlay(self, s: &Studio, w: f32, h: f32) -> Option<El> {
        let active = s.board.get(self.id)?.tag;
        let mut colors = row()
            .size(200., metrics::HIT)
            .items_center()
            .gap(space::XXS)
            .absolute(space::SM, 30.);
        for (i, (tag, name)) in CHOICES.iter().copied().enumerate() {
            let key = format!("tag-pick-{i}");
            let action = kit::action(&key, name, 30., 30., move |s: &mut Studio, tx| {
                self.choose(s, i, tx)
            })
            .role("menuitem")
            .child(mark(tag, 16.))
            .center();
            colors = colors.child(paida_ui::hint::<Studio>(
                state(action, active == tag, false),
                &key,
                name,
            ));
        }
        let pop = el()
            .key("tag-picker")
            .role("menu")
            .label("标签颜色")
            .size(224., 72.)
            .radius(radius::MENU)
            .border(space::HAIR, c(tone::EDGE_SOFT))
            .fill(c(tone::MENU))
            .elevation(tone::POPOVER_SHADOW)
            .hit()
            .child(label("标签颜色", font::CAPTION, tone::MUTED).absolute(space::MD, space::XS))
            .child(colors)
            .anchored(self.trigger(), Side::Bottom, Align::End, space::XXS)
            .anchored_round();
        let dismiss = super::super::panel::panel_backing(w, h)
            .key("dismiss-tag-picker")
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.editor.tag_picker = None;
                tx.instant();
            })
            .on_secondary_press_local(|s: &mut Studio, _, tx| {
                s.editor.tag_picker = None;
                tx.instant();
            });
        Some(box_at(0., 0., w, h).child(dismiss).child(pop))
    }
}

pub(in crate::studio) fn mark(tag: NodeTag, size: f32) -> El {
    let index = CHOICES.iter().position(|v| v.0 == tag).unwrap();
    if let Some(color) = tone::TAGS.get(index) {
        el().size(size, size).radius(size * 0.5).fill(c(*color))
    } else {
        scaled("close", size, tone::LESS)
    }
}

pub(in crate::studio) fn state(base: El, selected: bool, focused: bool) -> El {
    base.radius(radius::ELEMENT)
        .a11y_selected(selected)
        .border(
            space::HAIR,
            c(if selected || focused {
                tone::EDGE_STRONG
            } else {
                tone::MENU
            }),
        )
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
}

pub(in crate::studio) fn trigger(picker: Picker, tag: NodeTag, size: f32) -> El {
    let key = picker.trigger();
    let name = CHOICES.iter().find(|v| v.0 == tag).unwrap().1;
    let tip = format!("标签颜色 · {name}");
    let cell = kit::action(&key, &tip, size, size, move |s: &mut Studio, tx| {
        picker.open(s, tx);
    })
    .center()
    .radius(radius::CHIP)
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .child(if tag == NodeTag::None {
        let name = if picker.library { "more" } else { "tag" };
        scaled(name, (size * 0.7).min(font::SECTION), tone::SUBTLE)
    } else {
        mark(tag, (size * 0.47).min(9.))
    });
    paida_ui::hint::<Studio>(cell, &key, &tip)
}

pub(super) fn drama_trigger(
    picker: Picker,
    tag: NodeTag,
    width: f32,
    height: f32,
    scale: f32,
) -> El {
    use paida_ui::tokens::drama;
    let key = picker.trigger();
    let name = CHOICES.iter().find(|v| v.0 == tag).unwrap().1;
    let tip = format!("标签颜色 · {name}");
    let badge = if tag == NodeTag::None {
        scaled("tag", font::CONTROL * scale, drama::MUTED)
    } else {
        mark(tag, font::DETAIL * scale)
    };
    let cell = kit::action(&key, &tip, width, height, move |s: &mut Studio, tx| {
        picker.open(s, tx)
    })
    .center()
    .radius(radius::CHIP * scale)
    .hover(c(drama::ACTION.hover))
    .press(c(drama::ACTION.pressed))
    .child(
        row()
            .items_center()
            .gap(space::XXS * scale)
            .child(label("标签", font::BODY * scale, drama::MUTED))
            .child(badge),
    );
    paida_ui::hint::<Studio>(cell, &key, &tip)
}
