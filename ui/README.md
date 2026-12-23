# 拍嗒的桌面组件

`paida-ui` 是客户端工作区里的独立 Rust 包。正式程序在 [apps/desktop/src/studio/shell](../apps/desktop/src/studio/shell) 组合窗口，05 样板在 [examples/studio](../examples/studio) 组合评审场景。两者都调用 [desktop](lib.rs) 设置原生标签栏、系统外观和字体。演示图集、脚本和示例任务留在样板中。

## 从操作找到入口

| 要修改的行为 | 入口和约束 |
| --- | --- |
| 更改颜色、尺寸和时长 | 从 [tokens](tokens/README.md) 取值。每个自适应颜色有日夜两种值。新组件先选用途，再选状态。 |
| 解析当前窗口的色板 | [appearance.rs](appearance.rs) 限制在一次渲染中。嵌套预览结束时恢复原来的色板。 |
| 图标和插图 | [glyph.rs](glyph.rs) 是手绘矢量图标。[welcome.rs](welcome.rs) 绘制起步卡、图示、点阵和指针。项目媒体像素独立于界面配色。 |
| 按钮、开关、选项和文字输入 | [controls.rs](controls.rs) 负责可访问名称、键盘焦点和操作。禁用时移除回调。图片、视频上的按钮用固定媒体色。 |
| 悬停说明与分栏 | [hints.rs](hints.rs) 根据目标最新位置算提示框边界。左侧工具栏使用成列说明。[splitter.rs](splitter.rs) 把拖动范围和短握柄分开。 |
| 标题栏、菜单、弹窗 | [tabs.rs](tabs.rs) 和 [menu.rs](menu.rs) 管样式及位置。菜单由箭头键与当前列决定目标。回车只执行一次。[dialog.rs](dialog.rs) 管遮罩、焦点和关闭过程。 |
| 反向过渡、减少动态效果 | [motion.rs](motion.rs) 的 `Slide` 以窗口时钟计算进度。反向时从当前画面出发。静止后停止请求新帧。 |
| 操作后发生的业务变化 | 交给 [桌面命令适配器](../apps/desktop/src/studio/commands.rs) 和 [项目持有者](../crates/paida-service/src/host.rs)。组件不持有项目、生成服务配置或通信连接。 |

为窗口状态实现 `Window`，让它拥有独立的 `Hints`。绘制一帧时，先根据 `Appearance` 和 `cx.system_dark()` 确定当前外观，再用 `appearance::render` 包住内容，最后叠加提示。将 `Hints::poll` 和各面板的过渡放到窗口的 `poll` 回调中。只有窗口处理本机偏好和系统事件。

## 检查依赖与行为

从客户端根目录执行。基础检查和录屏工具相互独立。首次构建需要获取锁定依赖。Ubuntu 上的桌面编译依赖见 [linux-deps.sh](../tools/linux-deps.sh)。

```sh
python3 tools/check-lines.py
python3 tools/check-boundaries.py
python3 tools/paida-cargo.py test --locked --release --workspace --features verify --tests
cargo test --locked --release --manifest-path crates/Cargo.toml
python3 tools/paida-cargo.py test --locked --example studio --features verify
python3 tools/paida-cargo.py build --locked --release --features verify --bin paida
python3 tools/check-projects.py
python3 tools/check-workbench.py
python3 tools/check-playback-color.py --theme light
python3 tools/check-playback-color.py --theme dark
```

`check-boundaries.py` 检查两个 Rust 工作区的直接依赖和传递依赖，拒绝功能包互相引用和基础库依赖应用层，并检查控件源码是否出现内联颜色。交互回放会在临时目录建真实工程，经过只读与授权写入两种 MCP 连接，再次从桌面打开。媒体颜色检查另需本机构造测试片的 FFmpeg。

录制两段可复核的窗口演示时，使用下列命令。Windows 上为可执行文件名加 `.exe`。录屏专用的 `record` 选项只用于开发。录制和检查只使用独立临时目录。

```sh
python3 tools/paida-cargo.py build --locked --release --features record --bin paida --example studio
python3 tools/record-workbench.py target/release/paida target/workbench-video
python3 tools/record-projects.py target/release/paida target/project-views --film
python3 tools/measure-projects.py target/release/paida target/project-switches.json --iterations 1200
python3 tools/record-workbench.py target/release/paida target/workbench-video --sample-only
python3 examples/studio/check-interactions.py
python3 examples/studio/check-motion.py
```

07 的项目回放会在临时目录用 MCP 导入仓库里的样图，生成五对日夜截图。加 `--film` 时同时记录一次连续操作。压力测试在五个项目间循环切换，按间隔核对标题与素材节点，分别记录进程 RSS 和渲染帧 CPU 耗时。回放使用虚拟时钟，不能直接据此推算真实屏幕帧率或鼠标响应延迟。

片段一从空画布到输入文字和切换外观。片段二用本机样图和两条已存在的短片，经 MCP 导入临时项目后在界面内播放和选用，最后由只读连接核对候选及主版本。两段都不访问生成服务。最后一条命令仅打包单独的「雨夜试拍」样例，可以使用带媒体工具的安装版程序。解压后在首页点「打开项目」，选择「雨夜试拍」目录。
