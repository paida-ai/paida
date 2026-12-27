//! Actions on a blank drama card operate on this node, even when another
//! prompt was focused. All project writes still use the host's tools.
use super::*;
use crate::canvas::{AssetRole, Node};
use paida_feature_audio::AudioCapabilityKind;
use paida_ui::{
    controls::action,
    glyph::scaled,
    tokens::{font, metrics, radius, space},
};
use rune::row;

pub(super) fn glyph(n: &Node) -> &'static str {
    if n.camera().is_some() {
        return "pano";
    }
    match (n.kind, n.role()) {
        (Kind::Text, AssetRole::Script) => "script",
        (Kind::Text, AssetRole::Storyboard) => "board",
        (Kind::Text, AssetRole::Dialogue) => "wave",
        (Kind::Text, AssetRole::Note) => "note",
        (Kind::Text, _) => "text",
        (Kind::Image, AssetRole::Character) => "person",
        (Kind::Image, AssetRole::Scene) => "panels",
        (Kind::Image, AssetRole::Prop) => "cube",
        (Kind::Image, _) => "image",
        (Kind::Video, _) => "video",
        (Kind::Audio, _) => "wave",
        (Kind::Stage3D, _) => "stage3d",
        (Kind::Timeline, _) => "filmstrip",
    }
}

pub(super) fn is_scene(n: &Node) -> bool {
    n.kind == Kind::Image && n.role() == AssetRole::Scene && n.camera().is_none()
}

/// At a full-board overview even a small selected card needs a way in.
/// Give its controls a readable floor, still bounded by the card rectangle.
pub(super) fn action_zoom(s: &Studio, id: Id, [w, h]: Point) -> f32 {
    let z = s.board.view.zoom;
    if s.session.selected.as_slice() == [id] && w >= 96. && h >= 96. {
        z.max(0.56).min(w / 184.).min(h / 185.)
    } else {
        z
    }
}

fn retouch(s: &Studio, id: Id, tx: &mut Tx) {
    let root = s.session.root.clone();
    let board = s.board.active_canvas_id();
    tx.open_file(
        rune::FileDialogOptions {
            title: "选择要局部重绘的图片".to_owned(),
            filters: vec![(
                "图片".into(),
                drop::IMAGE_EXTS.iter().map(|v| (*v).to_owned()).collect(),
            )],
            ..Default::default()
        },
        move |s: &mut Studio, result, tx| {
            let path = match result {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(_) => return s.session.jobs.note("无法打开本机文件选择器"),
            };
            tx.instant();
            if s.project_transition_pending()
                || s.session.root != root
                || s.board.active_canvas_id() != board
                || !s
                    .board
                    .get(id)
                    .is_some_and(|n| n.kind == Kind::Image && n.image.is_none())
                || s.session.jobs.waiting(id)
            {
                return s.session.jobs.note("图片目标已变更，本次未导入");
            }
            match s.session.queue_import(Some(id), path) {
                Ok(task) => {
                    s.retouch_after_upload(task);
                    tx.wake_after(std::time::Duration::from_millis(50));
                }
                Err(msg) => s.session.jobs.note(msg),
            }
        },
    );
}

pub(super) fn blank(n: &Node, has_clip: bool) -> bool {
    match n.kind {
        Kind::Image => n.image.is_none() && n.camera().is_none(),
        Kind::Video => !has_clip,
        Kind::Audio => n.audio.is_none(),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Upload,
    Assets,
    Reference,
    Prompt,
    Audio(AudioCapabilityKind),
    FirstLast,
    VideoRef,
    Retouch,
    SceneBoard,
    Weather,
    EmptyView,
}

impl Action {
    fn key(self, n: &Node) -> String {
        let prefix = match self {
            Self::Upload if n.kind == Kind::Audio => "audio-import",
            Self::Upload => "card-upload",
            Self::Assets => "card-assets",
            Self::Reference => "card-reference",
            Self::Prompt => "card-prompt",
            Self::Audio(AudioCapabilityKind::Speech) => "audio-gen-open",
            Self::Audio(AudioCapabilityKind::SoundEffect) => "audio-effect",
            Self::Audio(AudioCapabilityKind::Music) => "audio-music",
            Self::FirstLast => "card-first-last",
            Self::VideoRef => "card-video-reference",
            Self::Retouch => "card-retouch",
            Self::SceneBoard => "scene-board",
            Self::Weather => "scene-weather",
            Self::EmptyView => "scene-empty",
        };
        format!("{prefix}-{}", n.id)
    }

    fn run(self, s: &mut Studio, id: Id, tx: &mut Tx) {
        if s.project_transition_pending()
            || s.prompt_composing()
            || s.board.get(id).is_none()
            || s.session.jobs.waiting(id)
        {
            return;
        }
        match self {
            Self::Reference => s.open_card_references(id, tx),
            Self::Prompt => s.focus_card_prompt(id, tx),
            Self::FirstLast => s.open_card_first_frame(id, tx),
            Self::VideoRef => s.open_card_video_reference(id, tx),
            Self::SceneBoard => s.insert_card_suggestion(
                id,
                "制作场景设定板，呈现场景全貌、空间关系、主要光源、色调和关键陈设。",
                tx,
            ),
            Self::Weather => s.insert_card_suggestion(
                id,
                "保持同一机位和场景布局，分别呈现晴日、雨天、黄昏和夜晚的光线与天气变化。",
                tx,
            ),
            Self::EmptyView => s.insert_card_suggestion(
                id,
                "拍摄无人空镜，保留环境细节与空间纵深，画面中不出现人物。",
                tx,
            ),
            Self::Upload | Self::Assets | Self::Retouch | Self::Audio(_) => {
                s.sync_text();
                s.editor.selected_link = None;
                s.session.selected = vec![id];
                s.after_edit();
                s.draft.close_popover();
                tx.blur();
                match self {
                    Self::Upload => s.pick(Some(id), tx),
                    Self::Assets => s.shell.open_assets(),
                    Self::Retouch => retouch(s, id, tx),
                    Self::Audio(capability) => {
                        s.open_audio_generation(id);
                        if let Some(draft) = s.audio.draft.as_mut() {
                            draft.set_capability(capability, &s.audio.catalog);
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
    }

    fn label(self, n: &Node) -> (&'static str, &'static str) {
        match self {
            Self::Upload => ("export", "上传"),
            Self::Assets => ("folder", "素材库"),
            Self::Reference => match (n.kind, n.role()) {
                (Kind::Video, _) => ("image", "图生视频"),
                (_, AssetRole::Character) => ("image", "参考图建角色"),
                (_, AssetRole::Scene) => ("image", "参考场景图"),
                (_, AssetRole::Prop) => ("cube", "参考道具图"),
                _ => ("image", "图生图"),
            },
            Self::Prompt => match (n.kind, n.role()) {
                (Kind::Video, _) => ("text", "文生视频"),
                (_, AssetRole::Character) => ("prompt", "描述角色外貌"),
                (_, AssetRole::Scene) => ("prompt", "描述场景氛围"),
                (_, AssetRole::Prop) => ("prompt", "描述道具细节"),
                _ => ("text", "文生图"),
            },
            Self::Audio(AudioCapabilityKind::Speech) => ("wave", "生成配音"),
            Self::Audio(AudioCapabilityKind::Music) => ("music", "生成背景音乐"),
            Self::Audio(AudioCapabilityKind::SoundEffect) => ("sound", "文生音效"),
            Self::FirstLast => ("panels", "首尾帧生成视频"),
            Self::VideoRef => ("video", "参考视频复刻"),
            Self::Retouch => ("brush", "局部重绘"),
            Self::SceneBoard => ("panels", "场景设定板"),
            Self::Weather => ("day", "昼夜天气变体"),
            Self::EmptyView => ("image", "无人空镜"),
        }
    }

    pub(super) fn button(self, n: &Node, width: f32, height: f32, scale: f32) -> El {
        let id = n.id;
        let key = self.key(n);
        let (icon, text) = self.label(n);
        let primary = matches!(self, Self::Upload | Self::Assets);
        let ink = if primary { drama::INK } else { drama::MUTED };
        let icon_size = font::SECTION * scale;
        let icon = scaled(icon, icon_size, ink);
        let cell = action(&key, text, width, height, move |s: &mut Studio, tx| {
            self.run(s, id, tx)
        })
        .center()
        .radius(radius::ELEMENT * scale)
        .hover_fill(c(drama::ACTION.hover))
        .press_fill(c(drama::ACTION.pressed))
        .child(
            row()
                .items_center()
                .gap((space::XXS + 2.) * scale)
                .child(icon)
                .child(label(text, font::CONTROL * scale, ink)),
        );
        if primary {
            cell.fill(c(drama::CONTROL))
        } else {
            cell
        }
    }
}

pub(super) fn refs(id: Id, scale: f32) -> El {
    let key = format!("card-mention-{id}");
    let tip = "引用素材";
    let side = metrics::ROW * scale;
    let control = action(&key, tip, side, side, move |s: &mut Studio, tx| {
        Action::Reference.run(s, id, tx);
    })
    .radius(side * 0.5)
    .center()
    .fill(c(drama::SCREEN))
    .hover(c(drama::ACTION.hover))
    .press(c(drama::ACTION.pressed))
    .child(scaled("at", font::SECTION * scale, drama::INK));
    paida_ui::hint::<Studio>(control, &key, tip)
}

/// Both the visual and hit geometry use the same local scale. Very small
/// cards remain draggable without covering a neighbour with invisible buttons.
pub(super) fn media(
    s: &Studio,
    n: &Node,
    [x, y, w, h]: [f32; 4],
    radius: f32,
    pending: bool,
    notices: usize,
) -> El {
    let id = n.id;
    let zoom = action_zoom(s, id, [w, h]);
    let card = el()
        .key(format!("node-body-{id}"))
        .size(w, h)
        .radius(radius)
        .clip_rounded(radius)
        .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
        .on_secondary_press_local(move |s: &mut Studio, p, tx| {
            s.open_node_popup(id, [x + p.x, y + p.y]);
            tx.instant();
        });
    let reserve = if w <= 154. {
        0.
    } else {
        match notices {
            0 => 0.,
            1 => metrics::COMMAND,
            _ => metrics::COMMAND + metrics::HIT,
        }
    };
    // Keep the card's actions in the visible part on short displays. When
    // there is room, their offsets are identical before and after selection.
    // Close to the lower edge the editor is placed above the node instead.
    let h_free = (h - reserve).max(0.);
    let mut available = h_free;
    if s.session.selected.as_slice() == [id] && !s.moving_nodes() && s.media_prompt_open(n) {
        let viewport = s.editor.viewport.get()[1];
        let editor_top = viewport - crate::studio::panel::drama_composer_reserve(n.kind);
        let room = editor_top - y - reserve - space::XS;
        if room > 0. {
            available = available.min(room);
        }
    }
    if super::character::is_character(n) {
        return super::character::content(s, n, card, [w, h], [reserve, available], pending);
    }
    if is_scene(n) {
        return super::character::scene(s, n, card, [w, h], [reserve, available], pending);
    }
    let card = card.linear_gradient(
        3. * std::f32::consts::FRAC_PI_4,
        [(0., c(drama::CARD)), (1., c(drama::SCREEN))],
    );
    let show_at = notices == 0 && n.kind != Kind::Audio;
    actions(
        card,
        n,
        [w, h_free],
        [reserve, available],
        zoom,
        pending,
        show_at,
    )
}

pub(super) fn actions(
    mut card: El,
    n: &Node,
    [w, h_free]: Point,
    [reserve, available]: Point,
    zoom: f32,
    pending: bool,
    show_at: bool,
) -> El {
    let audio = n.kind == Kind::Audio;
    let mut scale = zoom.min(1.4).min(w / 186.).min(h_free / 102.);
    if pending || scale < 0.4 || available < metrics::ROW * scale {
        let size = (h_free.min(w) * 0.18).clamp(5., 40.);
        return card.child(
            el().size(w, h_free)
                .absolute(0., reserve)
                .center()
                .child(scaled(glyph(n), size, drama::PLACEHOLDER)),
        );
    }
    if audio && available < 128. * scale {
        let margin = space::XS * scale;
        let width = (w - 3. * margin).min(264. * scale) / 2.;
        let height = metrics::ROW * scale;
        let top = reserve + (available - height) * 0.5;
        let x = (w - width * 2. - margin) * 0.5;
        return card
            .child(
                Action::Upload
                    .button(n, width, height, scale)
                    .absolute(x, top),
            )
            .child(
                Action::Audio(AudioCapabilityKind::Speech)
                    .button(n, width, height, scale)
                    .absolute(x + width + margin, top),
            );
    }
    let suggestions = match (n.kind, n.role()) {
        (Kind::Video, _) => [Action::Reference, Action::FirstLast, Action::VideoRef],
        (Kind::Audio, _) => [
            Action::Audio(AudioCapabilityKind::SoundEffect),
            Action::Audio(AudioCapabilityKind::Speech),
            Action::Audio(AudioCapabilityKind::Music),
        ],
        (_, AssetRole::Scene) => [Action::SceneBoard, Action::Weather, Action::EmptyView],
        (_, AssetRole::Prop) => [Action::Reference, Action::Prompt, Action::Retouch],
        _ => [Action::Prompt, Action::Reference, Action::Retouch],
    };
    let recommendation = if audio { 52. } else { 96. };
    let extent = recommendation + 4. * metrics::HIT;
    let expanded = available >= extent * scale * 0.72;
    if expanded {
        scale = scale.min(available / extent);
    }
    let width = 160. * scale;
    let height = metrics::ROW * scale;
    let left = (w - width) * 0.5;
    let content = if expanded { extent - 6. } else { 80. };
    let visible = if expanded { extent } else { 80. };
    let center = (h_free - content * scale) * 0.5;
    let top = reserve + center.min(available - visible * scale).max(0.);
    let inset = (space::SM + 1.) * scale;
    if show_at && (left >= inset + height || top >= inset + height) {
        card = card.child(refs(n.id, scale).absolute(inset, inset));
    }
    card = card.child(
        Action::Upload
            .button(n, width, height, scale)
            .absolute(left, top),
    );
    if !audio && available >= 80. * scale {
        card = card.child(
            Action::Assets
                .button(n, width, height, scale)
                .absolute(left, top + height + space::XS * scale),
        );
    }
    if expanded {
        let line = metrics::HIT * scale;
        let start = top + recommendation * scale;
        card = card.child(
            el().size(width, line)
                .absolute(left, start)
                .center()
                .child(label(
                    "你还可以试试",
                    font::BODY * scale,
                    drama::PLACEHOLDER,
                )),
        );
        for (i, action) in suggestions.into_iter().enumerate() {
            card = card.child(
                action
                    .button(n, width, line, scale)
                    .absolute(left, start + (i + 1) as f32 * line),
            );
        }
    }
    card
}
