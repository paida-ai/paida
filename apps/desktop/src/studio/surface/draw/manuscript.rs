//! Read-only preview of the formatting commands on a text card. The source
//! remains plain text for editing, undo, exports, and generation. No links,
//! embedded HTML, or other external content are loaded or executed.
use super::*;
use paida_ui::tokens::font;
use rune::Span;

#[derive(Default)]
struct Preview {
    display: String,
    spans: Vec<Span>,
    strikes: Vec<(usize, usize, Option<rune::Color>)>,
}

#[derive(Clone, Copy, Default)]
struct Style {
    heading: Option<f32>,
    quote: bool,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    link: bool,
}

impl Preview {
    fn run(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        let begin = self.display.len();
        self.display.push_str(text);
        let end = self.display.len();
        if style.strike {
            self.strikes.push((begin, end, None));
        }
        let mut span = Span::new(begin, end);
        if let Some(size) = style.heading {
            span = span.size(size);
        }
        if style.bold || style.heading.is_some() {
            span = span.weight(font::BOLD);
        }
        if style.italic {
            span = span.italic();
        }
        if style.quote {
            span = span.color(c(drama::MUTED));
        }
        if style.link {
            span = span.color(c(tone::LINK)).underline(c(tone::LINK));
        }
        if style.underline {
            span = span.underline(c(drama::INK));
        }
        if style.heading.is_some()
            || style.quote
            || style.link
            || style.underline
            || style.italic
            || style.bold
        {
            self.spans.push(span);
        }
    }

    fn line(&mut self, line: &str, size: f32) {
        let mut style = Style::default();
        let mut rest = line;
        if let Some(value) = rest.strip_prefix("> ") {
            self.display.push_str("│ ");
            style.quote = true;
            rest = value;
        }
        for (mark, factor) in [("# ", 1.55), ("## ", 1.34), ("### ", 1.16)] {
            if let Some(value) = rest.strip_prefix(mark) {
                rest = value;
                style.heading = Some(size * factor);
                break;
            }
        }
        if rest == "---" {
            self.run(
                "────────────",
                Style {
                    quote: true,
                    ..Style::default()
                },
            );
            return;
        }
        // Bound syntax work on imported or pasted text. Unrecognized markers
        // stay visible exactly as authored rather than dropping a paragraph.
        let mut budget = 128;
        while budget > 0 {
            let Some(at) = rest.find(['*', '~', '<', '[']) else {
                break;
            };
            budget -= 1;
            self.run(&rest[..at], style);
            rest = &rest[at..];
            let mut current = style;
            let (open, close) = if rest.starts_with("***") {
                current.bold = true;
                current.italic = true;
                ("***", "***")
            } else if rest.starts_with("**") {
                current.bold = true;
                ("**", "**")
            } else if rest.starts_with('*') {
                current.italic = true;
                ("*", "*")
            } else if rest.starts_with("~~") {
                current.strike = true;
                ("~~", "~~")
            } else if rest.starts_with("<u>") {
                current.underline = true;
                ("<u>", "</u>")
            } else if rest.starts_with('[') {
                current.link = true;
                ("[", "](")
            } else {
                self.run(&rest[..1], style);
                rest = &rest[1..];
                continue;
            };
            if let Some((content, after)) = rest[open.len()..].split_once(close)
                && !content.is_empty()
                && !content.starts_with(' ')
                && !content.ends_with(' ')
            {
                if !current.link {
                    self.run(content, current);
                    rest = after;
                    continue;
                }
                if let Some((address, tail)) = after.split_once(')')
                    && (address.starts_with("https://") || address.starts_with("http://"))
                {
                    self.run(content, current);
                    rest = tail;
                    continue;
                }
            }
            self.run(open, style);
            rest = &rest[open.len()..];
        }
        self.run(rest, style);
    }
    fn build(text: &str, size: f32) -> Self {
        let mut preview = Self::default();
        for (index, line) in text.split('\n').enumerate() {
            if index != 0 {
                preview.display.push('\n');
            }
            preview.line(line, size);
        }
        preview
    }
}

impl Studio {
    pub(in crate::studio) fn manuscript_preview(text: &str, size: f32) -> El {
        if !text.contains(['#', '*', '~', '<', '[', '>', '-']) {
            return label(text, size, drama::INK);
        }
        let preview = Preview::build(text, size);
        label(preview.display, size, drama::INK)
            .spans(preview.spans)
            .strikes(preview.strikes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_preview_renders_toolbar_markup_with_utf8_offsets_and_never_executes_html() {
        let input = "# 夜车\n**蓝色**的 *雨衣* ~~空~~<u>票根</u>\n> 后半句\n---\n[资料](https://example.invalid)\n<script>原样</script>";
        let p = Preview::build(input, font::BODY);
        assert_eq!(
            p.display,
            "夜车\n蓝色的 雨衣 空票根\n│ 后半句\n────────────\n资料\n<script>原样</script>"
        );
        let (a, b, _) = p.strikes[0];
        assert_eq!(&p.display[a..b], "空");
        for s in p.spans {
            assert!(
                p.display.is_char_boundary(s.start as usize)
                    && p.display.is_char_boundary(s.end as usize)
            );
        }
        let raw = "门牌 3 * 2 * 1\n[尚未闭合\n**原样";
        assert_eq!(Preview::build(raw, font::BODY).display, raw);
    }
}
