//! Formatting edits the text card body, never its separate AI instruction.
//! Keep Markdown source available for copy, undo and project interchange.
use super::*;
use draw::{action, item_text, symbol};
use sharing::Share;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Format {
    Heading(u8),
    Bold,
    Strike,
    Italic,
    Underline,
    Quote,
    Divider,
    Link,
    Clear,
}
use Format::*;

const FORMATS: [(Format, &str, &str, &str); 11] = [
    (Heading(1), "format-h1", "H1", "一级标题"),
    (Heading(2), "format-h2", "H2", "二级标题"),
    (Heading(3), "format-h3", "H3", "三级标题"),
    (Bold, "format-bold", "bold", "加粗"),
    (Strike, "format-strike", "strike", "删除线"),
    (Italic, "format-italic", "italic", "斜体"),
    (Underline, "format-underline", "underline", "下划线"),
    (Quote, "format-quote", "quote", "引用"),
    (Divider, "format-divider", "divider", "横线"),
    (Link, "format-link", "link", "添加链接"),
    (Clear, "format-clear", "erase-format", "清除格式"),
];

fn strip_lead(s: &str) -> &str {
    for mark in ["### ", "## ", "# ", "> "] {
        if let Some(plain) = s.strip_prefix(mark) {
            return plain;
        }
    }
    s
}

fn plain(s: &str) -> String {
    // Only remove complete matching delimiters. A partial selection or a
    // literal asterisk must never cause us to discard text or a link URL.
    let mut value = strip_lead(s);
    loop {
        let old = value;
        for (left, right) in [("**", "**"), ("~~", "~~"), ("*", "*"), ("<u>", "</u>")] {
            if let Some(inner) = value.strip_prefix(left).and_then(|v| v.strip_suffix(right)) {
                value = inner;
                break;
            }
        }
        if old == value {
            break;
        }
    }
    value.to_owned()
}

fn apply(field: &mut TextEdit, fmt: Format) {
    let full = &field.text;
    let mut a = field.anchor.min(field.focus);
    let mut b = field.anchor.max(field.focus);
    if !full.is_char_boundary(a) || !full.is_char_boundary(b) {
        return;
    }
    if a == b || matches!(fmt, Heading(_) | Quote | Divider) {
        a = full[..a].rfind('\n').map_or(0, |i| i + 1);
        if b > a && full[..b].ends_with('\n') {
            b -= 1;
        } else {
            b += full[b..].find('\n').unwrap_or(full.len() - b);
        }
    }
    // Inline styles belong to the words following a block marker.
    if matches!(fmt, Bold | Strike | Italic | Underline | Link)
        && (a == 0 || full[..a].ends_with('\n'))
    {
        a += full[a..b].len() - strip_lead(&full[a..b]).len();
    }
    let fragment = &full[a..b];
    let mut caret = None;
    let value = match fmt {
        Heading(_) | Quote => {
            let mark = match fmt {
                Heading(1) => "# ",
                Heading(2) => "## ",
                Heading(_) => "### ",
                _ => "> ",
            };
            let remove = fragment.split('\n').all(|v| v.starts_with(mark));
            fragment
                .split('\n')
                .map(|line| {
                    let plain = strip_lead(line);
                    if remove {
                        plain.to_owned()
                    } else {
                        format!("{mark}{plain}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Divider => {
            let line = if fragment.is_empty() {
                "---\n".to_owned()
            } else {
                format!("{fragment}\n---\n")
            };
            caret = Some(a + line.len());
            line
        }
        Link => {
            let link = format!("[{fragment}]()");
            caret = Some(
                a + if fragment.is_empty() {
                    1
                } else {
                    link.len() - 1
                },
            );
            link
        }
        Clear => fragment
            .split('\n')
            .map(plain)
            .collect::<Vec<_>>()
            .join("\n"),
        _ => {
            let (left, right) = match fmt {
                Bold => ("**", "**"),
                Strike => ("~~", "~~"),
                Italic => ("*", "*"),
                _ => ("<u>", "</u>"),
            };
            let strip = fragment
                .strip_prefix(left)
                .and_then(|v| v.strip_suffix(right))
                .filter(|s| fmt != Italic || (!s.starts_with('*') && !s.ends_with('*')));
            if let Some(inner) = strip {
                inner.to_owned()
            } else {
                if fragment.is_empty() {
                    caret = Some(a + left.len());
                }
                format!("{left}{fragment}{right}")
            }
        }
    };
    if &value == fragment {
        return;
    }
    field.set_selection(a, b);
    field.insert(&value);
    if let Some(pos) = caret {
        field.set_caret(pos);
    } else if a == b {
        field.set_caret(a + value.len());
    } else {
        field.set_selection(a, a + value.len());
    }
}

fn format_body(s: &mut Studio, id: Id, fmt: Format, tx: &mut Tx) {
    if s.current() != Some(id)
        || s.draft.owner != Some(id)
        || s.prompt_composing()
        || s.board.get(id).is_none_or(|n| n.kind != Kind::Text)
        || s.session.jobs.text_task(id).is_some()
    {
        return;
    }
    s.sync_text();
    let (a, b) = (s.draft.input.anchor, s.draft.input.focus);
    s.edit_text_card(id, false, tx);
    s.draft.input.set_selection(a, b);
    apply(&mut s.draft.input, fmt);
    s.sync_text();
    tx.focus("text-body-input", false);
    tx.instant();
}

const FULL: f32 = 844.;
const TOOLS: f32 = 488.;
pub(in crate::studio::panel) fn writing_width(available: f32) -> f32 {
    if available >= FULL {
        FULL
    } else {
        available.min(TOOLS + 2. * metrics::HIT)
    }
}

pub(in crate::studio::panel) fn writing_toolbar(
    s: &Studio,
    n: &Node,
    x: f32,
    y: f32,
    w: f32,
    height: f32,
) -> El {
    let hit = (height - space::XXS).min(metrics::HIT);
    let id = n.id;
    let mut bar = row()
        .key("shot-tools")
        .role("toolbar")
        .label("正文格式")
        .size(w, height)
        .instant_changes()
        .absolute(x, y)
        .items_center()
        .px(space::XXS)
        .radius(radius::MENU)
        .elevation(tone::BUTTON_SHADOW)
        .fill(c(ink::BAR))
        .border(space::HAIR, c(ink::BAR_EDGE));
    let compact = w < FULL;
    let shared = if compact {
        2. * metrics::HIT
    } else {
        Share::ACTIONS.iter().map(|op| op.width()).sum()
    };
    let small = w - shared < 378.;
    let count = if small { 10. } else { 12. };
    let width = ((w - shared - space::XS - 2. * hit) / count).min(35.);
    for (fmt, key, icon, title) in FORMATS {
        if small && matches!(fmt, Heading(2) | Heading(3)) {
            continue;
        }
        if fmt == Divider {
            let paper = action(
                "node-paper",
                "背景色",
                width,
                hit,
                s.draft.popover == Some(NodePopover::Paper),
                None,
                |s, tx| draw::toggle(s, NodePopover::Paper, tx),
            )
            .center()
            .child(symbol("paper-colour", font::TITLE, ink::INK))
            .child(
                el().size(font::SECTION, 3.)
                    .radius(radius::CHIP)
                    .absolute((width - font::SECTION) * 0.5, hit - 6.)
                    .fill(c(if n.paper == crate::canvas::TextPaper::Default {
                        ink::INK
                    } else {
                        writing::paper(n.paper)
                    })),
            );
            bar = bar.child(paper);
        }
        let content = if matches!(fmt, Heading(_)) {
            item_text(icon, font::BODY, ink::INK)
        } else {
            symbol(icon, font::TITLE, ink::INK)
        };
        bar = bar.child(
            action(
                key,
                &format!("{title} · 编辑正文"),
                width,
                hit,
                false,
                s.prompt_composing().then_some("请先确认当前输入"),
                move |s, tx| format_body(s, id, fmt, tx),
            )
            .center()
            .child(content),
        );
    }
    bar = bar
        .child(writing::expand("text-expand", false, hit))
        .child(writing::download(s, hit));
    for op in Share::ACTIONS {
        if compact && op == Share::Sync {
            continue;
        }
        let width = if compact { metrics::HIT } else { op.width() };
        bar = bar.child(op.button(s, id, width, hit, compact));
    }
    bar
}
