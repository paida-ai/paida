//! The drama canvas borrows the node's existing, project-bound editor.
//! Nothing here submits a provider request or saves model internals.
use super::*;
use paida_ui::tokens::{drama as ink, font, metrics, radius, space};

impl Studio {
    /// The in-card reference and prompt controls can be clicked without
    /// preselecting the node, including when another prompt is being edited.
    fn activate_card_editor(&mut self, id: Id) -> bool {
        if self.project_transition_pending()
            || self.board.get(id).is_none_or(|n| {
                !matches!(
                    n.kind,
                    Kind::Image | Kind::Video | Kind::Text | Kind::Audio | Kind::Stage3D
                ) || n.camera().is_some()
            })
            || self.draft.input.is_composing()
        {
            return false;
        }
        if self.current() != Some(id) {
            self.sync_text();
            self.editor.selected_link = None;
            self.session.selected = vec![id];
            self.after_edit();
        }
        if self.draft.owner != Some(id) {
            self.draft.rebind(&self.session.board, Some(id));
        }
        self.draft.media_prompt = Some(true);
        self.draft.close_popover();
        true
    }
    pub(in crate::studio) fn open_card_references(&mut self, id: Id, tx: &mut Tx) {
        if !self.activate_card_editor(id) {
            return;
        }
        let anchor = self.board.get(id).is_some_and(|n| n.kind == Kind::Video)
            && self
                .draft
                .prefs_for(id)
                .is_some_and(|p| p.video_mode == paida_core::render::VideoMode::FirstLastFrame);
        let popover = if anchor {
            let (first, last) = composer::keyframes::resolve_keyframes(self, id);
            NodePopover::FrameSlot(first.is_none() || last.is_some())
        } else {
            NodePopover::RefPicker
        };
        self.draft.toggle_popover(popover);
        tx.blur();
        tx.instant();
    }
    pub(in crate::studio) fn focus_card_prompt(&mut self, id: Id, tx: &mut Tx) {
        if self.activate_card_editor(id) {
            tx.focus("node-prompt", false);
            tx.instant();
        }
    }
}

mod asset_card;
mod character;
mod dialogue;
mod dialogue_mix;
mod draw;
mod duration;
mod footer;
mod manuscript;
mod scene;
pub(super) use manuscript::{writing_toolbar, writing_width};
pub(super) use scene::{audio_footer, reference_tools, stage_footer};
mod menu;
mod modes;
pub(super) use modes::menu as mode_menu;
mod options;
mod sharing;
mod shortcuts;
pub(super) use sharing::send_selection;
#[cfg(test)]
mod tests;
mod toolbar;

pub(super) use asset_card::{
    AssetCardEditor, is_asset_card_node, sheet as asset_card_sheet,
};
pub(super) use character::{
    Editor as CharacterEditor, actions as character_actions, sheet as character_sheet,
};
pub(super) use dialogue::{DialogueEditor, sheet as dialogue_sheet};
pub(super) use duration::key as duration_key;
pub(super) use footer::footer;
pub(super) use menu::panel as menu;
pub(super) use options::panel as options;
pub(super) use toolbar::Toolbar;

pub(super) const PROMPT_WIDTH: f32 = 960.;
pub(super) const PROMPT_HEIGHT: f32 = 228.;
/// Video selection extends beyond the underlying canvas rectangle. The
/// reference gaps are measured from the visible outline, not the hit box.
pub(super) const VIDEO_OUTLINE: f32 = 3.5;
pub(super) const BAR_GAP: f32 = 36.;
pub(super) const CARD_GAP: f32 = 10.;
/// Keep editors and their menus above the persistent creation dock.
pub(super) const FRAME_BOTTOM: f32 = metrics::PRODUCTION_DOCK[1] + space::SM + space::XS;
pub(super) const MENU_FRAME: &str = "drama-menu-frame";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum Menu {
    Design,
    Perspective,
    Paint,
    Extract,
    Ideas,
    Board,
    Source,
    Picture,
    Sound,
    Cut,
    Clip,
    Edit,
    Stage,
    StageCast,
    StageRatio,
    Style,
    Camera,
    Prompt,
    Polish,
    Extra,
}

impl Menu {
    fn key(self) -> &'static str {
        match self {
            Self::Design => "shot-design",
            Self::Perspective => "shot-perspective",
            Self::Paint => "shot-visual-edit",
            Self::Extract => "shot-extract",
            Self::Ideas => "shot-ideas",
            Self::Board => "shot-character-board",
            Self::Source => "shot-source",
            Self::Picture => "shot-picture",
            Self::Sound => "shot-sound",
            Self::Cut => "shot-cut",
            Self::Clip => "shot-clip",
            Self::Edit => "shot-edit",
            Self::Stage => "shot-stage",
            Self::StageCast => "stage-cast",
            Self::StageRatio => "stage-ratio",
            Self::Style => "node-style",
            Self::Camera => "shot-camera",
            Self::Prompt => "shot-prompt-tools",
            Self::Polish => "shot-polish",
            Self::Extra => "shot-extra",
        }
    }
    fn footer(self) -> bool {
        matches!(
            self,
            Self::StageCast
                | Self::StageRatio
                | Self::Style
                | Self::Camera
                | Self::Ideas
                | Self::Board
                | Self::Prompt
                | Self::Polish
                | Self::Extra
        )
    }
}

pub(super) fn gap(height: f32) -> f32 {
    if height >= 180. {
        17.
    } else if height >= 134. {
        10.
    } else {
        6.
    }
}

pub(super) fn panel_enabled(s: &Studio, n: &Node) -> bool {
    s.drama_canvas()
        && n.camera().is_none()
        && matches!(
            n.kind,
            Kind::Image | Kind::Video | Kind::Text | Kind::Audio | Kind::Stage3D
        )
}

impl Studio {
    /// Project styling is a visible sentence in the approval editor. Do not
    /// change the source node, duplicate existing words, or issue a request.
    pub(in crate::studio) fn drama_shot_prompt(&self, n: &Node) -> (String, Option<&'static str>) {
        let mut prompt = n.prompt.clone();
        if !panel_enabled(self, n) || !matches!(n.kind, Kind::Image | Kind::Video) {
            return (prompt, None);
        }
        if let Some(style) = self.drama_style()
            && !prompt.contains(style)
            && (!prompt.trim().is_empty() || !self.session.linked_texts(n.id).is_empty())
        {
            if !prompt.is_empty() && !prompt.ends_with('\n') {
                prompt.push('\n');
            }
            prompt.push_str(&format!("画面风格：{style}。"));
        }
        (prompt, composer::resolve_media(self, n).inherited_ratio)
    }
}

pub(super) fn idea_button(s: &Studio) -> El {
    let which = NodePopover::Drama(Menu::Ideas);
    draw::action(
        Menu::Ideas.key(),
        "灵感库",
        80.,
        metrics::HIT,
        s.draft.popover == Some(which),
        None,
        move |s, tx| draw::toggle(s, which, tx),
    )
    .center()
    .child(
        row()
            .size(80., metrics::HIT)
            .gap(space::XXS)
            .center()
            .child(draw::symbol("book", font::SECTION, ink::MUTED))
            .child(draw::item_text("灵感库", font::CAPTION, ink::MUTED)),
    )
}
