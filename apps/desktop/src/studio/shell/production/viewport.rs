//! Fixed-size viewport tools are anchored to the window, not the scene.
//! They never take over a drag or alter the inspector's reference order.
use super::*;
use crate::studio::controls::view;
use paida_service::operations::{ArrangeMode, ArrangeNodes};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Fit,
    Wires,
    Arrange,
    Characters,
    Map,
    Grid,
    Touch,
    Mouse,
    Theme,
}

impl Action {
    fn state(self, s: &Studio) -> (bool, bool) {
        let state = &s.shell.work.production;
        let filled = !s.board.nodes.is_empty();
        match self {
            Self::Fit => (filled, false),
            Self::Wires => (true, s.editor.hide_wires),
            Self::Arrange => (s.board.nodes.len() > 1, false),
            Self::Characters => (
                true,
                state.open
                    && state.tab == DrawerTab::Assets
                    && state.category == Category::Role(AssetRole::Character),
            ),
            Self::Map => (filled, s.editor.map && filled),
            Self::Grid => (true, state.snap_to_grid),
            Self::Touch => (true, !state.mouse_mode),
            Self::Mouse => (true, state.mouse_mode),
            Self::Theme => (true, matches!(state.menu, Some((Menu::Theme, _)))),
        }
    }

    fn apply(self, s: &mut Studio, tx: &mut Tx, at: Point) {
        if !self.state(s).0 {
            return;
        }
        match self {
            Self::Fit => s.fit(),
            Self::Wires => s.editor.toggle_wires(),
            Self::Arrange => {
                let ids = s.board.nodes.keys().copied().collect();
                if s.edit(Operation::ArrangeNodes(ArrangeNodes {
                    node_ids: ids,
                    mode: ArrangeMode::TidyGrid,
                    gap: None,
                    columns: None,
                })) {
                    s.fit()
                }
            }
            Self::Characters => {
                let on = self.state(s).1;
                let state = &mut s.shell.work.production;
                if on {
                    state.close()
                } else {
                    state.open = true;
                    state.set_tab(DrawerTab::Assets);
                    state.reset_filter();
                    state.grid = true;
                    state.set_category(Category::Role(AssetRole::Character));
                }
            }
            Self::Map => s.editor.map = !s.editor.map,
            Self::Grid => {
                s.shell.work.production.snap_to_grid = !s.shell.work.production.snap_to_grid
            }
            Self::Touch | Self::Mouse => s.shell.work.production.mouse_mode = self == Self::Mouse,
            Self::Theme => s.shell.work.production.show_menu(Menu::Theme, at),
        }
        tx.instant();
    }
}

pub(super) fn tools(s: &Studio, w: f32, h: f32) -> El {
    let [dw, _] = metrics::PRODUCTION_DOCK;
    let left = metrics::STUDIO_RAIL + space::MD;
    let dock_x = (w + metrics::STUDIO_RAIL - dw) * 0.5;
    let room = (dock_x - left - space::SM).max(158.);
    let width = room.min(346.);
    let height = metrics::ROW;
    let y = h - height - space::SM;
    let mut bar = rect(left, y, width, height, radius::ELEMENT, drama::CANVAS)
        .key("view-controls")
        .role("toolbar")
        .label("短剧视野和编辑")
        .border(space::HAIR, c(drama::BAR_EDGE))
        .child(super::super::panel_backing(width, height));
    let all = [
        ("fit", "undo", "重置视野 · F", Action::Fit),
        (
            "production-wires",
            "board-links",
            if s.editor.hide_wires {
                "显示连线"
            } else {
                "隐藏连线"
            },
            Action::Wires,
        ),
        ("production-arrange", "grid", "整理画布", Action::Arrange),
        (
            "production-images",
            "assets",
            "查看角色与场景",
            Action::Characters,
        ),
        ("production-map", "map", "画布小地图", Action::Map),
        ("production-snap", "snap-grid", "网格吸附", Action::Grid),
        (
            "production-touch",
            "touchpad",
            "触摸板模式 · 双指平移",
            Action::Touch,
        ),
        (
            "production-mouse",
            "cursor-mouse",
            "鼠标模式 · 滚轮缩放",
            Action::Mouse,
        ),
        ("production-theme", "palette", "画布配色", Action::Theme),
    ];
    let pct_w = if width < 300. { 46. } else { 50. };
    let ids = all
        .into_iter()
        .filter(|(_, _, _, kind)| {
            (width >= 262. || !matches!(kind, Action::Touch | Action::Mouse))
                && (width >= 218.
                    || !matches!(kind, Action::Grid | Action::Arrange | Action::Characters))
        })
        .collect::<Vec<_>>();
    let cell = (width - space::XS - pct_w) / ids.len() as f32;
    for (i, (key, glyph, tip, act)) in ids.into_iter().enumerate() {
        let (enabled, on) = act.state(s);
        let x = space::XXS + i as f32 * cell;
        let style = if !enabled {
            Style::Disabled
        } else if on && act != Action::Touch && act != Action::Mouse {
            Style::Selected
        } else {
            Style::Plain
        };
        let mut button = controls::scaled_tool(
            key,
            glyph,
            tip,
            [cell, 28.],
            16.,
            style,
            move |s: &mut Studio, tx| act.apply(s, tx, [left + x - 64., y]),
        )
        .a11y_selected(on);
        if matches!(act, Action::Touch | Action::Mouse) && !on {
            button = button.layer_opacity(0.58);
        }
        bar = bar.child(button.absolute(x, space::XXS));
    }
    let value = format!("{}%", (s.board.view.zoom * 100.).round());
    let zoom = controls::action(
        "zoom-reset",
        format!("缩放 · {value}"),
        pct_w,
        28.,
        |s: &mut Studio, tx| {
            s.draft.close_popover();
            s.editor.view_menu = Some(view::Menu::Zoom);
            tx.blur();
        },
    )
    .center()
    .radius(radius::SMALL)
    .hover(c(drama::ACTION.hover))
    .press(c(drama::ACTION.pressed))
    .child(label(value, font::BODY, drama::INK));
    bar = bar.child(
        paida_ui::hint::<Studio>(zoom, "zoom-reset", "缩放选项 · Ctrl / ⌘ + 滚轮")
            .absolute(width - pct_w - space::XXS, space::XXS),
    );
    if s.editor.map
        && let Some(map) = view::minimap(s, w, h)
    {
        bar = bar.child(map.absolute(0., -(120. + space::SM)));
    }
    bar
}
