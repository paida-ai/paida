//! Every visible action either invokes an existing studio command or inserts
//! editable language directly into the shot. No hidden sampler or prompt state.
use super::*;
use draw::{action, item_text, symbol};
use paida_core::render::VideoMode;
use rune::col;

#[derive(Clone, Copy)]
enum Action {
    Upload,
    Sources,
    Inspect,
    Preview,
    Export,
    Compare,
    Recut,
    Timeline,
    NewNode(Kind),
    OpenStage(Id),
    Cast(&'static str),
    Ratio(&'static str),
    Mention,
    Mode(VideoMode),
    Style(Option<&'static str>),
    Go(Menu),
    Character,
    Outfit,
    AssetCard,
    CreateVariant,
    Voice,
    Dialogue,
    Board(usize),
    Prompt(&'static str),
    Copy,
    Fold,
    Model,
    Params,
    Choose,
    Audio,
    Generate,
    LocalEdit,
    Scene,
    Expand,
    None,
}

impl Action {
    fn apply(self, s: &mut Studio, id: Id, tx: &mut Tx) {
        if s.current() != Some(id) || s.project_transition_pending() {
            return;
        }
        let origin = s.draft.popover;
        s.draft.close_popover();
        match self {
            Self::Upload => s.pick(Some(id), tx),
            Self::Sources => s.open_card_references(id, tx),
            Self::Inspect => s.focus_card_prompt(id, tx),
            Self::Preview => s.preview_media(id, tx),
            Self::Export => s.download(id, tx),
            Self::Compare => {
                s.sync_text();
                s.start_comparison(id, 0);
            }
            Self::Recut => {
                if let Some(take) = s.board.get(id).and_then(|n| n.roll.main()).map(|m| m.id) {
                    s.sync_text();
                    s.start_comparison(id, 0);
                    s.open_recut(crate::video::Target { node: id, take });
                }
            }
            Self::Timeline => s.enter_stage(shell::Stage::Edit),
            Self::NewNode(kind) => {
                let name = match kind {
                    Kind::Stage3D => "3D 导演台",
                    Kind::Audio => "配音",
                    Kind::Timeline => "多轨剪辑器",
                    _ => "视频",
                };
                let size = s.session.creative_size(kind, None);
                let at = match s.session.beside(id, size) {
                    Ok(at) => at,
                    Err(why) => {
                        s.session.jobs.note(why);
                        return;
                    }
                };
                s.sync_text();
                let link = matches!(kind, Kind::Video | Kind::Timeline);
                s.create_node_with_input(kind, at, name.into(), link.then_some(id));
                if kind == Kind::Stage3D
                    && let Some(new) = s.current().filter(|&node| node != id)
                {
                    s.stage_open(new);
                }
            }
            Self::OpenStage(stage) => s.stage_open(stage),
            Self::Cast(value) => s.draft.prefs_mut(id).stage_cast = Some(value),
            Self::Ratio(value) => s.draft.prefs_mut(id).stage_ratio = Some(value),
            Self::Mention => {
                s.show_director(Some(id));
                tx.focus("director-input", false);
            }
            Self::Mode(mode) => {
                s.node_mode(id, mode);
                if s.ordinary_media(&s.board.nodes[&id]) {
                    s.inspect_prompt(id, tx);
                }
            }
            Self::Style(style) => s.set_drama_style(style),
            Self::Character => s.open_character_card(id, tx),
            Self::Outfit => s.open_outfit_picker(id, tx),
            Self::AssetCard => s.open_asset_card(id, tx),
            Self::CreateVariant => s.open_variant_creator(id, tx),
            Self::Voice => s.open_character_audio(id, tx),
            Self::Dialogue => s.open_dialogue_editor(id, tx),
            Self::Board(index) => super::character::select_board(s, id, index, tx),
            Self::Go(next) => {
                s.draft.toggle_popover(NodePopover::Drama(next));
                if let Some(NodePopover::Drama(m)) = origin {
                    s.draft.drama_origin = Some(m);
                }
            }
            Self::Prompt(text) => {
                if s.draft.input.is_composing() {
                    return;
                }
                s.draft.media_prompt = Some(true);
                let field = &mut s.draft.input;
                field.set_caret(field.text.len());
                if !field.text.contains(text) {
                    if !field.text.trim().is_empty() && !field.text.ends_with('\n') {
                        field.insert("\n");
                    }
                    field.insert(text);
                }
                s.sync_text();
                tx.focus("node-prompt", false);
            }
            Self::Copy => {
                tx.copy(s.draft.input.text.clone());
                s.session.jobs.note("已复制提示词");
            }
            Self::Fold => s.fold_prompt(id, tx),
            Self::Model => {
                let n = &s.board.nodes[&id];
                let (sid, mid) = if n.kind == Kind::Audio {
                    let audio = composer::resolve_audio(s, n);
                    (
                        audio.profile.map(|p| p.id.clone()),
                        audio.model.map(|m| m.id),
                    )
                } else {
                    let media = composer::resolve_media(s, n);
                    let prefs = s.draft.prefs_for(id);
                    (
                        prefs
                            .and_then(|p| p.service_id.clone())
                            .or_else(|| media.profile.map(|p| p.id.clone())),
                        prefs
                            .and_then(|p| p.model_id.clone())
                            .or_else(|| media.model.map(|m| m.id)),
                    )
                };
                s.open_media_model_settings(sid, mid);
            }
            Self::Params => s.draft.toggle_popover(NodePopover::Params),
            Self::Choose => s.draft.toggle_popover(NodePopover::Model),
            Self::Audio => super::footer::toggle_audio(s, id),
            Self::Generate => s.open_generation(id),
            Self::LocalEdit => s.open_sheet(id, lab::Entry::Edit, true),
            Self::Scene => s.open_sheet(id, lab::Entry::Scene, true),
            Self::Expand => {
                s.draft.expanded = !s.draft.expanded;
                tx.focus("node-prompt", false);
            }
            Self::None => {}
        }
    }
}

struct Entry {
    label: String,
    icon: &'static str,
    action: Action,
    blocked: Option<&'static str>,
    selected: bool,
}
impl Entry {
    fn new(icon: &'static str, label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            icon,
            action,
            blocked: None,
            selected: false,
        }
    }
    fn off(mut self, blocked: bool, why: &'static str) -> Self {
        self.blocked = blocked.then_some(why);
        self
    }
    fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
}

fn choices(s: &Studio, n: &Node, which: Menu) -> Vec<Entry> {
    use Entry as E;
    let video = n.kind == Kind::Video;
    let ready = n.image.is_some() || n.roll.main().is_some();
    let film = n.roll.main().is_some();
    let no_film = "请先导入或生成视频";
    let helps = |icon, title, words| {
        E::new(icon, title, Action::Prompt(words)).selected(s.draft.input.text.contains(words))
    };
    let preview =
        || E::new("expand", "放大预览", Action::Preview).off(!ready, "请先导入或生成素材");
    let take = || E::new("compare", "候选对比与选片", Action::Compare).off(!film, no_film);
    let recut = || E::new("cut", "调整动作时点和环境声", Action::Recut).off(!film, no_film);
    let adjust = || E::new("settings", "设置当前模型", Action::Model);
    let mention = || E::new("at", "添加到导演对话", Action::Mention);
    let reference = || E::new("at", "引用画布素材", Action::Sources);
    let character = n.role() == crate::canvas::AssetRole::Character;
    match which {
        Menu::StageCast | Menu::StageRatio => {
            let cast = which == Menu::StageCast;
            let current = super::scene::stage_choices(s, n.id);
            let values: &[&'static str] = if cast {
                &["简易人模", "写实人模", "无人物"]
            } else {
                &["16:9", "9:16", "1:1", "4:3", "3:4", "21:9"]
            };
            values
                .iter()
                .map(|&value| {
                    if cast {
                        E::new("person", value, Action::Cast(value)).selected(current.0 == value)
                    } else {
                        E::new("camera-box", value, Action::Ratio(value))
                            .selected(current.1 == value)
                    }
                })
                .collect()
        }
        Menu::Design if character => vec![
            E::new("person", "角色设定卡", Action::Character),
            E::new("wardrobe", "选择角色服化道", Action::Outfit),
            E::new("lock", "编辑资产锁定卡", Action::AssetCard),
            E::new("copy", "创建变体（换装/换态）", Action::CreateVariant),
            E::new("image", "参考图建角色", Action::Sources),
            E::new("wave", "添加角色音频", Action::Voice),
            E::new("pencil", "编辑提示词", Action::Inspect),
        ],
        Menu::Design => {
            let mut entries = vec![
                E::new("image", "从本机上传", Action::Upload),
                reference(),
                E::new("pencil", "编辑提示词", Action::Inspect),
            ];
            if super::is_asset_card_node(n) {
                entries.push(E::new("lock", "编辑资产锁定卡", Action::AssetCard));
                entries.push(E::new("copy", "创建变体（换装/换态）", Action::CreateVariant));
            }
            entries.extend([
                E::new("prompt-pen", "设计灵感", Action::Go(Menu::Ideas)),
                E::new("shot-3d", "3D 预演", Action::Go(Menu::Stage)),
            ]);
            entries
        }
        Menu::Camera if !video => choices(s, n, Menu::Perspective),
        Menu::Perspective => vec![
            helps(
                "camera",
                "平视中景",
                "平视中景，主体位于三分线附近，保留环境纵深。",
            ),
            helps(
                "camera",
                "俯视全景",
                "高机位俯视全景，清楚呈现空间布局和主体位置。",
            ),
            helps("camera", "低角度仰拍", "从低处仰拍主体，保持透视自然。"),
            helps(
                "camera",
                "正面特写",
                "正面特写，浅景深，保留主体轮廓和细节。",
            ),
            helps(
                "camera",
                "侧面构图",
                "侧面构图，前景虚化，为主体留出视线空间。",
            ),
        ],
        Menu::Paint => vec![
            E::new("brush", "局部修改", Action::LocalEdit).off(!ready, "请先选择图片"),
            E::new("pano", "3D 场景", Action::Scene).off(!ready, "请先选择图片"),
            E::new("quality", "画面优化提示词", Action::Go(Menu::Picture)),
            E::new("picture-spark", "重新生成", Action::Generate)
                .off(s.session.jobs.generating(n.id).is_some(), "已有生成任务"),
        ],
        Menu::Extract => vec![
            preview(),
            E::new("download", "导出原图", Action::Export).off(!ready, "请先导入或生成图片"),
            E::new("video", "连接到新视频节点", Action::NewNode(Kind::Video))
                .off(!ready, "请先选择图片"),
            E::new("quality", "超分辨率", Action::None).off(true, "未接入超分辨率模型"),
            E::new("breakdown", "主体提取", Action::None).off(true, "未接入抠图模型"),
        ],
        Menu::Ideas if character => vec![
            helps(
                "person",
                "城市通勤",
                "雨后的清晨，一位刚下夜班的年轻人站在公交站，握紧略有磨损的公文包。",
            ),
            helps(
                "person",
                "古装侠客",
                "一位风尘仆仆的行者，额前碎发贴着皮肤，目光警觉，旧剑斜背。",
            ),
            helps(
                "person",
                "旧城手艺人",
                "年迈的钟表匠，银灰短发，戴圆框眼镜，手上有细小的机油痕迹。",
            ),
        ],
        Menu::Ideas => vec![
            helps(
                "image",
                "黄昏街角",
                "雨停后的街角，暖色店招映在潮湿的石板上，远处路人模糊。",
            ),
            helps(
                "image",
                "清晨茶馆",
                "斜入窗格的晨光照在木桌与瓷杯上，茶汽缓慢升起，空间安静通透。",
            ),
            helps(
                "image",
                "夜色站台",
                "末班车停在薄雾中的站台边，微冷的灯光沿铁轨向远方延伸。",
            ),
        ],
        Menu::Board => super::character::BOARDS
            .iter()
            .enumerate()
            .map(|(i, (title, _))| {
                E::new("frame", *title, Action::Board(i))
                    .selected(i == super::character::active_board(&s.draft.input.text))
            })
            .collect(),
        Menu::Source => vec![
            E::new(
                "import",
                if video {
                    "导入视频候选"
                } else {
                    "导入图片"
                },
                Action::Upload,
            ),
            reference(),
            preview(),
            mention(),
            E::new("download", "导出当前素材", Action::Export).off(!ready, "请先导入或生成素材"),
            E::new("breakdown", "自动拆分镜头", Action::None).off(true, "当前未接入镜头拆解服务"),
        ],
        Menu::Picture => {
            let mut options = vec![
                helps(
                    "quality",
                    "补充写实细节",
                    "保留自然皮肤纹理、真实材质与细微的环境反光。",
                ),
                helps(
                    "sun",
                    "补充自然光影",
                    "光线方向一致，明暗过渡柔和，高光保留细节。",
                ),
                helps(
                    "image",
                    "补充主体构图",
                    "主体清晰，背景层次分明，构图留出视线空间。",
                ),
            ];
            if !video {
                options.push(
                    E::new("brush", "局部修改", Action::LocalEdit).off(!ready, "请先选择图片"),
                );
                options.push(E::new("pano", "3D 场景", Action::Scene).off(!ready, "请先选择图片"));
            }
            options
        }
        Menu::Sound if video => vec![
            E::new("dialogue", "台词调整与对白轨", Action::Dialogue),
            helps(
                "volume",
                "补充环境声要求",
                "保留现场环境声与自然空间混响，音量平稳。",
            ),
            reference(),
            recut(),
            E::new("wave", "新建配音节点", Action::NewNode(Kind::Audio)),
            {
                let rm = composer::resolve_media(s, n);
                let (on, why) = super::footer::audio_status(&rm);
                E::new(
                    if on { "volume" } else { "mute" },
                    "成片声音",
                    Action::Audio,
                )
                .selected(on)
                .off(why.is_some(), why.unwrap_or_default())
            },
        ],
        Menu::Sound => vec![
            E::new("model", "选择音频模型", Action::Choose),
            E::new("wave", "配音与声音参数", Action::Params),
            adjust(),
            mention(),
        ],
        Menu::Cut => vec![take(), recut(), preview()],
        Menu::Clip if video => {
            let rm = composer::resolve_media(s, n);
            let mut options = Vec::new();
            for mode in [VideoMode::FirstLastFrame, VideoMode::Reference] {
                let supported = super::footer::supports_mode(s, n, &rm, mode);
                let active = s
                    .draft
                    .prefs_for(n.id)
                    .map(|p| p.video_mode)
                    .unwrap_or_default()
                    == mode;
                options.push(
                    E::new("video", mode.label(), Action::Mode(mode))
                        .selected(active)
                        .off(!supported, "当前模型不支持此模式"),
                );
            }
            options.extend([
                E::new("camera-box", "运镜提示词", Action::Go(Menu::Camera)),
                E::new("pencil", "编辑提示词", Action::Inspect),
                adjust(),
            ]);
            options
        }
        Menu::Clip => vec![
            E::new("video", "连接到新视频节点", Action::NewNode(Kind::Video))
                .off(!ready, "请先导入或生成图片"),
            E::new("picture-spark", "生成图片", Action::Generate)
                .off(s.session.jobs.generating(n.id).is_some(), "已有生成任务"),
            E::new("pencil", "编辑提示词", Action::Inspect),
            adjust(),
        ],
        Menu::Edit => vec![
            E::new("filmstrip", "打开项目剪辑台", Action::Timeline),
            E::new(
                "filmstrip",
                "新建多轨剪辑器",
                Action::NewNode(Kind::Timeline),
            )
            .off(!film, no_film),
            take(),
            recut(),
        ],
        Menu::Stage => {
            let mut entries = vec![E::new(
                "plus",
                "新建 3D 导演台",
                Action::NewNode(Kind::Stage3D),
            )];
            for node in s.board.nodes.values().filter(|n| n.kind == Kind::Stage3D) {
                entries.push(E::new(
                    "stage3d",
                    format!("打开 {}", node.title),
                    Action::OpenStage(node.id),
                ));
            }
            entries
        }
        Menu::Style => std::iter::once(
            E::new("close", "不使用风格", Action::Style(None)).selected(s.drama_style().is_none()),
        )
        .chain(Studio::drama_styles().iter().map(|&style| {
            E::new("image", style, Action::Style(Some(style)))
                .selected(s.drama_style() == Some(style))
        }))
        .collect(),
        Menu::Camera => vec![
            helps("camera", "固定机位", "镜头固定，机位和焦距保持不变。"),
            helps(
                "camera",
                "缓慢推进",
                "镜头沿视轴平稳缓慢推进，保持主体在画面中央。",
            ),
            helps("camera", "缓慢拉远", "镜头缓慢拉远，逐渐交代周围环境。"),
            helps(
                "camera",
                "横向跟拍",
                "镜头与人物同步横向跟拍，维持稳定距离。",
            ),
            helps("camera", "环绕拍摄", "镜头围绕主体平稳移动，保持视线连续。"),
            helps("camera", "轻微手持", "轻微自然的手持镜头感，运动平缓。"),
        ],
        Menu::Polish => vec![
            helps(
                "prompt-pen",
                "补充画面连续性",
                "角色面貌与服装保持一致，空间关系和光源方向连续。",
            ),
            helps(
                "prompt-pen",
                "补充表演要求",
                "动作起落自然，视线与表情随情绪细微变化。",
            ),
            helps(
                "prompt-pen",
                "补充真实环境细节",
                "现场光线与环境反射自然，物体接触处有真实阴影。",
            ),
            mention(),
        ],
        Menu::Extra | Menu::Prompt => {
            let mut entries = vec![];
            if which == Menu::Extra {
                entries.push(E::new("image", "画面风格", Action::Go(Menu::Style)));
                if character {
                    entries.push(E::new("person", "角色板", Action::Go(Menu::Board)));
                }
                if !video {
                    entries.push(E::new(
                        "camera",
                        "视角与构图",
                        Action::Go(Menu::Perspective),
                    ));
                }
                if video {
                    entries.push(E::new("camera", "运镜提示词", Action::Go(Menu::Camera)));
                }
                entries.push(E::new(
                    "prompt-pen",
                    "补充画面提示词",
                    Action::Go(Menu::Polish),
                ));
                if video {
                    let supported = composer::resolve_media(s, n).audio_toggle();
                    entries.push(
                        E::new("volume", "切换成片声音", Action::Audio)
                            .off(!supported, "声音由当前模型决定"),
                    );
                }
            }
            entries.extend([
                E::new("copy", "复制提示词", Action::Copy)
                    .off(s.draft.input.text.is_empty(), "提示词为空"),
                E::new(
                    "expand",
                    if s.draft.expanded {
                        "收起编辑器"
                    } else {
                        "展开编辑器"
                    },
                    Action::Expand,
                ),
                E::new("fold-prompt", "收起生成面板", Action::Fold),
                mention(),
                adjust(),
            ]);
            entries
        }
    }
}

pub(in crate::studio::panel) fn panel(s: &Studio, n: &Node, which: Menu, bounds: [f32; 4]) -> El {
    let [left, top, right, bottom] = bounds;
    let anchor = s.draft.drama_origin.unwrap_or(which);
    let width = if which == Menu::Style {
        184_f32
    } else {
        228_f32
    }
    .min((right - left).max(144.));
    let entries = choices(s, n, which);
    let height =
        (entries.len() as f32 * metrics::ROW + space::MD).min((bottom - top - space::XL).max(112.));
    let mut list = col()
        .size(width - space::MD, height - space::MD)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .absolute(space::XS, space::XS);
    for (i, e) in entries.into_iter().enumerate() {
        let key = match e.action {
            Action::Copy => "node-copy-prompt".into(),
            Action::Fold => "fold-generator".into(),
            Action::Upload => "shot-import-source".into(),
            Action::AssetCard => "shot-asset-card".into(),
            Action::CreateVariant => "shot-create-variant".into(),
            Action::Dialogue => "shot-dialogue".into(),
            Action::Model => "shot-model-settings".into(),
            Action::Generate => "image-generate".into(),
            _ => format!("{}-item-{i}", which.key()),
        };
        let id = n.id;
        let color = if e.blocked.is_some() {
            ink::PLACEHOLDER
        } else {
            ink::INK
        };
        let mut content = row()
            .size(width - space::MD, metrics::ROW)
            .items_center()
            .gap(space::XS)
            .px(space::XS)
            .child(symbol(e.icon, font::SECTION, color))
            .child(item_text(&e.label, font::BODY, color).grow(1.));
        if e.selected {
            content = content.child(symbol("check", font::CONTROL, ink::INK));
        }
        let op = e.action;
        list = list.child(
            action(
                &key,
                &e.label,
                width - space::MD,
                metrics::ROW,
                e.selected,
                e.blocked,
                move |s, tx| op.apply(s, id, tx),
            )
            .child(content),
        );
    }
    el().key(format!("{}-menu", which.key()))
        .role("menu")
        .label("节点操作")
        .size(width, height)
        .fill(c(ink::POPOVER))
        .radius(radius::MENU)
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(width, height).on_press(|_: &mut Studio| {}))
        .child(list)
        .anchored(
            anchor.key(),
            if anchor.footer() {
                rune::Side::Top
            } else {
                rune::Side::Bottom
            },
            rune::Align::Start,
            space::XS,
        )
        .anchored_in(super::MENU_FRAME)
        .anchored_round()
}
