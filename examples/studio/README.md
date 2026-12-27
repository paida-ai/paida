# 拍嗒桌面外壳 · Rune 评审样板 05

这是单独的 Rust 示例。窗口、菜单、输入、拖放和视频由 Rune 绘制或交给系统处理。首页、多个画布、短剧和单独对话共用同一标题栏。示例与 0.1.4 使用不同的应用标识，不会打开或迁移正式项目。

**试用前请区分两个程序。** 本页的 05 样板使用本地示例，保留演示用的试拍弹窗，不会发出网络请求。使用[拍嗒 12.8 桌面预览](../../README.md)时，点生成会自动校验并直接调用已配置的外部服务。即使没有报价，服务也可能计费。要先查看来源与费用，请打开画幅参数中的「生成参数与费用」。

## 先验证这次变化

1. 从首页点「图片生成」。选择示例并调整比例，再点发送。在样板中点「确认演示生成」后，切换到「视频生成」，写下另一段提示词。返回图片页，选第二张，点「添加到画布」。两种生成页各有独立标签、参数和历史。
2. 进画布，鼠标移过左侧工具栏和空白起步卡。进入「资产管理」可搜索、筛选、设标签、切换宫格或列表、定位画布节点和添加素材。左栏与助手都可以拖动边缘调宽。
3. 右键空白处，移到「新建节点」再进入「导演工具箱」。左右方向键和 Esc 可以逐层返回。双击是另一条入口，会直接列出所有节点。可试用表格、文字、图层顺序和撤销。
4. 打开助手，指向手形图标查看当前权限。切换到「仅讨论」可关闭助手试拍入口。输入 `@` 引用素材，输入 `/` 选择技能。
5. 在设置的「外观」里切换跟随系统、白天和暗夜。打开「模型供应商」选择 ComfyUI，展开高级选项并编辑工作流参数。编辑表单并「检查格式」，校验复用 `paida-generation`。预览只接收密钥环境变量名，不读取真实密钥，没有联网操作。

## 从空画布到试拍

1. 首页新建画布，从标题栏的加号再建一张。把鼠标移到第一张。悬停底板比选中标签矮 6 点，关闭按钮随指针离开而收起。拖动可调整顺序。`⌘0` 返回首页，`⌘W` 关闭标签，`⌘⇧T` 恢复。
2. 切回第一张。双击空白处选择「从资产库选择」，插入林岚。也可以用「从模板开始」一次放入一组，或从「创建角色」起步。右键另有画布与节点菜单。按 Esc 取消。
3. 从图片右侧的加号拉到空白处，选择视频。输入镜头要求，点画幅和清晰度调节候选数及运镜。在样板中点「确认演示试拍」后去第二张新建角色，随后回到第一张。点候选数量，设第二版为主版本，可在同一张卡片里播放。
4. 拖动工具可预览放置点。`V` 选择，`H` 抓手，空格拖动画布。框选多个节点或按 Shift 调整选择，同组移动只记一步。输入时按字母或空格不会执行画布快捷键。

## 继续检查短剧交接

新项目第一次进入工作室时会创建自己的第一集。检查已有分镜可打开示例作品。

1. 从「最近项目」打开「全剧素材」。拖动人物组名，然后选右边的「车窗回眸」。用播放键查看样片，点击右上角的版本数比较候选。
2. 进入短剧工作室。顶栏保留独立画布，鼠标可拖动标签。点左侧「分镜」，进入《末班电车》，切换平铺，点第三段。
3. 预览 V2。点击「对比版本」，确认后才点「选用」。点「剪辑」核对时间线里的第三段，导出检查能另存本机 JSON 清单。
4. 切回独立画布，选择「新建」菜单。创建对话不会带走此前在短剧输入框里保留的草稿。关闭再恢复标签可以继续。

## 运行与检查

从客户端仓库根目录运行。构建使用仓库固定的 Rune 版本和平台媒体补丁。只运行交互样板时无需登录、配置生成服务、下载模型或连接拍嗒服务端。

```sh
python3 tools/paida-cargo.py run --release --locked --example studio
python3 tools/paida-cargo.py test --locked --example studio --features verify
python3 tools/paida-cargo.py clippy --locked --example studio --features verify -- -D warnings
```

在 macOS 上运行 `bash examples/studio/package-mac.sh` 生成独立的 `dist/Paida-Studio-05/PaidaStudio.app` 和对应架构的压缩包。该脚本只为 Apple Silicon 版做过实机验证。它不会安装、替换或启动正式应用。需要系统原生播放能力，视频是已随包带入的示例，未接入正式版的任意视频转换流程。

用下面的命令在独立输入脚本下检查组拖动、视频放大、版本选用、剪辑、文件投放和导出。脚本使用 Python 3.10 或更新版本，回放只操作本示例的离屏窗口，导出写入临时目录。录制视频时构建机需要可用的 FFmpeg。

```sh
python3 tools/paida-cargo.py build --release --locked --example studio --features record
python3 examples/studio/check-canvas.py
python3 examples/studio/check-interactions.py
python3 examples/studio/check-motion.py --out target/studio-05-recording
python3 examples/studio/check-review.py --canvas-video target/studio-new.mp4 --video target/studio-walkthrough.mp4
```

`check-canvas.py` 检查首次打开、标签、双击、文字编辑、连线、模板、框选、拖放和项目隔离，支持把可执行文件路径作为第一个参数。`check-review.py` 回放完整的画布试拍、短剧和临时文件流程，覆盖 64 个检查点。省略两项视频参数可跳过录屏，也可用 `--executable` 指定已构建的示例。已有的视频文件不会被覆盖。截图场景见 `--list-scenes`。

`check-interactions.py` 检查两种系统外观下的手动切换和恢复、菜单、分隔条、独立生成页、提示、长文本滚动和 token 边界。`check-motion.py` 在 60 fps 下回放 `motion-walkthrough.json` 与 `generation-walkthrough.json`，有 64 个检查点。省略 `--out` 时只验证，不录制。应用打包命令请放在录制之后，或用 `--executable` 显式指定带 `record` 的构建。

## 边界

- 本机图片支持拖放和文件选择器，示例只解码明确选中的 JPG、PNG 和 WebP。关联目录用于下次选择和在文件管理器中打开，不遍历目录。剧本支持纯文本导入。只有外观选择保存在独立的 `ai.paida.studio.review05` 设备目录。预览项目、其余偏好、供应商表单、任务和对话在本次运行期间保留。测试和录制构建不会读写外观文件。
- 画布、分镜和剪辑共享内存中的示例内容。任务乱序返回靠固定的片段和节点标识定位。生成参数、助手回复、MCP 授权、局部涂抹和交付检查用于评审流程。不会发起网络请求、访问真实凭据或上传素材。
- 可播放三段原生测试视频，其余镜头按静帧预演。全景控件演示参考图取景，未接图片转场景的外部服务。音轨与声线为界面示例。未接工程导出、正式合成和项目持久化。
- 这些入口进入正式产品时，创作命令要走共享项目服务及对应 MCP 权限测试。保留窗口视野、标签和输入焦点属于表现层，接入配置与凭据由用户在设备上管理。禁止把此示例的数据结构当作新的项目格式。

## 代码位置

| 关注点 | 文件 |
| --- | --- |
| 入口、窗口、键盘 | `main.rs`、`tabs.rs`、`keys.rs` |
| 首页、项目与本机图片 | `lobby.rs`、`catalog.rs`、`local.rs` |
| 项目归属、导航与空白状态 | `ownership.rs`、`work.rs`、`start.rs`、`stage_ui.rs` |
| 画布视野、放置与编辑 | `graph.rs`、`surface.rs`、`gestures.rs`、`editing.rs` |
| 节点、提示词与选片 | `nodes.rs`、`composer.rs`、`popover.rs`、`tools.rs` |
| 助手、任务与临时数据 | `agent.rs`、`jobs.rs`、`model.rs`、`fixture.rs` |
| 分镜、监看、交付 | `shots.rs`、`monitor.rs`、`transport.rs`、`delivery.rs` |
| 界面与主题 | [共享组件](../../ui/README.md)、[原绘图标](../../ui/glyph.rs)、本目录的 `appearance.rs`、`paint.rs`、`motion.rs` |
| 面板、分隔和菜单 | `split.rs`、`library.rs`、`overlay.rs`、`panels.rs`、`menu_stack.rs`、`node_extras.rs` |
| 独立生成页 | `creation.rs`、`creation_page.rs`、`creation_input.rs` |
| 模型配置和偏好 | `providers.rs`、`provider_form.rs`、`preferences.rs` |
| 设计评审图 | `review_sheets.rs` 仅用于验证构建的 `project-host` 和 `token-reference` 场景 |
| 回归样例 | `tests.rs`、`walkthrough.json`、`canvas-walkthrough.json`、`check-canvas.py`、`check-review.py` |

05 版图标与起步卡角色头像由拍嗒自行绘制。卡片照片取自此前内置 ImageGen 生成的原创图集，人物为虚构。测试视频和全景来自本仓库已有样例，见[样片说明](../../samples/README.md)。不含即梦的素材、账号信息或网页代码。
