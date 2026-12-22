//! Isolated desktop design study. Does not open, mutate or submit a user's real projects.
#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "verify")),
    windows_subsystem = "windows"
)]
use rune::{
    App, AppSpec, Color, ColorScheme, Cursor, Cx, El, Key, KeyEvent, LineCap, Pixels, Shape,
    SurfaceFit, TextEdit, TextStyle, Titlebar, Tx, canvas, el, text, text_input,
};
const BAR: f32 = 44.;
mod agent;
mod catalog;
mod delivery;
mod fixture;
mod glyph;
mod graph;
mod jobs;
mod keys;
mod lobby;
mod local;
mod model;
mod monitor;
mod nodes;
mod overlay;
mod paint;
mod panels;
mod shots;
mod tabs;
#[cfg(test)]
mod tests;
mod tools;
mod transport;
mod work;
use fixture::*;
use glyph::icon;
use model::{Desk, Dialog};
use paint::*;
use tabs::Page;

fn view(s: &Desk, cx: &mut Cx<Desk>) -> El {
    let (w, h) = cx.window_size();
    let h = h.max(600.);
    let content = match s.tabs.active {
        Page::Home => lobby::view(s, w, h - BAR),
        _ => work::view(s, w, h - BAR),
    };
    let page = el()
        .size(w, h)
        .fill(c(BG))
        .child(content.key(format!("page-{:?}", s.tabs.active)))
        .child(tabs::view(s, w, cx.chrome_insets()))
        .on_drop_files(|s: &mut Desk, paths, tx| {
            if s.dialog == Dialog::None {
                s.attach(paths);
                tx.instant()
            }
        });
    overlay::show(s, w, h, page)
}
fn main() {
    let wh = std::env::var("PAIDA_REVIEW_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((
                w.parse::<f32>().ok()?.clamp(900., 2560.),
                h.parse::<f32>().ok()?.clamp(600., 1600.),
            ))
        })
        .unwrap_or((1370., 900.));
    let spec = AppSpec::<Desk> {
        scenes: &[
            ("script", |s| {
                s.visit(Page::Canvas(0));
                s.visit(Page::Drama(0));
                s.active().scene = 1;
            }),
            ("assets", |s| {
                s.visit(Page::Canvas(0));
                s.visit(Page::Drama(0));
                s.change_stage(Stage::Assets)
            }),
            ("canvas", |s| {
                s.visit(Page::Canvas(0));
                s.join_drama()
            }),
            ("episodes", |s| {
                s.visit(Page::Canvas(0));
                s.change_stage(Stage::Episodes)
            }),
            ("list", |s| {
                s.visit(Page::Canvas(0));
                s.change_stage(Stage::Board)
            }),
            ("contact", |s| {
                s.change_stage(Stage::Board);
                s.active().grid = true
            }),
            ("shot", |s| {
                s.visit(Page::Canvas(0));
                s.change_stage(Stage::Shot);
                s.select_version(1)
            }),
            ("compare", |s| {
                s.change_stage(Stage::Shot);
                s.select_version(1);
                s.active().compare = true
            }),
            ("cut", |s| {
                s.visit(Page::Canvas(0));
                s.change_stage(Stage::Cut)
            }),
            ("focus", |s| {
                s.visit(Page::Canvas(0));
                s.active().selected = Some(11);
                s.tv.hovered = Some(11);
            }),
            ("brief", |s| {
                s.change_stage(Stage::Shot);
                s.quote(18);
                s.set_draft("试两种近景，保留对白");
                s.send()
            }),
            ("task", |s| {
                s.change_stage(Stage::Shot);
                s.queue(&[s.sequence_id()]);
                s.dialog = Dialog::Tasks;
                s.toast = None
            }),
            ("shortcuts", |s| s.dialog = Dialog::Help),
            ("recent", |s| {
                s.new_chat("林岚的夜景定妆");
                s.send();
                s.new_chat("电车内的两种运镜");
                s.send();
                s.visit(Page::Home);
                s.home.recents = 1;
            }),
            ("folder", |s| s.dialog = Dialog::Folder),
            ("projectmenu", |s| {
                s.visit(Page::Canvas(0));
                s.visit(Page::Drama(0));
                s.dialog = Dialog::Tab(Page::Canvas(0), 164., 44.)
            }),
            ("services", |s| s.dialog = Dialog::Settings(0)),
            ("delivery", |s| {
                s.change_stage(Stage::Cut);
                s.dialog = Dialog::Export
            }),
            ("versions", |s| {
                s.visit(Page::Canvas(0));
                s.active().selected = Some(11);
                s.dialog = Dialog::Compare
            }),
            ("mask", |s| {
                s.visit(Page::Canvas(0));
                s.active().selected = Some(0);
                s.open_mask();
                s.drawing
                    .push(vec![[0.35, 0.77], [0.45, 0.8], [0.53, 0.89]])
            }),
            ("pano", |s| s.dialog = Dialog::Panorama),
            ("new-tab", |s| {
                s.visit(Page::Canvas(0));
                s.dialog = Dialog::New(318.)
            }),
            ("free", |s| s.visit(Page::Canvas(0))),
            ("chat", |s| s.new_chat("")),
            ("studio", |s| s.section(Section::Studio)),
            ("shelf", |s| s.shelf(1)),
            ("explore", |s| s.section(Section::Explore)),
            ("opened", |s| {
                s.visit(Page::Canvas(0));
                s.visit(Page::Drama(0));
                s.visit(Page::Home)
            }),
            ("new", |s| s.dialog = Dialog::New(138.)),
            ("mcp", |s| s.dialog = Dialog::Settings(1)),
            ("empty", |s| s.start()),
        ],
        on_key: Some(keys::key),
        setup: Some(|s, w| {
            s.pics.cache = rune::ImageCache::new(w.clone());
            s.tv.awake = Some(w)
        }),
        poll: Some(transport::poll),
        min_size: Some((900., 600.)),
        ..AppSpec::new("拍嗒 · 桌面设计预览", wh, Desk::new, view)
    };
    rune::set_app_id("ai.paida.studio.review");
    let app = App::new(spec)
        .titlebar(Titlebar::new(BAR))
        .color_scheme(ColorScheme::Dark)
        .font_smoothing(rune::FontSmoothing::Off)
        .cpu_first(rune::CpuFirst::Off)
        .on_window_event(|s, event, tx| {
            if matches!(event, rune::WindowEvent::Occluded(true)) {
                s.tv.pause();
                s.tv.pending = None;
                tx.instant();
            }
            false
        });
    keys::menu().into_iter().fold(app, App::menu_item).run();
}
