use super::*;
use draw::{action, item_text, symbol};
use rune::{TextStyle, text_input};

const TRACK: &str = "node-duration-slider";
const NUMBER: &str = "node-duration-input";
fn legal(s: &Studio, n: &Node) -> Vec<u32> {
    let rm = composer::resolve_media(s, n);
    let mut choices = if let Some(spec) = rm.spec {
        if spec.durations.is_empty() {
            spec.seconds_default().into_iter().collect()
        } else {
            spec.durations
        }
    } else if rm.typed() {
        Vec::new()
    } else {
        rm.constraints
            .map(|mc| mc.legal_durations())
            .unwrap_or_default()
    };
    choices.sort_unstable();
    choices.dedup();
    choices
}
fn set(s: &mut Studio, id: Id, sec: Option<u32>) {
    if s.draft.owner != Some(id) || s.draft.popover != Some(NodePopover::Params) {
        return;
    }
    s.pin_node_model(id);
    s.draft.prefs_mut(id).seconds = sec;
    s.draft.duration_edit = None;
}
fn change(s: &mut Studio, delta: isize) {
    let Some(n) = s.current().and_then(|id| s.board.get(id)) else {
        return;
    };
    let opts = legal(s, n);
    let id = n.id;
    let current = composer::resolve_media(s, n)
        .tuple
        .seconds
        .unwrap_or_default();
    let i = opts.binary_search(&current).unwrap_or_default();
    if let Some(value) = i
        .checked_add_signed(delta)
        .and_then(|index| opts.get(index))
    {
        set(s, id, Some(*value));
    }
}
fn confirm(s: &mut Studio, tx: &mut Tx) {
    if let Some(n) = s.current().and_then(|id| s.board.get(id))
        && let Some(input) = s.draft.duration_edit.as_ref()
    {
        let sec = input.text.trim().parse::<u32>().ok();
        if sec.is_some_and(|v| legal(s, n).contains(&v)) {
            set(s, n.id, sec);
        } else {
            s.draft.duration_edit = None;
            s.session.jobs.note("当前模型不支持该时长，已保留原值");
        }
    }
    tx.focus(TRACK, false);
    tx.instant();
}
pub(in crate::studio::panel) fn key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.drama_canvas() || s.draft.popover != Some(NodePopover::Params) {
        return false;
    }
    let number = tx.focused() == Some(NUMBER);
    if !number && tx.focused() != Some(TRACK) {
        return false;
    }
    match e.key {
        Key::Left | Key::Right if number => return false,
        Key::Up | Key::Right => change(s, 1),
        Key::Down | Key::Left => change(s, -1),
        Key::Enter if number => confirm(s, tx),
        Key::Enter => {
            s.draft.close_popover();
            tx.focus("node-params-trigger", false);
        }
        _ => return false,
    }
    tx.instant();
    true
}
pub(super) fn section(s: &Studio, n: &Node, width: f32) -> El {
    let opts = legal(s, n);
    let id = n.id;
    let current = composer::resolve_media(s, n)
        .tuple
        .seconds
        .or_else(|| opts.first().copied());
    let index = opts
        .binary_search(&current.unwrap_or_default())
        .unwrap_or_default();
    let enabled = opts.len() > 1;
    let last = opts.len().saturating_sub(1);
    let numeric = if width >= 340. { 90. } else { 72. };
    let rail = width - numeric - space::XL;
    let value = current.map(|v| v.to_string()).unwrap_or_else(|| "—".into());
    let initial = TextEdit::new(value.clone());
    let entry = s.draft.duration_edit.as_ref().unwrap_or(&initial);
    let x = index as f32 / last.max(1) as f32 * rail;
    let mut slider = el()
        .key(TRACK)
        .size(rail, 24.)
        .role("slider")
        .label(format!("片段时长 {value} 秒，方向键调整"))
        .focusable(enabled)
        .disabled(!enabled)
        .keyboard_focus_only()
        .focus_ring(1.5, 1., c(ink::ACTION.focus))
        .child(
            el().size(rail, 12.)
                .absolute(0., 6.)
                .radius(radius::MARQUEE)
                .fill(c(ink::TRACK)),
        )
        .child(
            el().size(x, 12.)
                .absolute(0., 6.)
                .radius(radius::MARQUEE)
                .fill(c(ink::TRACK_FILL)),
        );
    let ticks = (last.saturating_sub(1)).min(8);
    for step in 1..=ticks {
        let left = step as f32 / (ticks + 1) as f32 * rail;
        slider = slider.child(
            el().size(1., 4.)
                .absolute(left - 0.5, 10.)
                .fill(c(ink::MUTED).alpha(0.4)),
        );
    }
    if enabled {
        slider = slider.child(
            el().size(4., 16.)
                .absolute(x - 2., 4.)
                .radius(radius::CHIP)
                .fill(c(ink::INK)),
        );
    }
    let mut row = el().size(width, 44.);
    for tick in 0..=last.min(3) {
        let pos = (tick * last + last.min(3) / 2) / last.min(3).max(1);
        let Some(&sec) = opts.get(pos) else {
            continue;
        };
        let left = (pos as f32 / last.max(1) as f32 * (rail - 6.) - 11.).clamp(-11., rail - 17.);
        row = row.child(
            action(
                &format!("node-dur-{sec}"),
                &format!("{sec} 秒"),
                28.,
                18.,
                false,
                (!enabled).then_some("由模型固定"),
                move |s, _| set(s, id, Some(sec)),
            )
            .center()
            .child(item_text(sec.to_string(), font::DETAIL, ink::MUTED))
            .absolute(left, 24.),
        );
    }
    if enabled {
        slider = slider
            .cursor(Cursor::Pointer)
            .on_drag(move |s: &mut Studio, d, tx| {
                if d.phase == Phase::Down {
                    tx.focus(TRACK, false);
                    d.data = s
                        .draft
                        .prefs_for(id)
                        .and_then(|p| p.seconds)
                        .map_or(-1., |v| v as f32);
                }
                let sec = if d.cancelled() {
                    (d.data >= 0.).then_some(d.data as u32)
                } else {
                    Some(opts[((d.x / d.w).clamp(0., 1.) * last as f32).round() as usize])
                };
                set(s, id, sec);
                tx.instant();
            });
    }
    let number = if enabled {
        let saved = initial.clone();
        let selected = initial.clone();
        text_input(entry, TextStyle::new(font::CONTROL, font::MEDIUM))
            .single_line()
            .key(NUMBER)
            .label("输入模型支持的秒数并回车")
            .on_edit(move |s: &mut Studio| {
                s.draft.duration_edit.get_or_insert_with(|| saved.clone())
            })
            .on_focus_change(move |s: &mut Studio, on, tx| {
                if on && s.draft.popover == Some(NodePopover::Params) {
                    let field = s
                        .draft
                        .duration_edit
                        .get_or_insert_with(|| selected.clone());
                    field.set_selection(0, field.text.len());
                    tx.instant();
                }
            })
            .on_submit(confirm)
            .color(c(ink::INK))
            .caret(c(ink::INK), c(tone::SELECTION))
            .size(numeric - 43., 21.)
            .absolute(space::SM, 7.)
    } else {
        item_text(value, font::CONTROL, ink::MUTED).absolute(space::SM, 8.)
    };
    let mut field = el()
        .size(numeric, 36.)
        .radius(radius::ELEMENT)
        .fill(c(ink::TRACK))
        .child(number)
        .child(item_text("s", font::CAPTION, ink::PLACEHOLDER).absolute(numeric - 32., 9.));
    if enabled {
        for (name, icon, delta, y) in [("add", "up-small", 1, 1.), ("sub", "down-small", -1, 17.)] {
            let blocked = (delta == 1 && index == last) || (delta == -1 && index == 0);
            field = field.child(
                action(
                    &format!("node-duration-{name}"),
                    if delta == 1 {
                        "增加时长"
                    } else {
                        "减少时长"
                    },
                    20.,
                    17.,
                    false,
                    blocked.then_some("已到模型允许的范围边界"),
                    move |s, _| change(s, delta),
                )
                .center()
                .child(symbol(
                    icon,
                    font::BODY,
                    if blocked {
                        ink::PLACEHOLDER
                    } else {
                        ink::MUTED
                    },
                ))
                .absolute(numeric - 21., y),
            );
        }
    }
    row.child(slider).child(field.absolute(width - numeric, 1.))
}
