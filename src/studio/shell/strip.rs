//! Project tabs share geometry with the reference shell. Stable path identity
//! is kept out of accessibility IDs and all filenames stay outside captions.
use super::*;
use rune::{ChromeInsets, Phase};
use std::rc::Rc;
use tabs::Slot;

#[derive(Default)]
pub(super) struct Strip {
    pub over: Option<usize>,
    pub moving: Option<(usize, f32)>,
}
impl Studio {
    fn picked_tab(&mut self, index: usize) {
        if self.project_transition_pending() {
            return;
        }
        if let Some(path) = self.shell.desk.order.get(index).cloned() {
            let on_create = self.gen_ui.page().is_some();
            if on_create {
                self.gen_ui.close_page();
            }
            if on_create && path == self.session.root && !self.shell.home_visible {
                self.shell.reset_hover();
            } else if self.shell.home_visible || on_create || path != self.session.root {
                self.visit_project(path)
            }
        }
    }
    pub(super) fn reopen(&mut self) {
        if let Some((path, _)) = self.shell.desk.closed.last().cloned() {
            self.visit_project(path)
        } else {
            self.session.jobs.note("没有可恢复的标签页");
        }
    }
    pub(super) fn tab_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.deck.expanded() || self.compare.is_some() {
            return false;
        }
        let order = &self.shell.desk.order;
        if key.mods.ctrl && key.key == Key::Tab {
            let i = if self.shell.home_visible {
                0
            } else {
                order
                    .iter()
                    .position(|v| *v == self.session.root)
                    .map_or(0, |i| i + 1)
            };
            let next = (i + if key.mods.shift { order.len() } else { 1 }) % (order.len() + 1);
            if next == 0 {
                self.go_home()
            } else {
                self.picked_tab(next - 1)
            }
        } else if key.is_command('0') {
            self.go_home()
        } else if key.is_command('w') && !self.shell.home_visible {
            let result = self.close_project();
            self.note_result(result);
        } else if key.is_command('t') {
            if key.mods.shift {
                self.reopen()
            } else {
                self.create_workspace()
            }
        } else if let Some(n) = (1..=9u8).find(|n| key.is_command((b'0' + n) as char)) {
            let index = if n == 9 {
                order.len().saturating_sub(1)
            } else {
                n as usize - 1
            };
            self.picked_tab(index);
        } else {
            return false;
        }
        tx.instant();
        true
    }
}
fn item(s: &Studio, slot: Slot<usize>, slots: &Rc<Vec<Slot<usize>>>) -> El {
    let Slot { page: i, x, w: tw } = slot;
    let path = &s.shell.desk.order[i];
    let label = s.title_for(path);
    let live = path == &s.session.root;
    let active = live && !s.shell.home_visible && s.gen_ui.page().is_none();
    let state = &s.shell.strip;
    let hover = state.over == Some(i);
    let shift = state
        .moving
        .filter(|(p, _)| *p == i)
        .map_or(0., |(_, dx)| dx);
    let held = shift.abs() >= space::XXS;
    let fg = if active || hover || held { INK } else { LESS };
    let motion = Rc::clone(slots);
    let key = if live {
        "current-project".to_owned()
    } else {
        format!("project-tab-{i}")
    };
    let clipped = tabs::measure(&label) > tw - 55.;
    let help = clipped.then(|| (key.clone(), label.clone()));
    let mut tab = tabs::tab(&key, &label, x + shift, tw, active, hover || held)
        .on_pointer_move_local(move |s: &mut Studio, _, tx| {
            if s.shell.strip.over == Some(i) || s.shell.strip.moving.is_some() {
                tx.live_only();
            } else {
                s.shell.strip.over = Some(i);
                tx.instant();
            }
        })
        .on_hover_change(move |s: &mut Studio, on, tx| {
            if let Some((key, title)) = &help {
                s.shell.hints.enter(key, title, on);
                tx.wake_after(std::time::Duration::ZERO);
            }
            if !on && s.shell.strip.over == Some(i) {
                s.shell.strip.over = None;
                tx.instant();
            }
        })
        .on_secondary_press(move |s: &mut Studio, p, tx| {
            s.tab_context(i, [p.x, p.y]);
            tx.instant();
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.picked_tab(i);
            tx.instant()
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            match d.phase {
                Phase::Down => s.shell.strip.moving = Some((i, 0.)),
                Phase::Move => {
                    if let Some(hot) = motion.iter().find(|q| q.page == i) {
                        let lo = motion[0].x - hot.x;
                        let hi = motion.last().unwrap().end() - hot.end();
                        let dx = d.dx.clamp(lo.min(0.), hi.max(0.));
                        s.shell.strip.moving = Some((i, dx));
                    }
                }
                Phase::Up => {
                    s.shell.strip.moving = None;
                    if !d.cancelled() {
                        if d.dx.abs() < space::XXS {
                            s.picked_tab(i);
                        } else if let Some(to) = tabs::position(&motion, i, d.dx) {
                            let pos = motion[0].page + to;
                            let order = &mut s.shell.desk.order;
                            if i != pos && i < order.len() && pos < order.len() {
                                let item = order.remove(i);
                                order.insert(pos, item);
                                s.shell.strip.over = None;
                                let focus = if order[pos] == s.session.root {
                                    "current-project".to_string()
                                } else {
                                    format!("project-tab-{pos}")
                                };
                                tx.focus(focus, false);
                                s.shell.save_device();
                            }
                        }
                    }
                }
            }
            tx.instant();
        })
        .child(icon("project-mark", 15., fg).absolute(9., 8.5))
        .child(
            box_at(30., 0., tw - 55., metrics::HIT)
                .center_y()
                .clip_rounded(0.)
                .child(
                    caption(
                        &label,
                        font::BODY,
                        if active { font::MEDIUM } else { font::NORMAL },
                        fg,
                    )
                    .max_w(tw - 55.)
                    .single_line()
                    .truncate_fade(),
                ),
        );
    let owner = s.opened(path);
    if owner.is_some_and(|v| v.busy() || v.is_saving()) {
        tab = tab.child(rect(11., 27., 10., 2., 1., BLUE));
    } else if owner.is_some_and(|v| v.storage.error.is_some())
        || owner.is_none() && s.shell.index.issue(path).is_some()
    {
        tab = tab.child(rect(13., 26., 4., 4., 2., WARNING));
    }
    if hover && !held {
        tab = tab.child(
            controls::tool(
                if live {
                    "close-project".to_string()
                } else {
                    format!("tab-close-{i}")
                },
                "close",
                "关闭标签页",
                21.,
                21.,
                Style::Plain,
                move |s: &mut Studio, _| {
                    if let Some(path) = s.shell.desk.order.get(i).cloned() {
                        let result = s.close_tabs(vec![path], None);
                        s.note_result(result);
                    }
                },
            )
            .absolute(tw - 26., 5.5),
        );
    }
    if clipped { tab.help(label) } else { tab }
}

pub(super) fn view(s: &Studio, w: f32, margin: ChromeInsets) -> El {
    let home = s.shell.home_visible;
    let x = margin.leading.max(if cfg!(target_os = "macos") {
        90.
    } else {
        space::SM
    });
    let order = &s.shell.desk.order;
    let current = order.iter().position(|p| *p == s.session.root);
    let ids: Vec<_> = (0..order.len()).collect();
    let (slots, extra) = tabs::layout(&ids, current, x + 44., w - margin.trailing - 90., |i| {
        s.title_for(&order[i])
    });
    let slots = Rc::new(slots);
    let mut bar = tabs::strip(w).child(
        controls::tool(
            "fixed-home",
            "home",
            "首页",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.go_home(),
        )
        .role("tab")
        .a11y_selected(home)
        .fill(c(if home { RAIL_ACTIVE } else { TAB.normal }))
        .absolute(x, 6.),
    );
    let preview = tabs::preview(&slots, s.shell.strip.moving);
    let hide = |i| (!home && current == Some(i)) || s.shell.strip.over == Some(i);
    let moving = s
        .shell
        .strip
        .moving
        .filter(|(_, dx)| dx.abs() >= space::XXS)
        .map(|(i, _)| i);
    if preview.first().is_some_and(|q| !hide(q.page)) {
        bar = bar.child(rect(x + 40., 16., 1., 12., 0., PROJECT_DOT).key("home-separator"));
    }
    let mut held = None;
    for (n, q) in preview.iter().enumerate() {
        if !hide(q.page) && preview.get(n + 1).is_none_or(|v| !hide(v.page)) && moving.is_none() {
            bar = bar.child(
                rect(q.end() + 2., 16., 1., 12., 0., PROJECT_DOT).key(format!("slot-divider-{n}")),
            );
        }
        let node = item(s, *q, &slots);
        if moving == Some(q.page) {
            held = Some(node);
        } else {
            bar = bar.child(node);
        }
    }
    let px = slots.last().map_or(x + 44., |q| q.end() + space::SM);
    bar = bar.child(
        controls::tool(
            "tab-create",
            "add",
            "新建画布",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.create_workspace(),
        )
        .absolute(px, 6.),
    );
    if extra {
        bar = bar.child(
            controls::tool(
                "overflow",
                "drop",
                "所有标签页",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                move |s: &mut Studio, _| s.all_tabs(px + 64.),
            )
            .absolute(px + 34., 6.),
        );
    }
    if let Some(node) = held {
        bar = bar.child(node);
    }
    bar
}
