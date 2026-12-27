//! Viewport palette in screen coordinates. Board controls never alter nodes.
use super::*;
use crate::canvas::{Node, Point};
use paida_ui::glyph::scaled as glyph;
use paida_ui::paint::{border, box_at, rect};
use rune::{Key, KeyEvent, Phase, Shape, canvas};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::studio) enum Menu {
    Pointer,
    Zoom,
}

#[derive(Clone, Copy)]
enum Action {
    Select,
    Hand,
    In,
    Out,
    All,
    Selection,
    Scale(f32),
}

type Choice = (&'static str, &'static str, &'static str, Action);

impl Menu {
    fn items(self) -> &'static [Choice] {
        match self {
            Self::Pointer => &[
                ("pointer-select", "pointer", "选择与框选", Action::Select),
                ("pointer-pan", "hand", "平移画布", Action::Hand),
                ("pointer-fit", "fit", "适应视野", Action::All),
            ],
            Self::Zoom => &[
                ("zoom-larger", "add", "放大视图", Action::In),
                ("zoom-smaller", "minus", "缩小视图", Action::Out),
                ("zoom-all", "fit", "适配画布", Action::All),
                ("zoom-selected", "frame", "缩放至选中项", Action::Selection),
                ("zoom-50", "search", "缩放至 50%", Action::Scale(0.5)),
                ("zoom-100", "reset", "缩放至 100%", Action::Scale(1.)),
                ("zoom-200", "search", "缩放至 200%", Action::Scale(2.)),
            ],
        }
    }
    fn trigger(self) -> &'static str {
        match self {
            Self::Pointer => "pointer-options",
            Self::Zoom => "zoom-reset",
        }
    }
}

impl Action {
    fn enabled(self, s: &Studio) -> bool {
        match self {
            Self::Selection => !s.session.selected.is_empty(),
            Self::In => s.board.view.zoom < 4.,
            Self::Out => s.board.view.zoom > 0.00001,
            _ => true,
        }
    }

    fn active(self, s: &Studio) -> bool {
        match self {
            Self::Select => s.editor.select_tool,
            Self::Hand => !s.editor.select_tool,
            Self::Scale(z) => (s.board.view.zoom - z).abs() < 0.0001,
            _ => false,
        }
    }

    fn run(self, s: &mut Studio) {
        s.editor.view_menu = None;
        if !self.enabled(s) {
            return;
        }
        match self {
            Self::Select => s.editor.select_tool = true,
            Self::Hand => s.editor.select_tool = false,
            Self::In => s.zoom(1.2),
            Self::Out => s.zoom(1. / 1.2),
            Self::All => s.fit(),
            Self::Selection => fit_selection(s),
            Self::Scale(z) => s.zoom(z / s.board.view.zoom),
        }
    }
}

fn bounds<'a>(nodes: impl Iterator<Item = &'a Node>) -> Option<[f32; 4]> {
    nodes
        .map(|n| {
            [
                n.pos[0],
                n.pos[1],
                n.pos[0] + n.size[0],
                n.pos[1] + n.size[1],
            ]
        })
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}

fn fit_selection(s: &mut Studio) {
    let Some([l, t, r, b]) = bounds(s.session.selected.iter().filter_map(|id| s.board.get(*id)))
    else {
        return;
    };
    s.update_viewport();
    let [cx, cy] = s.session.viewport.center();
    let [w, h] = s.session.viewport.size;
    let z = (w / (r - l).max(1.))
        .min(h / (b - t).max(1.))
        .clamp(0.00001, 4.);
    s.board.view.zoom = z;
    s.board.view.offset = [cx - (l + r) * z * 0.5, cy - (t + b) * z * 0.5];
    s.release_outside_view();
    s.session.changed();
}

fn open(s: &mut Studio, menu: Menu, tx: &mut Tx) {
    s.draft.close_popover();
    s.editor.view_menu = Some(menu);
    tx.blur();
}

pub(in crate::studio) fn key(s: &mut Studio, menu: Menu, e: &KeyEvent, tx: &mut Tx) -> bool {
    let items = menu.items();
    let current = items.iter().position(|v| tx.focused() == Some(v.0));
    match e.key {
        Key::Escape => {
            s.editor.view_menu = None;
            tx.focus(menu.trigger(), false);
        }
        Key::Up | Key::Down | Key::Tab => {
            let back = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
            if let Some(i) =
                paida_ui::menu::advance(current, items.len(), back, |i| items[i].3.enabled(s))
            {
                tx.focus(items[i].0, false);
            }
        }
        Key::Enter => {
            if let Some(i) = current {
                items[i].3.run(s);
                tx.focus(menu.trigger(), false);
            }
        }
        _ => {}
    }
    tx.instant();
    true
}

pub(in crate::studio) fn overlay(s: &Studio, menu: Menu, window_w: f32, h: f32) -> El {
    let w = s.editor.viewport.get()[0];
    let [left, top, _, _] = view_controls_rect(s.shell.left(w), h);
    let items = menu.items();
    let mw = 188.;
    let mh = metrics::HIT * items.len() as f32 + space::XS;
    let x = if s.drama_canvas() {
        if menu == Menu::Pointer {
            (w + metrics::STUDIO_RAIL + metrics::PRODUCTION_DOCK[0]) * 0.5 - mw
        } else {
            metrics::STUDIO_RAIL + space::MD + (w * 0.5 - 192.).clamp(120., 346.) - mw
        }
    } else {
        left + if menu == Menu::Zoom { 76. } else { 0. }
    };
    let x = x.clamp(space::XS, (w - mw - space::XS).max(space::XS));
    let y = (top - mh - space::XS).max(metrics::TITLE_BAR + space::XXS);
    let mut popup = rect(x, y, mw, mh, radius::MENU, tone::MENU)
        .key(if menu == Menu::Zoom {
            "zoom-options"
        } else {
            "pointer-menu"
        })
        .role("menu")
        .label(if menu == Menu::Zoom {
            "缩放"
        } else {
            "指针工具"
        })
        .elevation(tone::POPOVER_SHADOW)
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .child(super::super::panel::panel_backing(mw, mh));
    let width = mw - space::XS;
    for (i, &(key, drawing, title, action)) in items.iter().enumerate() {
        let active = action.active(s);
        let enabled = action.enabled(s);
        let ink = if enabled { tone::INK } else { tone::DISABLED };
        let line = if enabled {
            kit::action(
                key,
                title,
                width,
                metrics::HIT,
                move |s: &mut Studio, tx| {
                    action.run(s);
                    tx.blur();
                },
            )
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
        } else {
            el().key(key)
                .label(title)
                .size(width, metrics::HIT)
                .disabled(true)
        };
        let mut inner = row()
            .size(width, metrics::HIT)
            .px(space::XS)
            .items_center()
            .gap(space::XS)
            .child(glyph(drawing, font::SECTION, ink))
            .child(label(title, font::BODY, ink));
        if active {
            inner = inner
                .child(el().grow(1.))
                .child(glyph("check", font::CONTROL, ink));
        }
        popup = popup.child(
            line.role("menuitem")
                .a11y_selected(active)
                .radius(radius::ELEMENT)
                .child(inner)
                .absolute(space::XXS, space::XXS + i as f32 * metrics::HIT),
        );
    }
    box_at(0., 0., window_w, h)
        .child(
            super::super::panel::panel_backing(window_w, h)
                .key("dismiss-view-menu")
                .on_drag(|s: &mut Studio, d, tx| {
                    if d.phase == Phase::Up {
                        s.editor.view_menu = None;
                        tx.instant();
                    }
                })
                .on_secondary_press_local(|s: &mut Studio, _, tx| {
                    s.editor.view_menu = None;
                    tx.instant();
                }),
        )
        .child(popup)
}

fn switch(
    key: &str,
    glyph_name: &str,
    tip: &str,
    active: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let button = kit::action(key, tip, 27., 28., run)
        .radius(radius::SMALL)
        .center()
        .a11y_selected(active)
        .fill(if active {
            c(tone::LAYER)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .child(glyph(
            glyph_name,
            font::SECTION,
            if active { tone::INK } else { tone::LESS },
        ));
    paida_ui::hint::<Studio>(button, key, tip)
}

fn palette(s: &Studio) -> El {
    let [width, height] = metrics::VIEW_CONTROLS;
    let hidden = s.editor.hide_wires;
    let zoom_open = s.editor.view_menu == Some(Menu::Zoom);
    let zoom = s.board.view.zoom * 100.;
    let value = if zoom < 1. {
        "<1%".into()
    } else {
        format!("{zoom:.0}%")
    };
    let percent = kit::action(
        "zoom-reset",
        format!("缩放选项，当前 {value}"),
        51.,
        28.,
        |s: &mut Studio, tx| open(s, Menu::Zoom, tx),
    )
    .center()
    .radius(radius::SMALL)
    .a11y_selected(zoom_open)
    .fill(if zoom_open {
        c(tone::LAYER)
    } else {
        rune::Color::TRANSPARENT
    })
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .child(label(
        value,
        font::MICRO,
        if zoom_open { tone::INK } else { tone::LESS },
    ));
    rect(0., 0., width, height, radius::CONTROL, tone::CANVAS_GLASS)
        .key("zoom-palette")
        .fill(c(tone::CANVAS_GLASS).alpha(0.90))
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .child(super::super::panel::panel_backing(width, height))
        .child(
            switch(
                "pointer-options",
                if s.editor.select_tool {
                    "select"
                } else {
                    "hand"
                },
                if s.editor.select_tool {
                    "选择与框选 · 左键拖动空白处，H 平移"
                } else {
                    "平移画布 · V 切回框选"
                },
                true,
                |s, tx| open(s, Menu::Pointer, tx),
            )
            .absolute(4., 4.),
        )
        .child(
            switch(
                "view-map",
                "map",
                "画布小地图",
                s.editor.map,
                |s, _| {
                    s.editor.map = !s.editor.map;
                },
            )
            .absolute(34., 4.),
        )
        .child(
            switch(
                "view-wires",
                "connections",
                if hidden {
                    "显示连线"
                } else {
                    "隐藏连线"
                },
                !hidden,
                |s, _| {
                    s.editor.toggle_wires();
                },
            )
            .absolute(64., 4.),
        )
        .child(border(99., 13., 1., 10.))
        .child(paida_ui::hint::<Studio>(percent, "zoom-reset", "缩放选项").absolute(104., 4.))
}

pub(super) fn bar(s: &Studio, left: f32, w: f32, h: f32) -> El {
    let [x, y, width, height] = view_controls_rect(left, h);
    let mut bar = box_at(x, y, width, height)
        .key("view-controls")
        .role("toolbar")
        .label("画布视图控制")
        .child(palette(s));
    if s.editor.map
        && let Some(map) = minimap(s, w, h)
    {
        bar = bar.child(map.absolute(0., -(120. + space::SM)));
    }
    bar
}

pub(in crate::studio) fn minimap(s: &Studio, w: f32, h: f32) -> Option<El> {
    let [l, t, r, b] = bounds(s.board.nodes.values())?;
    let scale = (178. / (r - l).max(1.)).min(100. / (b - t).max(1.));
    let origin = [99. - (l + r) * scale * 0.5, 60. - (t + b) * scale * 0.5];
    let mut dots = Shape::new();
    for n in s.board.nodes.values() {
        let ink = if s.session.selected.contains(&n.id) {
            tone::BLUE
        } else {
            tone::DISABLED
        };
        dots = dots.rounded_rect(
            [
                origin[0] + n.pos[0] * scale,
                origin[1] + n.pos[1] * scale,
                (n.size[0] * scale).max(2.),
                (n.size[1] * scale).max(2.),
            ],
            2.,
            c(ink),
        );
    }
    let eye = s.board.view;
    let left = s.shell.left(w) + 64.;
    let world = eye.world([left, metrics::TITLE_BAR]);
    let size = [
        (w - left) * scale / eye.zoom,
        (h - metrics::TITLE_BAR) * scale / eye.zoom,
    ];
    let position = [origin[0] + world[0] * scale, origin[1] + world[1] * scale];
    let center = [(w + left) * 0.5, (h + metrics::TITLE_BAR) * 0.5];
    let map = rect(0., 0., 198., 120., radius::CONTROL, tone::SURF)
        .key("minimap")
        .clip_rounded(radius::CONTROL)
        .border(space::HAIR, c(tone::EDGE))
        .child(canvas(dots).size(198., 120.).absolute(0., 0.))
        .child(
            box_at(position[0], position[1], size[0], size[1])
                .fill(c(tone::BLUE).alpha(0.10))
                .border(space::HAIR, c(tone::BLUE)),
        )
        .child(
            box_at(0., 0., 198., 120.)
                .key("map-pan")
                .label("拖动小地图定位画布")
                .help("拖动小地图定位画布")
                .cursor(Cursor::Grab)
                .on_wheel_any(|_, _| true)
                .on_magnify(|_: &mut Studio, _, _| true)
                .on_drag(move |s: &mut Studio, d, tx| {
                    if d.phase == Phase::Down {
                        d.data_xy = s.board.view.offset;
                    }
                    let at: Point = [(d.x - origin[0]) / scale, (d.y - origin[1]) / scale];
                    let z = s.board.view.zoom;
                    s.board.view.offset = if d.cancelled() {
                        d.data_xy
                    } else {
                        [center[0] - at[0] * z, center[1] - at[1] * z]
                    };
                    s.release_outside_view();
                    if d.phase == Phase::Up && !d.cancelled() {
                        s.session.changed();
                    }
                    tx.instant();
                }),
        );
    Some(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Kind, project::uid};
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    fn key_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
        crate::studio::view(s, cx).key_layer(crate::studio::on_key)
    }

    fn step(rt: &mut Runtime<Studio>) {
        rt.invalidate();
        rt.frame(0.);
    }

    fn click(rt: &mut Runtime<Studio>, key: &str) {
        step(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        step(rt);
    }

    fn rect_of(rt: &Runtime<Studio>, key: &str) -> [f32; 4] {
        rt.presented(key)
            .unwrap_or_else(|| panic!("missing rect {key}"))
            .0
    }

    fn separate(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1]
    }

    fn send_key(rt: &mut Runtime<Studio>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        step(rt);
    }

    #[test]
    fn desktop_bottom_left_matches_05_single_row_and_minimap_clearance() {
        for (w, h) in [(840., 560.), (1360., 850.)] {
            for dark in [true, false] {
                let dir = std::env::temp_dir().join(format!("paida-view-bar-{}", uid()));
                let mut s = Studio::open_project(dir.clone()).unwrap();
                let a = s.create(Kind::Text, [180., 220.], "剧本", "").unwrap();
                let b = s.create(Kind::Image, [580., 220.], "角色", "").unwrap();
                s.link(a, b, true).unwrap();
                s.session.selected = vec![b];
                s.after_edit();
                let mut rt = Runtime::new(s, key_view, (w, h), Env::new(dark, 1.));
                step(&mut rt);

                let expected = [space::SM, h - 36. - space::SM, 158., 36.];
                assert_eq!(rect_of(&rt, "view-controls"), expected);
                assert_eq!(rect_of(&rt, "zoom-palette"), expected);
                for key in ["pointer-options", "view-map", "view-wires", "zoom-reset"] {
                    let r = rect_of(&rt, key);
                    assert!(
                        r[0] >= expected[0]
                            && r[1] >= expected[1]
                            && r[0] + r[2] <= expected[0] + expected[2]
                            && r[1] + r[3] <= expected[1] + expected[3],
                        "{key} escaped 05 palette: {r:?} vs {expected:?}"
                    );
                }
                for removed in ["undo", "redo", "delete", "zoom-in", "zoom-out", "fit"] {
                    assert!(
                        rt.find(removed).is_none(),
                        "unexpected permanent button {removed} on desktop canvas"
                    );
                }

                click(&mut rt, "view-map");
                let map = rect_of(&rt, "minimap");
                assert_eq!(map, [space::SM, expected[1] - 120. - space::SM, 198., 120.]);
                assert!(separate(map, expected));

                click(&mut rt, "open-assets");
                let left = rt.state.shell.left(w);
                assert!(left > 0.);
                let shifted = [left + space::SM, h - 36. - space::SM, 158., 36.];
                assert_eq!(rect_of(&rt, "view-controls"), shifted);
                assert_eq!(
                    rect_of(&rt, "minimap"),
                    [left + space::SM, shifted[1] - 120. - space::SM, 198., 120.]
                );
                for other in ["project-assets", "canvas-tools", "edit-panel"] {
                    assert!(
                        separate(shifted, rect_of(&rt, other)),
                        "view-controls overlapped {other} at {w}x{h}"
                    );
                }

                drop(rt);
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }

    #[test]
    fn zoom_pointer_menus_and_shortcuts_keep_real_canvas_actions() {
        let dir = std::env::temp_dir().join(format!("paida-view-actions-{}", uid()));
        let mut s = Studio::open_project(dir.clone()).unwrap();
        let a = s.create(Kind::Text, [140., 220.], "剧本", "").unwrap();
        let b = s.create(Kind::Image, [640., 260.], "角色", "").unwrap();
        s.session.selected = vec![b];
        s.after_edit();
        let mut rt = Runtime::new(s, key_view, (1360., 850.), Env::new(true, 1.));
        step(&mut rt);

        assert!(rt.state.editor.select_tool);
        click(&mut rt, "pointer-options");
        let pmenu = rect_of(&rt, "pointer-menu");
        let bar = rect_of(&rt, "view-controls");
        assert!(pmenu[1] + pmenu[3] < bar[1]);
        click(&mut rt, "pointer-pan");
        assert!(!rt.state.editor.select_tool);
        click(&mut rt, "pointer-options");
        click(&mut rt, "pointer-select");
        assert!(rt.state.editor.select_tool);

        let z0 = rt.state.board.view.zoom;
        click(&mut rt, "zoom-reset");
        let zmenu = rect_of(&rt, "zoom-options");
        assert!(zmenu[1] + zmenu[3] < bar[1]);
        click(&mut rt, "zoom-larger");
        assert!((rt.state.board.view.zoom / z0 - 1.2).abs() < 0.001);
        click(&mut rt, "zoom-reset");
        click(&mut rt, "zoom-smaller");
        assert!((rt.state.board.view.zoom - z0).abs() < 0.001);

        click(&mut rt, "zoom-reset");
        click(&mut rt, "zoom-50");
        assert!((rt.state.board.view.zoom - 0.5).abs() < 0.001);
        click(&mut rt, "zoom-reset");
        click(&mut rt, "zoom-200");
        assert!((rt.state.board.view.zoom - 2.).abs() < 0.001);
        click(&mut rt, "zoom-reset");
        click(&mut rt, "zoom-100");
        assert!((rt.state.board.view.zoom - 1.).abs() < 0.001);

        rt.state.board.view.offset = [5000., 5000.];
        step(&mut rt);
        assert!(rt.find(&format!("node-body-{a}")).is_none());
        click(&mut rt, "zoom-reset");
        click(&mut rt, "zoom-all");
        assert!(rt.find(&format!("node-body-{a}")).is_some());
        assert!(rt.find(&format!("node-body-{b}")).is_some());

        click(&mut rt, "zoom-reset");
        click(&mut rt, "zoom-selected");
        let body = rect_of(&rt, &format!("node-body-{b}"));
        assert!(
            body[0] > 60. && body[1] > 92. && body[0] + body[2] < 1360. && body[1] + body[3] < 850.
        );

        let before_zoom = rt.state.board.view.zoom;
        send_key(&mut rt, Key::Text("+".into()), Mods::default());
        assert!(rt.state.board.view.zoom > before_zoom);
        send_key(&mut rt, Key::Text("-".into()), Mods::default());
        assert!((rt.state.board.view.zoom - before_zoom).abs() < 0.001);

        send_key(&mut rt, Key::Text("h".into()), Mods::default());
        assert!(!rt.state.editor.select_tool);
        send_key(&mut rt, Key::Text("v".into()), Mods::default());
        assert!(rt.state.editor.select_tool);

        let cmd = Mods {
            cmd: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Mods::default()
        };
        let cmd_shift = Mods { shift: true, ..cmd };
        click(&mut rt, "add-text");
        assert_eq!(rt.state.board.nodes.len(), 3);
        send_key(&mut rt, Key::Command('z'), cmd);
        assert_eq!(rt.state.board.nodes.len(), 2);
        send_key(&mut rt, Key::Command('z'), cmd_shift);
        assert_eq!(rt.state.board.nodes.len(), 3);
        click(&mut rt, &format!("node-body-{b}"));
        send_key(&mut rt, Key::Delete, Mods::default());
        assert_eq!(rt.state.board.nodes.len(), 2);

        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn non_shell_demo_retains_legacy_view_controls() {
        let mut rt = Runtime::new(
            Studio::demo(),
            crate::studio::view,
            (1360., 850.),
            Env::new(true, 1.),
        );
        step(&mut rt);
        step(&mut rt);
        for key in ["undo", "redo", "zoom-out", "zoom-reset", "zoom-in", "fit"] {
            assert!(rt.find(key).is_some(), "missing legacy control {key}");
        }
        let before = rt.state.board.view.zoom;
        click(&mut rt, "zoom-in");
        assert!(rt.state.board.view.zoom > before);
        click(&mut rt, "zoom-out");
        assert!((rt.state.board.view.zoom - before).abs() < 0.001);

        rt.set_viewport((700., 560.), 1.);
        for _ in 0..3 {
            rt.frame(1. / 60.);
        }
        step(&mut rt);
        let compact = rect_of(&rt, "view-controls");
        assert_eq!([compact[2], compact[3]], [122., 72.]);
    }
}
