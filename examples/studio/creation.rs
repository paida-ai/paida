//! Independent picture and video surfaces. Only a confirmed, immutable snapshot
//! enters the same review job queue used by board nodes and film shots.
use super::*;
use paida_generation::{Dimensions, validate_inputs};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Image,
    Video,
}
impl Mode {
    pub fn video(self) -> bool {
        self == Self::Video
    }
    pub fn id(self) -> usize {
        usize::from(self.video())
    }
    pub fn title(self) -> &'static str {
        if self.video() {
            "视频生成"
        } else {
            "图片生成"
        }
    }
    pub fn icon(self) -> &'static str {
        if self.video() { "video" } else { "image" }
    }
    pub fn scene(self) -> &'static str {
        if self.video() {
            "generate-video"
        } else {
            "generate-image"
        }
    }
    pub fn qualities(self) -> [&'static str; 3] {
        if self.video() {
            ["720P", "1080P", "2K"]
        } else {
            ["1K", "2K", "4K"]
        }
    }
    pub fn count(self, n: usize) -> String {
        format!("{} {}", n, if self.video() { "条" } else { "张" })
    }
}
pub const RATIOS: [&str; 5] = ["16:9", "9:16", "1:1", "4:3", "21:9"];
pub const STYLES: [&str; 5] = ["原始风格", "电影质感", "胶片颗粒", "自然光", "手绘分镜"];
pub const LENGTHS: [u32; 5] = [4, 5, 6, 8, 10];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionList {
    Kind,
    Model,
    Size,
    Count,
    Length,
    Style,
    Material,
    Target,
}
#[derive(Clone, Copy)]
pub struct Options {
    pub supplier: Option<usize>,
    pub ratio: usize,
    pub quality: usize,
    pub count: usize,
    pub length: usize,
    pub style: usize,
}
impl Options {
    fn new(mode: Mode) -> Self {
        Self {
            supplier: None,
            ratio: 0,
            quality: usize::from(!mode.video()),
            count: if mode.video() { 1 } else { 4 },
            length: 0,
            style: 0,
        }
    }
    fn dimensions(self, mode: Mode) -> Dimensions {
        let edge = if mode.video() {
            [1280, 1920, 2048]
        } else {
            [1024, 2048, 4096]
        }[self.quality];
        let (a, b) = [(16, 9), (9, 16), (1, 1), (4, 3), (21, 9)][self.ratio];
        let fit = |v: u32| (v * edge / a.max(b)).div_ceil(2) * 2;
        Dimensions {
            width: fit(a),
            height: fit(b),
        }
    }
    pub fn format(self, mode: Mode) -> String {
        format!(
            "{}  ·  {}",
            RATIOS[self.ratio],
            mode.qualities()[self.quality]
        )
    }
}
#[derive(Clone)]
pub struct Intent {
    pub prompt: String,
    pub reference: Vec<usize>,
    pub preset: Options,
    pub provider: String,
    pub model: String,
    pub mode: Mode,
}
impl Intent {
    pub fn summary(&self) -> String {
        let mode = self.mode;
        let o = self.preset;
        let length = if mode.video() {
            format!("  ·  {} 秒", LENGTHS[o.length])
        } else {
            String::new()
        };
        format!(
            "{}{length}  ·  {}  ·  {}",
            o.format(mode),
            mode.count(o.count),
            STYLES[o.style]
        )
    }
}
pub struct Entry {
    pub request: Intent,
    pub results: Vec<usize>,
    pub destinations: Vec<(usize, usize)>,
    pub selected: usize,
}
pub struct Generator {
    pub prompt: TextEdit,
    pub references: Vec<usize>,
    pub preset: Options,
    pub history: Vec<Entry>,
    pub current: Option<usize>,
    pub popup: Option<(OptionList, f32)>,
    pub expanded: bool,
    pub scroll: f32,
    pub options_scroll: f32,
    pub offset: usize,
}
impl Generator {
    pub fn new(mode: Mode) -> Self {
        Self {
            prompt: TextEdit::new("").with_return_inserts_newline(true),
            references: vec![],
            preset: Options::new(mode),
            history: vec![],
            current: None,
            popup: None,
            expanded: false,
            scroll: 0.,
            options_scroll: 0.,
            offset: 0,
        }
    }
    pub fn entry(&self) -> Option<&Entry> {
        self.current.and_then(|i| self.history.get(i))
    }
    pub fn reset(&mut self, mode: Mode) {
        self.prompt = TextEdit::new("").with_return_inserts_newline(true);
        self.references.clear();
        self.preset = Options::new(mode);
        self.current = None;
        self.popup = None;
        self.expanded = false;
    }
    pub fn set_prompt(&mut self, text: &str) {
        self.prompt = TextEdit::new(text).with_return_inserts_newline(true);
    }
    pub fn pick(&mut self, row: OptionList, x: f32) {
        self.popup = Some((row, x));
        self.options_scroll = 0.;
    }
}

impl Desk {
    pub fn creation(&self) -> Option<Mode> {
        if let Page::Generate(mode) = self.tabs.active {
            Some(mode)
        } else {
            None
        }
    }
    pub fn generator(&self, mode: Mode) -> &Generator {
        &self.generators[mode.id()]
    }
    pub fn generator_mut(&mut self, mode: Mode) -> &mut Generator {
        &mut self.generators[mode.id()]
    }
    pub fn choose_tool(&mut self, i: usize) {
        if i < 2 {
            self.open_creation(if i == 0 { Mode::Image } else { Mode::Video })
        } else {
            self.dialog = Dialog::Work(i);
        }
    }
    pub fn open_creation(&mut self, mode: Mode) {
        self.visit(Page::Generate(mode));
        self.generator_mut(mode).popup = None;
    }
    pub fn provider_for(&self, mode: Mode) -> usize {
        let index = self
            .generator(mode)
            .preset
            .supplier
            .unwrap_or(self.providers.defaults[mode.id()]);
        self.providers.active(index, mode.video())
    }
    pub fn material(&mut self, mode: Mode, art: usize) {
        let limit = self.providers.list[self.provider_for(mode)]
            .saved
            .reference_limit()
            .min(5);
        let g = self.generator_mut(mode);
        g.popup = None;
        if TAKES.contains(&art) {
            self.alert("当前配置使用图片参考，请选一张图片");
        } else if g.references.contains(&art) {
            self.alert("已引用这张图片");
        } else if g.references.len() >= limit {
            self.alert(format!("该服务最多使用 {limit} 张参考，请先移除已有引用"));
        } else {
            g.references.push(art);
        }
    }
    pub fn restore_generation(&mut self, mode: Mode, index: usize, copy: bool) {
        self.stop_media();
        let g = self.generator_mut(mode);
        let Some(entry) = g.history.get(index) else {
            return;
        };
        let data = entry.request.clone();
        g.current = if copy { None } else { Some(index) };
        g.references = data.reference;
        g.preset = data.preset;
        g.set_prompt(&data.prompt);
        g.expanded = false;
        g.popup = None;
    }
    pub fn generation_plan(&self, mode: Mode) -> Result<Intent, String> {
        let g = self.generator(mode);
        let idx = self.provider_for(mode);
        let p = &self.providers.list[idx].saved;
        let cap = providers::medium(mode.video(), !g.references.is_empty());
        let text = g.prompt.text.trim();
        validate_inputs(
            p,
            cap,
            text,
            g.references.len(),
            Some(g.preset.dimensions(mode)),
            mode.video().then_some(LENGTHS[g.preset.length]),
        )?;
        let mut preset = g.preset;
        preset.supplier = Some(idx);
        let model = if p.model.is_empty() {
            p.driver.label().to_owned()
        } else {
            p.model.clone()
        };
        Ok(Intent {
            mode,
            prompt: text.to_owned(),
            reference: g.references.clone(),
            preset,
            provider: p.name.clone(),
            model,
        })
    }
    pub fn plan_creation(&mut self, mode: Mode) {
        self.generator_mut(mode).popup = None;
        match self.generation_plan(mode) {
            Ok(intent) => {
                self.pending_creation = Some(intent);
                self.dialog = Dialog::CreateTrial;
            }
            Err(e) => self.alert(e),
        }
    }
    pub fn confirm_creation(&mut self) {
        let Some(data) = self.pending_creation.take() else {
            return;
        };
        if self.tabs.active != Page::Generate(data.mode) {
            return;
        }
        let mode = data.mode;
        self.stop_media();
        let g = self.generator_mut(mode);
        let index = g.history.len();
        g.history.push(Entry {
            request: data,
            results: vec![],
            destinations: vec![],
            selected: 0,
        });
        g.current = Some(index);
        g.scroll = 0.;
        g.expanded = false;
        self.queue(&[Target::Generation(mode, index)]);
    }
    pub fn place_creation(&mut self, mode: Mode, canvas: Option<usize>) {
        let Some(source) = self.generator(mode).current else {
            return;
        };
        let Some(entry) = self.generator(mode).entry() else {
            return;
        };
        let Some(art) = entry.results.get(entry.selected).copied() else {
            return;
        };
        let snapshot = entry.request.clone();
        let versions = entry.results.clone();
        let selected = entry.selected;
        self.generator_mut(mode).popup = None;
        if let Some(b) = canvas {
            self.visit(Page::Canvas(b));
        } else {
            self.start();
        }
        self.cancel_board_action();
        let name = trim(&snapshot.prompt, 15);
        let mut node = self.draft(graph::Kind::media(art), name);
        node.versions = versions;
        node.choose(selected);
        node.provider = snapshot.preset.supplier.unwrap_or(mode.id());
        node.refs = snapshot.reference;
        node.ratio = snapshot.preset.ratio;
        node.quality = snapshot.preset.quality;
        node.amount = snapshot.preset.count;
        node.style = snapshot.preset.style;
        node.length = snapshot.preset.length;
        node.prompt = TextEdit::new(snapshot.prompt).with_return_inserts_newline(true);
        let board = self.board_id();
        let id = self.insert(node);
        let entry = &mut self.generator_mut(mode).history[source];
        if entry.request.preset.count > entry.results.len() {
            entry.destinations.push((board, id));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfers_keep_render_options_and_later_takes_do_not_change_the_selection() {
        let mut s = Desk::new();
        let mode = Mode::Video;
        s.open_creation(mode);
        let g = s.generator_mut(mode);
        g.set_prompt("横移看向站台");
        g.preset.quality = 0;
        g.preset.count = 3;
        g.preset.length = 1;
        g.preset.style = 2;
        let plan = s
            .generation_plan(mode)
            .expect("sample video preset must validate");
        assert_eq!(plan.preset.count, 3);
        s.plan_creation(mode);
        s.confirm_creation();
        assert_eq!(s.jobs.len(), 3);
        s.tick_jobs(10.);
        s.tick_jobs(11.81);
        s.place_creation(mode, None);
        let chosen = s.board().nodes[0].art;
        s.tick_jobs(15.);
        let node = &s.board().nodes[0];
        assert_eq!(node.versions.len(), 3);
        assert_eq!(node.art, chosen);
        assert_eq!(composer::resolution(node), "720P");
        assert_eq!(node.amount, 3);
        assert_eq!(node.length, 1);
        assert_eq!(node.style, 2);
        assert!(s.generator(mode).entry().unwrap().destinations.is_empty());
    }
    #[test]
    fn generation_snapshot_survives_navigation_and_arrives_without_an_automatic_adoption() {
        let mut s = Desk::new();
        let (still, film) = (Mode::Image, Mode::Video);
        s.open_creation(still);
        s.generator_mut(still).set_prompt("灯光 A");
        s.plan_creation(still);
        s.generator_mut(still).set_prompt("灯光 B");
        s.confirm_creation();
        s.confirm_creation();
        assert_eq!(s.jobs.len(), 4);
        s.open_creation(film);
        s.generator_mut(film).set_prompt("我的视频");
        s.tick_jobs(20.);
        s.tick_jobs(24.);
        assert_eq!(s.tabs.active, Page::Generate(film));
        assert!(s.generator(film).entry().is_none());
        let entry = s.generator(still).entry().unwrap();
        assert_eq!(entry.request.prompt, "灯光 A");
        assert_eq!(entry.results.len(), 4);
        assert_eq!(s.generator(still).prompt.text, "灯光 B");
        s.open_creation(still);
        s.place_creation(still, None);
        assert_eq!(s.board().count(), 1);
        assert_eq!(s.board().nodes[0].versions.len(), 4);
        assert_eq!(s.board().nodes[0].amount, 4);
        assert_eq!(s.board().nodes[0].prompt.text, "灯光 A");
        s.undo_board(false);
        assert!(s.board().is_empty());
        assert_eq!(s.generator(still).entry().unwrap().results.len(), 4);
    }
}
