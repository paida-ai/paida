//! A short hover handoff keeps the submenu open while crossing the gutter or
//! moving diagonally. Each column keeps its own selection and keyboard focus.
use super::*;
use std::time::Duration;

impl Menu {
    fn in_column(self, level: usize) -> Self {
        let mut sub = self;
        if level > 0 {
            sub.panel = self.trail[level - 1].unwrap_or(self.panel);
        }
        sub
    }
    fn select(&mut self, level: usize, k: usize, child: Option<Panel>) {
        self.cursor[level] = Some(k);
        self.focus = level;
        self.pending = None;
        if level < 2 {
            self.trail[level] = child;
            self.trail[level + 1..].fill(None);
            self.cursor[level + 1..].fill(None);
            self.branch_start[level..].fill(None);
        }
    }
    fn hide_child(&mut self) {
        let Some(i) = self.trail.iter().rposition(Option::is_some) else {
            return;
        };
        self.trail[i] = None;
        self.cursor[i + 1] = None;
        self.focus = i;
        self.pending = None;
    }
}
impl Desk {
    pub fn step_menus(&mut self, clock: f64) -> bool {
        let Some(mut m) = self.stage_ui().menu else {
            return false;
        };
        let mut dirty = false;
        if let Some((depth, index, since)) = &mut m.pending {
            let elapsed = clock - *since.get_or_insert(clock);
            let delay = if m.trail.get(*depth).copied().flatten().is_some() {
                0.135
            } else {
                0.071
            };
            if elapsed > delay || self.motion.slow {
                let level = *depth;
                let k = *index;
                let child = self.lines(m.in_column(level)).get(k).and_then(next);
                m.select(level, k, child);
            }
            dirty = true;
        }
        for (level, start) in m.branch_start.iter_mut().enumerate() {
            if m.trail[level].is_some() && clock - *start.get_or_insert(clock) < 0.15 {
                dirty = true;
            }
        }
        self.edit_ui().menu = Some(m);
        dirty
    }
    fn point_menu(&mut self, level: usize, index: usize, child: Option<Panel>, tx: &mut Tx) {
        let Some(mut m) = self.stage_ui().menu else {
            return;
        };
        if m.cursor[level] == Some(index) && m.trail.get(level).copied().flatten() == child {
            if m.pending.is_none() {
                tx.live_only();
                return;
            }
            m.pending = None;
        } else if m.pending.is_some_and(|(l, k, _)| l == level && k == index) {
            tx.live_only();
            return;
        } else if child.is_some() || m.trail.get(level).copied().flatten().is_some() {
            m.pending = Some((level, index, None));
            tx.wake_after(Duration::from_millis(12));
        } else {
            m.select(level, index, None);
        }
        self.edit_ui().menu = Some(m);
        tx.instant();
    }
    fn run_option(&mut self, level: usize, index: usize, keyboard: bool, tx: &mut Tx) {
        let Some(mut m) = self.stage_ui().menu else {
            return;
        };
        let context = m.in_column(level);
        let Some(item) = self.lines(context).get(index).cloned() else {
            return;
        };
        if !item.allowed {
            return;
        }
        if let Some(panel) = next(&item)
            && level < 2
        {
            m.select(level, index, Some(panel));
            if keyboard {
                m.focus = level + 1;
                m.cursor[level + 1] = Some(0);
            }
            self.edit_ui().menu = Some(m);
        } else {
            self.handle_line(context, index, tx)
        }
        tx.instant();
    }
    fn back_one_menu(&mut self) {
        if let Some(mut m) = self.stage_ui().menu
            && m.trail[0].is_some()
        {
            m.hide_child();
            self.edit_ui().menu = Some(m);
        } else {
            self.cancel_board_action();
        }
    }
    pub fn popup_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(mut m) = self.stage_ui().menu else {
            return false;
        };
        if m.panel == Panel::Options {
            if matches!(e.key, Key::Escape | Key::Enter) {
                self.edit_ui().menu = None;
                return true;
            }
            return false;
        }
        let level = m.focus;
        let rows = self.lines(m.in_column(level));
        if rows.is_empty() {
            self.cancel_board_action();
            return true;
        }
        match e.key {
            Key::Escape | Key::Left => self.back_one_menu(),
            Key::Enter | Key::Right => {
                let index = m.cursor[level].unwrap_or(0);
                if e.key == Key::Enter || rows.get(index).and_then(next).is_some() {
                    self.run_option(level, index, true, tx);
                }
            }
            Key::Up | Key::Down => {
                let up = e.key == Key::Up;
                let delta = if up { rows.len() - 1 } else { 1 };
                let mut i = m.cursor[level].unwrap_or(if up { 0 } else { rows.len() - 1 });
                for _ in 0..rows.len() {
                    i = (i + delta) % rows.len();
                    if rows[i].allowed {
                        m.select(level, i, None);
                        break;
                    }
                }
                self.edit_ui().menu = Some(m);
            }
            _ => return false,
        }
        tx.instant();
        true
    }
}
fn next(row: &Line) -> Option<Panel> {
    if let Cmd::Open(panel) = row.code {
        Some(panel)
    } else {
        None
    }
}
fn shortcut(code: Cmd) -> Option<&'static str> {
    let mac = cfg!(target_os = "macos");
    match code {
        Cmd::Paste => Some(if mac { "⌘  V" } else { "Ctrl V" }),
        Cmd::Copy => Some(if mac { "⌘  C" } else { "Ctrl C" }),
        Cmd::Duplicate => Some(if mac { "⌘  D" } else { "Ctrl D" }),
        Cmd::Undo => Some(if mac { "⌘  Z" } else { "Ctrl Z" }),
        Cmd::Redo => Some(if mac { "⌘ ⇧ Z" } else { "Ctrl ⇧ Z" }),
        _ => None,
    }
}
struct Column {
    panel: Panel,
    entries: Vec<Line>,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    step: f32,
    heading: Option<&'static str>,
    dividers: &'static [usize],
}
impl Column {
    fn new(s: &Desk, m: Menu, width: f32, h: f32) -> Self {
        let panel = m.panel;
        let heading = match panel {
            Panel::Create => Some("新建节点"),
            Panel::Add => Some("添加节点"),
            _ => None,
        };
        let dividers: &[usize] = match panel {
            Panel::Empty => &[1, 3, 5],
            Panel::Create => &[12],
            Panel::Node => &[3, 5, 7],
            _ => &[],
        };
        let extra = space::XXS
            + if heading.is_some() { space::XXL } else { 0. }
            + dividers.len() as f32 * space::XS;
        let entries = s.lines(m);
        let n = entries.len().max(1) as f32;
        let step = ((h - 70. - extra) / n).clamp(27., metrics::COMMAND);
        let height = step * n + extra;
        Self {
            panel,
            entries,
            left: 0.,
            top: 0.,
            width,
            height,
            step,
            heading,
            dividers,
        }
    }
    fn row_top(&self, index: usize) -> f32 {
        let after_title = if self.heading.is_some() {
            space::XXL
        } else {
            0.
        };
        space::XXS
            + after_title
            + index as f32 * self.step
            + self.dividers.iter().filter(|&&d| d <= index).count() as f32 * space::XS
    }
}
fn item(col: &Column, m: Menu, level: usize, i: usize) -> El {
    let entry = &col.entries[i];
    let width = col.width - 8.;
    let height = col.step - space::XXS;
    let top = col.row_top(i);
    let label_only = col.panel == Panel::Empty;
    let selected = m.cursor[level] == Some(i);
    let hovered = selected && entry.allowed;
    let child = next(entry);
    let tone = if entry.allowed { INK } else { SUBMENU.disabled };
    let key = if level == 0 {
        format!("menu-item-{i}")
    } else {
        format!("submenu-{level}-{i}")
    };
    let x = if label_only { 12. } else { 36. };
    let mut option = action(key, &entry.label, width, height, move |s, tx| {
        s.run_option(level, i, false, tx)
    })
    .role("menuitem")
    .on_pointer_move_local(move |s: &mut Desk, _, tx| s.point_menu(level, i, child, tx))
    .a11y_selected(hovered)
    .radius(radius::ELEMENT)
    .hover(c(SUBMENU.hover))
    .fill(if hovered {
        c(SUBMENU.active)
    } else {
        Color::TRANSPARENT
    })
    .child(
        caption(&entry.label, font::BODY, font::NORMAL, tone)
            .max_w(width - x - 27.)
            .single_line()
            .truncate_fade()
            .absolute(x, (height - 19.) / 2.),
    );
    if !label_only {
        option = option.child(icon(entry.icon, 15., tone).absolute(12., (height - 15.) / 2.));
    }
    if matches!(entry.code, Cmd::Open(Panel::Director)) && width > 171. {
        option = option.child(
            rect(
                width - 60.,
                (height - 15.) / 2.,
                26.,
                15.,
                radius::CHIP,
                ACCENT_SOFT,
            )
            .center()
            .child(label("New", 9., BRAND)),
        );
    }
    if !label_only
        && (entry.label == "工作流模板" || matches!(entry.code, Cmd::Open(Panel::Director)))
    {
        option = option.child(rect(23., height / 2. - 9., 4., 4., 2., BRAND));
    }
    if child.is_some() || entry.active {
        option = option.child(
            icon(
                if entry.active { "check" } else { "right" },
                13.,
                if entry.active { BLUE } else { MUTED },
            )
            .absolute(width - 26., (height - 13.) / 2.),
        );
    } else if let Some(keys) = shortcut(entry.code) {
        option = option.child(
            box_at(width - 84., 0., 73., height).center_y().child(
                label(keys, font::BODY, SUBTLE)
                    .absolute(if keys.len() < 7 { 40. } else { 24. }, (height - 19.) * 0.5),
            ),
        );
    }
    if !entry.allowed {
        option = option.inert();
    }
    option.absolute(4., top)
}
pub fn view(s: &Desk, menu: Menu, w: f32, h: f32) -> El {
    if menu.panel == Panel::Options
        && let Some(i) = s.state().selected
    {
        return composer::settings(s, menu.at, w, h, i);
    }
    let mut root = el()
        .size(w, h)
        .absolute(0., 0.)
        .key("canvas-popover")
        .role("dialog")
        .modal_tx(true, |s: &mut Desk, tx| {
            s.back_one_menu();
            tx.instant();
        })
        .key_layer(|s: &mut Desk, key, tx| s.popup_key(key, tx))
        .child(
            hit("dismiss-menu", "收起菜单", w, h, |s| {
                s.cancel_board_action()
            })
            .cursor(Cursor::Default)
            .absolute(0., 0.),
        );
    let [px, py] = menu.at;
    let cap: f32 = if menu.panel == Panel::Provider {
        235.
    } else {
        200.
    };
    let width = if menu.panel == Panel::Empty {
        cap.min((w - 24.) / 3.)
    } else {
        cap.min((w - 24.) / 2.)
    };
    let mut cols = vec![Column::new(s, menu, width, h)];
    for level in 1..=2 {
        if menu.trail[level - 1].is_none() {
            break;
        }
        cols.push(Column::new(s, menu.in_column(level), width, h));
    }
    let dx = width + space::XXS;
    let base = if px + width + 8. > w { px - width } else { px };
    let spread = (cols.len() - 1) as f32 * dx;
    let right = base + width + spread + 8. <= w || base < spread + 8. && base < (w - width) / 2.;
    let left = if right {
        base.clamp(8., (w - width - spread - 8.).max(8.))
    } else {
        base.clamp(spread + 8., (w - width - 8.).max(spread + 8.))
    };
    let mut y = py;
    for (level, col) in cols.iter_mut().enumerate() {
        col.left = left + level as f32 * if right { dx } else { -dx };
        col.top = y.clamp(60., (h - col.height - 8.).max(60.));
        y = col.top + col.row_top(menu.cursor[level].unwrap_or(0)) - space::XXS;
    }
    for (level, col) in cols.iter().enumerate() {
        let a = if level == 0 {
            s.motion.menu.at()
        } else {
            menu.branch_start[level - 1].map_or(0., |start| {
                ((s.motion.clock() - start) / 0.126).clamp(0., 1.) as f32
            })
        };
        let a = if s.motion.slow {
            1.
        } else {
            1. - (1. - a).powi(3)
        };
        let mut surface = rect(
            col.left,
            col.top + (1. - a) * 3.,
            width,
            col.height,
            radius::MENU,
            SUBMENU.normal,
        )
        .key(format!("menu-panel-{level}"))
        .role("menu")
        .elevation(POPOVER_SHADOW)
        .layer_opacity(0.26 + 0.74 * a);
        if let Some(text) = col.heading {
            surface = surface.child(txt(text, font::CAPTION, SUBTLE, 16., 11.));
        }
        for (i, _) in col.entries.iter().enumerate() {
            if col.dividers.contains(&i) {
                surface = surface.child(
                    border(16., col.row_top(i) - 6., width - 32., 1.).fill(c(OUTLINE).alpha(0.66)),
                );
            }
            surface = surface.child(item(col, menu, level, i));
        }
        root = root.child(surface)
    }
    root
}
