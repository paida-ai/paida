//! One real window. The launcher stays at the left even when every document is closed.
use super::*;
use rune::{ChromeInsets, Phase};

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum Page {
    Home,
    Canvas(usize),
    Drama(usize),
    Chat(usize),
}
impl Page {
    fn icon(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Canvas(_) => "frame",
            Self::Drama(_) => "clip",
            Self::Chat(_) => "sparkle",
        }
    }
}

#[derive(Debug)]
pub struct Tabs {
    pub active: Page,
    pub order: Vec<Page>,
    visits: Vec<Page>,
    closed: Vec<Page>,
    moving: Option<(Page, f32)>,
    pub over: Option<Page>,
}
impl Default for Tabs {
    fn default() -> Self {
        Self {
            active: Page::Home,
            order: vec![],
            visits: vec![Page::Home],
            closed: vec![],
            moving: None,
            over: None,
        }
    }
}
impl Tabs {
    pub fn visit(&mut self, page: Page) {
        if page != Page::Home && !self.order.contains(&page) {
            self.order.push(page);
        }
        self.closed.retain(|x| *x != page);
        self.visits.retain(|x| *x != page);
        self.visits.push(page);
        self.active = page;
        self.moving = None;
    }
    pub fn close(&mut self, page: Page) {
        if page == Page::Home || !self.order.contains(&page) {
            return;
        }
        self.order.retain(|x| *x != page);
        self.visits.retain(|x| *x != page);
        self.closed.push(page);
        self.active = *self.visits.last().unwrap_or(&Page::Home);
        self.moving = None;
        self.over = None;
    }
    pub fn other(&mut self, keep: Page, right: bool) {
        let Some(index) = self.order.iter().position(|x| *x == keep) else {
            return;
        };
        for (i, k) in self.order.clone().into_iter().enumerate().rev() {
            if i != index && (!right || i > index) {
                self.close(k)
            }
        }
    }
    fn reorder(&mut self, page: Page, offset: isize) {
        let Some(index) = self.order.iter().position(|x| *x == page) else {
            return;
        };
        let next = index
            .saturating_add_signed(offset)
            .min(self.order.len() - 1);
        self.order.remove(index);
        self.order.insert(next, page);
    }
    pub fn cycle(&self, delta: isize) -> Page {
        let i = self
            .order
            .iter()
            .position(|p| *p == self.active)
            .map_or(0, |i| i + 1);
        let next = (i as isize + delta).rem_euclid((self.order.len() + 1) as isize) as usize;
        if next == 0 {
            Page::Home
        } else {
            self.order[next - 1]
        }
    }
    pub fn recent_pages(&self) -> impl Iterator<Item = Page> + '_ {
        self.visits
            .iter()
            .rev()
            .copied()
            .filter(|page| *page != Page::Home)
    }
    pub fn last_closed(&self) -> Option<Page> {
        self.closed.last().copied()
    }
}
fn item(s: &Desk, name: Page, tw: f32, x: f32) -> El {
    let selected = s.tabs.active == name;
    let hover = s.tabs.over == Some(name);
    let fg = if selected { INK } else { LESS };
    let label = s.tab_name(name);
    let shift = s
        .tabs
        .moving
        .filter(|(p, _)| *p == name)
        .map_or(0., |(_, dx)| dx);
    let held = shift.abs() > 3.;
    let task = s.jobs.iter().any(|j| j.source == name && !j.finished);
    let mut body = el()
        .key(format!("tab-{name:?}"))
        .label(label.clone())
        .role("tab")
        .a11y_selected(selected)
        .focusable(true)
        .size(tw, 38.)
        .absolute(x + shift, 6.)
        .fill(if selected {
            c(BLACK)
        } else if hover || held {
            c(0x242426)
        } else {
            c(NAV)
        })
        .corners([9., 9., 0., 0.])
        .cursor(Cursor::Pointer)
        .on_hover_change(move |s: &mut Desk, inside, _| {
            if inside {
                s.tabs.over = Some(name)
            } else if s.tabs.over == Some(name) {
                s.tabs.over = None
            }
        })
        .on_secondary_press(move |s: &mut Desk, p, tx| {
            s.dialog = Dialog::Tab(name, p.x, p.y);
            tx.instant();
        })
        .on_drag(move |s: &mut Desk, d, tx| {
            tx.instant();
            match d.phase {
                Phase::Down => {
                    s.visit(name);
                    s.tabs.moving = Some((name, 0.))
                }
                Phase::Move => s.tabs.moving = Some((name, d.dx)),
                Phase::Up => {
                    if !d.cancelled() {
                        s.tabs.reorder(name, (d.dx / (tw + 5.)).round() as isize);
                    }
                    s.tabs.moving = None;
                }
            }
        })
        .child(icon(name.icon(), 15., fg).absolute(10., 9.))
        .child(
            caption(
                trim(&label, ((tw - 55.) / 13.).max(2.) as usize),
                13.,
                if selected { 555. } else { 460. },
                fg,
            )
            .absolute(32., 7.)
            .max_w(tw - 55.)
            .truncate_fade(),
        );
    if selected || hover {
        body = body.child(
            hit(
                format!("close-{name:?}"),
                "关闭标签页",
                23.,
                23.,
                move |s| s.close_page(name),
            )
            .center()
            .radius(5.)
            .hover(c(0x454548))
            .child(icon("close", 13., fg))
            .absolute(tw - 27., 5.),
        );
    } else {
        body = body.child(border(tw + 2., 10., 1., 12.).fill(c(0x3b3b3d)));
    }
    if task {
        body = body.child(rect(12., 29., 10., 2., 1., BLUE));
    }
    body
}
pub fn view(s: &Desk, w: f32, margin: ChromeInsets) -> El {
    // Reserve space for the actual system controls, including left-hand Linux layouts.
    let x = margin
        .leading
        .max(if cfg!(target_os = "macos") { 90. } else { 12. });
    let spare = w - x - margin.trailing - 110.;
    let max = (spare / 108.).floor().max(1.) as usize;
    let n = s.tabs.order.len();
    let extra = n > max;
    let shown = n.min(max);
    let active = s
        .tabs
        .order
        .iter()
        .position(|p| *p == s.tabs.active)
        .unwrap_or(0);
    let left = (active + 1).saturating_sub(shown);
    let tw = (spare / shown.max(1) as f32 - 6.).clamp(100., 174.);
    let mut strip = rect(0., 0., w, BAR, 0., NAV)
        .key("window-tabs")
        .role("tablist")
        .label("已打开的页面")
        .child(box_at(0., 0., w, BAR).key("window-drag").window_drag())
        .child(
            hit("fixed-home", "首页", 32., 32., |s| s.visit(Page::Home))
                .role("tab")
                .a11y_selected(s.tabs.active == Page::Home)
                .center()
                .fill(c(if s.tabs.active == Page::Home {
                    PAPER
                } else {
                    NAV
                }))
                .radius(8.)
                .hover(c(0x323234))
                .help("首页")
                .child(icon("home", 18., LESS))
                .absolute(x, 6.),
        );
    if s.tabs.active == Page::Home {
        strip = strip.child(rect(x + 40., 16., 1., 12., 0., 0x383839));
    }
    let mut moving = None;
    for (i, p) in s.tabs.order.iter().skip(left).take(shown).enumerate() {
        let slot = item(s, *p, tw, x + 44. + (tw + 6.) * i as f32);
        if s.tabs.moving.is_some_and(|(v, _)| v == *p) {
            moving = Some(slot)
        } else {
            strip = strip.child(slot);
        }
    }
    let px = x + 44. + shown as f32 * (tw + 6.) + if n > 0 { 6. } else { 4. };
    strip = strip.child(
        hit("plus-menu", "新建", 32., 32., move |s| {
            s.dialog = Dialog::New(px)
        })
        .center()
        .hover(c(0x2b2b2d))
        .radius(8.)
        .help("新建画布项目或对话")
        .child(icon("add", 19., MUTED))
        .absolute(px, 6.),
    );
    if extra {
        strip = strip.child(
            tool("overflow", "drop", "所有标签", 30., 30., |s| {
                s.dialog = Dialog::AllTabs
            })
            .absolute(px + 33., 7.),
        );
    }
    if let Some(tab) = moving {
        strip = strip.child(tab);
    }
    strip
}

#[cfg(test)]
mod tests {
    use super::{Page::*, Tabs};
    #[test]
    fn close_returns_to_previous_and_never_removes_home() {
        let mut t = Tabs::default();
        for p in [Canvas(0), Home, Drama(0), Drama(0)] {
            t.visit(p)
        }
        assert_eq!(t.order.len(), 2);
        t.close(Drama(0));
        assert_eq!(t.active, Home);
        t.close(Home);
        assert_eq!(t.last_closed(), Some(Drama(0)));
        assert_eq!(t.order, vec![Canvas(0)]);
        t.visit(Drama(0));
        assert_eq!(t.last_closed(), None);
    }
    #[test]
    fn reorder_and_close_on_the_right_preserve_the_active_document() {
        let mut t = Tabs::default();
        for p in [Drama(0), Canvas(0), Chat(0), Canvas(1), Canvas(0)] {
            t.visit(p)
        }
        t.reorder(Canvas(1), -20);
        assert_eq!(t.order, vec![Canvas(1), Drama(0), Canvas(0), Chat(0)]);
        t.other(Drama(0), true);
        assert_eq!(t.order, vec![Canvas(1), Drama(0)]);
        assert_eq!(t.active, Canvas(1));
        t.other(Drama(0), false);
        assert_eq!(t.active, Drama(0));
        t.close(Drama(0));
        assert_eq!(t.active, Home);
        assert_eq!(t.cycle(-1), Home);
    }
}
