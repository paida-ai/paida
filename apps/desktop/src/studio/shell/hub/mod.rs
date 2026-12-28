//! The launcher owns navigation and unsent text. The only path from here
//! to a document edit is an explicit action through the shared commands.
use super::*;
use crate::canvas::{Id, Kind};
use crate::studio::{
    lab,
    services::{CreateMode, SettingsSection},
};
use rune::TextEdit;
use std::path::Path;
mod dialogs;
mod drama;
mod files;
mod landing;
mod launch;
mod library;
mod project;
pub(super) use dialogs::overlay;
pub(super) use drama::studio;
pub(super) use files::{Attachment, FileList};
pub(super) use landing::creative;
pub(super) use launch::{Arrival, Intent};
pub(super) use library::{browse, recent_notes};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Create,
    Explore,
    Tools,
    Drama,
    Edit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::studio) enum Tool {
    Image,
    Video,
    Sound,
    Retouch,
    Scene,
    Board,
    Role,
    Place,
    Template,
}
use Tool::*;
pub(in crate::studio) const TOOLS: [(Tool, &str, &str, &str); 6] = [
    (Image, "image", "生成图片", "设计角色和场景"),
    (Video, "video", "生成视频", "让画面动起来"),
    (Sound, "microphone", "对白与声音", "整理对白和声音参考"),
    (Retouch, "brush", "局部修改", "圈出修改区域"),
    (Scene, "cube", "图片转场景", "环视取景"),
    (Board, "clip", "分镜试拍", "比较镜头版本"),
];
pub(in crate::studio) const SKILLS: [&str; 7] = [
    "剧本开发",
    "角色形象设计",
    "分镜设计",
    "局部重拍",
    "电影感运镜",
    "场景扩展",
    "参考图生视频",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::studio) enum Source {
    Home,
    Drama,
    Director,
    Canvas,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::studio) enum Dialog {
    Help,
    DramaGuide,
    ProjectMemory,
    Inspiration,
    ShootingIdeas,
    Skills(Source),
    Pick(Source),
    Files(Source),
    Images(Tool),
    Aspect,
    Style,
    Subject,
    More,
    Projects(Stage),
}

#[derive(Default)]
pub(super) struct Hub {
    pub section: Section,
    pub idea: TextEdit,
    pub script: TextEdit,
    pub intake: usize,
    pub aspect: usize,
    pub style: usize,
    pub asset: Option<Attachment>,
    pub script_asset: Option<Attachment>,
    pub files: FileList,
    pub history: bool,
    pub scroll: f32,
    pub hover: Option<usize>,
    pub left: Option<usize>,
    glow: Slide,
    pub dialog: Option<Dialog>,
    last: Option<Dialog>,
    transition: Slide,
    pub pending: Option<Intent>,
}
impl Hub {
    pub(super) fn init() -> Self {
        Self {
            intake: 1,
            script: files::multiline(""),
            ..Self::default()
        }
    }
    pub fn tick(&mut self, clock: f64, reduce: bool) -> bool {
        if self.hover.is_some() && self.hover != self.left {
            self.left = self.hover;
            self.glow.snap(0.);
        }
        let changed = self
            .glow
            .step(clock, self.hover.is_some(), duration::TOOL, reduce);
        let motion = self
            .transition
            .step(clock, self.dialog.is_some(), duration::DIALOG, reduce);
        if self.dialog.is_none() && self.transition.at() == 0. {
            self.last = None;
        }
        changed || motion
    }
    pub fn reveal(&self, i: usize) -> f32 {
        if self.left == Some(i) {
            self.glow.at()
        } else {
            0.
        }
    }
}
impl Studio {
    pub(in crate::studio) fn poster_art(&self, idx: usize, w: f32, h: f32, r: f32) -> El {
        self.shell
            .illustrations
            .photo(&self.pictures, idx, [w, h], r, self.snapshot)
    }
    pub(in crate::studio) fn show_dialog(&mut self, dialog: Dialog) {
        self.shell.clear_hints();
        let hub = &mut self.shell.hub;
        if hub.last.is_none() {
            hub.transition.snap(0.);
        }
        hub.dialog = Some(dialog);
        hub.last = Some(dialog);
    }
    pub(in crate::studio) fn dismiss_hub(&mut self) {
        self.shell.hub.dialog = None;
        self.shell.clear_hints();
    }
    pub(in crate::studio) fn dialog_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key == Key::Escape {
            self.dismiss_hub();
            tx.instant();
            return true;
        }
        !matches!(key.key, Key::Tab | Key::Enter)
    }
    pub(super) fn dashboard(&mut self, section: Section) {
        if !self.shell.home_visible || self.gen_ui.page().is_some() {
            self.go_home();
        }
        self.shell.hub.section = section;
        self.shell.gallery.open = false;
        self.shell.hub.scroll = 0.;
        self.shell.reset_hover();
    }
    pub(in crate::studio) fn prompt_skill(&mut self, source: Source, i: usize, tx: &mut Tx) {
        let (input, key) = match source {
            Source::Director => (&mut self.shell.work.message, "director-input"),
            Source::Canvas => return,
            Source::Home => (&mut self.shell.hub.idea, "idea"),
            Source::Drama => (&mut self.shell.hub.script, "drama-idea"),
        };
        let mut value = input.text.clone();
        for name in SKILLS {
            if let Some(t) = value.strip_prefix(&format!("/ {name}  ")) {
                value = t.to_owned();
                break;
            }
        }
        *input = TextEdit::new(format!("/ {}  {value}", SKILLS[i]))
            .with_return_inserts_newline(source != Source::Home);
        input.set_caret(input.text.len());
        self.dismiss_hub();
        tx.focus(key, false);
        tx.instant();
    }
    pub(in crate::studio) fn writing_field(&self, tx: &Tx) -> bool {
        tx.focused().is_some_and(|key| {
            matches!(key, "idea" | "director-input" | "drama-idea" | "script-field" | "shot-negative-prompt")
                || key.starts_with("dialogue-line-")
                || key.starts_with("shot-lip-window-")
                || key.starts_with("asset-card-")
                || key.starts_with("asset-variant-")
        })
    }
}
pub(super) fn send(key: &str, title: &str, ready: bool, source: Source) -> El {
    let control = if ready {
        controls::action(
            key,
            title,
            metrics::HIT,
            metrics::HIT,
            move |s: &mut Studio, _| s.start_idea(source),
        )
        .fill(c(ACTION.normal))
        .hover_fill(c(ACTION.hover))
        .press_fill(c(ACTION.pressed))
    } else {
        el().key(key.to_owned())
            .label(title.to_owned())
            .role("button")
            .disabled(true)
            .size(metrics::HIT, metrics::HIT)
            .fill(c(SELECTED))
    };
    paida_ui::hint::<Studio>(
        control.center().radius(radius::TILE).child(icon(
            "send",
            metrics::TOOL_ICON,
            if ready { ON_PRIMARY } else { LABEL.disabled },
        )),
        key,
        title,
    )
}
pub(super) fn hover(node: El, i: usize) -> El {
    node.on_hover_change(move |s: &mut Studio, over, tx| {
        if over {
            s.shell.hub.hover = Some(i);
        } else if s.shell.hub.hover == Some(i) {
            s.shell.hub.hover = None;
        }
        tx.instant();
    })
}
