//! Full-screen editing uses the project cut, card-local audio and existing
//! director. The transition preserves the workspace dock and open draft.
use super::*;
use paida_ui::{appearance::Elevation, controls};
use rune::{ChromeInsets, TextEdit};

mod library;
mod monitor;
mod view;
pub(in crate::studio) use view::screen;

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Draft,
    Ratio,
    Note,
    More,
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Ratio {
    #[default]
    Native,
    Wide,
    Vertical,
    Square,
}
impl Ratio {
    fn title(self) -> &'static str {
        match self {
            Self::Native => "原比例",
            Self::Wide => "16:9",
            Self::Vertical => "9:16",
            Self::Square => "1:1",
        }
    }
    fn aspect(self, source: f32) -> f32 {
        match self {
            Self::Native => source,
            Self::Wide => 16. / 9.,
            Self::Vertical => 9. / 16.,
            Self::Square => 1.,
        }
    }
}

pub(super) struct Editor {
    pub(super) open: bool,
    previous: Option<(bool, bool)>,
    menu: Option<Menu>,
    ratio: Ratio,
    query: TextEdit,
    notes: TextEdit,
    original_note: String,
    collapsed: bool,
    available_only: bool,
    pub(super) tab: Choice,
    pub(super) page: usize,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            open: false,
            previous: None,
            menu: None,
            ratio: Ratio::Native,
            query: TextEdit::new(""),
            notes: TextEdit::new("").with_return_inserts_newline(true),
            original_note: String::new(),
            collapsed: false,
            available_only: false,
            tab: Choice::Video,
            page: 0,
        }
    }
}
impl Editor {
    pub(super) fn export_ratio(&self) -> paida_core::video::TimelineAspect {
        use paida_core::video::TimelineAspect;
        match self.ratio {
            Ratio::Native => TimelineAspect::Source,
            Ratio::Square => TimelineAspect::Square,
            Ratio::Vertical => TimelineAspect::Vertical,
            Ratio::Wide => TimelineAspect::Wide,
        }
    }
    pub(super) fn switch(&mut self, tab: Choice) {
        self.tab = tab;
        self.query = TextEdit::new("");
        self.page = 0;
        self.menu = None;
        self.collapsed = false;
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    ToggleLibrary,
    ClearSearch,
    ToggleFilter,
    Upload,
    More,
    Draft,
    Save,
    Note,
    SaveNote,
    Ratio,
    SetRatio(Ratio),
    Dismiss,
    Back,
    Sequence,
}

pub(in crate::studio) fn expanded(s: &Studio) -> bool {
    s.timeline.screen.open
        && s.timeline.project == s.root
        && s.shell.work.stage.on_canvas()
        && s.timeline
            .owner
            .is_some_and(|id| s.board.get(id).is_some_and(|n| n.kind == Kind::Timeline))
        && !s.shell.home_visible
        && !s.shell.preferences
        && !s.gen_ui.visible()
        && s.gen_ui.page().is_none()
        && !s.project_transition_pending()
}

pub(super) fn open(s: &mut Studio, id: Id, tx: &mut Tx) {
    if s.timeline.screen.open {
        leave(s, tx);
        return;
    }
    s.timeline.picker = None;
    let previous = s.timeline_director();
    s.timeline.screen = Editor {
        open: true,
        previous: Some(previous),
        ..Default::default()
    };
    if s.timeline.playback.is_none() && s.timeline.snapshot.duration > 0. {
        transport::seek(s, id, s.timeline.cursor, false, false);
    }
    tx.blur();
}

pub(super) fn leave(s: &mut Studio, tx: &mut Tx) {
    if let Some(previous) = s.timeline.screen.previous.take()
        && s.timeline.project == s.root
    {
        s.restore_timeline_director(previous);
    }
    s.timeline.playback = None;
    s.timeline.screen = Editor::default();
    s.timeline.picker = None;
    tx.blur();
    tx.instant();
}

pub(super) fn command(s: &mut Studio, id: Id, cmd: Command, tx: &mut Tx) {
    if !s.timeline.screen.open {
        return;
    }
    use Command::*;
    let editor = &mut s.timeline.screen;
    match cmd {
        ToggleLibrary => editor.collapsed = !editor.collapsed,
        ToggleFilter => {
            editor.available_only = !editor.available_only;
            editor.page = 0;
        }
        ClearSearch => {
            editor.query = TextEdit::new("");
            editor.page = 0;
            tx.blur();
        }
        More => editor.menu = Some(Menu::More),
        Draft => editor.menu = Some(Menu::Draft),
        Ratio => editor.menu = Some(Menu::Ratio),
        SetRatio(r) => {
            editor.ratio = r;
            editor.menu = None;
        }
        Dismiss => {
            editor.menu = None;
            tx.blur();
        }
        Upload => library::upload(s, id, tx),
        Back => leave(s, tx),
        Save => {
            editor.menu = None;
            match s.flush() {
                Ok(()) => s.session.jobs.note("当前剪辑已保存到项目"),
                Err(e) => s.session.jobs.note(e.to_string()),
            }
        }
        Sequence => {
            let selected = s.timeline.selected;
            leave(s, tx);
            if let Some(src) = selected
                && s.board.get(src).is_some_and(|n| n.kind == Kind::Video)
            {
                s.shell.work.shot_id = Some(src);
            }
            s.enter_stage(shell::Stage::Edit);
        }
        Note => {
            let original = s
                .session
                .board
                .get(id)
                .map(|n| n.prompt.clone())
                .unwrap_or_default();
            let sep = if original.is_empty() { "" } else { "\n" };
            let time = card::stamp(s.timeline.cursor);
            let text = format!("{original}{sep}[{time}] ");
            editor.original_note = original;
            editor.notes = TextEdit::new(text).with_return_inserts_newline(true);
            editor.menu = Some(Menu::Note);
            tx.focus("timeline-note-field", false);
        }
        SaveNote => {
            let prompt = editor.notes.text.trim().to_owned();
            if s.session
                .board
                .get(id)
                .is_none_or(|n| n.prompt != editor.original_note)
            {
                s.session.jobs.note("批注已在其他地方更新，请重新打开");
                return;
            }
            if s.edit(Operation::Text(paida_service::operations::Text {
                node_id: id,
                title: None,
                prompt: Some(prompt),
                asset_role: None,
                paper: None,
                tag: None,
                shot: None,
                ..Default::default()
            })) {
                s.timeline.screen.menu = None;
                s.session.save_soon();
                tx.blur();
            }
        }
    }
}

pub(in crate::studio) fn full_key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(id) = s.timeline.owner else {
        return true;
    };
    if s.timeline.export.open {
        return super::key(s, e, tx);
    }
    if let Some(handled) = s.director_key(e, tx) {
        return handled;
    }
    let focused = tx.focused();
    if s.timeline.screen.menu.is_some() {
        if e.key == Key::Escape && !s.timeline.screen.notes.is_composing() {
            act(s, id, Action::Full(Command::Dismiss), tx);
            return true;
        }
        return !matches!(focused, Some("timeline-note-field"))
            && !matches!(e.key, Key::Enter | Key::Tab);
    }
    if matches!(focused, Some("timeline-search" | "timeline-note-field")) {
        if e.key == Key::Escape && !s.timeline.screen.query.is_composing() {
            act(s, id, Action::Full(Command::ClearSearch), tx);
            return true;
        }
        return false;
    }
    if focused.is_some_and(|name| name.starts_with("director-")) {
        return false;
    }
    if e.key == Key::Escape {
        act(s, id, Action::Full(Command::Back), tx);
        return true;
    }
    if e.is_command('s') {
        act(s, id, Action::Full(Command::Save), tx);
        return true;
    }
    if e.is_command('z') {
        act(
            s,
            id,
            if e.mods.shift {
                Action::Redo
            } else {
                Action::Undo
            },
            tx,
        );
        return true;
    }
    if super::key(s, e, tx) {
        return true;
    }
    !matches!(e.key, Key::Tab | Key::Enter)
}
