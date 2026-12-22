# 拍嗒 Paida · 无限画布验证版

拍嗒是面向 AI 导演的单人桌面工作台。这个分支验证 Rune 的画布、真实模型回片和节点内的原生视频播放。完整产品约定见[工作仓库](https://github.com/paida-ai/wrokspace)，首版发布要求见[视频节点 V1–V5](https://github.com/paida-ai/wrokspace/blob/main/docs/video-node.md)。

## 0.1.1 视频节点

播放前，卡片显示从实际播放文件第 0 帧提取的无损封面。起播时封面留在视频层下方，解码与纹理上传期间不会因撤去封面而露出底色。普通桌面构建在启动时初始化视频渲染后端。能看到画面后再比较起播和片内变化，播放器保留原片本身的明暗变化。

- 新导入与生成的片段使用同目录下的 `*.poster.png`。旧项目首次显示某个片段时，拍嗒会在后台逐个补齐封面，保留 JPEG。缺少 FFmpeg 时沿用原封面。
- 对全范围 SDR、颜色矩阵与解码器默认值不同的片段，还有需要处理帧顺序或编码的文件，拍嗒会生成本地 `*.preview.mp4`。已有预览也需校正时会另存 `*.display.mp4`。这会增加等待时间和磁盘用量。原片保持不变。
- 预览采用可跨系统播放的 SDR 色阶。HDR、广色域及外接显示器的色彩校准需另行验证。

## 第一次试用

打开「雨夜来电」示例。两张参考图连接到「视频 03 · 窗边」，右上角的数字是这个节点已有的版本数。内置示例可以直接离线播放。所有候选的[生成与编码来源](samples/README.md)都在仓库里。

1. 拖人物、场景或视频卡片，连线会跟随。拖空白处平移，滚轮绕指针缩放，触控板可双指平移和捏合。点左下角的适应按钮回到全图。
2. 短暂停留在视频上会静音试看。单击进入持续播放。拖最下方的进度条，松手停在目标帧。放大、返回后继续检查同一镜头。
3. 点右上角数量，分别试看主视频和候选。点「设为主视频」才改变选用结果。撤销后仍可重新选择。
4. 拖入本地文件，或从节点上方「导入候选」加入自己的回片。输入框上方的加号会添加一份参考并连回该节点。从右侧连接点拖到另一张卡片能增删引用。
5. 如果已经配置离线模型，在视频节点下输入画面描述并生成一版。等待时可继续操作，结果会回到原来的卡片。停止生成、移动视野和改选其他卡片都不会替换已选版本。

| 操作 | 快捷键 |
| --- | --- |
| 框选、平移、适应全部 | `V`、`H`、`F` |
| 新增文字、图片、视频 | `T`、`I`、`N` |
| 播放或暂停、静音、逐帧、退出放大或比较 | 空格、`M`、左右方向键、`Esc` |
| 导入、保存、撤销、重做 | ⌘ 或 Ctrl 加 `O`、`S`、`Z`、`Shift+Z` |

文字输入时编辑器优先处理按键。删除节点保留原片。当前预览版只打开一张本地画布。分镜、完整 3D 片场、助手引擎和剪辑交付仍在后续计划内。

## 项目和隐私

默认项目在用户主目录的 `Documents/Paida/雨夜来电`。可用环境变量 `PAIDA_PROJECT_DIR` 指定另一份项目的绝对路径。首次打开空目录会复制示例。退出后再拷贝整份目录，避免复制进行中的任务。

- 剧集画布在 `episodes/ep01/canvases/main.canvas.json`，本机导入和生成文件在 `episodes/ep01/assets`。保留项目里的 `samples` 文件夹。
- 每条原片都有自己的封面。含 B 帧或需要兼容处理的文件会另建短 GOP 的 H.264 预览，导出只取原片。磁盘不足或解码失败时保留已有候选。
- 在本地记录创作提示词、参考连线和选用版本。没有上传服务，没有后台模型下载，也没有接入通用编程 Agent。请勿将私人项目、凭据或模型文件加入仓库。
- 模型配置和运行时留在当前设备。换机可重播项目已有片段，重新生成需要在新设备配置模型。验证版不会在重启后自动重新提交任务。

## 运行

使用 Rust stable 和锁定文件，当前验证工具链为 Rust 1.100.1。Rune 的确切提交见 [Cargo.toml](Cargo.toml)。录屏和性能测量工具只在指定构建中启用。

| 平台 | 启动和依赖 |
| --- | --- |
| macOS | 运行本机生成的 `dist/Paida.app`。开发机可用 `bash tools/package-mac.sh` 生成本地临时签名包。 |
| Windows x64 | 解压便携包并打开 `Paida.exe`。系统需具备 Media Foundation。导入及生成需在 PATH 或程序旁放置 FFmpeg 和 FFprobe。 |
| Ubuntu 24.04 amd64 / arm64 | 按 CPU 选择安装包。x64 运行 `sudo apt install ./paida-preview_0.1.1_amd64.deb`，ARM64 选择 `_arm64.deb` 后启动 `paida-preview`。包声明 GStreamer、FFmpeg、桌面与字体依赖。可分别在 Wayland 与 X11 试用。 |

从源码启动时，在本仓库使用下面的构建入口。Windows 可将 `python3` 换成 `python`。脚本把锁定的 Rune 媒体依赖复制到当前项目的 `target` 下，在 Mac 和 Linux 应用[色彩修正](tools/rune-sdr.patch)，保留 Cargo 全局配置与上游缓存。直接启动未配置的 Cargo 会跳过这一步。Linux 的构建及运行依赖可直接核对[手动验证流程](.github/workflows/verify.yml)。

```sh
python3 tools/paida-cargo.py run --locked --release
```

FFmpeg 必须包含 libx264 和 AAC 编码器。可用 `PAIDA_FFMPEG_DIR` 指定同时含 FFmpeg、FFprobe 的绝对目录。Mac 的打包脚本把本机提供的模型与工具路径写入包内配置，转发应用前请留意这些本机路径。

## 可选的本机回片

本次接通了 DreamShaper 8 和 AnimateDiff-Lightning 四步文生视频，支持 MPS、CUDA 或 CPU。参考图用于画布组织，当前模型仅接收文字，建议用英文试拍。这个验证路径用于确认生成、入库和播放。首版的自填接口、ComfyUI 和多参考条件生成另行接入。

单独准备 Python 3.11 虚拟环境。首次下载公开权重约 3.4 GiB，另需 Python 运行空间。下列命令适用于 macOS 和 Linux。Windows 可用 Python 3.11 创建同样的虚拟环境，解释器在 `venv/Scripts/python.exe`。

```sh
runtime="$HOME/PaidaRuntime"
python3.11 -m venv "$runtime/venv"
export PAIDA_VIDEO_PYTHON="$runtime/venv/bin/python"
export PAIDA_VIDEO_MODELS="$runtime/models"
"$PAIDA_VIDEO_PYTHON" -m pip install -r tools/requirements-generation.txt
"$PAIDA_VIDEO_PYTHON" tools/fetch-model.py "$PAIDA_VIDEO_MODELS"
python3 tools/paida-cargo.py run --locked --release
```

权重来自 [DreamShaper 8](https://huggingface.co/Lykon/dreamshaper-8) 和 [AnimateDiff-Lightning](https://huggingface.co/ByteDance/AnimateDiff-Lightning)。下载脚本固定了模型修订号。使用和分发前请核对各模型的许可。模型推理进程只读本地权重。

## 复现验证

安装 FFmpeg 和 FFprobe，保持原生测试窗口可见。测试在临时项目中检查纯灰、彩色色卡、不同分辨率和矩阵、全范围输入、带 B 帧的预览、旧 JPEG 升级和真实模型回片。程序读取节点内部的已绘制像素，测试同时校验后半段有运动。指定 `PAIDA_TEST_EXE` 可直接验证已打包的程序。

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
- 在配置好权重的设备上，`python3 tools/paida-cargo.py test --release --locked --features verify --test generation -- --ignored --nocapture` 会真实生成一条候选并另测主动取消。验证不调用付费接口。

验证构建便于复测和评估。正式签名、发行安装体验、实机音视频同步与长期运行需要分别取证。

### Linux 解码资源检查

分别以 `idle`、`decoder`、`pair` 设置环境变量 `PAIDA_RESOURCE_MODE`，运行下方命令。三种条件依次为空白绘制、反复新建播放器、交替使用两个播放器。每次单独启动进程，循环 1200 次，记录常驻内存、匿名内存、线程及文件描述符。该测试使用离屏虚拟时钟，单独保留两个播放器仅用于查明内存变化的来源。

```sh
python3 tools/paida-cargo.py test --release --locked --features verify --test resource_use -- --ignored --nocapture
```

### 无硬件加速时的对照实验

可选特性 `software-preview` 用于比较 Windows WARP 和 Linux llvmpipe 的开销。实验包直接启动 `Paida.exe` 沿用原生表面，运行 `Software-preview.cmd` 则对同一播放器输出的 SDR 字节帧使用 Rune 的 CPU 绘制。实验只处理紧密排列的 NV12、BGRA、BGRX 与 RGBX，遇到 HDR、旋转或 GPU 专用平面时回到原生表面。

这一实验需要 Rune 锁定版本的内部 `test-hooks` 接口。常规构建不启用。开发验证时可执行 `PAIDA_CPU_PREVIEW=1 python3 tools/paida-cargo.py test --release --locked --features software-preview --test run-demo -- --ignored --nocapture`，要求报告中的每条视频都有实际 CPU 图像。播放、寻帧、声音和时钟仍由同一个 Rune 播放器负责。

Windows 独立实验先运行 `python tools/prepare-media-qa.py --windows-software`，编译时使用 `cargo --config target/windows-qa/paths.toml build --release --locked --features software-preview`。实验启动脚本同时设置 `PAIDA_CPU_PREVIEW=1` 和 `RUNE_VIDEO_DECODE=software`。两者同时启用时，跳过等待不会出现的 D3D 呈现设备。默认硬件路径保持不变。

Ubuntu 便携实验包先装常规版需要的运行库。直接运行 `Paida` 使用标准路径，运行同目录的 `software-preview.sh` 使用 CPU 绘制。安装包和两种便携启动方式共用本地项目，请一次只打开一个。
