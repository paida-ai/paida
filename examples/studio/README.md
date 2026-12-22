# 拍嗒桌面外壳 · Rune 评审样板

这是单独的 Rust 示例。窗口、菜单、输入、拖放和视频由 Rune 绘制或交给系统处理。首页、多个画布、短剧和单独对话共用同一标题栏。示例与 0.1.4 使用不同的应用标识，不会打开或迁移正式项目。

## 先试一分钟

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

在 macOS 上运行 `bash examples/studio/package-mac.sh` 生成独立的 `dist/PaidaStudio.app` 和对应架构的压缩包。该脚本只为 Apple Silicon 版做过实机验证。它不会安装、替换或启动正式应用。需要系统原生播放能力，视频是已随包带入的示例，未接入正式版的任意视频转换流程。

用下面的命令在独立输入脚本下检查组拖动、视频放大、版本选用、剪辑、文件投放和导出。脚本使用 Python 3.10 或更新版本，回放只操作本示例的离屏窗口，导出写入临时目录。录制视频时构建机需要可用的 FFmpeg。

```sh
python3 tools/paida-cargo.py build --release --locked --example studio --features record
python3 examples/studio/check-review.py --video target/studio-walkthrough.mp4
```

`check-review.py` 不传 `--video` 时只复核检查点，不生成录屏。传入已经存在的文件名会中止，避免覆盖自己的回放。可以用 `--executable` 指定已构建的示例。窗口图由同一二进制的 `--snap` 生成，示例场景见 `--list-scenes`。

## 边界

- 本机图片支持拖放和文件选择器，示例只解码明确选中的 JPG、PNG 和 WebP。关联目录用于下次选择和在文件管理器中打开，不遍历目录。剧本支持纯文本导入。项目、偏好、任务和对话只在运行期间保留。
- 画布、分镜和剪辑共享内存中的示例内容。任务乱序返回靠固定的片段和节点标识定位。生成参数、助手回复、MCP 授权、局部涂抹和交付检查用于评审流程。不会发起网络请求、访问真实凭据或上传素材。
- 可播放三段原生测试视频，其余镜头按静帧预演。全景控件演示参考图取景，未接图片转场景的外部服务。音轨与声线为界面示例。未接工程导出、正式合成和项目持久化。
- 这些入口进入正式产品时，创作命令要走共享项目服务及对应 MCP 权限测试。保留窗口视野、标签和输入焦点属于表现层，接入配置与凭据由用户在设备上管理。禁止把此示例的数据结构当作新的项目格式。

## 代码位置

| 关注点 | 文件 |
| --- | --- |
| 入口、窗口、键盘 | `main.rs`、`tabs.rs`、`keys.rs` |
| 首页、项目与本机图片 | `lobby.rs`、`catalog.rs`、`local.rs` |
| 项目内导航与画布 | `work.rs`、`graph.rs`、`nodes.rs`、`tools.rs` |
| 助手、任务与临时数据 | `agent.rs`、`jobs.rs`、`model.rs`、`fixture.rs` |
| 分镜、监看、交付 | `shots.rs`、`monitor.rs`、`transport.rs`、`delivery.rs` |
| 视觉控件、弹窗与偏好 | `paint.rs`、`glyph.rs`、`overlay.rs`、`panels.rs` |
| 回归样例 | `tests.rs`、`walkthrough.json`、`check-review.py` |

图片图集由内置 ImageGen 生成，人物为虚构。测试视频和全景来自本仓库已有样例，见[样片说明](../../samples/README.md)。不含即梦的素材、账号信息或网页代码。
