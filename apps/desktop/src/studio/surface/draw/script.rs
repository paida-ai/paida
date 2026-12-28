//! Empty screenplay card. Both asynchronous inputs address one empty script
//! on one project canvas. Neither can replace writing added while away.
use super::*;
use crate::canvas::{AssetRole, Node};
use paida_service::{Operation, operations::Text};
use paida_ui::{
    controls::action,
    glyph::scaled,
    tokens::{font, metrics, radius, space},
};
use rune::FileDialogOptions;
use std::path::PathBuf;

const TYPES: [&str; 3] = ["txt", "md", "fountain"];

fn decode(value: &str) -> Result<String, String> {
    let value = value.strip_prefix('\u{feff}').unwrap_or(value);
    if value.len() > Studio::SCRIPT_BYTES {
        return Err("剧本超过 32 KiB，请分场导入".to_owned());
    }
    if value.trim().is_empty() || value.contains('\0') {
        return Err("没有可用的剧本正文".to_owned());
    }
    Ok(value.replace("\r\n", "\n").replace('\r', "\n"))
}

struct Destination {
    project: PathBuf,
    canvas: Id,
    id: Id,
}

impl Destination {
    fn accepts(&self, s: &Studio) -> bool {
        !s.project_transition_pending()
            && self.project == s.session.root
            && self.canvas == s.board.active_canvas_id()
            && !s.prompt_composing()
            && !s.session.jobs.waiting(self.id)
            && s.board.get(self.id).is_some_and(|n| {
                n.kind == Kind::Text && n.role() == AssetRole::Script && n.prompt.is_empty()
            })
            && (s.draft.owner != Some(self.id) || s.draft.input.text.is_empty())
    }

    fn write(self, s: &mut Studio, source: impl FnOnce() -> Result<String, String>, tx: &mut Tx) {
        tx.instant();
        if !self.accepts(s) {
            s.session.jobs.note("项目或剧本已更改，本次未导入");
            return;
        }
        let value = match source() {
            Ok(v) => v,
            Err(err) => return s.session.jobs.note(err),
        };
        if s.edit(Operation::Text(Text {
            node_id: self.id,
            title: None,
            prompt: Some(value),
            asset_role: None,
            tag: None,
            paper: None,
            shot: None,
            ..Default::default()
        })) {
            s.sync_text();
        }
    }
}

fn insert(s: &mut Studio, id: Id, paste: bool, tx: &mut Tx) {
    let target = Destination {
        project: s.session.root.clone(),
        canvas: s.board.active_canvas_id(),
        id,
    };
    if !target.accepts(s) {
        return;
    }
    s.sync_text();
    s.editor.selected_link = None;
    s.session.selected = vec![id];
    s.after_edit();
    tx.blur();
    if paste {
        tx.read_clipboard(move |s: &mut Studio, content, tx| {
            target.write(s, || decode(content.text()), tx);
        });
    } else {
        tx.open_file(
            FileDialogOptions {
                title: "上传剧本".into(),
                filters: vec![("UTF-8 纯文本剧本".into(), TYPES.map(String::from).to_vec())],
                ..Default::default()
            },
            move |s: &mut Studio, result, tx| match result {
                Ok(Some(path)) => target.write(s, || decode(&Studio::read_card_script(&path)?), tx),
                Ok(None) => {}
                Err(_) => s.session.jobs.note("无法打开本机文件选择器"),
            },
        );
    }
}

impl Studio {
    pub(in crate::studio) fn blank_script(&self, card: El, n: &Node, [w, h]: Point) -> El {
        let id = n.id;
        let scale = self.board.view.zoom.min(1.5).min(w / 184.).min(h / 144.);
        if scale < 0.4 {
            return card
                .center()
                .child(scaled("script", (h * 0.24).min(space::XXL), drama::MUTED));
        }
        let mut body = rune::col()
            .absolute(0., 0.)
            .size(w, h)
            .center()
            .gap(space::XS * scale);
        for (key, title, glyph) in [
            ("ai", "AI 生剧本", "sparkle"),
            ("upload", "上传剧本", "export"),
            ("paste", "粘贴剧本", "copy"),
        ] {
            let icon = scaled(glyph, font::SECTION * scale, drama::INK);
            let button = action(
                format!("script-{key}-{id}"),
                title,
                160. * scale,
                metrics::ROW * scale,
                move |s: &mut Studio, tx| {
                    if key == "ai" {
                        s.focus_card_prompt(id, tx);
                    } else {
                        insert(s, id, key == "paste", tx);
                    }
                },
            )
            .center()
            .radius(radius::ELEMENT * scale)
            .fill(c(drama::CONTROL))
            .hover_fill(c(drama::ACTION.hover))
            .press_fill(c(drama::ACTION.pressed))
            .child(
                rune::row()
                    .items_center()
                    .gap(space::XS * scale)
                    .child(icon)
                    .child(label(title, font::CONTROL * scale, drama::INK)),
            );
            body = body.child(button);
        }
        card.child(body)
    }
}

fn begin_text(s: &mut Studio, id: Id, tx: &mut Tx) {
    if s.project_transition_pending()
        || s.prompt_composing()
        || !s.board.get(id).is_some_and(|node| node.kind == Kind::Text)
    {
        return;
    }
    s.sync_text();
    s.editor.selected_link = None;
    s.session.selected = vec![id];
    s.after_edit();
    s.edit_text_card(id, false, tx);
}

impl Studio {
    pub(in crate::studio) fn blank_text(&self, card: El, n: &Node, [w, h]: Point) -> El {
        let id = n.id;
        let z = super::cards::action_zoom(self, id, [w, h])
            .min(1.5)
            .min(w / 222.)
            .min(h / 196.);
        if z < 0.4 {
            if w >= 72. && h >= 38. && self.board.view.zoom >= 0.4 {
                let name = "编辑文本";
                let key = format!("card-write-{id}");
                let button = action(
                    &key,
                    name,
                    metrics::HIT,
                    metrics::HIT,
                    move |s: &mut Studio, tx| begin_text(s, id, tx),
                )
                .center()
                .radius(radius::ELEMENT)
                .fill(c(drama::CONTROL))
                .hover_fill(c(drama::ACTION.hover))
                .press_fill(c(drama::ACTION.pressed))
                .child(scaled("pencil", font::SECTION, drama::INK));
                return card
                    .center()
                    .child(paida_ui::hint::<Studio>(button, &key, name));
            }
            return card
                .center()
                .child(scaled("text", (h * 0.22).clamp(5., 32.), drama::MUTED));
        }
        let side = metrics::ROW * z;
        let inset = space::SM * z;
        let write = action(
            format!("card-write-{id}"),
            "编辑文本",
            w - 2. * inset - side,
            side,
            move |s: &mut Studio, tx| begin_text(s, id, tx),
        )
        .center()
        .radius(radius::ELEMENT * z)
        .hover_fill(c(drama::ACTION.hover))
        .press_fill(c(drama::ACTION.pressed))
        .child(
            label("双击编辑文本", font::BODY * z, drama::MUTED).key(format!("node-content-{id}")),
        );
        let mut body = card
            .child(super::cards::refs(id, z).absolute(inset, inset))
            .child(write.absolute(inset + side, inset));
        let actions = [
            (
                "storyboard",
                "board",
                "生成分镜脚本",
                "请根据故事逐镜编写分镜脚本，列出景别、机位、画面、角色动作、对白和时长。",
            ),
            (
                "roles",
                "person",
                "角色场景设定",
                "请列出主要人物的身份、动机和造型，说明各场景的时间、地点与氛围。",
            ),
            (
                "expand",
                "prompt",
                "扩写润色",
                "在保留原意和人物关系的前提下，补充可拍摄的动作与场景细节，润色对白。",
            ),
        ];
        let width = 186. * z;
        let row = metrics::HIT * z;
        let start = side + inset + (h - side - inset - 4. * row) * 0.4;
        let left = (w - width) * 0.5;
        body = body.child(
            el().size(width, row)
                .center()
                .absolute(left, start)
                .child(label("你还可以试试", font::BODY * z, drama::PLACEHOLDER)),
        );
        for (i, (suffix, icon, title, suggestion)) in actions.into_iter().enumerate() {
            let choice = action(
                format!("text-{suffix}-{id}"),
                title,
                width,
                row,
                move |s: &mut Studio, tx| s.insert_card_suggestion(id, suggestion, tx),
            )
            .center()
            .radius(radius::ELEMENT * z)
            .hover_fill(c(drama::ACTION.hover))
            .press_fill(c(drama::ACTION.pressed))
            .child(
                rune::row()
                    .items_center()
                    .gap(space::XS * z)
                    .child(scaled(icon, font::SECTION * z, drama::MUTED))
                    .child(label(title, font::CONTROL * z, drama::MUTED)),
            );
            body = body.child(choice.absolute(left, start + (i + 1) as f32 * row));
        }
        body
    }
}
