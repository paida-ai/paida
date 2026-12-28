# 拍嗒 Paida · 桌面工作台 12.9

拍嗒是面向 AI 导演的单人桌面工作台。这个分支验证可替换的 Rune 界面、局部修改、全景场景、原生视频和独立项目服务。完整产品约定见[工作仓库](https://github.com/paida-ai/wrokspace)，首版发布要求见[视频节点 V1–V5](https://github.com/paida-ai/wrokspace/blob/main/docs/video-node.md)。

**12 导演助手与模型接入** 运行 `python3 tools/paida-cargo.py run --locked --release`。从首页新建空白项目，或打开一份已有拍嗒目录。项目操作经过[命令入口](crates/paida-service/src/host.rs)，窗口使用[共享组件与外观](ui/README.md)。新项目默认空白，最近项目只显示本机工程。

[桌面外壳评审样板 05](examples/studio/README.md)使用独立的 Rune 窗口，可从空画布双击创建节点、拉线添加视频、配置试拍、切换标签和比较回片，再进入短剧、分镜和剪辑。支持独立的图片和视频生成页、资产侧栏和[日夜主题](ui/tokens/README.md)。样板只保存外观选择，其他演示操作只在本次运行期间保留。

12 为工作台迭代编号，包版本沿用 0.1.4。建议先用副本打开旧项目。独立音频节点需要本版客户端，旧客户端可能拒绝打开或丢弃新增字段。

## 12.9 · Tela 模型与镜头参数

在「设置 → 媒体模型」选中已连接的 Tela，添加或编辑模型。新拉取的目录项如明确声明 H3 系列、视频能力和兼容帧率，拍嗒会提供 H3 转换。旧模型保留原方式，可手动切换。使用新配置前请备份设备设置，老客户端可能不识别新字段。

1. 在「基础信息」选择「H3 转换」，核对模型实际支持的生成方式。
2. 在「画幅与时长」选择默认档位，按需编辑每种比例和分辨率对应的像素。默认表把横屏 720P 映射到 1280 × 736，竖屏映射到 736 × 1280。宽高需是 32 的倍数。可选规格与设备实际显存是两个限制。
3. 在「参考与声音」设定每类素材上限及成片声音。全能参考可以单独使用视频或声音。视频只送画面，声音须单独引用。锁定原声时只能选一段声音。关闭成片声音前先移除声音参考。
4. 保存后回到画布。「首尾帧」只放一张图时用于固定起幅，第二张图决定结尾。「全能参考」里的一张图用于普通引导。点画幅参数可在发单前看到实际尺寸、帧数与预计时长。

独立页的「添加到画布」会把成片和去掉素材标记的描述写入项目。新节点不会自动连接原来的参考素材。需要复拍时，可在独立页复用原参数，或在新节点重新选取素材。重启后从任务记录中找回的镜头需要补选本机素材。

画布、独立页、导演提案和项目服务使用同一组镜头字段。[模型转换](crates/paida-generation/src/flow/tela/plan.rs)负责选择规格，按 24 fps 向上对齐到 `17n + 5` 帧。选 2 秒得到 56 帧，约 2.33 秒。选 5 秒得到 124 帧，约 5.17 秒。[提交适配器](crates/paida-generation/src/flow/tela/wire.rs)只把实际尺寸、帧数、音轨模式和已选择的素材传给 Tela。种子 0 在该服务会被换成随机值，复拍请使用非零种子。

[模型设置回放脚本](tools/record-tela129-settings.py)和[画布请求检查](tools/record-tela129.py)只使用本机隔离服务。均可传 `--app` 指向带 `record` 功能的程序，以 `--output` 指定新目录。

## 12.8 · 直接生成

**点生成即提交，可能产生费用。** 拍嗒自动在本机检查输入和模型参数，校验通过后直接向所选服务发单。没有报价时也会提交。只想了解用量时先查看参数，实际费用以服务商账单为准。切换模型、查看估价和编辑草稿都不会自动提交。

- **普通画布和短剧画布**　选好模型、素材和规格，点图片或视频节点的生成箭头。需要先调整时打开画幅参数，点「生成参数与费用」查看来源、模型、实际规格和估价。可在这里调整输入，点「参数与全文」查看完整提示词，再点「开始生成」。
- **独立生成页**　填写提示词并按需添加参考，点生成即可提交。若提示模型未配置或素材不匹配，调整后再生成。
- **写作和导演助手**　文本节点点生成箭头，导演对话点发送。需要时先改「写作选项」或「对话偏好」。助手提出的媒体任务只有在提案上点「生成」才会发单。画布修改仍需点「应用提案」。

[生成服务用法](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-8-progress/docs/generation-services.md) · [MCP 与 HTTP 提交规则](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-8-progress/docs/project-service.md#直接提交与费用)

## 12.8 · 查看模型能力，跟踪当前任务

- 进入「设置 → 媒体模型 → 工作流与参数」。在「基础信息」切换用途，查看每次需要放几份素材、可用的画幅和分辨率组合、成片声音和实际帧数。点「镜头参数」调整画布可选项，点「模型参数」核对采样等固定值。
- 普通画布、短剧画布、独立生成页和生成参数面板都用「全能参考」。需要锁定起点和终点时选「首尾帧」。两者可以使用同一个模型下的不同工作流。
- 提交后在卡片或任务中心看进度。「采样 3/8 步 · 38%」指当前采样节点。后续的解码、合成和下载有各自的状态。反向代理未开启 WebSocket 时，任务仍可按原编号查询结果。见[进度与转发配置](examples/generation/comfy-models.md#查看进度)。

## 12.7 · 在模型中配好工作流，按镜头创作

1. 在「设置 → 媒体模型」添加 ComfyUI 连接。点「添加模型」，填写创作时要看到的模型名称和标识，选择用途并导入工作流。在「模型参数」里设好步数、引导强度等固定值，核对输入绑定和依赖，校验并启用。详见[模型设置与请求示例](examples/generation/comfy-models.md)。
2. 在画布或独立生成页选模型、填提示词、放素材、选规格。首尾帧按位置区分首帧与尾帧。全能参考按图片、视频、音频分别排序。使用已配置相应工作流的模型时，单张图片也可区分普通参考与首帧。其他连接如何处理单图取决于服务映射。生成页的图片可直接用作视频首帧。
3. 可在「生成参数与费用」查看实际尺寸、时长、声音、预计费用与外发内容。同一模型按镜头用途和素材组合选择匹配的执行方式。如果同一组合有多个匹配项，可在模型设置中指定默认项。
4. 生成路径只收标准字段。采样值、工作流版本、节点编号、接口映射和凭据均由服务侧管理。修改模型设置后，桌面在下一次生成时重新预检。已接单任务保留原始回执，恢复只查原任务。
5. 对于局部重绘与全景扩展，按用途选用图片模型。重绘工作流没有设置尺寸时使用原图尺寸。全景采用选中模型的 2∶1 画幅。未绑定种子的工作流不会收到随机种子。通过项目接口使用模型工作流时，先调用 `generation_plan`，提交时将 `input_fingerprint` 作为 `if_input_fingerprint` 传给 `image_retouch` 或 `panorama_create`，同时传相同模型和实际选区或构图。

### 从加号开始试拍

打开短剧项目，在底部点「＋」。这里有十类节点。跨画布的角色与场景可以通过「项目记忆」找回。两个项目即使节点编号相同，收藏、风格和默认画幅也互相独立。

| 节点 | 第一步 | 核对方法 |
| --- | --- | --- |
| 剧本 | 上传 UTF-8 的 TXT、Markdown 或 Fountain，或粘贴剧本 | 「AI 生剧本」打开写作指令，选好模型和引用后点生成 |
| 分镜故事板 | 从「片段 01」开始写，按加号新增片段 | 每个片段都有一个关联视频。切到「平铺模式」比较内容，点视频参数可定位到原视频，导出可保存清单 |
| 角色 | 填设定卡，选择服化道，按需添加角色音频 | 人物设定和服装要求写到该卡的输入框 |
| 场景 | 选择场景设定板、昼夜天气变体或无人空镜 | 检查生成前的文字和画面规格 |
| 3D 导演台 | 打开导演台，摆机位或排动作 | 拍摄机位图和动态预演，回到画布引用。外部 3D 建模接口尚未接入 |
| 文本 | 输入内容，用四角调大小 | 标题、加粗等使用纯文本标记，缩放可撤销 |
| 图片 | 选文生图、图生图或局部重绘 | 生图后连到视频节点。局部重绘需所选服务支持蒙版 |
| 视频 | 选模型，在「全能参考」和「首尾帧」间切换 | 两个帧位分别绑定。参数菜单依模型公开的有效组合启用，点击生成后自动检查再提交 |
| 音频 | 在音效、配音和背景音乐中选择用途 | 只能使用已配置的能力。采样率或编码由模型决定时，选项会注明原因 |
| 多轨剪辑器 | 添加视频和至多两条独立声音，点「全屏编辑」 | 选择主片，调整顺序、音轨、预览比例并导出新的项目视频 |

- 点击「添加到工具箱」收藏已有节点。点击工具箱中的「复用」会复制该节点。收藏只记本机的项目与节点编号。删除原节点后，相应入口会隐藏。
- 「发送到其他画布」在同项目内复制 1 到 64 个节点。未选上游需明确勾选后才会一起复制。素材文件在项目内复用，完整编组会保留，片场及快照会独立复制。缺失引用、有未完成或待核对任务时会阻止操作。切到目标画布可一次撤销复制。
- 同一项目的多轨剪辑器共用视频顺序。在目标画布新建剪辑器可分别关联声音。声音从片头开始，超过视频的尾音会续黑场。导出支持 1 到 32 个主片、最多 10 分钟，每份素材不超过 256 MiB，总计不超过 1 GiB。成片为 H.264 MP4，24 fps，长边不超过 1920，支持原比例、16:9、9:16 和 1:1。保留原画面比例，必要时留黑。有声音时输出双声道 AAC，48 kHz。本机需可用的 FFmpeg 与 FFprobe。
- 自动字幕和跨节点同步块尚未接入。音乐库仅列项目里的声音。未配置的服务不会产生模拟成片。

用 `python3 tools/check-studio127-nodes.py --app target/release/paida --output target/nodes-review` 在空的输出目录位置复查双主题下的十类入口。使用带 `--features verify` 构建的程序。测试只在临时目录创建短剧，不会授权外部生成。

## 12.6 · 先重剪，再选片

1. 选中画布上的视频，点「重剪对比」或「候选」。分镜、剪辑工作台也能进入「重剪与对比」。在想用的那一版旁边点「本地重剪」，单片也可操作。
2. 拖动「原片」找到动作。中点已有一个可移动时点，初始不变速。调「原片时点」对准动作，再拖动「重剪」把它提前或推迟。用左右键逐帧定位，按 M 添加时点，Shift 加左右键调时。聚焦滑杆时，左右键直接微调该项。用「设置跳剪」跳过紧接着的重复动作，最多用 1 秒补帧过渡。首尾和总帧数固定，帧号从 0 起算。
3. 试听并选中当前画布的一条环境声，也能拖入文件或点「导入音频」。导入单独新增画布节点。新音轨从头覆盖整段，不会混入原声。过短、近乎静音或有长时间空白的音频不会生成候选。
4. 点「保存为新候选」。视频和环境声只在本机处理。对比页将原片与结果并排，播放时可用「同刻看左侧」或「同刻看右侧」切到另一版并暂停，非活动的一侧显示封面。用「设为参照」换左侧对照。只有点「设为主视频」或多版缩略里的「设为主版本」才会选片，回到画布可撤销。
5. 再次打开新版候选的「本地重剪」，可以直接在成片上换声，也可以点「从 V1 重调」回到它的原片，恢复上次的时点和可用的音频。按钮中的版本号随实际来源变化。较早的项目没有这份记录，仍可重剪已有素材。

适用于项目内 128 MiB 以内、单条 H.264 画面轨的 MP4。要求每秒 12 至 60 帧的整数恒定帧率，共 2 至 900 帧，宽高均为 32 至 2048 之间的偶数。每段至少保留两帧，最多 31 个动作时点。插帧可能令快速运动边缘变形，请逐帧对看。旧客户端重新保存时可能丢弃用来恢复剪法的新字段，建议保留副本。

## 12.5 · 从同一构图开始

1. 在 3D 导演台的动态预演中排好动作。例如在「接打电话」后用「放下电话」，稍作停顿再给对手安排「点头回应」。在起幅和动作转折处分别拍照，保持机位与画幅一致。
2. 点「导出视频」，在「起幅照片」里选择用来对照的彩照。导出前按照片原尺寸核对实际首帧，包括首个分镜使用的机位。可在「环境声」中选当前画布的音频，默认无声。本机导出同时检查音轨时长和信号覆盖，声音是否适合场景需要试听。
3. 要交给生成服务时，点「生成提案 → 按帧引导」，按时间选择 2 至 8 张照片，点「加入草稿」。拍嗒按快照整理相对帧号和动作时序。草稿不发单，工作流必须能把这些图片绑定到相应帧位。发送对话和提交媒体任务是两次独立调用，可能分别计费。环境声音轨不会随照片发出。

需要调整回片节奏时，已取得写入授权的 MCP 或 HTTP 客户端可用 `video_recut`。它按指定区间在本机重剪，替换新候选的音轨，保留原片和当前主片。详见[操作与权限](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-5-continuity/docs/project-service.md)。

## 12.4 · 一个镜头拍两版

把同一张机位照片连接到一个视频节点。先点生成拍 A 版，等待回片。保留现有主片，再给同一节点准备 B 版。可以只换运镜或随机种子，再点一次生成。两次调用都可能计费，工作流没有报价也会提交。

如果在服务受理后关闭拍嗒，重开原项目并在任务中心核对原任务。还在排队时可稍后再查。核对只取回原任务的结果，不会补发新任务。缺少受理记录时请先到服务商处确认，避免重复计费。已有主片保持不变，比较两版后再点选要采用的候选。保留项目副本并在同一台设备上完成恢复。

本分支改进了 ComfyUI 视频与预览图混合输出时的恢复。每次查询完成后，任务列表只保留原生成任务。外部助手仍可用该次查询编号读取单次结果。详见[试拍和恢复记录](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-4-pilot/docs/studio/studio-12-4.md)。

## 12.3 · 把预演交给导演助手

1. 从 3D 导演台点「生成提案」，选择图片、视频或首尾帧视频。按需要的顺序点选机位照片、深度图、片场封面或预演主候选的封面。「加入草稿」仅准备本地文字和引用。
2. 在导演助手「对话偏好」开启「修改建议」，使用支持工具调用的文本模型。按需开启「附带图片」，点发送。文本模型可能单独计费。收到生成提案后，可展开或拒绝。
3. 要调整提案，可点「参数」查看服务、模型、画幅、分辨率、发送内容、首尾帧顺序和结果去向。修改提示词或参数后，点「刷新估价」可查看本地报价，不会发单。仅选择图片或封面时只发静帧。全能参考中显式选择视频会发送该主候选的无声画面，显式选择音频才会发送声音。场景文件始终留在本机。
4. 直接点提案上的「生成」，或在参数面板里点「生成」。拍嗒会检查当前请求并提交，即使服务没有提供报价。实际费用以服务商账单为准，停止接收仍可能计费。通过提案卡跟踪任务、定位结果，已有视频节点保留当前主候选。

本分支独立预览，程序包沿用 0.1.4。未接入模型时仍可离线排演和准备草稿。[12.3 的预演实测，录制于直接生成改版前](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-3-generation/docs/studio/studio-12-3.md)

## 在画布上排演 3D 镜头

1. 在普通画布左侧选择「3D 导演台」，或从短剧画布底部的「添加节点」进入。点击卡片上的「进入导演台」。
2. 在「静态预演」里摆放角色、物体和机位。切换到「动态预演」，选中对象后用 Shift + I 记录关键帧。拍照、深度图和预演视频均由本机渲染，不需要配置生成服务。
3. 在短剧项目中选中单个导演台，按 Command / Ctrl + C，切换同一项目的另一张画布再粘贴。两张画布复用同一份 GLB 模型，位置、姿势、机位及后续修改各自保存。需要另一份可单独带走的工程时，使用项目复制。
4. 拍照结果会成为连接到片场的图片。导出视频后切换画布，视频仍会回到发起导出的画布。也可以从片场或照片托盘点「生成提案」，把构图交给导演助手。

存有导演台的项目应使用本版或兼容新节点的版本打开。旧版应用无法识别这种节点。新操作的权限见 [3D 参数](crates/paida-service/src/operations/stage.rs)和[授权测试](crates/paida-service/tests/stage3d_mcp.rs)。

## 先试一次分镜改稿

1. 打开「设置 → 文本模型 → 添加供应商」，选择文本协议，配置外部服务。可拉取目录或手动填写模型 ID。选择 Chat Completions、Responses 或 Anthropic Messages，核对智能配置的窗口和输出上限。展开「高级配置」可声明输入类型与模型能力，添加推理等级并填写参数映射。参见[供应商设置](examples/generation/README.md)和[拍嗒插件接口](plugins/README.md)。
2. 在画布右键剧本节点，选择「添加到对话」。也可以在浮窗输入 `@` 搜索节点。打开「修改建议」后，请支持工具的模型“把剧本拆成一远一近两个草稿，保留原对白”。
3. 点文本节点或导演助手的模型名，在「思考强度」选档。再次点击已选档位可恢复默认。选好模型、等级和是否附图后，点发送即调用服务。续聊会带上当前会话的历史文字、引用摘要和已处理的提案信息。原始音频不随聊天发送。只在本机记录创作要求时，直接写进画布的文本节点。
4. 查看提案、展开详情、应用或拒绝。应用草稿和改写提示词均经过项目服务校验。一次撤销可回退整份已应用的提案。应用画布提案不会发起图片、视频或独立音频任务，助手也不会替你选片。

[OpenCode Rune 分层对照](ARCHITECTURE.md) · [验收操作](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-3-generation/docs/studio/studio-12.md) · [命令与授权](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-8-progress/docs/project-service.md)

## 两种画布

- **普通创作**　首页「新建画布」保留 05 的工具列和「资产管理」。普通画布里点左上角房子图标回到首页，从首页进入「短剧工作室」。
- **选择与视野**　从空白处左键拖动框选，Shift 追加，Esc 取消。按住空格拖动或用中键、右键拖动平移。H 切换抓手，V 切回选择。普通画布左下角提供指针、小地图、连线和缩放。短剧画布还可整理、开关网格吸附、切换鼠标和触摸板模式。F 适应全部，+ 和 − 调节倍率。撤销、重做与删除快捷键仍可使用。
- **短剧创作**　从「短剧工作室」直接进入画布，或从剧本左栏点「制作资产库」。顶部可以切换「列表」和「画布」，左栏常驻剧本、制作资产库、分镜和剪辑。点「主画布」右侧箭头，只会列出当前短剧的画布。标题栏可搜索和新建，左侧六个点可在同一置顶分区内拖动排序。行尾的「更多」可置顶、重命名和删除。删除后可在同一项目的「已删除的画布」中还原。至少保留一张画布。要打开其他项目，回首页或切换顶部标签。每张画布保留独立的节点、编组、引用、视野和撤销记录。撤销记录只在项目打开期间保留。
- **找素材**　进入「列表」查看整个项目。多画布时可切换「全部画布」「当前画布」，查看卡片上的来源画布。点卡片定位原节点。卡片的「…」菜单可以修改分类。展开短剧画布左上角的「资产库」可搜当前项目、按编组筛选、切换列表和宫格。「未播放」筛选本次打开项目后尚未正式播放的主视频，悬停预览不算播放。
- **项目视频**　在剪辑工作台选择「项目视频」，选中片段并点「加入剪辑」。在「已选片段」中调整顺序或移出，源视频仍留在原画布。要合成片段和声音，回到短剧画布，点底部「＋ → 多轨剪辑器」。
- **导演助手**　点「与 AI 对话」，拖标题空白处移动浮窗，拖四边调大小。点标题查看当前项目的会话，有多条时可搜索。完整回复下方可点「复制回复」。点「固定到侧边栏」让画布为对话让出空间，拖左边缘调宽，切回浮窗会恢复先前的位置和大小。「更多操作」里可复位。当前标签内暂存未发送的草稿和引用，切换目标会话后请核对再发。
- **文本与连线**　双击文本卡编辑。上方可以选背景色、展开编辑器和导出文本。在下方输入指令，按需调整模型、思考强度和「写作选项」。改写时可勾选「附上当前正文用于改写」。点上箭头直接生成，完整结果会写回当前节点，支持撤销。点「添加到导演助手」可转为对话。选中节点可沿流光查看连线方向。左下角可以隐藏连线、打开小地图或点击百分比，选择 50%、100%、200%、适应全部或缩放至选中项。
- **核对输入**　点缩略图定位来源。空间不足时点「+N」查看全部已连接的输入。点名称定位，点右侧叉号断开一条引用，撤销可恢复。文本卡交给助手时也会带上折叠的输入，底部显示多条引用的总数。
- **查看素材**　普通画布只给纯导入的图片和视频显示上方工具条，点「编辑提示词」后可以继续写。空节点和已有提示词、输入或生成记录的节点自动展开编辑区。点工具条的 @ 添加到对话草稿。右键或点「更多操作」可以查看上下游引用、创建副本、编组或删除。
- **编辑提示词**　回车换行，长文本可在输入区内滚动。点右上角的收起按钮保留草稿、参数和选中状态。编辑文字时按 Esc 结束输入，再按一次收起面板。图片与视频选项取自当前模型。视频有多个可用时长时，可拖动滑块、点数字或按左右键调整。
- **视频选片**　悬停静音预览，移出回到封面。点播放键开始正式播放。点右上角的候选数进入对比，选用后可撤销。缩小到只剩缩略图时，还能点节点标题打开上方工具条。
- **添加引用**　选中节点后，点左侧加号选择或取消输入参考，点右侧加号或向空白处拉线创建下游节点。选择节点类型后才写入，卡片和连线可以一起撤销。点标题右端的标签图标设置颜色，在「资产管理 → 画布资产」也可以改色或筛选。

## 从剧本到选片

- 在首页写想法、插入技能或引用素材，然后创建画布。也可在「短剧工作室」直接粘贴，或追加 UTF-8 编码的 TXT、Markdown、Fountain 剧本。单个文字节点最多 32 KiB，超限保留原稿。
- 剧本和画布上的文字节点共享内容。创建角色、场景设定或示例草稿只写入本地节点。选择素材才会导入。点击生成才会调用模型。
- 右键或双击新建音频节点。可以导入 WAV 并试听、拖动波形、导出。按供应商能力选择配音、音乐或音效。查看参数和报价不会发单，点生成直接提交。
- 从首页左侧进入「短剧工作室」，点「继续上次的项目」或选择最近项目，再选择左边的分镜或剪辑。普通画布不显示短剧入口，时间线、分镜列表和对白编辑使用普通视图。可预览采用的镜头、导入素材、逐帧查看、放大、比较候选和手动选片。多轨剪辑器可以调整视频顺序，导出项目 MP4。暂不导出剪映工程。
- [11 使用指南与验证边界](https://github.com/paida-ai/wrokspace/blob/codex/studio-11/docs/studio/studio-11.md) · [两版实拍素材与离线回归](tests/fixtures/studio11/README.md)

默认构建命令保持不变。macOS 可用 `PAIDA_DIST_DIR="$PWD/dist/Paida-Studio-12" bash tools/package-mac.sh` 指定产物目录。

## 找回和整理项目

- 首页「最近项目」按打开顺序排列。点「查看全部」进入项目库，可以按名称搜索、收藏、筛选时间，或按修改时间、创建时间、最近打开和名称排序。在缩略图上右键或点标题旁的「…」展开操作。
- 画布左上角点名称直接改名，点箭头切换项目。回车或离开标题会提交有效名称，Esc 放弃。项目库里用「修改名称」对话框。显示名最多 50 个字，随工程保存。目录名和素材路径保持原样。
- 标签可以拖动排序。右键可关闭当前、其他或右侧标签页。按 Ctrl + Tab 循环切换，配合 Shift 反向切换。Command / Ctrl 加 T 新建画布，加 W 关闭项目，加 Shift + T 恢复刚才关闭的标签，加 0 回到首页。按 1 至 8 切到对应标签，9 切到最后一个，数字键也需同时按 Command / Ctrl。
- 切换项目会保留原来的选区、视野、撤销历史和未完成任务，并停掉播放。项目写入锁一直保留到关掉标签。生成或复制尚未完成的项目不能关闭。已开启 MCP 连接时先断开，再切换项目。
- 启动时恢复上次的标签顺序，只有上次正在看的项目立即取得编辑锁。关闭「设置 → 启动时恢复项目标签」可从首页开始。会话恢复不恢复连接、生成授权或撤销栈。已移动的项目可从卡片菜单「重新定位项目」选取新目录。
- 「复制项目」将本项目所有画布（含可还原的画布）、所有候选和引用的素材放进文稿下的 `Paida/项目副本 N`，不包含配置、密钥和未引用文件。复制会占用额外磁盘空间。「从列表移除」只整理本机记录。再次打开原目录即可回到列表。

## 现有的 0.1.4 验证包

导入视频、提取封面、生成兼容预览和播放不需要单独安装 FFmpeg、FFprobe 或 GStreamer。包内提供 FFmpeg 8.1.4、FFprobe 8.1.4 和 dav1d 1.5.5 软件解码器，Ubuntu 包另带私有 GStreamer 1.28.10 及播放插件。无需修改系统 PATH，也不会自动下载编解码器。已有项目按原来的目录打开。

| 平台 | 安装与启动 |
| --- | --- |
| macOS · Apple Silicon | 打开 `Paida-0.1.4-arm64.dmg`，将 Paida 拖到应用程序文件夹。内置工具最低要求 macOS 13。预览版为临时签名，尚未公证。 |
| Windows x64 | 运行 `Paida-Setup-0.1.4-x64.exe`，从开始菜单打开 Paida。也可以完整解压 `Paida-win-x64.zip`。保留同目录的 `media` 文件夹。播放使用系统 Media Foundation。只有软件显示适配器时自动走软件预览。预览版安装包暂无发行商签名。 |
| Ubuntu 24.04 · amd64 / arm64 | 按处理器选择并安装 `paida-preview_0.1.4_amd64.deb` 或 `paida-preview_0.1.4_arm64.deb`，在应用菜单中打开拍嗒。可在 X11 和 Wayland 使用。 |

若提示内置工具缺失，重新运行安装程序或将便携包完整解压到新目录。升级前请退出旧窗口。项目默认保存在用户目录的 `Documents/Paida`。详见[安装与播放测试记录](https://github.com/paida-ai/wrokspace/blob/main/docs/installed-media.md)。

拍嗒只提供创作工具。生成由用户接入的服务处理。安装包不带模型、推理环境或用户凭据，启动时不会下载权重、启动 ComfyUI 或运行 Tela。没有可用服务时，已有项目仍然可以打开、编辑和播放。

## 第一次接入生成服务

1. 打开「设置 → 媒体模型」，选择「添加供应商」。可接入 OpenAI 兼容的图片或视频接口、自定义 HTTP、ComfyUI 和 Tela。输入服务名、基础地址和对应的模型 ID。只勾选该接口实际支持的能力。
2. 按需选择系统凭据、环境变量、密钥文件或无鉴权。配置保存在当前设备。使用自定义 HTTP 可在「接口映射」填写请求与返回字段，ComfyUI 在「添加模型」中配置每个模型的工作流及参数，可选导入已审核的模型包。连接测试不会提交生成。
3. 新建图片或视频节点，点输入框里的加号选择上游文字或图片。连接已有正文的文本卡后，可以把本地提示词留空。点图片缩略图插入图片标记。点上箭头即可提交。需要先核对服务与素材时，打开画幅参数中的「生成参数与费用」。点参考卡取消或重新加入，点「参数与全文」看合并后的提示词。上方工具条的 @ 仍用于交给导演助手。
4. 空白图片节点直接接收图片。在已有图上点「生成新图」会得到独立节点。视频回到原节点的候选区，保留已选版本。停止接收结果后应到原服务核对执行和计费状态。

另见[服务接入说明、配置示例与 MCP 参数](examples/generation/README.md)。每次切换服务都不会自动提交。

## 图片节点与全景场景

点击左上角的文件夹图标或按 Command / Ctrl + Shift + O 打开项目。解压配套示例后，选择含 `episodes` 的「雨夜电车」目录。项目由一个进程持有，切换前需要关闭当前 MCP 连接。

- 选中图片 → 局部修改。涂抹蒙版，右键擦除，空格拖动平移，滚轮缩放。可导出黑白蒙版，或选择调色、柔焦、AI 重绘。新结果与来源相连。选区外保留原始像素。
- 选中图片 → 3D 场景。可直接载入 2∶1 全景，也可用普通照片试构图。在快速构图模式中，未拍到的方向以网格标示。AI 扩景可以补画并修缝。全景从固定观察点取景，不能推断真实距离。
- 选中场景卡片后拖动环视，滚轮调视野，拖标题移动整张卡片。点「取景」可精调相机和切换横、竖、方形画幅。「拍照到画布」新建独立 PNG，不改变原图。

调色、柔焦、已有全景、构图和拍照可以离线使用。重绘需接入支持蒙版的编辑服务，会发送原图与蒙版。扩景需支持 2∶1 输出，会发送投影图与补全区域蒙版。完整过程见[图片工具图解](https://github.com/paida-ai/wrokspace/blob/main/docs/picture-tools.md)。

## 外部助手和独立部署

- 只读连接可调用 `stage_catalog` 和 `stage_get` 查看项目的模型目录与指定片场。读取媒体字节仍需独立授权。
- 允许写入后可使用 `stage_create`、`stage_apply`、`stage_import_model`、`stage_capture`、`stage_snapshot_restore` 和 `stage_render_video`。在活动画布上复用本项目的已有片场时，给 `stage_create` 传 `source_node_id` 和 `position`，省略 `template`。只有已授权写入的桌面连接可使用 `stage_viewport`。
- 内置导演助手对明确引用的片场可提出调整建议，须人工审批。助手不能覆盖实测尺寸。审批不会启动外部生成。

右上角的 MCP 开关默认关闭。打开后将地址和令牌分别配置到可信客户端，使用 Streamable HTTP。勾选的写入、素材读取、复制项目及外部生成权限只针对当前项目。关闭连接后令牌失效。

- `--mcp --project <目录>` 启动无窗口标准输入输出服务。`--mcp-window` 使用同一个桌面窗口接收命令。
- `generation_plan` 和 `image_generate`、`video_generate` 共用镜头字段，按服务与模型自动匹配。预检返回 `input_fingerprint` 时，提交必须带上 `if_input_fingerprint`。视频和音频引用额外要求 `--read-media`。`node_update.shot` 只改草稿。
- 默认只读。可单独开启 `--write` 与 `--read-media`，允许生成时使用 `--write --allow-generation`。桌面 MCP 开关可直接连接已经打开的项目，不要在另一个进程重复打开同一个目录。
- 已授权的 MCP 或 HTTP 客户端在发起生成和对话时可以省略 `confirm`。旧客户端的 `confirm: true` 仍可用，显式传 `confirm: false` 会阻止本次外发。当前版本的 `generation_services` 和 `audio_plan` 会返回 `confirmation_required: false`。请先核对已部署的服务版本。
- 只有附加 `--write --allow-generation --allow-director` 后，才允许文本节点生成、读写导演对话和处理提案。调用 `text_generate` 或 `director_send` 即发出请求。发送引用图片同时要求 `--read-media` 和 `include_images: true`。对话与模型凭据分开存放，设置与连接测试仅由操作者执行。
- 模型工具 `propose_generation` 只能建议一次图片或视频任务。`director_decide` 可拒绝这类提案。用 `director_generation_plan` 在本机预检，再以同一组 `thread_id`、`message_id`、`call_id` 和一次性 `plan_id` 调用 `director_generation_submit`。默认允许无报价任务。要拒绝这类提案，提交时传 `accept_unknown_cost: false`。含图片、封面、视频或音频的提案在这两步都需要 `--read-media`。预检有效期为 5 分钟，提交返回 `task_id`，用 `task_get` 查询。详见[字段定义](crates/paida-service/src/operations/director.rs)和[授权测试](crates/paida-service/tests/director_generation.rs)。
- `canvas_state` 返回 `project_kind`、`active_canvas`、按显示顺序排列的 `canvases`、`deleted_canvases` 和 `cut_node_ids`。短剧写入工具有 `canvas_create`、`canvas_switch`、`canvas_rename`、`canvas_pin`、`canvas_move`、`canvas_delete`、`canvas_restore` 和 `project_set_cut`。删除需要准确的 `confirm_name`，改名其他画布需要 `expected_name`。编号只在当前项目中有效。
- 增加第二张画布后，项目使用多画布格式。保存非默认顺序、置顶、已删除画布或剪辑序列时使用 `paida.canvases.v2`。旧版无法读写这种格式，需要兼容旧版时请提前备份。
- `canvas_state.project_title` 是保存的显示名。旧工程没有该字段时返回 null。只有写连接可用 `project_rename`，参数是 `title` 和可选的 `if_revision`。复制还需允许读素材，并由宿主预先指定目标库，例如 `--write --read-media --copy-to /absolute/library`。随后可调用 `project_duplicate`，传入可选的 `title`，用 `task_get` 轮询任务。工具不能传入目录、切换工程或枚举本机最近项目。
- [共享 Rust 工作区](crates)中的 `paida-core` 管理画布、文件、任务和编辑，`paida-generation` 负责接入外部生成服务，`paida-service` 提供操作清单、MCP 和 HTTP。这三个模块与协议、会话、存储、插件契约、插件执行及 3D 片场模块组成九个无界面库。独立部署见[服务仓库](https://github.com/paida-ai/server/tree/codex/studio-12-3-generation)和[接口用法](https://github.com/paida-ai/wrokspace/blob/codex/studio-12-3-generation/docs/project-service.md)。

开发时可单独编译无窗口服务并在临时项目中验证操作。以下验证视频导入的命令在开发环境寻找 FFmpeg 和 FFprobe。客户端和服务镜像自带对应工具。

```sh
cargo test --release --locked --manifest-path crates/Cargo.toml
cargo build --release --locked --manifest-path crates/Cargo.toml -p paida-service
python3 tools/check-service.py crates/target/release/paida-service --media
python3 tools/check-generation.py crates/target/release/paida-service
python3 tools/check-http.py --binary crates/target/release/paida-service
```

## 视频节点

播放前，卡片显示从实际播放文件第 0 帧提取的无损封面。起播时封面留在视频层下方，解码与纹理上传期间不会因撤去封面而露出底色。普通桌面构建在启动时初始化视频渲染后端。能看到画面后再比较起播和片内变化，播放器保留原片本身的明暗变化。

- 新导入与生成的片段使用同目录下的 `*.poster.png`。旧项目首次显示某个片段时，拍嗒会在后台逐个补齐封面，保留 JPEG。旧封面升级失败时保留原图。
- 对全范围 SDR、颜色矩阵与解码器默认值不同的片段，还有需要处理帧顺序或编码的文件，拍嗒会生成本地 `*.preview.mp4`。已有预览也需校正时会另存 `*.display.mp4`。这会增加等待时间和磁盘用量。原片保持不变。
- 预览采用可跨系统播放的 SDR 色阶。HDR、广色域及外接显示器的色彩校准需另行验证。

## 第一次试用

点「新建画布」，在空白处双击，选择文本、图片或视频。也可以右键，经过「新建节点」进入子菜单。画布上方的「资产管理」能按类型与文字筛选，点资产可定位节点。点顶部首页图标能回到首页再切回来。多个项目标签各自保留视野和草稿。

需要试播两版素材时，可用「打开项目」选择旧版的「雨夜来电」文件夹，或在开发环境用 `PAIDA_SAMPLE_DIR` 指定单独的临时目录。样片的[生成与编码来源](samples/README.md)保留在仓库中。

1. 在空白处左键拖动默认框选节点，Shift 追加，Esc 取消。拖动选中的卡片可一起移动，连线会跟随。空格加左键、中键或右键拖动都能平移，右键原地松开才弹出菜单。按 H 切换到抓手，按 V 切回选择。滚轮上下平移，按住 Ctrl 滚动可绕指针缩放，Mac 也可按住 ⌘。触控板支持双指平移和捏合。点左下角的百分比菜单可以回到全图。
2. 短暂停留在视频上会静音试看。单击进入持续播放。拖最下方的进度条，松手停在目标帧。放大、返回后继续检查同一镜头。
3. 点右上角数量，分别试看主视频和候选。点「设为主视频」才改变选用结果。撤销后仍可重新选择。
4. 拖入本地文件，或从节点上方「导入候选」加入自己的回片。输入框上方的加号会添加一份参考并连回该节点。从右侧连接点拖到另一张卡片能增删引用。
5. 如果已经接入视频服务，在视频节点下输入画面描述并生成一版。等待时可继续操作，结果会回到原来的卡片。停止生成、移动视野和改选其他卡片都不会替换已选版本。

| 操作 | 快捷键 |
| --- | --- |
| 框选、平移、适应全部 | `V`、`H`、`F` |
| 新增文字、图片、视频 | `T`、`I`、`N` |
| 播放或暂停、静音、逐帧、退出放大或比较 | 空格、`M`、左右方向键、`Esc` |
| 画布内导入、保存、撤销、重做 | ⌘ 或 Ctrl 加 `O`、`S`、`Z`、`Shift+Z` |
| 新建、打开项目、设置 | ⌘ 或 Ctrl 加 `N`、`Shift+O`、`,`。在首页也可用 ⌘ 或 Ctrl 加 `O` 打开项目。 |

文字输入时编辑器优先处理按键。删除节点保留原片。普通项目保留一张画布，短剧项目可在同一目录内管理多张画布。可同时打开多个项目。完整分镜编排和剪辑交付仍在后续计划内。

## 资产类别和验证

`node_create` 和 `node_update` 可携带 `asset_role`。图片可用 `character`、`scene`、`prop`，文本可用 `script`、`dialogue`、`storyboard`、`note`。显式设置 `plain` 可恢复普通分类。读写权限和原有操作一致，`canvas_state` 与 `node_get` 均返回当前分类。兼容旧项目中由拍嗒生成的编号标题。旧客户端可能丢弃分类字段，避免用它回写新版项目。

构建带 `record` 特性的客户端后，用 `python3 tools/record-canvas-detail.py target/release/paida target/canvas-detail --scale 2 --film --pixels` 回放节点、缩放、连线、会话和侧栏切换。脚本使用临时项目、仓库样片和本机回环服务。`--pixels` 需要 PATH 上的 FFmpeg 和 FFprobe，会检查文字与图标的可见像素、日夜素材像素和连续帧中的流光。用 `--scale 1` 和另一个输出目录复测标准屏。Windows 可执行文件扩展名为 `.exe`。

用 `python3 tools/record-canvas-detail.py target/release/paida target/canvas-samples --samples-only` 生成「画布练习项目.zip」。八个可编辑项目包括六个普通项目和两部短剧，从单张文本卡到 87 个节点、185 条连线，均通过桌面 MCP 建立。导出只包含项目画布和仓库样片，已有同名压缩包时请使用新输出目录。

用 `python3 tools/check-canvas-scope.py target/release/paida --evidence target/canvas-scope.json` 核对短剧项目的复制、已删除画布的恢复、视频顺序和项目隔离。脚本在临时目录创建练习项目，交错执行 208 次操作，反复重开并检查每张画布的编号、名称与位置。也可直接指定打包应用的可执行文件。

## 项目和隐私

新项目保存在用户主目录下的 `Documents/Paida/未命名项目`，目录重名时按序号另建。用 `PAIDA_LIBRARY_DIR` 可以选择其他本机目录。用 `--project <目录>` 或 `PAIDA_PROJECT_DIR` 打开已存在的工程。目录缺失或上锁时会提示。请在退出后再搬走工程，以便等待任务和写入结束。

- 设备的 `Paida/desktop.json` 保存外观、减少动态效果和至多 12 个项目路径。macOS 使用 `~/Library/Application Support`，Windows 使用 `%APPDATA%`，Linux 使用 `$XDG_CONFIG_HOME` 或 `~/.config`。在独立的测试环境可用 `PAIDA_DESKTOP_STATE` 指定偏好文件的绝对路径。

- 剧集画布在 `episodes/ep01/canvases/main.canvas.json`，本机导入和生成文件在 `episodes/ep01/assets`。旧工程有 `samples` 时也需保留该文件夹。
- 每条原片都有自己的封面。含 B 帧或需要兼容处理的文件会另建短 GOP 的 H.264 预览，导出只取原片。磁盘不足或解码失败时保留已有候选。
- 项目记录创作提示词、参考连线、来源服务 ID 和选用版本。提交生成会向指定服务发送提示词和选定素材。模型地址、工作流和凭据留在运行服务的设备上。请勿将私人项目或密钥加入仓库。
- 设备 SQLite 按项目保存对话历史。换机可以播放已有片段，继续生成需在新设备接入服务。任务账本保留可核对的外部任务信息，重启不会重发。不要在多个实例中同时编辑服务设置。

## 构建与运行

[手动打包流程](.github/workflows/packaged-media.yml)把编译和干净环境验收放在不同的主机上。构建入口在 [tools/media](tools/media)，锁定下载地址和 SHA-256。第一次构建需要网络，后续可以用本地缓存。每个安装包附带对应的未修改源码、编译脚本与许可文本，详见[组件声明](tools/media/NOTICE.txt)。

- Mac 开发机需安装 Rust stable、Xcode 命令行工具、pkg-config、Meson 1.4 以上和 Ninja。执行 `bash tools/package-mac.sh --projects` 在 `dist/Paida-Studio-07` 生成本机临时签名的 `Paida07.app` 与 DMG。常规构建仍使用 `bash tools/package-mac.sh`。
- Linux 构建依赖见 [ci-deps.sh](tools/media/ci-deps.sh)。执行 `python3 tools/media/build.py --platform linux`，再以 `python3 tools/paida-cargo.py build --locked --release --features bundled-media,software-preview` 编译，最后执行 `bash tools/package-linux.sh`。
- Windows 的 FFmpeg 辅助程序在 Linux x64 用 MinGW-w64 编译。将 `target/media-runtime/windows/media` 原样复制到 Windows 构建机，配置 Rust、Python、Visual Studio C++ 工具与 NSIS 后运行 `tools/package-windows.ps1`。脚本静态链接 VC 运行库，并检查主程序和两个工具的 DLL 依赖。

从源码启动时，在本仓库使用下面的构建入口。Windows 可将 `python3` 换成 `python`。脚本把锁定的 Rune 媒体依赖复制到当前项目的 `target` 下，在 Mac 和 Linux 应用[色彩修正](tools/rune-sdr.patch)，保留 Cargo 全局配置与上游缓存。直接启动未配置的 Cargo 会跳过这一步。Linux 的构建及运行依赖可直接核对[手动验证流程](.github/workflows/verify.yml)。

```sh
python3 tools/paida-cargo.py run --locked --release
```

未打包的开发版本允许用 `PAIDA_FFMPEG_DIR` 指定带 libx264 和 AAC 的 FFmpeg 及 FFprobe。带 `bundled-media` 的应用只认包内程序，忽略此变量。

## 复现验证

运行以下命令可以在隔离项目中检查 3D 导演台的实际界面、主视口与画中画的日夜像素、MCP 授权和后台视频回填。Windows 可执行文件带 `.exe` 后缀。

```sh
python3 tools/paida-cargo.py build --locked --release --features record --bin paida
python3 tools/record-stage3d.py target/release/paida target/stage3d
python3 tools/check-service.py target/release/paida --desktop --media --evidence target/stage3d-mcp.json
```

12 的界面和操作回放仅用仓库素材与回环测试服务。运行以下命令可以核对架构、独立服务、真实渲染和日夜切换。

```sh
cargo fetch --locked
cargo fetch --manifest-path crates/Cargo.toml --locked
python3 tools/compare-rune.py
python3 tools/check-boundaries.py
cargo test --release --locked --workspace --manifest-path crates/Cargo.toml
python3 tools/paida-cargo.py test --workspace --locked --release --features verify
python3 tools/paida-cargo.py build --locked --release --features record
python3 tools/record-studio12.py target/release/paida target/studio-12 --film
python3 tools/record-canvas-detail.py target/release/paida target/canvas-detail --scale 2 --film --pixels
```

Windows 运行回放时给可执行文件加上 `.exe`。性能专项单独执行。要在 500 节点的正式工作区做持续测试，加上 `PAIDA_SOAK_WORKSPACE=1` 和 `PAIDA_SOAK_COMMANDS=1`。前者创建临时工作目录、调用保存、结束后重开并核对工程，后者在拖动中穿插与 MCP 使用同一入口的命令。输入和松手耗时在 Rune 应用模型内测量，不代表显示器延迟。

正式窗口与 05 样板由不同入口启动。两者共用的组件测试、项目交接回放、日夜主题与候选验证步骤见[组件库说明](ui/README.md)。

验证已安装版本时使用 [verify.py](tools/media/verify.py)，安装包提供所有媒体工具。以下源码回归测试另需开发机提供 FFmpeg 和 FFprobe，用于生成测试输入和独立参考帧。保持原生测试窗口可见。测试在临时项目中检查纯灰、彩色色卡、不同分辨率和矩阵、全范围输入、带 B 帧的预览、旧 JPEG 升级和已归档的真实回片。程序读取节点内部的已绘制像素，测试同时校验后半段有运动。指定 `PAIDA_TEST_EXE` 可直接验证已打包的程序。

在 Linux 上，启用 `verify` 或 `record` 时，该入口会另外应用[虚拟时钟补丁](tools/linux-virtual.patch)。补丁只处理离屏验证所用的暂停取帧。正常安装包的实时播放使用 GStreamer。Rune 原始代码遵循 [MIT 许可](tools/Rune-LICENSE.txt)。

```sh
python3 tools/paida-cargo.py test --release --locked --features verify
PAIDA_EVIDENCE=evidence python3 tools/paida-cargo.py test --release --locked --features verify --test color -- --ignored --nocapture
python3 tools/paida-cargo.py test --release --locked --features verify --test load -- --ignored --nocapture
python3 tools/paida-cargo.py test --release --locked --features verify --test run-demo -- --ignored --nocapture
PAIDA_HD_TEST=1 python3 tools/paida-cargo.py test --release --locked --features verify --test run-demo -- --ignored --nocapture
PAIDA_EVIDENCE=evidence PAIDA_SOAK_SECONDS=1860 python3 tools/paida-cargo.py test --release --locked --features verify --test soak -- --ignored --nocapture
python3 tools/paida-cargo.py build --release --locked --features verify
python3 tools/check-playback-color.py
python3 tools/native-trace.py --passive
bash tools/record.sh
```

- `load` 测输入与 CPU 布局，`soak` 连续拖动、平移、切换候选并用原生解码器读帧。两者都不能代替物理屏幕反馈。
- `run-demo` 会在独立临时项目上打开客户端窗口。1080p 样片由真实生成素材升采样，专门测暂停、静音、定位、进一帧和返回。没有硬件时应标明软件渲染。
- `native-trace.py --passive` 使用 Rune 自带的窗口脚本和实际提交、呈现回调。平台未提供呈现时钟时，该栏为 `null`。省略 `--passive` 将改用强制逐帧追踪，用于诊断。
- `native-trace.py --pan-only --sizes 500` 用程序驱动同一路径平移画布，单独对比静态素材的绘制开销。可分别设置 `RUNE_CPU_FIRST=only` 和 `RUNE_CPU_FIRST=off`。此项不含鼠标输入与视频播放，不能作为用户操作延迟。
- `record.sh` 生成 16.5 秒无声交互回放。只操作临时示例项目，检查画面里确实出现了两条候选、放大和选用后的撤销。
- `tools/check-generation.py` 在临时目录启动隔离的 HTTP 测试服务，验证已编译程序的 MCP 协议、提交、预检、查询、取消、授权和重开。桌面程序加 `--desktop`，带窗口测试加 `--live`。不需要外部账号，不测供应商的出图质量。

验证已运行的 ComfyUI 可以使用下方命令。只在可写入测试文件的独立测试服务上执行，替换成实际地址。脚本使用 ComfyUI 自带的色卡、蒙版、合成与视频保存节点，提交六个任务并核对历史与回片。要求服务支持这些节点及视频编码。测试不加载检查点或个人素材，也不会替用户启动 ComfyUI。

```sh
python3 tools/check-comfyui.py crates/target/release/paida-service --endpoint http://127.0.0.1:8188/api
```

验证构建便于复测和评估。正式签名、发行安装体验、实机音视频同步与长期运行需要分别取证。

### Linux 解码资源检查

分别以 `idle`、`decoder`、`pair` 设置环境变量 `PAIDA_RESOURCE_MODE`，运行下方命令。三种条件依次为空白绘制、反复新建播放器、交替使用两个播放器。每次单独启动进程，循环 1200 次，记录常驻内存、匿名内存、线程及文件描述符。该测试使用离屏虚拟时钟，单独保留两个播放器仅用于查明内存变化的来源。

```sh
python3 tools/paida-cargo.py test --release --locked --features verify --test resource_use -- --ignored --nocapture
```

### 无硬件加速时的对照实验

Windows 和 Linux 安装包启用 `software-preview`。在 Windows，拍嗒先通过 DXGI 枚举适配器。仅当确认没有 Rune 可用的硬件适配器时，普通窗口和 `--mcp-window` 自动选择软件预览，绕开 WARP 驱动。发现硬件、探测失败或调用方显式指定了解码、绘制或适配器选项时，保留原有选择。无窗口的 `--mcp` 和 `--check-media` 跳过探测。仅当前进程生效，项目文件和系统设置不变。

软件预览仍使用同一个播放器处理解码、播放、寻帧、音频和时钟。Rune 的 CPU 绘制路径通过锁定版本的 `test-hooks` 接口读取紧密排列的 SDR 帧，包括 NV12、BGRA、BGRX 与 RGBX。HDR、旋转和 GPU 专用平面交回原生表面，这些格式需要单独验证。便携包的 `Software-preview.cmd` 仍可用于手动切换。

Windows 开发验证使用 `python tools/paida-cargo.py test --release --locked --features software-preview --test run-demo -- --ignored --nocapture`。只有 `PAIDA_CPU_PREVIEW=1` 和 `RUNE_VIDEO_DECODE=software` 同时生效时才会跳过等待 D3D 呈现设备。可用 `PAIDA_CPU_PREVIEW=0` 对照标准路径。在只有软件适配器的宿主上，用 `PAIDA_TEST_REQUIRE_CPU=1` 要求每条视频有实际的 CPU 输出帧，测试标记本身不切换绘制模式。

Linux 本地视频在窗口可见、仍处于初始预加载、尚未收到第一帧时，等待 4 秒后最多重开同一个本地文件一次。再次等待 8 秒仍无画面就暂停并显示错误，允许用户手动重试。切换候选会重新计时，暂停、拖动进度、已有首帧和窗口被遮挡时不会触发恢复。MCP 的 `video_player` 在执行过这一恢复时附加 `local_reopens: 1`，超时时返回 `playback_error: first_frame_timeout`，解码失败时返回 `decoder_failed`。不重试外部生成请求，也不改变主版本。

在有显示会话的 Linux 机器上可用 `python3 tools/retention_window.py /usr/bin/paida-preview --rounds 160 --evidence 新路径.jsonl` 复核已安装的客户端。可加 `--cpu` 检查软件预览。脚本使用临时项目中的两条回片，记录显示时间推进、主版本、私有库加载和进程资源，不启用生成。

Ubuntu 24.04 桌面用户可完整解压便携包。直接运行大写开头的 `Paida` 使用标准路径，运行同目录的 `software-preview.sh` 使用 CPU 绘制。使用 `bash tools/package-linux.sh --projects` 生成的 07 版 DEB 安装后可用 `paida-studio-07-cpu`。标准 DEB 安装版也可以通过 `paida-preview-cpu` 启动。两种启动方式共用本地项目，同一个项目请只用一个窗口编辑。

## 开发规范

[每个代码文件最多 1000 行](AGENTS.md)，包括注释和空行。工作区检查使用 `python3 tools/check-lines.py`，提交前检查暂存版本。
