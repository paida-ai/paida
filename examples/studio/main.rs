//! Isolated desktop design study. Does not open, mutate or submit a user's real projects.
#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "verify")),
    windows_subsystem = "windows"
)]
use rune::{
    App, AppSpec, Color, ColorScheme, Cursor, Cx, El, Key, KeyEvent, LineCap, Pixels, Shape,
    SurfaceFit, TextEdit, TextStyle, Titlebar, Tx, canvas, el, text, text_input,
};
const BAR: f32 = metrics::TITLE_BAR;
mod appearance;
#[path = "../../ui/tokens/mod.rs"]
mod tokens;
use appearance::Elevation;
use tokens::*;
mod agent;
mod catalog;
mod composer;
mod creation;
mod creation_input;
mod creation_page;
#[cfg(feature = "verify")]
mod review_sheets;
use creation::Mode;
mod delivery;
mod editing;
mod fixture;
mod gestures;
mod glyph;
mod graph;
mod jobs;
mod keys;
mod library;
mod lobby;
mod local;
mod model;
mod monitor;
mod motion;
mod node_extras;
mod nodes;
mod overlay;
mod ownership;
mod paint;
mod panels;
mod popover;
mod preferences;
mod provider_form;
mod providers;
mod shots;
mod split;
mod stage_ui;
mod start;
mod surface;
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
    let dark = s.appearance.is_dark(cx.system_dark());
    s.render_dark.set(dark);
    appearance::render(dark, || window_contents(s, cx))
}
fn window_contents(s: &Desk, cx: &mut Cx<Desk>) -> El {
    let (w, h) = cx.window_size();
    s.window.set([w, h]);
    let h = h.max(600.);
    #[cfg(feature = "verify")]
    if let Some(sheet) = s.review_sheet {
        return review_sheets::view(sheet, w, h);
    }
    let content = match s.tabs.active {
        Page::Home => lobby::view(s, w, h - BAR),
        Page::Generate(mode) => creation_page::view(s, mode, w, h - BAR).absolute(0., BAR),
        _ => work::view(s, w, h - BAR),
    };
    let page = el()
        .size(w, h)
        .fill(c(BG))
        .child(if s.creation().is_some() {
            content
        } else {
            content.key(format!("page-{:?}", s.tabs.active))
        })
        .child(tabs::view(s, w, cx.chrome_insets()))
        .on_drop_move(|s: &mut Desk, p, tx| {
            if s.is_canvas() && s.dialog == Dialog::None {
                let pos = s.current_eye().point([p.x, p.y]);
                s.edit_ui().ghost = Some((graph::Kind::Image, pos));
                tx.instant();
            }
        })
        .on_drop_hover(|s: &mut Desk, on, tx| {
            if !on && s.is_canvas() {
                s.edit_ui().ghost = None;
                tx.instant()
            }
        })
        .on_drop_files(|s: &mut Desk, paths, tx| {
            if s.dialog == Dialog::None {
                s.document_drop(paths, tx);
                tx.instant()
            }
        });
    let page = overlay::show(s, w, h, page);
    motion::hint_layer(s, cx, page, w, h)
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
            #[cfg(feature = "verify")]
            ("project-host", |s| {
                s.review_sheet = Some(review_sheets::Sheet::Host)
            }),
            #[cfg(feature = "verify")]
            ("token-reference", |s| {
                s.review_sheet = Some(review_sheets::Sheet::Tokens)
            }),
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
            ("generate-image", |s| s.open_creation(Mode::Image)),
            ("generate-video", |s| s.open_creation(Mode::Video)),
            ("appearance", |s| s.dialog = Dialog::Settings(4)),
            ("workspace-tabs", |s| {
                s.projects[0].title = "末班车里的陌生人".into();
                s.visit(Page::Drama(0));
                s.home.writing = 0;
                s.home.script = TextEdit::new("雾散前。");
                s.open_story();
                s.new_chat("");
            }),
            ("drama-start", |s| {
                s.home.writing = 2;
                s.open_story();
            }),
            ("fresh-image", |s| {
                s.start();
                s.add_node(graph::EMPTY, "图片 1");
                s.board_mut().nodes[0].prompt =
                    TextEdit::new("雨夜的电车站台，远处透出暖色的灯光。")
            }),
        ],
        on_key: Some(keys::key),
        setup: Some(|s, w| {
            s.pics.cache = rune::ImageCache::new(w.clone());
            s.tv.awake = Some(w)
        }),
        poll: Some(transport::poll),
        min_size: Some((900., 600.)),
        ..AppSpec::new("拍嗒 · 桌面设计预览 05", wh, Desk::new, view)
    };
    rune::set_app_id("ai.paida.studio.review05");
    let app = App::new(spec)
        .titlebar(Titlebar::new(BAR))
        .color_scheme(ColorScheme::System)
        .font_smoothing(rune::FontSmoothing::Off)
        .cpu_first(rune::CpuFirst::Off)
        .on_window_event(|s, event, tx| {
            if let rune::WindowEvent::Key(k) = event
                && k.physical_key == rune::PhysicalKey::Code(rune::PhysicalKeyCode::Space)
            {
                if k.pressed {
                    if !s.space && s.is_canvas() && s.dialog == Dialog::None && !keys::editing(tx) {
                        s.space = true;
                        s.tap_media = true;
                    }
                } else {
                    let tapped = s.tap_media && s.space;
                    s.space = false;
                    s.tap_media = false;
                    if tapped
                        && s.is_canvas()
                        && s.dialog == Dialog::None
                        && let Some(node) = s.state().selected
                    {
                        s.toggle_node(node)
                    }
                }
                tx.instant();
            }
            if s.tabs.over.is_some()
                && (matches!(
                    event,
                    rune::WindowEvent::PointerLeft { .. } | rune::WindowEvent::Focused(false)
                ) || matches!(event, rune::WindowEvent::PointerMoved { y, .. } if *y >= BAR))
            {
                s.tabs.over = None;
                tx.instant();
            }
            if matches!(event, rune::WindowEvent::Focused(false)) {
                s.space = false;
                s.tap_media = false;
                s.motion.clear_hover();
            }
            if matches!(event, rune::WindowEvent::Occluded(true)) {
                s.tv.pause();
                s.tv.pending = None;
                tx.instant();
            }
            false
        });
    keys::menu().into_iter().fold(app, App::menu_item).run();
}
