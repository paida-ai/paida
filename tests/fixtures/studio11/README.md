# 两版视频回归样本

这两条短片来自拍嗒通过外部 ComfyUI 生成的一次试拍。[原始参考图](tram-reference.png)为蓝调时刻的海边电车。生图使用 Qwen Image 2.1，图生视频使用 MiniMax H3，两个候选的随机种子分别为 1101 和 1102。拍嗒没有内置推理引擎或权重。

两条 MP4 都是 768 × 448、24 fps、124 帧，带 AAC 音轨。容器的 `udta` 元数据已替换为同长度的空闲区，逐流 SHA-256 和音视频时间基、时长均与回片一致。样本只用于开发验收，不随安装包分发。

## 离线复测

在客户端根目录运行，使用临时工程，禁止向生成服务提交任务。原生窗口测试需要桌面会话。Windows 将程序名换成 `paida.exe`。

```sh
python3 tools/paida-cargo.py build --locked --release --features record --bin paida
python3 tools/test-pilot-11.py
python3 tools/check-pilot-loopback.py target/release/paida
python3 tools/studio11_fixture.py target/release/paida
python3 tools/record-studio11.py target/release/paida target/studio11 --film
python3 tools/paida-cargo.py test --release --locked --features verify --test color -- --ignored --nocapture
```

- `check-pilot-loopback.py` 使用进程内回环服务与临时设备配置。覆盖只读重开、两版选用顺序、凭据脱敏、失败不重发等行为。`--live` 额外启用原生窗口。
- `studio11_fixture.py` 把本目录两条真实回片作为本地文件重新导入，用桌面 MCP 在不授权生成的条件下预览两版。必须读到实际推进的视频时间。比较和关闭后，重开仍应采用第二版。
- `record-studio11.py` 在两种主题下检查真实 UI 操作和窗口元素位置。用 `--scale 2` 生成 Retina 截图。脚本导入的参考图与试拍时提交给外部服务的 PNG 一致，导入前校验 SHA-256。
- 色彩测试重建预览和封面，先跑 14 组检查。对原片按时间戳匹配预览，核对 16 处色块、运动标记及切换时的连续画面。另在同一窗口走 A → B → A，每次都在第 24 帧定位，前进一帧再后退，核对 9 次实际读回与两段源视频的差异。备用候选始终不替换主视频。
- 只看单条回片可以设 `PAIDA_COLOR_CASES=tram-a`。指定分组会跳过跨候选验证。保存报告可设置 `PAIDA_EVIDENCE` 指向空目录。Windows 仅有软件适配器时用 `--features verify,software-preview` 验证自动切换，加 `PAIDA_TEST_REQUIRE_CPU=1` 会在缺少实际软件帧时判定失败。

- 复测分数缩放时，可同时设 `PAIDA_COLOR_FRACTIONAL=1` 和 `PAIDA_COLOR_CASES=tram-a,tram-b`。探针记录每帧的逻辑边界、显示比例、实际裁切尺寸和 17 个采样点。换算时按像素中心回到视频纹理，不能把向外取整后多出的部分当作画面。裁切不完整或测试过程中比例发生变化时，保留原始读回并报错。

## 外部服务预检

```sh
python3 tools/pilot-11.py target/release/paida --desktop
python3 tools/pilot-11.py target/release/paida --desktop --service SERVICE_ID --reference-image TEST.png
```

这两条命令不提交生成。真实试拍需要用户确认素材外发、服务及可能费用，指定全新或空的工程目录，显式开启执行并设置 1 或 2 次的上限。参数请查看 `python3 tools/pilot-11.py --help`。推荐用标准输入提供提示词。报告应使用新路径，保留所有失败证据。状态不明时先检查原任务，避免重复扣费。
