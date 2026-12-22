# 拍嗒的设计 token 与状态变体

`ui/tokens` 提供不依赖 Rune 的 Rust 类型。[正式桌面窗口](../../src/studio/shell)和 [Rune 交互样板](../../examples/studio/README.md)通过同一个[外观适配器](../appearance.rs)解析颜色、阴影和原生窗口外观。主题属于设备偏好，不随项目、MCP 命令或生成请求传输。

## 组件怎样取值

| 文件 | 负责内容 |
| --- | --- |
| `mod.rs` | `Appearance` 和 `Swatch`。每个界面色分别定义暗夜、白天两个值。媒体遮罩、标识等可用固定颜色。 |
| `variants.rs` | `TAB`、`SUBMENU`、`ROW`、`FIELD`、`ACTION`、`TOOL`、`TILE` 和 `LABEL`。每组定义普通、悬停、选中、按下、禁用与焦点值。 |
| `metrics.rs` | `space`、`font`、`radius`、`metrics`、`duration` 与阴影层次。窗口布局用逻辑点。 |
| `artwork.rs` | 原创图标插画和示例卡片的固定色板，不改变原片。 |
| `tests.rs` | 主题解析、主要文字与背景的对比度、状态区分和固定媒体色。 |

新增控件先选语义。普通列表行使用 `ROW`，悬停和选中分别使用 `ROW.hover` 与 `ROW.active`。焦点边线选 `FIELD.focus`。覆盖照片、视频和缩略图的文字使用 `ON_MEDIA` 与 `MEDIA` 遮罩。普通按钮的前景、背景使用 `ON_PRIMARY` 和 `ACTION.normal`。避免把浅色模式写成反色滤镜。

单个画布坐标、时间码和矢量路径属于几何或媒体数据，独立于界面度量。新图标在 [`ui/glyph.rs`](../glyph.rs) 中用圆角路径绘制，复用统一视觉尺寸。图标按钮要同时给人可读名称及悬停反馈，工具栏可用成列提示。

## 主题切换

默认跟随系统。显式白天、暗夜只覆盖当前窗口。切回跟随系统后清除原生窗口覆盖。主题字段只记录 `day`、`night` 或 `system`。颜色解析限制在一次渲染作用域内，所以外观页可以在同一窗口并排展示两种预览。

动画用窗口时钟驱动。中途改变方向时，从当前值开始。没有过渡时停止请求帧。拖动命中区独立于绘制的短握柄。减少动态效果的开关可以让主要面板直接到达目标状态。

## 复核

在客户端根目录运行下列命令。截图命令支持 `--theme light` 和 `--theme dark`。`tools/check-boundaries.py` 检查正式工程与样板的颜色来源和依赖方向，`check-interactions.py` 复用同一检查。

```sh
python3 tools/check-boundaries.py
python3 tools/paida-cargo.py test --locked -p paida-ui
python3 tools/paida-cargo.py test --locked --example studio --features verify
python3 tools/paida-cargo.py build --locked --release --example studio --features record
python3 examples/studio/check-interactions.py
python3 examples/studio/check-motion.py
target/release/examples/studio --scene token-reference --theme light --size 1370x932 --scale 2 --settle --snap target/design-day.png
```
