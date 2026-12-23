//! Byte-buffered Server-Sent Events (SSE) decoder.
//! Splits lines strictly on raw CR/LF bytes so multi-byte UTF-8 characters
//! (such as CJK text) split across transport chunks are never corrupted.

pub const MAX_SSE_LINE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_SSE_EVENT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SSE_TOTAL_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SseEvent {
    pub event: String,
    pub data: String,
}

#[derive(Default)]
struct SseState {
    event_name: String,
    data_lines: Vec<String>,
    data_bytes: usize,
    saw_first_line: bool,
}

#[derive(Default)]
pub(crate) struct SseDecoder {
    pending: Vec<u8>,
    total_bytes: usize,
    state: SseState,
}

impl SseDecoder {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<SseEvent>, String> {
        self.total_bytes = self
            .total_bytes
            .checked_add(chunk.len())
            .ok_or("SSE 响应体超出大小限制")?;
        if self.total_bytes > MAX_SSE_TOTAL_BYTES {
            return Err("SSE 响应体超出大小限制".into());
        }
        if self.pending.len() > MAX_SSE_LINE_BYTES {
            return Err("SSE 单行超出大小限制".into());
        }
        self.pending.extend_from_slice(chunk);

        let mut events = Vec::new();
        let mut cursor = 0usize;
        while cursor < self.pending.len() {
            let slice = &self.pending[cursor..];
            let Some(pos) = slice.iter().position(|&b| b == b'\n' || b == b'\r') else {
                break;
            };
            let abs = cursor + pos;
            if self.pending[abs] == b'\r' && abs + 1 >= self.pending.len() {
                // Hold trailing CR so a CRLF split across chunks is handled as one break.
                break;
            }
            let line_bytes = &self.pending[cursor..abs];
            if line_bytes.len() > MAX_SSE_LINE_BYTES {
                return Err("SSE 单行超出大小限制".into());
            }
            let line = decode_line(line_bytes, !self.state.saw_first_line)?;
            self.state.saw_first_line = true;
            cursor = if self.pending[abs] == b'\r' && self.pending[abs + 1] == b'\n' {
                abs + 2
            } else {
                abs + 1
            };
            if let Some(ev) = self.state.consume_line(line)? {
                events.push(ev);
            }
        }
        if cursor > 0 {
            self.pending.drain(..cursor);
        }
        if self.pending.len() > MAX_SSE_LINE_BYTES {
            return Err("SSE 单行超出大小限制".into());
        }
        Ok(events)
    }

    pub fn finish(&mut self) -> Result<Vec<SseEvent>, String> {
        let mut events = Vec::new();
        if !self.pending.is_empty() {
            let mut rest = std::mem::take(&mut self.pending);
            if rest.last() == Some(&b'\r') {
                rest.pop();
            }
            if rest.len() > MAX_SSE_LINE_BYTES {
                return Err("SSE 单行超出大小限制".into());
            }
            let line = decode_line(&rest, !self.state.saw_first_line)?;
            self.state.saw_first_line = true;
            if let Some(ev) = self.state.consume_line(line)? {
                events.push(ev);
            }
        }
        if let Some(ev) = self.state.dispatch() {
            events.push(ev);
        }
        Ok(events)
    }
}

impl SseState {
    fn consume_line(&mut self, line: &str) -> Result<Option<SseEvent>, String> {
        if line.is_empty() {
            return Ok(self.dispatch());
        }
        if line.starts_with(':') {
            return Ok(None);
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => {
                if value.len() > MAX_SSE_LINE_BYTES {
                    return Err("SSE 事件名超出大小限制".into());
                }
                self.event_name.clear();
                self.event_name.push_str(value);
            }
            "data" => {
                let extra = value.len() + usize::from(!self.data_lines.is_empty());
                self.data_bytes = self
                    .data_bytes
                    .checked_add(extra)
                    .ok_or("SSE 事件数据超出大小限制")?;
                if self.data_bytes > MAX_SSE_EVENT_BYTES {
                    return Err("SSE 事件数据超出大小限制".into());
                }
                self.data_lines.push(value.to_owned());
            }
            _ => {
                // Ignore `id`, `retry`, and unknown fields so servers cannot alter retry policy.
            }
        }
        Ok(None)
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        let event = std::mem::take(&mut self.event_name);
        if self.data_lines.is_empty() {
            self.data_bytes = 0;
            return None;
        }
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        self.data_bytes = 0;
        Some(SseEvent { event, data })
    }
}

fn decode_line(bytes: &[u8], strip_bom: bool) -> Result<&str, String> {
    let trimmed = if strip_bom && bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    std::str::from_utf8(trimmed).map_err(|_| "SSE 数据包含无效的 UTF-8 字节".into())
}
