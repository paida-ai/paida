//! A single operation catalogue for the native bridge, MCP and HTTP.
//! Adding an operation requires a schema and a permission. There is no raw
//! filesystem, process, network, or provider configuration tool.
use paida_core::{
    canvas::{AssetRole, Id, NodeTag, Point, TextPaper},
    imagery::{Aspect, Edit, Lens, Method, Stroke},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod canvas;
mod continuity;
mod dialogue;
mod director;
mod stage;
pub use canvas::{
    ApplyTemplate, ArrangeMode, ArrangeNodes, CloneNodes, CopyToCanvas, GroupNodes, GroupUpdate,
    Reconnect, TemplateKind, Ungroup,
};
pub use continuity::{
    ContinuityPackCreate, ContinuityPackDelete, ContinuityPackUpdate, VariantCreate,
};
pub use dialogue::{DialogueMix, DialoguePrepareAudio, DialogueTrackUpdate};
pub use director::{
    AudioPlayer, AudioPlayerAction, DirectorDecide, DirectorGenerationPlan,
    DirectorGenerationSubmit, DirectorId, DirectorSend,
};
pub use paida_core::writing::GenerateText as TextGenerate;
pub use stage::{
    StageApply, StageCapture, StageCreate, StageGet, StageImportModel, StageRenderVideo,
    StageSnapshotRestore, StageViewport, StageViewportAction,
};

#[derive(Clone, Copy, Default, Debug)]
pub struct Access {
    pub write: bool,
    pub read_media: bool,
    pub allow_generation: bool,
    pub allow_director: bool,
    pub allow_copy: bool,
    pub desktop: bool,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Read,
    Write,
    Media,
    Generation,
    Director,
    CopyProject,
    Display,
}
impl Access {
    pub fn permits(self, p: Permission) -> bool {
        match p {
            Permission::Read => true,
            Permission::Write => self.write,
            Permission::Media => self.read_media,
            Permission::Generation => self.write && self.allow_generation,
            Permission::Director => self.write && self.allow_generation && self.allow_director,
            Permission::CopyProject => self.write && self.read_media && self.allow_copy,
            Permission::Display => self.write && self.desktop,
        }
    }
}

macro_rules! args{
    ($name:ident { $($fields:tt)* })=>{
        #[derive(Debug,Deserialize,JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name{$($fields)*}
    };
}
args!(Empty {});
args!(DuplicateProject{pub title:Option<String>,});
args!(Rename{
    /// Project display title. 1 to 50 characters. This does not move the folder.
    #[schemars(length(min = 1, max = 50))]
    pub title:String,
});
args!(CanvasCreate{
    /// Unique display name within the current project. Never a path.
    #[schemars(length(min = 1, max = 50))]
    pub name:String,
});
args!(CanvasRename{
    /// An inactive page requires its exact current name in expected_name.
    pub canvas_id:Id,
    pub expected_name:Option<String>,
    #[schemars(length(min = 1, max = 50))]
    pub name:String,
});
args!(CanvasSwitch{pub canvas_id:Id,});
args!(CanvasPin{
    pub canvas_id:Id,
    pub pinned:bool,
});
args!(CanvasMove{
    pub canvas_id:Id,
    pub target_id:Id,
    pub after:bool,
});
args!(CanvasDelete{
    pub canvas_id:Id,
    /// Must equal the current full name of the page.
    pub confirm_name:String,
});
args!(CanvasRestore{pub canvas_id:Id,});
args!(ProjectCut{
    /// Unique video IDs in playback order. An empty list clears the cut.
    pub node_ids:Vec<Id>,
});
args!(Page{
    pub offset:Option<usize>,
    /// At most 200 nodes per page.
    pub limit:Option<usize>,
});
args!(One{pub node_id:Id,});
args!(Task{pub task_id:Id,});
args!(TaskFilter{
    pub include_completed:Option<bool>,
    pub recoverable_only:Option<bool>,
});
args!(TaskReconcile{
    pub task_id:Id,
    /// When true, import the recovered media as a new node without touching existing nodes.
    #[serde(default)]
    pub attach_as_new:bool,
});
args!(Many{pub node_ids:Vec<Id>,});
args!(Link{pub from:Id,pub to:Id,});
args!(ConnectCreated{
    /// Index of an earlier create edit in the same batch, starting at zero.
    pub from_edit:usize,
    /// Index of another earlier create edit in the same batch, starting at zero.
    pub to_edit:usize,
});
args!(ConnectCreatedTo{
    /// Index of an earlier create edit in the same batch, starting at zero.
    pub from_edit:usize,
    /// ID of a node that already exists in the active canvas.
    pub to:Id,
});
args!(Move{pub node_ids:Vec<Id>,pub delta:Point,});
args!(Resize{
    pub node_id:Id,
    /// Optional top-left corner in canvas coordinates. Omit to keep it fixed.
    pub position:Option<Point>,
    /// Plain text cards 120×80 to 8192×8192. Timeline width 840–8192, height unchanged.
    pub size:Point,
});
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub node_id: Id,
    pub title: Option<String>,
    pub prompt: Option<String>,
    /// Optional asset role. Omit to preserve existing or legacy inferred role on rename.
    pub asset_role: Option<AssetRole>,
    /// Theme-relative text card background. Omit to preserve, "default" to reset.
    pub paper: Option<TextPaper>,
    /// Color label for any kind of node. Omit to preserve, "none" to clear.
    pub tag: Option<NodeTag>,
    /// Optional complete shot draft. Omit to preserve, {} to reset. Never triggers generation.
    pub shot: Option<paida_core::render::ShotSettings>,
    /// Optional structured asset card for Character/Scene/Prop image nodes. Omit to preserve.
    pub asset_card: Option<paida_core::continuity::AssetCard>,
    /// Set true to clear the existing asset card (mutually exclusive with asset_card).
    #[serde(default)]
    pub clear_asset_card: bool,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    Image,
    Text,
    Video,
    Audio,
    Stage3d,
    // A live view of the project's ordered short-drama edit.
    Timeline,
}
args!(Create{
    pub kind: Type,
    pub position: Point,
    pub title: Option<String>,
    pub prompt: Option<String>,
    /// Opt in to the square writing card. Text only. Omit for the compact layout.
    #[serde(default)]
    pub square_text: bool,
    /// Optional asset role. Character/Scene/Prop require image; Script/Dialogue/Note/Storyboard require text.
    pub asset_role:Option<AssetRole>,
    /// Existing references to connect to the new node.
    #[serde(default)]
    pub inputs:Vec<Id>,
});
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum GraphEdit {
    Create(Create),
    Text(Box<Text>),
    Move(Move),
    Resize(Resize),
    Delete(Many),
    Duplicate(One),
    Connect(Link),
    /// Link two nodes just created in this transaction without guessing their ids.
    ConnectCreated(ConnectCreated),
    /// Link a newly created node to an existing node in the same batch.
    ConnectCreatedTo(ConnectCreatedTo),
    Disconnect(Link),
    Group(GroupNodes),
    GroupUpdate(GroupUpdate),
    Ungroup(Ungroup),
    Clone(CloneNodes),
    Arrange(ArrangeNodes),
    Reconnect(Reconnect),
}
args!(Batch{pub edits:Vec<GraphEdit>,});
args!(Viewport{
    pub offset:Option<Point>,
    pub zoom:Option<f32>,
    #[serde(default)]
    pub fit:bool,
});
args!(Choose{pub node_id:Id,pub take_id:Id,});
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub node_id: Id,
    /// Omit for text/image/video generation inferred from the node. Use inpaint or panorama for a masked operation.
    pub capability: Option<paida_core::generation::Capability>,
    /// 素材标记 @图片[ID]、@视频[ID] 和 @音频[ID] 必须指向对应的已选素材。
    #[serde(default)]
    pub prompt: String,
    pub service_id: Option<String>,
    pub model: Option<String>,
    /// 按发送顺序提供图片 ID。模型绑定的输入需要显式选图，无图请传 []。旧连接可按连线推断。
    pub reference_ids: Option<Vec<Id>>,
    /// Optional start anchor frame node ID (valid in anchored reference mode or first_last_frame).
    pub first_frame_id: Option<Id>,
    /// Optional end anchor frame node ID (requires first_frame_id).
    pub last_frame_id: Option<Id>,
    /// Body text from directly connected text cards, in order. An omitted
    /// or empty list sends no text references. The local prompt comes last.
    #[serde(default)]
    pub text_reference_ids: Vec<Id>,
    /// Ordered, directly connected video nodes. Only the chosen visual tracks are shared.
    #[serde(default)]
    pub video_reference_ids: Vec<Id>,
    /// Ordered, directly connected sound nodes. Empty means no sound upload.
    #[serde(default)]
    pub audio_reference_ids: Vec<Id>,
    /// 仅视频节点可选。全能参考用 `reference`，首尾帧用 `first_last_frame`。
    /// 只选一张图时也请明确模式，以区分普通参考与首帧。首尾帧模式按首帧、尾帧排序。
    #[serde(default)]
    pub video_mode: Option<paida_core::render::VideoMode>,
    /// 可选尺寸。优先用画幅与分辨率档位，预检结果中的 size 是模型实际输出尺寸。
    pub size: Option<paida_core::generation::Dimensions>,
    /// 申请的视频时长。模型补帧时，可用预检结果的 frames 和 fps 换算预计片长。
    pub seconds: Option<u32>,
    /// Optional aspect ratio label validated against the selected model.
    pub aspect_ratio: Option<String>,
    /// Optional resolution tier label validated against the selected model.
    pub resolution: Option<String>,
    /// Optional audio toggle allowed only for video models declaring audio_control=toggle.
    pub generate_audio: Option<bool>,
    pub seed: Option<u32>,
    /// Optional project-level continuity lock pack ID.
    pub continuity_pack_id: Option<Id>,
    /// Optional start/end anchor adherence strength (`strict`, `balanced`, `loose`).
    pub anchor_strength: Option<paida_core::generation::AnchorStrength>,
    /// Optional motion video guidance mode (`balanced`, `semantic_only`, `full`).
    pub motion_guidance: Option<paida_core::generation::MotionGuidance>,
    /// Optional shot-level negative prompt (<= 2048 UTF-8 bytes).
    pub negative_prompt: Option<String>,
    /// Optional anti-onscreen-text toggle (`None` inherits continuity pack setting).
    pub no_onscreen_text: Option<bool>,
    /// Optional shot framing/scale label (e.g. `近景`, `中景`, `全景`, `特写`).
    pub shot_scale: Option<String>,
    /// Optional semantic dialogue/lip-sync performance mode (`auto`, `lip_sync`, `voice_guide`, `silent_listen`, `ambient_only`).
    pub performance_mode: Option<paida_core::generation::PerformanceMode>,
    /// Optional millisecond lip-sync window (`start_ms < end_ms <= 600000`), valid only with `performance_mode = "lip_sync"`.
    pub lip_sync_window: Option<paida_core::generation::LipSyncWindow>,
}
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Generate {
    /// When generation_plan returns input_fingerprint, supply that exact digest.
    pub if_input_fingerprint: Option<String>,
    pub node_id: Id,
    /// Local instruction only. May be omitted if text_reference_ids supply the prompt.
    /// 素材标记 @图片[ID]、@视频[ID] 和 @音频[ID] 必须指向对应的已选素材。
    #[serde(default)]
    pub prompt: String,
    /// An existing service ID from generation_services. Omit for the default.
    pub service_id: Option<String>,
    /// Optional model ID declared on the selected service.
    pub model: Option<String>,
    /// 按发送顺序提供图片 ID。模型绑定的输入需要显式选图，无图请传 []。旧连接可按连线推断。
    pub reference_ids: Option<Vec<Id>>,
    /// Optional start anchor frame node ID (valid in anchored reference mode or first_last_frame).
    pub first_frame_id: Option<Id>,
    /// Optional end anchor frame node ID (requires first_frame_id).
    pub last_frame_id: Option<Id>,
    /// Body text from directly connected text cards, in order. An omitted
    /// or empty list sends no text references. The local prompt comes last.
    #[serde(default)]
    pub text_reference_ids: Vec<Id>,
    /// Ordered, directly connected video nodes. Only the chosen visual tracks are shared.
    #[serde(default)]
    pub video_reference_ids: Vec<Id>,
    /// Ordered, directly connected sound nodes. Empty means no sound upload.
    #[serde(default)]
    pub audio_reference_ids: Vec<Id>,
    /// 仅视频节点可选。全能参考用 `reference`，首尾帧用 `first_last_frame`。
    /// 只选一张图时也请明确模式，以区分普通参考与首帧。首尾帧模式按首帧、尾帧排序。
    #[serde(default)]
    pub video_mode: Option<paida_core::render::VideoMode>,
    /// 可选尺寸。优先用画幅与分辨率档位，预检结果中的 size 是模型实际输出尺寸。
    pub size: Option<paida_core::generation::Dimensions>,
    /// 申请的视频时长。模型补帧时，可用预检结果的 frames 和 fps 换算预计片长。
    pub seconds: Option<u32>,
    /// Optional aspect ratio label validated against the selected model.
    pub aspect_ratio: Option<String>,
    /// Optional resolution tier label validated against the selected model.
    pub resolution: Option<String>,
    /// Optional audio toggle allowed only for video models declaring audio_control=toggle.
    pub generate_audio: Option<bool>,
    pub seed: Option<u32>,
    /// Optional project-level continuity lock pack ID.
    pub continuity_pack_id: Option<Id>,
    /// Optional start/end anchor adherence strength (`strict`, `balanced`, `loose`).
    pub anchor_strength: Option<paida_core::generation::AnchorStrength>,
    /// Optional motion video guidance mode (`balanced`, `semantic_only`, `full`).
    pub motion_guidance: Option<paida_core::generation::MotionGuidance>,
    /// Optional shot-level negative prompt (<= 2048 UTF-8 bytes).
    pub negative_prompt: Option<String>,
    /// Optional anti-onscreen-text toggle (`None` inherits continuity pack setting).
    pub no_onscreen_text: Option<bool>,
    /// Optional shot framing/scale label (e.g. `近景`, `中景`, `全景`, `特写`).
    pub shot_scale: Option<String>,
    /// Optional semantic dialogue/lip-sync performance mode (`auto`, `lip_sync`, `voice_guide`, `silent_listen`, `ambient_only`).
    pub performance_mode: Option<paida_core::generation::PerformanceMode>,
    /// Optional millisecond lip-sync window (`start_ms < end_ms <= 600000`), valid only with `performance_mode = "lip_sync"`.
    pub lip_sync_window: Option<paida_core::generation::LipSyncWindow>,
    /// Optional for authorized callers. False cancels this submission.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub confirm: bool,
}
impl Generate {
    pub fn options(&self) -> paida_core::render::Options {
        paida_core::render::Options {
            service_id: self.service_id.clone(),
            model: self.model.clone(),
            references: self.reference_ids.clone(),
            first_frame_id: self.first_frame_id,
            last_frame_id: self.last_frame_id,
            text_reference_ids: self.text_reference_ids.clone(),
            video_reference_ids: self.video_reference_ids.clone(),
            audio_reference_ids: self.audio_reference_ids.clone(),
            video_mode: self.video_mode,
            size: self.size,
            seconds: self.seconds,
            seed: self.seed,
            aspect_ratio: self.aspect_ratio.clone(),
            resolution: self.resolution.clone(),
            generate_audio: self.generate_audio,
            continuity_pack_id: self.continuity_pack_id,
            anchor_strength: self.anchor_strength,
            motion_guidance: self.motion_guidance,
            negative_prompt: self.negative_prompt.clone(),
            no_onscreen_text: self.no_onscreen_text,
            shot_scale: self.shot_scale.clone(),
            performance_mode: self.performance_mode,
            lip_sync_window: self.lip_sync_window,
        }
    }
}
args!(AudioPlan{
    pub node_id:Id,
    #[serde(default)]
    pub prompt:String,
    /// Optional service ID from generation_services. Omit for the default.
    pub service:Option<String>,
    /// Optional model ID declared on the selected service.
    pub model:Option<String>,
    pub capability:paida_core::audio::AudioCapability,
    pub voice:Option<String>,
    pub seconds:Option<u32>,
    pub request_id:Option<String>,
});
impl AudioPlan {
    pub fn options(&self) -> paida_core::audio::AudioOptions {
        paida_core::audio::AudioOptions {
            service: self.service.clone(),
            model: self.model.clone(),
            capability: self.capability,
            voice: self.voice.clone(),
            seconds: self.seconds,
            request_id: self.request_id.clone(),
        }
    }
}
args!(AudioGenerate{
    pub node_id:Id,
    pub prompt:String,
    /// Optional service ID from generation_services. Omit for the default.
    pub service:Option<String>,
    /// Optional model ID declared on the selected service.
    pub model:Option<String>,
    pub capability:paida_core::audio::AudioCapability,
    pub voice:Option<String>,
    pub seconds:Option<u32>,
    pub request_id:Option<String>,
    /// Optional for authorized callers. False cancels this submission.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub confirm:bool,
});
impl AudioGenerate {
    pub fn options(&self) -> paida_core::audio::AudioOptions {
        paida_core::audio::AudioOptions {
            service: self.service.clone(),
            model: self.model.clone(),
            capability: self.capability,
            voice: self.voice.clone(),
            seconds: self.seconds,
            request_id: self.request_id.clone(),
        }
    }
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "step", rename_all = "snake_case", deny_unknown_fields)]
pub enum TransferStep {
    Begin {
        extension: String,
        total_bytes: u64,
        node_id: Option<Id>,
        /// Optional canvas coordinate used when node_id is omitted.
        #[serde(default)]
        position: Option<Point>,
    },
    Part {
        upload_id: Id,
        offset: u64,
        data_base64: String,
    },
    Status {
        upload_id: Id,
    },
    Finish {
        upload_id: Id,
    },
    Abort {
        upload_id: Id,
    },
}
args!(Transfer{pub transfer:TransferStep,});
args!(Import{
    /// Omit for a new card. On a video, append a take. On an image, replace it. On an audio node, fill if empty or create a linked audio node.
    pub node_id:Option<Id>,
    pub extension:String,
    /// File content without a data URI prefix, at most 16 MiB decoded.
    pub data_base64:String,
    /// Optional canvas coordinate used when node_id and reference_for are omitted.
    #[serde(default)]
    pub position:Option<Point>,
    /// Create an upstream media card connected to this active-canvas node. Mutually exclusive with node_id and position.
    pub reference_for:Option<Id>,
    /// For PNG/JPEG/WebP imports to a video configured with shot.video_mode=first_last_frame only. Requires reference_for.
    pub frame_role:Option<paida_core::jobs::FrameRole>,
});
#[derive(Debug, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Asset {
    #[default]
    Original,
    Poster,
    Preview,
    Mask,
    Source,
}
args!(Read{
    pub node_id:Id,
    pub take_id:Option<Id>,
    #[serde(default)]
    pub asset:Asset,
    /// Byte offset. Continue from next_offset until eof.
    pub offset:Option<u64>,
    pub count:Option<usize>,
});
args!(Retouch{
    pub service_id:Option<String>,
    /// Model chosen within the selected service. Only for remote image edits.
    pub model:Option<String>,
    /// Required for a model workflow. Use the matching generation_plan result.
    pub if_input_fingerprint:Option<String>,
    /// Optional. False blocks the external operation without affecting local edits.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub confirm:bool,
    pub node_id:Id,
    /// tint and blur are offline. mask exports a black and white PNG.
    /// inpaint uses an authorized external service.
    pub mode:Edit,
    #[serde(default)]
    pub strokes:Vec<Stroke>,
    /// Optional image node holding a same-sized grayscale mask.
    pub mask_node_id:Option<Id>,
    pub prompt:Option<String>,
    pub color:Option<[u8;3]>,
    pub amount:Option<f32>,
    pub seed:Option<u32>,
});
args!(Scene{
    pub service_id:Option<String>,
    /// Model chosen within the selected service. Only for remote image edits.
    pub model:Option<String>,
    /// Required for a model workflow. Use the matching generation_plan result.
    pub if_input_fingerprint:Option<String>,
    /// Optional. False blocks the external operation without affecting local edits.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub confirm:bool,
    pub node_id:Id,
    /// existing accepts a complete 2:1 map, frame shows unobserved space as a grid,
    /// extend sends the projected reference and selection to an external service.
    pub method:Method,
    pub placement:Option<Lens>,pub prompt:Option<String>,pub seed:Option<u32>,
});
args!(SetCamera{pub node_id:Id,pub camera:Lens,});
args!(Capture{pub node_id:Id,pub camera:Option<Lens>,pub aspect:Option<Aspect>,});
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerAction {
    Status,
    Preview,
    Play,
    Pause,
    Stop,
    Seek,
    NextFrame,
    PreviousFrame,
    ToggleMute,
    Expand,
    Collapse,
    Compare,
    CloseCompare,
    Retry,
}
args!(Player{
    pub action:PlayerAction,
    pub node_id:Option<Id>,
    pub take_id:Option<Id>,
    pub seconds:Option<f64>,
});
#[derive(Serialize, Clone)]
pub struct Spec {
    pub name: &'static str,
    pub description: &'static str,
    pub permission: Permission,
    pub input_schema: Value,
}
fn schema<T: JsonSchema>(write: bool) -> Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(T)).unwrap();
    if write {
        schema["properties"]["if_revision"] = json!({"type":"integer","minimum":0,"description":"可选。项目版本变化时拒绝执行并要求重新读取。"});
    }
    schema
}
macro_rules! operations{
    ($($tag:ident ($param:ty) $name:literal $access:ident $description:literal;)+)=>{
        #[derive(Debug)]
        #[allow(clippy::large_enum_variant)]
        pub enum Operation {$( $tag($param), )+}
        impl Operation {
            pub fn permission(&self)->Permission{match self{$(Self::$tag(_)=>Permission::$access,)+}}
            pub fn parse(name:&str,value:Value)->Result<Self,String>{
                match name{
                    $($name=>serde_json::from_value(value).map(Self::$tag).map_err(|e|format!("参数无效 · {}",e.to_string().chars().take(144).collect::<String>())),)+
                    _=>Err("未知操作".into())
                }
            }
        }
        pub fn catalogue(access:Access)->Vec<Spec>{
            vec![$(Spec{name:$name,permission:Permission::$access,description:$description,input_schema:schema::<$param>(!matches!(Permission::$access,Permission::Read|Permission::Media))},)+]
                .into_iter().filter(|s|access.permits(s.permission)).collect()
        }
    };
}
operations! {
    State(Page) "canvas_state" Read "列出当前项目的画布、活动画布编号、一致性锁定包摘要与角色声线总数，读取该画布的节点、编组、引用、视野、候选、任务与版本号。节点分页返回。";
    ContinuityPackList(Empty) "continuity_pack_list" Read "列出当前项目全部跨画布一致性锁定包及各引用节点的健康状态（live/missing/archived_canvas、画布、角色分类与变体标签），不含本地路径与服务密钥。";
    VoiceCastList(Empty) "voice_cast_list" Read "列出当前项目全部活画布的多人角色声线档案（含跨集变体继承、绑定音频健康态与时长）及项目可用音频清单，不含本地路径与服务密钥。";
    ContinuityPackCreate(ContinuityPackCreate) "continuity_pack_create" Write "创建项目级跨画布一致性锁定包，可选传入 stage_node_id 自动从 3D 片场提取角色、场景、道具与机位锚点，单步可撤销。";
    ContinuityPackUpdate(ContinuityPackUpdate) "continuity_pack_update" Write "原子更新一致性锁定包，不改写历史候选的 Origin.continuity 溯源记录，单步可撤销。";
    ContinuityPackDelete(ContinuityPackDelete) "continuity_pack_delete" Write "删除指定一致性锁定包，仅删包记录不删节点或媒体文件，单步可撤销。";
    AssetVariantCreate(VariantCreate) "asset_variant_create" Write "基于已有角色、场景或道具图片节点同画布或跨画布派生变体卡，继承主体标识、声线档案与锁定特征，不污染母卡与原集，单步可撤销。";
    DialogueTrackUpdate(DialogueTrackUpdate) "dialogue_track_update" Write "原子更新视频节点的结构化对白轨（出镜角色、有序对白句、错配发声人改派并继承声线、默认环境声或清空），返回 A5 错配告警，单步可撤销。";
    DialoguePrepareAudio(DialoguePrepareAudio) "dialogue_prepare_audio" Write "在本机按源区间裁剪并按镜头毫秒偏移精确对齐选中对白句（可选电话带通滤波），生成规范 WAV 音频节点并连入视频节点，离线可用、单步可撤销，返回任务号。";
    VideoDialogueMix(DialogueMix) "video_dialogue_mix" Write "在本机 48 kHz 采样域按毫秒精确对齐合成多轨对白、电话带通滤波、原声与环境底声，优先 H.264 逐包无损直拷并追加为新视频候选，保留原主片、单步可撤销，返回任务号。";
    CanvasCreate(CanvasCreate) "canvas_create" Write "在当前项目中新建并打开一张空画布，不改变项目目录。";
    CanvasRename(CanvasRename) "canvas_rename" Write "按编号重命名画布，非当前画布须提供原名 expected_name。";
    CanvasPin(CanvasPin) "canvas_pin" Write "在当前短剧内置顶或取消置顶画布。";
    CanvasMove(CanvasMove) "canvas_move" Write "在相同置顶分区内移动画布到目标前或后。";
    CanvasDelete(CanvasDelete) "canvas_delete" Write "按准确名称确认，将画布移到已删除，至少保留一张。";
    CanvasRestore(CanvasRestore) "canvas_restore" Write "还原本项目已删除的画布，不切换当前画布。";
    ProjectCut(ProjectCut) "project_set_cut" Write "设置本短剧的剪辑序列，按顺序提交不重复的视频节点编号。";
    CanvasSwitch(CanvasSwitch) "canvas_switch" Write "在当前项目内切换到 canvas_state 列出的画布，恢复独立视野并清除选区。";
    Node(One) "node_get" Read "查看单个节点的内容、资产类别、结构化资产卡、对白轨、所属编组、上下游关系、候选（含生成溯源、一致性快照与脱敏对白合轨记录）、素材状态和全景相机。";
    Create(Create) "node_create" Write "创建文字、图片、视频、音频或 3D 节点。短剧项目还可创建 timeline 剪辑器，显示项目剪辑顺序并接入视频或最多两条同画布声音轨。";
    Duplicate(One) "node_duplicate" Write "复制节点和输入连线，保留原素材。";
    CloneNodes(CloneNodes) "nodes_clone" Write "克隆多个节点并复制内部连线及完全选中的编组，不接受宿主机路径。";
    CopyToCanvas(CopyToCanvas) "nodes_copy_to_canvas" Write "在同一短剧项目的另一张画布上复制当前画布节点，保留原节点、选区和素材，目标页可撤销。遗漏上游时默认拒绝，可显式设置 include_upstream 将关联节点一起复制。";
    Text(Text) "node_update" Write "修改标题、提示词、资产类别、结构化资产卡、颜色标签、文本背景色或 shot 镜头草稿。省略字段保持原值，不触发生成。";
    Move(Move) "nodes_move" Write "按画布坐标的相对位移移动一个或多个节点。";
    Resize(Resize) "node_resize" Write "调整短剧普通文本卡范围 120×80 至 8192×8192，可同时移动左上角。多轨剪辑器可水平调整，宽度 840 至 8192。单次撤销同时还原位置和尺寸。";
    Delete(Many) "nodes_delete" Write "移除节点及关联线，同步从编组摘除，保留素材文件，可以撤销。";
    GroupNodes(GroupNodes) "nodes_group" Write "将 1 至 200 个节点编为一组，已在旧组中的节点会自动迁入。";
    GroupUpdate(GroupUpdate) "group_update" Write "修改编组名称或语义色索引（0 至 4），可清除颜色。";
    Ungroup(Ungroup) "nodes_ungroup" Write "解散指定编组，保留全部节点与连线。";
    ArrangeNodes(ArrangeNodes) "nodes_arrange" Write "对齐、均匀分布或按网格整理多个节点，无位移变化时不升版本。";
    ApplyTemplate(ApplyTemplate) "canvas_apply_template" Write "在画布添加结构化节点模板（含连线与编组），单次撤销整组清空，不含示例媒体。";
    Connect(Link) "nodes_connect" Write "添加有向引用，拒绝循环或重复连线。连接视频到剪辑器会追加到项目剪辑序列，连接音频会加入该剪辑器的声音轨。";
    Disconnect(Link) "nodes_disconnect" Write "移除引用。断开剪辑器的视频输入会从项目剪辑序列移除该镜头，音频则仅从该剪辑器移除。";
    Reconnect(Reconnect) "nodes_reconnect" Write "事务内先断开旧线再连接新线，若成环、重复或缺节点则回滚保留旧线。";
    Batch(Batch) "canvas_batch" Write "原子执行最多 32 条画布命令，可整体撤销。connect_created 的 from_edit 与 to_edit 按从 0 开始的下标连接此前 create 的两个节点。connect_created_to 使用 from_edit 和已有节点 ID to。结果顺序与输入一致。";
    Select(Many) "canvas_select" Write "选中一组节点。空数组表示取消选中。";
    View(Viewport) "canvas_view" Write "调整缩放和平移，或用 fit 适应整张画布。";
    Undo(Empty) "canvas_undo" Write "撤销上一次画布修改，不重新提交生成任务。";
    Redo(Empty) "canvas_redo" Write "恢复上一次撤销，只引用已有结果。";
    DuplicateProject(DuplicateProject) "project_duplicate" CopyProject "将当前版本与已引用的素材复制到预先授权的项目库，不接受路径。可用 task_get 查询结果。";
    Rename(Rename) "project_rename" Write "修改当前项目的显示名称，1 至 50 个字。可以撤销，目录和素材路径保持不变。";
    Save(Empty) "project_save" Write "保存当前项目并等待写入完成。";
    Upload(Transfer) "media_upload" Write "分块传入较大素材。begin 申明大小，按 offset 提交 part，status 查看位置，finish 或 abort 结束。";
    Import(Import) "media_import" Write "导入项目媒体，返回可轮询的任务编号。禁止传宿主机路径。";
    Read(Read) "media_read" Media "读取已登记节点的原片、封面、预览、蒙版或来源图片，按块返回 base64。";
    Retouch(Retouch) "image_retouch" Write "用原图归一化笔划或蒙版做调色、柔焦、蒙版导出或 AI 重绘。输出独立图片节点。";
    Scene(Scene) "panorama_create" Write "从当前图片创建可环视的 360 度场景。可载入已有全景、快速构图或外部 AI 扩景。";
    SetCamera(SetCamera) "panorama_view" Write "指定全景朝向、俯仰及水平视野角度。";
    Capture(Capture) "panorama_capture" Write "将指定相机视角拍成新的图片节点，可选横屏、竖屏或方形。";
    Services(Empty) "generation_services" Generation "列出已授权的生成服务、模型、能力、标准创作参数和参考素材限制。";
    Plan(Plan) "generation_plan" Generation "预览模型、参考素材、实际画幅、时长和费用，不上传素材或提交任务。返回 input_fingerprint 时，提交须回传为 if_input_fingerprint。";
    AudioPlan(AudioPlan) "audio_plan" Generation "预览独立音频生成选用的服务、模型、限制、音色与本地报价，不发送请求或参考文件。";
    AudioGenerate(AudioGenerate) "audio_generate" Generation "提交独立语音、音乐或音效生成，仅发送所选文本提示词与参数，返回任务号。已有音频会保留。";
    ImageGenerate(Generate) "image_generate" Generation "提交文生图或带参考的图片编辑。文字参考 text_reference_ids 仅从显式选择的直连文本读取。返回任务号，保留原图。";
    Generate(Generate) "video_generate" Generation "提交文生视频、图生视频、首尾帧或全能参考。视频仅发主候选画面，音频须另选。模型内部参数由服务应用。追加候选，保留原选片。";
    RetakePrepare(paida_core::retake_plan::PrepareRetake) "video_retake_prepare" Write "按从零开始的左闭右开帧区间在项目内抽取指定参考图，创建关联补拍视频节点，可选按对白句裁剪对齐口型驱动音频。仅本地准备，不发单或覆盖原片，返回任务号。";
    Retake(paida_core::video::Retake) "video_retake" Write "在原片中按从零开始的左闭右开帧区间替换画面，保留整片时长及原声或按 audio_mode 仅替换区间对白音轨。两条候选均显式指定，仅追加到原视频节点，返回本地任务号。";
    Recut(paida_core::video::Recut) "video_recut" Write "按指定帧区间在本机重剪定帧率 H.264 MP4，明确用项目环境声替换音轨。仅追加新候选，保留当前主片，返回任务号。";
    TimelineExport(paida_core::video::TimelineExport) "timeline_export" Write "在本机按当前剪辑顺序合成 1 至 32 个主片和至多两条同步声音轨，最长 10 分钟。输出项目内新的 H.264 MP4 视频节点，返回任务号，不接受路径。";
    Choose(Choose) "video_choose" Write "选用已有视频候选，不会生成新片。";
    Task(Task) "task_get" Read "查询任务进度、输出节点与候选编号。";
    TaskList(TaskFilter) "task_list" Read "列出当前项目的持久化与在途任务及可恢复数量，不含地址、密钥与宿主机路径。";
    TaskReconcile(TaskReconcile) "task_reconcile" Generation "对已中断或待核对的外部任务执行只读 GET 恢复查询，不会重发生成请求。";
    TaskDismiss(Task) "task_dismiss" Write "移除已结束或已中断的任务记录，拒绝移除仍在执行中的任务。";
    Cancel(Task) "task_cancel" Write "请求停止仍在处理的任务。";
    DirectorSend(DirectorSend) "director_send" Director "向已授权的导演对话模型发送一轮请求。附带参考图还需 read_media 与 include_images=true；音频节点仅传安全文本元数据。";
    DirectorStop(DirectorId) "director_stop" Director "请求停止当前项目指定导演对话的流式回复。";
    DirectorHistory(Empty) "director_history" Director "仅列出当前项目的导演对话摘要，不触发网络请求、不切换当前对话。";
    DirectorThread(DirectorId) "director_thread" Director "按编号读取当前项目的一条导演对话快照，禁止跨项目访问，不触发网络请求或重放提案。";
    DirectorDecide(DirectorDecide) "director_decide" Director "批准画布修改或拒绝单条待确认提案。生成提案在此只能拒绝。要生成，请用 director_generation_plan 和 director_generation_submit。";
    DirectorGenerationPlan(DirectorGenerationPlan) "director_generation_plan" Director "本地预检单条导演生成提案的服务、模型、提示词、参考素材和费用。含图片或封面需 read_media。返回 plan_id，不外发、不入队。";
    DirectorGenerationSubmit(DirectorGenerationSubmit) "director_generation_submit" Director "按本次预检的 plan_id 提交一次生成，可能产生费用。accept_unknown_cost=false 时不接收无报价任务。使用图片、封面、视频或声音需 read_media。返回 task_id，使用 task_get 跟踪。";
    DirectorCurrent(Empty) "director_current" Director "读取当前项目绑定的导演对话状态与流式回复快照，不触发网络请求。";
    TextGenerate(TextGenerate) "text_generate" Director "向已授权的文本模型发起节点文本生成任务，写回同一文本节点且可撤销，返回任务号。references 仅限已连接上游；附带图片或视频封面还需 read_media 与 include_images=true；可用 task_get、text_generation_status 查询，task_cancel 取消。";
    TextGenerationStatus(Task) "text_generation_status" Director "按任务号读取当前项目文本生成任务的安全状态与用量元数据，不返回正文或外发内容，不触发网络请求。";
    Player(Player) "video_player" Display "控制已连接桌面的播放、定位、逐帧、静音、放大和候选比较。";
    AudioPlayer(AudioPlayer) "audio_player" Display "控制已连接桌面的独立音频播放、逐句区间试听（可选电话带通预览）、暂停、定位、停止和状态查询。";
    StageCatalog(Empty) "stage_catalog" Read "列出 3D 导演台内置白模角色、道具、动作姿势、机位运镜预设与本项目已导入的共享 3D 模型资产。";
    StageCreate(StageCreate) "stage_create" Write "在画布上创建 3D 导演台节点并初始化独立片场场景（支持 blank/dialogue/office 模板）。";
    StageGet(StageGet) "stage_get" Read "读取 3D 场景、拍摄历史、模型和镜头描述。可用 guide_node_ids 按时间核对同一机位的 2 到 8 份彩色照片并准备动作引导，不发单。";
    StageApply(StageApply) "stage_apply" Write "原子提交一批 3D 片场结构化操作（摆位、机位、姿态、轨迹、关键帧、校准尺寸），默认保护实测几何不被覆盖。";
    StageImportModel(StageImportModel) "stage_import_model" Write "将 Base64 编码的二进制 .glb 模型校验并去重导入项目共享 library/models/ 资产库。";
    StageSnapshotRestore(StageSnapshotRestore) "stage_snapshot_restore" Write "按快照编号将 3D 导演台恢复到历史拍摄时刻的完整场景，可单步撤销。";
    StageCapture(StageCapture) "stage_capture" Write "将 3D 导演台当前或全部机位离线渲染为画布图片节点（可选深度图），冻结快照并附带中文影视提示词。";
    StageRenderVideo(StageRenderVideo) "stage_render_video" Write "在本机导出 3D 预演 MP4，可指定本片场照片核对起幅、指定项目音频作为环境声。默认无声并沿用片场帧率，返回可轮询任务号。";
    StageViewport(StageViewport) "stage_viewport" Display "控制已连接桌面的 3D 导演台整窗视图打开、关闭、视角切换、选中对象与时间轴预览。";
}
