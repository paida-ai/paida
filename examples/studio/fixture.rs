//! Fictional review data. Only the desktop's in-memory copy is edited.
use super::*;
pub const SKILLS: [&str; 7] = [
    "剧本开发",
    "角色形象设计",
    "分镜设计",
    "局部重拍",
    "电影感运镜",
    "场景扩展",
    "参考图生视频",
];
pub const TOOLS: [(&str, &str, &str); 6] = [
    ("image", "生成图片", "设计角色和场景"),
    ("video", "生成视频", "让画面动起来"),
    ("sound", "对白与声音", "逐句审听配音"),
    ("brush", "局部修改", "圈出修改区域"),
    ("cube", "图片转场景", "环视取景"),
    ("clip", "分镜试拍", "比较镜头版本"),
];
pub const IMAGES: [(&str, usize, &str); 14] = [
    ("林岚", 4, "角色"),
    ("许川", 2, "角色"),
    ("滨江站", 0, "场景"),
    ("末班车厢", 3, "场景"),
    ("终点站台", 6, "场景"),
    ("黑色手机", 1, "道具"),
    ("旧车票", 5, "道具"),
    ("车窗回眸", 18, "视频"),
    ("低头迟疑", 19, "视频"),
    ("雨幕与倒影", 20, "视频"),
    ("晨雾", 8, "场景"),
    ("雨夜街景", 22, "场景"),
    ("林岚 · 青色外套", 21, "角色"),
    ("许川 · 电话", 7, "角色"),
];
pub const TAKES: [usize; 3] = [18, 19, 20];
pub const CHAPTERS: [&str; 3] = ["末班电车", "另一半车票", "雾散之前"];

pub fn duration(art: usize) -> f64 {
    if art == 20 { 3. } else { 2. }
}
pub fn scene_name(art: usize) -> &'static str {
    IMAGES
        .iter()
        .find(|i| i.1 == art)
        .map_or("构图参考", |i| i.0)
}

static NEXT_SHOT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
pub struct Shot {
    pub id: usize,
    pub name: String,
    pub brief: TextEdit,
    pub reference: Vec<usize>,
    pub choices: Vec<usize>,
    pub chosen: usize,
    pub preview: usize,
    pub seconds: f64,
    pub start: f64,
    pub end: f64,
    pub sound: bool,
    pub line: TextEdit,
    pub speaker: usize,
    pub framing: usize,
    pub motion: usize,
}
impl Shot {
    pub fn new(
        art: usize,
        seconds: f64,
        shot: usize,
        motion: usize,
        desc: &str,
        refs: &[usize],
    ) -> Self {
        Self {
            id: NEXT_SHOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            name: scene_name(art).to_owned(),
            brief: TextEdit::new(desc),
            reference: refs.to_vec(),
            choices: if art == 18 { TAKES.to_vec() } else { vec![art] },
            chosen: 0,
            preview: 0,
            seconds,
            start: 0.,
            end: seconds,
            sound: true,
            line: TextEdit::new(""),
            speaker: 1,
            framing: shot,
            motion,
        }
    }
    pub fn picture(&self) -> usize {
        self.choices[self.chosen]
    }
    pub fn sample(&self) -> usize {
        self.choices[self.preview]
    }
    pub fn length(&self) -> f64 {
        self.end - self.start
    }
    pub fn adopt(&mut self) {
        if self.preview == self.chosen {
            return;
        }
        let len = self.length();
        self.chosen = self.preview;
        if TAKES.contains(&self.picture()) {
            self.seconds = duration(self.picture())
        }
        self.start = 0.;
        self.end = len.min(self.seconds);
    }
}
pub struct Sequence {
    pub title: String,
    pub scenes: Vec<(String, String, TextEdit)>,
    pub shots: Vec<Shot>,
    pub active: usize,
}
fn manuscript(name: &str, site: &str, text: &str) -> (String, String, TextEdit) {
    (
        name.to_owned(),
        site.to_owned(),
        TextEdit::new(text).with_return_inserts_newline(true),
    )
}
impl Sequence {
    pub fn empty(name: &str, body: &str) -> Self {
        Self {
            title: name.to_owned(),
            scenes: vec![manuscript("第一场", "内 · 日", body)],
            shots: vec![],
            active: 0,
        }
    }
    pub fn duration(&self) -> f64 {
        self.shots.iter().map(Shot::length).sum()
    }
    pub fn offset(&self) -> f64 {
        self.shots.iter().take(self.active).map(Shot::length).sum()
    }
}
pub struct Drama {
    pub memory: TextEdit,
    pub title: String,
    pub episodes: Vec<Sequence>,
    pub episode: usize,
    pub board: usize,
    pub assets: Vec<usize>,
}
impl Drama {
    pub fn rain() -> Self {
        let mut shots = vec![
            Shot::new(
                0,
                3.,
                0,
                0,
                "雨夜的滨江站。末班电车沿湿漉漉的轨道驶入，车灯划过雨幕。",
                &[0],
            ),
            Shot::new(
                3,
                2.5,
                1,
                1,
                "沿着电车过道缓慢向前，暖色顶灯依次亮起。",
                &[3],
            ),
            Shot::new(
                18,
                2.,
                3,
                1,
                "林岚望向窗外，车灯掠过她的脸。她听到身后的动静，缓缓回头。",
                &[4, 3],
            ),
            Shot::new(1, 2., 4, 0, "座位上的手机震动，屏幕在暗处亮起。", &[1, 3]),
            Shot::new(5, 2.5, 4, 2, "她捏紧半张旧票，指尖轻轻颤抖。", &[5, 4]),
            Shot::new(
                2,
                3.,
                2,
                0,
                "雨中的许川没有动。他盯着刚停下的电车。",
                &[2, 6],
            ),
            Shot::new(
                6,
                3.,
                0,
                3,
                "她撑起伞走向空旷的站台。电车从身后驶离。",
                &[4, 6],
            ),
        ];
        shots[3].line = TextEdit::new("别在下一站下车。");
        let mut episodes = vec![Sequence {
            title: CHAPTERS[0].into(),
            scenes: vec![
                manuscript(
                    "滨江站",
                    "外 · 夜",
                    "雨越下越大。沿江的街道上，末班电车缓缓驶近。\n\n车门打开，林岚收起湿漉漉的伞，踏上空荡荡的车厢。",
                ),
                manuscript(
                    "电车车厢",
                    "内 · 夜",
                    "林岚靠着窗。霓虹掠过她的脸，她忽然回过头。\n\n座位上的手机亮起。来电显示是那个消失了三年的号码。她接起电话。\n\n许川（电话）\n「别在下一站下车。」\n\n林岚攥紧口袋里的半张旧车票。",
                ),
                manuscript(
                    "终点站台",
                    "外 · 夜",
                    "车速渐缓。隔着一片雨幕，许川就站在候车亭下。",
                ),
            ],
            shots,
            active: 2,
        }];
        for (i, art, prop, details) in [
            (
                1,
                7,
                5,
                "许川接起响了很久的电话。他在窗台上找到另外半张票。",
            ),
            (2, 8, 6, "雾渐渐散了。林岚走出车站，朝江边走去。"),
        ] {
            episodes.push(Sequence {
                title: CHAPTERS[i].into(),
                active: 0,
                scenes: vec![manuscript(
                    if i == 1 { "出租屋" } else { "沿江路" },
                    if i == 1 { "内 · 夜" } else { "外 · 晨" },
                    details,
                )],
                shots: vec![
                    Shot::new(art, 3., 2, 0, details, &[art]),
                    Shot::new(prop, 2., 3, 2, "画面停在沉默的瞬间。", &[prop]),
                ],
            });
        }
        Self {
            memory: TextEdit::new("雨夜电车，偏青的环境光和钨丝灯。保持演员和对白一致。"),
            title: "雨夜来电".into(),
            episodes,
            episode: 0,
            board: 0,
            assets: IMAGES.iter().map(|i| i.1).collect(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Script,
    Assets,
    Graph,
    Episodes,
    Board,
    Shot,
    Cut,
}
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Section {
    Create,
    Explore,
    Tools,
    Shelf,
    Studio,
    Edit,
}
pub struct Conversation {
    pub input: TextEdit,
    pub quoted: Option<usize>,
    pub sent: String,
    pub sent_ref: Option<usize>,
    pub response: bool,
    pub bound: Option<Target>,
    pub target: Target,
}
impl Conversation {
    pub fn new() -> Self {
        Self {
            input: TextEdit::new(""),
            quoted: None,
            sent: String::new(),
            sent_ref: None,
            response: false,
            bound: None,
            target: Target::Chat,
        }
    }
}
pub struct ViewState {
    pub library: library::Library,
    pub canvas: editing::Interaction,
    pub stage: Stage,
    pub agent: bool,
    pub drawer: bool,
    pub thread: Conversation,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub selected: Option<usize>,
    pub frame: Option<[f32; 4]>,
    pub list_scroll: f32,
    pub library_filter: usize,
    pub grid: bool,
    pub cursor: f64,
    pub compare: bool,
    pub scene: usize,
}
impl ViewState {
    pub fn new(key: Page) -> Self {
        Self {
            library: Default::default(),
            canvas: Default::default(),
            stage: Stage::Script,
            agent: matches!(key, Page::Drama(_)),
            drawer: false,
            thread: Conversation::new(),
            zoom: 1.,
            pan: [0., 0.],
            selected: None,
            frame: None,
            list_scroll: 0.,
            library_filter: 0,
            grid: false,
            cursor: 0.,
            compare: false,
            scene: 0,
        }
    }
}
/// Rune passes absolute scene time into poll. Start counting on the first draw,
/// regardless of how long the window was idle before a gesture.
#[derive(Default)]
pub struct Timer(Option<f64>);
impl Timer {
    pub fn elapsed(&mut self, clock: f64) -> f64 {
        (clock - *self.0.get_or_insert(clock)).max(0.)
    }
}

pub struct Job {
    pub source: Page,
    pub title: String,
    pub target: Target,
    pub result: usize,
    pub finished: bool,
    pub candidate: Option<usize>,
    pub timer: Timer,
    pub delay: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Generation(Mode, usize),
    Shot(usize, usize, usize),
    Node(usize, usize),
    Chat,
}
