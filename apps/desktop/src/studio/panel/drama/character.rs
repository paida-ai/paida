//! Character details remain editable text in the existing shot. The summary
//! sheet never writes a separate profile or submits to the generation service.
use super::*;
use crate::canvas::AssetRole;
use draw::{action, item_text, symbol};
use rune::{TextStyle, text_input};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::studio::panel) enum Sheet {
    #[default]
    Profile,
    Wardrobe,
}
impl Sheet {
    fn title(self) -> &'static str {
        match self {
            Self::Profile => "角色设定卡",
            Self::Wardrobe => "角色服化道",
        }
    }
    fn labels(self) -> [(&'static str, &'static str); 3] {
        match self {
            Self::Profile => [
                ("角色身份", "姓名、年龄、职业与人物关系"),
                ("外貌特征", "身高、体型、脸型和辨识特征"),
                ("性格气质", "表情、习惯动作和姿态"),
            ],
            Self::Wardrobe => [
                ("服装造型", "外套、内搭、鞋子、颜色和材质"),
                ("发型妆容", "发型、妆感和年代特征"),
                ("随身道具", "配饰、随身物品及其使用方式"),
            ],
        }
    }
}

#[derive(Default)]
pub(in crate::studio::panel) struct Editor {
    id: Id,
    source: String,
    pub(super) fields: [TextEdit; 3],
    sheet: Sheet,
}
impl Editor {
    pub(super) fn read(id: Id, source: &str, sheet: Sheet) -> Self {
        let labels = sheet.labels();
        let fields = std::array::from_fn(|i| {
            let prefix = format!("{}：", labels[i].0);
            TextEdit::new(
                source
                    .lines()
                    .find_map(|line| line.strip_prefix(&prefix))
                    .unwrap_or_default(),
            )
        });
        Self {
            id,
            source: source.into(),
            fields,
            sheet,
        }
    }

    pub(super) fn apply(&self) -> String {
        let mut result = self.source.clone();
        for ((label, _), field) in self.sheet.labels().iter().zip(&self.fields) {
            let prefix = format!("{label}：");
            let replacement = field.text.split_whitespace().collect::<Vec<_>>().join(" ");
            // Update just the first owned line. Retain plain author text,
            // mentions, manual formatting and every other line as written.
            let existing = result
                .split_inclusive('\n')
                .scan(0, |pos, line| {
                    let start = *pos;
                    *pos += line.len();
                    Some((start, line))
                })
                .find(|(_, line)| line.starts_with(&prefix))
                .map(|(start, line)| {
                    (start, line.trim_end_matches(['\n', '\r']).len(), line.len())
                });
            if let Some((start, len, whole)) = existing {
                if replacement.is_empty() {
                    result.replace_range(start..start + whole, "");
                    if len == whole && result.ends_with('\n') {
                        result.pop();
                    }
                } else {
                    result.replace_range(start + prefix.len()..start + len, &replacement);
                }
            } else if !replacement.is_empty() {
                if !result.is_empty() && !result.ends_with('\n') {
                    result.push('\n');
                }
                result.push_str(&prefix);
                result.push_str(&replacement);
            }
        }
        result
    }
}

impl Studio {
    fn edit_character(&mut self, id: Id, sheet: Sheet, tx: &mut Tx) {
        if !self.drama_canvas()
            || !self
                .board
                .get(id)
                .is_some_and(|n| n.kind == Kind::Image && n.role() == AssetRole::Character)
            || !self.activate_card_editor(id)
        {
            return;
        }
        self.draft.toggle_popover(NodePopover::Character);
        self.draft.character = Editor::read(id, &self.draft.input.text, sheet);
        tx.focus("shot-character-field-0", false);
        tx.instant();
    }
    pub(in crate::studio) fn open_character_card(&mut self, id: Id, tx: &mut Tx) {
        self.edit_character(id, Sheet::Profile, tx);
    }
    pub(in crate::studio) fn open_outfit_picker(&mut self, id: Id, tx: &mut Tx) {
        self.edit_character(id, Sheet::Wardrobe, tx);
    }
    fn apply_character(&mut self, tx: &mut Tx) {
        let editor = &self.draft.character;
        if editor.fields.iter().any(TextEdit::is_composing) {
            return;
        }
        if self.current() != Some(editor.id)
            || self.draft.input.text != editor.source
            || !self
                .board
                .get(editor.id)
                .is_some_and(|n| n.role() == AssetRole::Character && n.prompt == editor.source)
        {
            self.session.jobs.note("角色内容已变更，请重新打开设定卡");
            return;
        }
        let next = editor.apply();
        self.draft.close_popover();
        self.draft.input = media_editor(&next);
        self.draft.input.set_caret(next.len());
        self.draft.group = None;
        self.sync_text();
        tx.focus("node-prompt", false);
        tx.instant();
    }
}

pub(in crate::studio::panel) fn actions(id: Id, width: f32) -> El {
    let w = (width - 3. * space::XS) * 0.5;
    let mut row = row()
        .size(width, 52.)
        .gap(space::XS)
        .items_center()
        .px(space::XS);
    for (key, icon, sheet) in [
        ("shot-character-card", "person", Sheet::Profile),
        ("shot-character-outfit", "wardrobe", Sheet::Wardrobe),
    ] {
        row = row.child(
            action(key, sheet.title(), w, 44., false, None, move |s, tx| {
                s.edit_character(id, sheet, tx)
            })
            .fill(c(ink::COMPOSER))
            .border(space::HAIR, c(ink::COMPOSER_EDGE))
            .radius(radius::MENU)
            .center()
            .child(
                rune::row()
                    .size(w, 44.)
                    .gap(space::XS)
                    .center()
                    .child(symbol(icon, font::TITLE, ink::INK))
                    .child(item_text(sheet.title(), font::BODY, ink::INK)),
            ),
        );
    }
    row
}

pub(in crate::studio::panel) fn sheet(s: &Studio, bounds: [f32; 4]) -> El {
    let [left, top, right, bottom] = bounds;
    let w = 498_f32.min((right - left - space::XL).max(264.));
    let h = 404_f32.min((bottom - top - space::MD).max(336.));
    let edit = &s.draft.character;
    let sheet = edit.sheet;
    let title = sheet.title();
    let padding = space::LG;
    let inner = w - padding * 2.;
    let mut body = el()
        .key("shot-character-editor")
        .role("dialog")
        .label(title)
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(ink::POPOVER))
        .elevation(tone::WINDOW_SHADOW)
        .absolute((left + right - w) / 2., (top + bottom - h) / 2.)
        .child(panel_backing(w, h).on_press(|_: &mut Studio| {}))
        .child(item_text(title, font::SECTION, ink::INK).absolute(padding, padding))
        .child(
            action(
                "shot-character-cancel",
                "关闭，保留原提示词",
                metrics::HIT,
                metrics::HIT,
                false,
                None,
                |s, tx| {
                    s.draft.close_popover();
                    tx.blur();
                },
            )
            .center()
            .child(symbol("close", font::SECTION, ink::MUTED))
            .absolute(w - 44., space::SM),
        );
    let pitch = (h - 142.) / 3.;
    for (i, ((label, placeholder), field)) in sheet.labels().iter().zip(&edit.fields).enumerate() {
        let y = 61. + pitch * i as f32;
        let input = text_input(field, TextStyle::new(font::BODY, font::NORMAL))
            .single_line()
            .key(format!("shot-character-field-{i}"))
            .label(*label)
            .on_edit(move |s: &mut Studio| &mut s.draft.character.fields[i])
            .on_submit(move |_: &mut Studio, tx| {
                tx.focus(
                    if i < 2 {
                        format!("shot-character-field-{}", i + 1)
                    } else {
                        "shot-character-apply".into()
                    },
                    false,
                );
            })
            .placeholder(*placeholder, c(ink::PLACEHOLDER))
            .color(c(ink::INK))
            .caret(c(ink::INK), c(tone::SELECTION))
            .size(inner - space::XL, 20.)
            .absolute(space::SM, 8.);
        body = body
            .child(item_text(*label, font::CAPTION, ink::MUTED).absolute(padding, y))
            .child(
                el().size(inner, 36.)
                    .radius(radius::ELEMENT)
                    .fill(c(ink::SEGMENTS))
                    .border(
                        space::HAIR,
                        c(if field.focused {
                            ink::ACTION.focus
                        } else {
                            ink::TRACK
                        }),
                    )
                    .absolute(padding, y + 21.)
                    .child(input),
            );
    }
    if sheet == Sheet::Wardrobe {
        let labels = ["通勤装", "民国长衫", "江湖短打"];
        let descriptions = [
            "深灰短外套，米色衬衫，黑色皮鞋",
            "藏青棉布长衫，布扣，黑布鞋",
            "靛蓝交领短打，窄袖束腕，深棕腰带",
        ];
        let width = (inner - space::MD) / 3.;
        for (i, label) in labels.iter().enumerate() {
            let active = edit.fields[0].text == descriptions[i];
            body = body.child(
                action(
                    &format!("shot-costume-{i}"),
                    label,
                    width,
                    26.,
                    active,
                    None,
                    move |s, _| {
                        s.draft.character.fields[0] = TextEdit::new(descriptions[i]);
                    },
                )
                .fill(c(if active { ink::SELECTED } else { ink::COMPOSER }))
                .center()
                .child(item_text(*label, font::CAPTION, ink::INK))
                .absolute(padding + (width + space::XS) * i as f32, h - 88.),
            );
        }
    }
    let note = if w > 380. {
        "应用后可在提示词中继续修改"
    } else {
        "仅修改提示词"
    };
    let next = edit.apply();
    let disabled = (next == edit.source).then_some("请先填写或修改内容");
    body.child(item_text(note, font::CAPTION, ink::MUTED).absolute(padding, h - 43.))
        .child(
            action(
                "shot-character-apply",
                "应用到提示词",
                114.,
                34.,
                false,
                disabled,
                |s, tx| s.apply_character(tx),
            )
            .fill(c(if disabled.is_some() {
                ink::TRACK
            } else {
                ink::INK
            }))
            .radius(radius::CONTROL)
            .center()
            .child(item_text(
                "应用到提示词",
                font::BODY,
                if disabled.is_some() {
                    ink::MUTED
                } else {
                    ink::BAR
                },
            ))
            .absolute(w - padding - 114., h - 53.),
        )
}

pub(super) const BOARDS: [(&str, &str); 4] = [
    ("默认角色板", ""),
    (
        "角色三视图",
        "角色板：同一角色的正面、侧面与背面全身像并排展示，服饰与比例一致。",
    ),
    (
        "表情角色板",
        "角色板：同一角色的平静、惊讶、喜悦、愤怒与悲伤表情，保持五官一致。",
    ),
    (
        "半身角色板",
        "角色板：同一角色的正面半身与四分之三侧面半身像，妆造一致。",
    ),
];
pub(super) fn active_board(text: &str) -> usize {
    BOARDS
        .iter()
        .position(|(_, line)| !line.is_empty() && text.lines().any(|v| v == *line))
        .unwrap_or_default()
}
pub(super) fn select_board(s: &mut Studio, id: Id, index: usize, tx: &mut Tx) {
    let Some((_, line)) = BOARDS.get(index) else {
        return;
    };
    if s.current() != Some(id) || s.draft.input.is_composing() {
        return;
    }
    let mut parts = s
        .draft
        .input
        .text
        .split('\n')
        .filter(|v| !BOARDS.iter().any(|(_, row)| !row.is_empty() && v == row))
        .collect::<Vec<_>>();
    if !line.is_empty() {
        if parts == [""] {
            parts.clear();
        }
        parts.push(line);
    }
    s.draft.input = media_editor(&parts.join("\n"));
    s.draft.input.set_caret(s.draft.input.text.len());
    s.sync_text();
    tx.focus("node-prompt", false);
}
