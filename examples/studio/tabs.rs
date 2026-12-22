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
            Self::Chat(_) => "stars",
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
// Width includes 30 pt leading content and a reserved close target. Neither hover nor
// activation changes the strip's metrics. Long CJK titles shrink before short ones.
const STRIP: u32 = 0x171717;
const ROLLOVER: u32 = 0x2d2d2d;
const ACTIVE: u32 = 0x0f0f0f;
const GAP: f32 = 6.;
fn title_len(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            ' ' => 3.8,
            '-' | '·' => 5.,
            _ if c.is_ascii() => 7.5,
            _ => 13.,
        })
        .sum()
}
fn width(name: &str) -> f32 {
    (title_len(name) + 70.).ceil().clamp(135., 246.)
}
fn tail(left: bool, tone: u32) -> El {
    let d = if left {
        "M0 10 C6 10 10 6 10 0 V10 Z"
    } else {
        "M0 0 C0 6 4 10 10 10 H0 Z"
    };
    canvas(Shape::new().fill_svg(d, c(tone)).view_box(10., 10.)).size(10., 10.)
}
fn caption_tab(name: Page, fg: u32) -> El {
    if matches!(name, Page::Drama(_)) {
        let path=Shape::new().stroke_svg("M3 10V19Q3 21 5 21H19Q21 21 21 19V10ZM3 10L2 6Q2 5 4 4.8L18 2Q20 1.5 20.5 3L21 6ZM7 4L10 8.5M14 3L17 7",1.55,LineCap::Round,c(fg));
        return canvas(path.view_box(24., 24.)).size(15., 15.);
    }
    if matches!(name, Page::Canvas(_)) {
        return canvas(
            Shape::new()
                .stroke_svg("M6 3V20M17 3V13M3 6H20M3 17H13", 1.9, LineCap::Round, c(fg))
                .fill_svg(
                    "M17 12Q17 17 22 17Q17 17 17 22Q17 17 12 17Q17 17 17 12",
                    c(fg),
                )
                .view_box(24., 24.),
        )
        .size(15., 15.);
    }
    icon(name.icon(), 15., fg)
}
#[derive(Clone, Copy)]
struct Slot {
    page: Page,
    x: f32,
    w: f32,
}
impl Slot {
    fn middle(self) -> f32 {
        self.x + self.w / 2.
    }
    fn end(self) -> f32 {
        self.x + self.w
    }
}
fn slots(s: &Desk, start: f32, max_end: f32) -> (Vec<Slot>, bool) {
    let available = (max_end - start).max(108.);
    let limit = ((available + GAP) / (90. + GAP)).floor().max(1.) as usize;
    let count = s.tabs.order.len().min(limit);
    if count == 0 {
        return (vec![], false);
    }
    let hot = s
        .tabs
        .order
        .iter()
        .position(|p| *p == s.tabs.active)
        .unwrap_or(0);
    let start_at = (hot + 1).saturating_sub(count);
    let shown = &s.tabs.order[start_at..start_at + count];
    let mut ws = shown
        .iter()
        .map(|p| width(&s.tab_name(*p)))
        .collect::<Vec<_>>();
    let room = available - (count - 1) as f32 * GAP;
    // Cap wider titles at the largest common width that fits.
    let mut cap = room / count as f32;
    for _ in 0..count {
        let remaining = ws.iter().filter(|v| **v > cap).count();
        if remaining == 0 {
            break;
        }
        let fitted = ws.iter().filter(|v| **v <= cap).sum::<f32>();
        cap = (room - fitted) / remaining as f32;
    }
    let mut x = start;
    let mut list = vec![];
    for (p, w) in shown.iter().zip(ws.iter_mut()) {
        let w = w.min(cap).floor();
        list.push(Slot { page: *p, x, w });
        x += w + GAP;
    }
    (list, s.tabs.order.len() > count)
}
fn position(slots: &[Slot], key: Page, dx: f32) -> Option<usize> {
    let hot = slots.iter().find(|q| q.page == key)?;
    let middle = hot.middle() + dx;
    Some(
        slots
            .iter()
            .filter(|q| q.page != key && q.middle() < middle)
            .count(),
    )
}
fn item(s: &Desk, slot: Slot, slots: &std::rc::Rc<Vec<Slot>>) -> El {
    let Slot {
        page: name,
        x,
        w: tw,
    } = slot;
    let selected = s.tabs.active == name;
    let hover = s.tabs.over == Some(name);
    let fg = if selected || hover {
        0xffffff
    } else {
        0xb8b8b8
    };
    let label = s.tab_name(name);
    let shift = s
        .tabs
        .moving
        .filter(|(p, _)| *p == name)
        .map_or(0., |(_, dx)| dx);
    let held = shift.abs() >= 4.;
    let active = if s.light_canvas && matches!(name, Page::Canvas(_)) {
        0x3a3a3b
    } else {
        ACTIVE
    };
    let h = if selected { 38. } else { 32. };
    let motion = slots.clone();
    let mut body = el()
        .key(format!("tab-{name:?}"))
        .label(label.clone())
        .role("tab")
        .a11y_selected(selected)
        .focusable(true)
        .size(tw, h)
        .absolute(x + shift, 6.)
        .fill(c(if selected {
            active
        } else if hover {
            ROLLOVER
        } else {
            STRIP
        }))
        .corners(if selected { [8., 8., 0., 0.] } else { [8.; 4] })
        .cursor(Cursor::Pointer)
        // Reopening the background after a modal can synthesize a hover enter.
        // Only pointer motion should reveal the close button.
        .on_pointer_move_local(move |s: &mut Desk, _, tx| {
            if s.tabs.over == Some(name) {
                tx.live_only();
            } else {
                s.tabs.over = Some(name);
                tx.instant();
            }
        })
        .on_hover_change(move |s: &mut Desk, on, tx| {
            if !on && s.tabs.over == Some(name) {
                s.tabs.over = None;
                tx.instant();
            }
        })
        .on_secondary_press(move |s: &mut Desk, p, tx| {
            s.dialog = Dialog::Tab(name, p.x, p.y);
            tx.instant()
        })
        .on_drag(move |s: &mut Desk, d, tx| {
            tx.instant();
            match d.phase {
                Phase::Down => {
                    if s.tabs.active != name {
                        s.visit(name)
                    }
                    // An accessibility press is not a pointer enter. Keep hover independent.
                    s.tabs.moving = Some((name, 0.));
                }
                Phase::Move => {
                    if let Some(hot) = motion.iter().find(|q| q.page == name) {
                        let lo = motion[0].x - hot.x;
                        let hi = motion.last().unwrap().end() - hot.end();
                        s.tabs.moving = Some((name, d.dx.clamp(lo.min(0.), hi.max(0.))));
                    }
                }
                Phase::Up => {
                    if !d.cancelled()
                        && d.dx.abs() >= 4.
                        && let Some(index) = motion.iter().position(|q| q.page == name)
                        && let Some(target) = position(&motion, name, d.dx)
                    {
                        s.tabs.reorder(name, target as isize - index as isize)
                    }
                    s.tabs.moving = None;
                }
            }
        });
    if selected {
        body = body
            .child(tail(true, active).absolute(-10., 28.))
            .child(tail(false, active).absolute(tw, 28.));
    }
    let max = tw - 55.;
    if title_len(&label) > max {
        body = body.help(label.clone())
    }
    body = body.child(caption_tab(name, fg).absolute(9., 8.5)).child(
        box_at(30., 0., max, 32.).center_y().clip_rounded(0.).child(
            caption(label, 13., if selected { 540. } else { 400. }, fg)
                .max_w(max)
                .single_line()
                .truncate_fade(),
        ),
    );
    if hover && !held {
        body = body.child(
            hit(
                format!("close-{name:?}"),
                "关闭标签页",
                20.,
                20.,
                move |s| s.close_page(name),
            )
            .center()
            .radius(5.)
            .hover(c(0x454545))
            .child(
                canvas(
                    Shape::new()
                        .stroke_svg("M5 5L19 19M19 5L5 19", 1.48, LineCap::Round, c(fg))
                        .view_box(24., 24.),
                )
                .size(12., 12.),
            )
            .absolute(tw - 26., 6.),
        );
    }
    if s.jobs.iter().any(|j| j.source == name && !j.finished) {
        body = body.child(rect(11., 27., 10., 2., 1., BLUE))
    }
    body
}
pub fn view(s: &Desk, w: f32, margin: ChromeInsets) -> El {
    let x = margin
        .leading
        .max(if cfg!(target_os = "macos") { 90. } else { 12. });
    let (slots, extra) = slots(s, x + 44., w - margin.trailing - 96.);
    let slots = std::rc::Rc::new(slots);
    let mut strip = rect(0., 0., w, BAR, 0., STRIP)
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
                    0x292929
                } else {
                    STRIP
                }))
                .radius(8.)
                .hover(c(ROLLOVER))
                .help("首页")
                .child(canvas(Shape::new().stroke_svg("M3.5 10Q3.5 9 5 7.8L10.5 3Q12 2 13.5 3L19 7.8Q20.5 9 20.5 10V19Q20.5 20.8 18.7 20.8H14V16Q12 14.5 10 16V20.8H5Q3.5 20.8 3.5 19Z",1.72,LineCap::Round,c(if s.tabs.active==Page::Home{LESS}else{0x909090})).view_box(24.,24.)).size(17.,17.))
                .absolute(x, 6.),
        );
    let hide = |p: Page| p == s.tabs.active || Some(p) == s.tabs.over;
    let mut moving = None;
    let mut preview = slots.to_vec();
    if let Some((p, dx)) = s.tabs.moving
        && dx.abs() >= 4.
        && let Some(index) = preview.iter().position(|q| q.page == p)
        && let Some(to) = position(&preview, p, dx)
    {
        let hot = preview.remove(index);
        preview.insert(to, hot);
        let mut left = x + 44.;
        for q in &mut preview {
            if q.page != p {
                q.x = left
            }
            left += q.w + GAP;
        }
    }
    if slots.first().is_none_or(|k| !hide(k.page)) {
        strip = strip.child(rect(x + 40., 16., 1., 12., 0., 0x383838).key("home-separator"));
    }
    for (i, q) in preview.iter().enumerate() {
        if !hide(q.page)
            && preview.get(i + 1).is_none_or(|next| !hide(next.page))
            && s.tabs.moving.is_none()
        {
            strip =
                strip.child(rect(q.end() + 2., 16., 1., 12., 0., 0x383838).key(format!("rule-{i}")))
        }
        let face = item(s, *q, &slots);
        if s.tabs.moving.is_some_and(|(k, _)| k == q.page) {
            moving = Some(face)
        } else {
            strip = strip.child(face);
        }
    }
    let px = slots.last().map_or(x + 34., |q| q.end() + 12.);
    strip = strip.child(
        hit("plus-menu", "新建", 32., 32., move |s| {
            s.dialog = Dialog::New(px)
        })
        .center()
        .hover(c(ROLLOVER))
        .radius(8.)
        .help("新建画布项目或对话")
        .child(icon("add", 17., 0x898989))
        .absolute(if slots.is_empty() { px + 12. } else { px }, 6.),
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
