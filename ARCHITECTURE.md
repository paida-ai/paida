# 拍嗒桌面端 · OpenCode Rune 对照

桌面层以 [OpenCode Rune 015fd91](https://github.com/anomalyco/opencode-rune/blob/015fd9139798e77a7f8a1de9cf5e7d4be256acb8/ARCHITECTURE.md) 为裁剪起点。该仓库已归档，日常对照 [OpenCode 主仓 9ecb408 的 packages/desktop](https://github.com/anomalyco/opencode/blob/9ecb40804f905bc62c8febb10c733ba8c504e871/packages/desktop/ARCHITECTURE.md)。两个版本分别留档。应用继续使用拍嗒 05 的视觉基线。

## 四层入口

| 上游 | 拍嗒 | 修改位置 |
| --- | --- | --- |
| `plugins/` | [供应商脚本](plugins/README.md) | 新增供应商的模型目录、请求格式、参数联动、估价和任务解析 |
| `features/` | [功能模块](features/) | 独立的用户意图、状态变化、控件与宿主回调。每个模块单独编译 |
| `crates/` | [复用库](crates/) | 领域无关的执行基础、会话窗口、插件契约，以及拍嗒工程与生成服务 |
| `apps/desktop/` | [桌面程序](apps/desktop/src/) | 组装功能、绑定当前项目、转交事件、调度异步结果与打开系统对话框 |

这些层次用于决定修改位置。实际的 Rust 依赖从应用指向功能或基础库，功能只能向下依赖基础库。脚本通过受限的宿主契约与应用交互。

```mermaid
flowchart TD
  app["apps/desktop · Rune 宿主"] --> ui["paida-ui · 设计系统"]
  app --> features["features/* · 相互独立"]
  features --> kernel["paida-kernel · 状态槽和窗口约束"]
  features --> ui
  app --> view["session-view · 消息与提案"]
  view --> ui
  app --> service["paida-service · 项目操作与授权"]
  client["MCP / HTTP 客户端"] --> service
  service --> project["paida-core · 工程、素材与撤销"]
  project --> storage["paida-storage · 本机 SQLite"]
  project --> runtime["paida-runtime · OpenCode 会话步骤"]
  project --> gen["paida-generation · 外部服务适配"]
  gen --> kit["paida-kit · HTTP 和 SSE"]
  gen --> scripts["paida-plugin-runtime · 受限 JS"]
  scripts --> contract["paida-plugin-spec · 数据与请求契约"]
  plugin["plugins/* · 供应商定义"] -. 受限输入与输出 .-> scripts
```

## 版本对照表

| OpenCode Rune 相对路径 | 拍嗒实现 | 边界 |
| --- | --- | --- |
| `crates/opencode-kit` | [paida-kit](crates/paida-kit/) | 文本模型目录、流事件和提供方连接接口。凭据由受信任的宿主解析 |
| `crates/opencode-runtime` | [paida-runtime](crates/paida-runtime/) | 单轮消息、工具输入与结束状态。无窗口和磁盘依赖 |
| `crates/opencode-storage` | [paida-storage](crates/paida-storage/) | 设备数据库按项目隔离。对话和待核实的提案不随项目移动 |
| `crates/opencode-plugin-spec` | [paida-plugin-spec](crates/paida-plugin-spec/) | 插件接口、数据检查和请求计划。无需脚本引擎 |
| `crates/opencode-plugin-runtime` | [paida-plugin-runtime](crates/paida-plugin-runtime/) | 每次调用独立的受限运行环境，限制内存、执行时间和输入输出 |
| `crates/opencode-kernel` | [paida-kernel](crates/paida-kernel/) | 共享几何、宿主反馈、状态槽 |
| `crates/opencode-ui` | [paida-ui](crates/paida-ui/Cargo.toml) | 组件保留在 [ui](ui/)，令牌入口为 [ui/tokens](ui/tokens/) |
| `crates/session-view` | [session-view](crates/session-view/) | 用展示数据和宿主接口渲染消息。窗口与项目由外部持有 |
| `features/connect`、`settings` | [连接](features/connect/)、[设置](features/settings/) | 目录预览、服务选择和参数编辑。配置不向 MCP 开放 |
| `features/composer-input`、`mentions`、`history` | [输入](features/composer-input/)、[引用](features/mentions/)、[历史](features/history/) | 选择节点与引用节点互不替代。切换会话由宿主协调 |
| `features/timeline-extras`、`panels`、`mcp` | [工具提议](features/timeline-extras/)、[浮窗](features/panels/)、[授权](features/mcp/) | 操作意图和授权分开。审批结果经项目服务校验 |
| 拍嗒专有 | [3D 编辑状态](features/stage3d/)、[无窗口 3D 内核](crates/paida-stage3d/)、[片场存储与导出](crates/paida-core/src/stage/) | 桌面在宿主内组装编辑器和 GPU 视口。无窗口服务复用 CPU 渲染、时间轴、快照与项目操作。 |
| 拍嗒专有 | [音频](features/audio/)、[项目服务](crates/paida-service/)、[工程](crates/paida-core/)、[模型接入](crates/paida-generation/) | 不把画布、模型提交、媒体处理和存储塞进桌面入口 |

OpenCode Core 的来源另外追踪。[会话推进及事件处理](https://github.com/anomalyco/opencode/tree/9ecb40804f905bc62c8febb10c733ba8c504e871/packages/core/src/session/runner)裁剪为随包执行的同步状态机。参见[提取记录](crates/paida-runtime/src/director_step/PROVENANCE.md)和[原许可](crates/paida-runtime/src/director_step/UPSTREAM_LICENSE.MIT)。不加载通用编程工具。脚本插件与导演会话分别创建独立的执行环境。

## 12.3 的生成确认

桌面宿主把 [3D 片场中的显式选择](apps/desktop/src/studio/stage3d/generation.rs)交给导演草稿。会话步骤的 Rust 和 QuickJS 两端验证同一份工具参数。模型只会看到准备提案的工具。时间线发出查看、拒绝、定位和查任务的操作，宿主负责打开审核界面和绑定当前工程。

[共享项目核心](crates/paida-core/src/director/generation/)用指定输入建立只读的预检环境，沿用画布生成的服务、参数、费用和提示词计算。确认时复核短期编号及其绑定的内容，保存决定、预留任务、保存目标和连线，再交给[生成队列](crates/paida-core/src/jobs/generate.rs)。工作线程用确认时读到的图片，避免按同名文件重新读取。

[插件动态规格](crates/paida-generation/src/media_limits.rs)在本机解析。模型目录和运行时规格同时约束有效输入。审核不读取密钥或探测连接。MCP 和 HTTP 使用[相同的两步操作](crates/paida-service/src/dispatch/director.rs)，在两次请求上分别核对素材权限。最终账单由供应商决定。

在装有 FFmpeg 的开发机可通过以下命令复现。示例只连接临时的回环服务，使用隔离的设置、项目、会话与账本。

```sh
python3 tools/paida-cargo.py build --release --locked --features record --bin paida
python3 -X utf8 tools/test_director_generation.py
python3 -X utf8 tools/check-director-generation.py target/release/paida target/director-generation --film
```

## 12.6 的桌面重剪

- [重剪页](apps/desktop/src/studio/recut/)绑定项目、画布、视频节点和候选。后台读取真实的 H.264 帧序。草稿只存在当前窗口，拖动一次形成一次撤销，导入环境声单独走现有媒资入口。
- 保存使用既有的 `video_recut` 写操作，提交前的本地核验对象不进入 MCP 或 HTTP 请求。写入时重新核对冻结素材和音频。完整的等速换声只在视频包、解码配置和时间戳可核对时复用视频轨，其他情况沿用本地视频滤镜。
- 新候选在项目里保存可选的 `recut` 记录。恢复时以原候选编号、原片内容摘要、帧率、长度和完整区间重新核验。音频节点和资产编号须同时匹配。恢复只填草稿。旧项目无需迁移。
- [对比页](apps/desktop/src/studio/compare/)的参照和播放状态与项目主片分离。一次只运行一个视频播放器。同刻切换根据已经显示的帧定位另一版。只有明确选择才发 `video_choose`。
- [桌面验收](tools/check-studio126-desktop.py)在临时目录建立合成图卡项目，使用真实键鼠交互保存候选、恢复剪法并手选。逐帧核对动作，按 100 毫秒窗口核对音频，重开后复核主片和源文件。

## 12.5 的起幅、动作和声音

片场内核计算骨骼与动作片段。共享核心从拍摄历史和不可变快照核对彩色机位图，按显式顺序整理时间点。导出与首帧检查共用相机选择、分镜范围和渲染参数。桌面选择器只维护临时选择，确认后调用共享核心，切换片场不会带入上一镜头的引用。

预演与本地重剪共用项目音频核验。只有明确点名的素材才会进入本机编码器。重剪只接受现有候选 ID、音频节点 ID、帧率和整数帧区间，滤镜和命令由核心生成。编码完成还要核对源素材、音轨和所属画布。取消或回填失败时清理新文件。MCP、HTTP 共用写入授权，读回媒体另需素材权限。整个过程不依赖 Rune、模型或在线服务。

## 12.4 的候选和只读恢复

一次生成有一个原始任务号和一条持久回执。每次 `task_reconcile` 另外返回一个查询号，可以用 `task_get` 读取查询结果。查询结束后只在当前会话保留最近 64 份查询结果，任务中心、画布状态和待核对列表都按原始任务显示。移除查询号只释放临时结果。只有原任务持有供应商回执，清除原任务时同时释放与之相关的临时结果。

画布与独立生成页从已有任务记录读取原始生成能力。ComfyUI 的实时轮询和重开核对使用[同一个输出筛选函数](crates/paida-generation/src/comfy.rs)。它先按工作流指定的输出节点与目标媒体类型筛选，同类型的多个输出节点仍须明确指定。任务处于排队或执行状态时，原任务继续保留外部号，核对不会重新提交。

以下测试只需要仓库样例、开发机的媒体工具与本机回环端口。测试数据和账本由测试自行隔离。

```sh
cargo test --manifest-path crates/Cargo.toml --release --locked -p paida-generation --test comfy_recovery
cargo test --manifest-path crates/Cargo.toml --release --locked -p paida-core --test comfy_recovery
cargo test --manifest-path crates/Cargo.toml --release --locked -p paida-service --test recovery_10
```

## 如何对照上游

[目录清单](upstream/opencode-rune.json)记录每个目录的 Git 树对象和使用目的。根目录执行以下命令检查本地映射、传递依赖、功能隔离和语义色。首次检出先用 Cargo 获取两套锁定依赖。工作区中的两个 Cargo 清单使服务器可以仅编译无界面部分。

```sh
cargo fetch --locked
cargo fetch --manifest-path crates/Cargo.toml --locked
python3 tools/compare-rune.py
python3 tools/check-boundaries.py
python3 tools/test_check_boundaries.py
python3 tools/test_compare_rune.py
python3 tools/check-lines.py
```

已有 OpenCode 源码时，把下面的路径换成检出目录。默认比较指定仓库的 HEAD，也可以用 `--ref` 指定已取得的提交。脚本只读 Git 树，不联网、不改源码、不自动更新清单。自动检查可加 `--fail-on-change`。需要留档时加 `--json`，记录每个本地目录、对应来源、基线树对象和实际树对象。新增拍嗒专有模块时，在清单和 `tools/compare-rune.py` 中分别登记。

```sh
python3 tools/compare-rune.py --checkout ../opencode
python3 tools/compare-rune.py --archive --checkout ../opencode-rune
python3 tools/compare-rune.py --checkout ../opencode --ref HEAD --json --fail-on-change
```

先按输出的上游目录查看变更，再核对拍嗒的同名模块和测试。重点检查事件顺序、对话中断、工具确认、目录变动和权限。确认需要吸收的变化后，单独更新相应实现、来源记录与树对象。升级 Rune 渲染器时还要验证桌面组件与三端媒体后端。
