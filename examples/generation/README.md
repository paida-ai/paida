# 在拍嗒中连接生成服务

一个服务配置对应一个模型接口或一份 ComfyUI 工作流。可给生图、视频、重绘和全景分别选用不同的服务。所有服务都由创作者或部署人员事先准备。拍嗒不会运行模型。运行在同一台电脑的独立服务也只通过 HTTP 访问。

## 先选连接方式

在「生成服务」中新建连接。填写名称和基础地址，再选接口类型、鉴权方式及对应能力。「测试连接」只读元数据，不发送项目内容。它只能证明地址与基础权限可用。验证模型还需在画布确认一次生成。

| 类型 | 服务约定 | 配置要点 |
| --- | --- | --- |
| OpenAI 兼容 | 文字生成图片用 `POST /v1/images/generations`，编辑用 `POST /v1/images/edits`。视频用 `POST /v1/videos` | 这是接口格式。填写实际供应商提供的模型 ID。基础地址末尾可带 `/v1`。图片编辑和视频请求用 multipart。多张编辑图使用重复的 `image[]`，视频只接收一张首帧。 |
| 自定义 HTTP | 支持 JSON 和 multipart，支持同步返回媒体、Base64、下载链接或任务号轮询 | 只想改地址和模型名时可先试兼容接口。字段不同再导入下方请求映射。 |
| ComfyUI | [原生 ComfyUI 路由](https://docs.comfy.org/development/comfyui-server/comms_routes) | 导入受信任的 API 格式工作流。新版服务建议将基础地址填为 `http://127.0.0.1:8188/api` 或远端的对应地址。旧服务可使用无后缀的地址。拍嗒上传输入，提交 `/prompt`，查询对应的 `/history/{id}`，通过 `/view` 下载结果。 |
| Tela | [sfumato-ai/tela 的 HTTP 服务](https://github.com/sfumato-ai/tela/blob/main/docs/cli.md#persistent-server--tela-serve) | 对接已运行的 `tela serve`。图片与视频使用 JSON。可留空模型 ID。单张编辑图绑定 `image`，单张首帧绑定 `input_reference`，多图使用 `refs`。 |

兼容接口和 Tela 从 `data[0].b64_json` 或 `data[0].url` 接收图片。视频有任务号时查询 `GET /v1/videos/{id}`，完成后读取返回链接或 `/content`。实际模型可用性、计费、分辨率与时长由供应商决定。使用帧数参数时不要再设时长。

## 三份可导入的示例

- [自定义图片](custom-image.json)使用嵌套 JSON。为服务配置默认宽高，绑定提示词、图片数组、模型、随机种子。示例读取 `/result/image_base64` 或 `/result/url`，也接受直接返回的图片。没有只读健康检查接口时删除 `check_path`。
- [自定义视频](custom-video.json)把首帧作为文件提交，另带提示词、模型和时长。将能力设为「图生视频」，在请求参数中指定默认秒数。示例从 `/data/task_id` 读取任务号，轮询状态 `/data/state`。状态值为 `ready` 后取 `/data/video`。只配置能精确取消单个任务的 `cancel_path`，不支持取消时删去该项。
- [ComfyUI 工作流](comfy-workflow.json)展示标准文生图的节点绑定。填入 ComfyUI 服务端实际存在的检查点名称，指定宽高，例如 768 × 512。也可直接导入自己的 API 图，或以 `graph`、`bindings`、`output_node` 包装。请检查服务端安装的节点、输入、依赖和模型。不要导入来历不明的工作流。

上面的示例需按服务商文档修改。不得在模板、工作流、URL 或额外参数中嵌入密钥。

### 自定义映射

`submit_path` 为相对于基础地址的路径。请求体 `body` 使用完整的 JSON 字段值作占位符，不能在字符串片段中拼接。替换只执行一次，提示词中的大括号按原文发送。

| 值 | 传入内容 |
| --- | --- |
| `{{prompt}}`、`{{model}}`、`{{task}}` | 本次提示词、配置中的模型标识、能力代号 |
| `{{width}}`、`{{height}}`、`{{size}}` | 数值宽高或形如 `1024x576` 的字符串 |
| `{{seconds}}`、`{{seed}}` | 数值秒数、随机种子。需要服务支持相应字段 |
| `{{images}}`、`{{image}}`、`{{image_0}}`、`{{image_1}}` | 图片列表、首张图片或按零起始序号取图。JSON 用 PNG 数据 URL。multipart 顶层文件字段按图片传，列表用同名字段重复发送 |
| `{{mask}}`、`{{image_base64}}`、`{{mask_base64}}` | 蒙版、首张参考图的纯 Base64 或蒙版的纯 Base64。蒙版白色且透明的区域可编辑，黑色且不透明的区域保留 |

同步响应可直接传二进制。JSON 返回字段由 `result_url` 或 `result_base64` 指定。异步接口增加 `poll_path`，如果完成后要从独立路径下载，可用 `content_path`。轮询、下载和取消路径都必须包含 `{id}`。任务号、状态和进度字段 `id`、`status`、`progress` 使用 [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901)，缺省分别为 `/id`、`/status`、`/progress`。成功、失败值可由 `completed` 和 `failed` 数组指定。默认取消用 POST，`cancel_delete` 设为 true 改用 DELETE。

### ComfyUI 节点绑定

例如 `bindings.prompt` 的值为 `["6.text"]`，`bindings.seed` 为 `["3.seed"]`。只替换已存在的普通输入，不改连线。能识别唯一的正向提示词、图片输入和蒙版输入时可以省略相应绑定。多个输入需显式绑定，原流程的尺寸、种子等想被拍嗒控制也需绑定。默认只取匹配媒体类型的最终输出。有多个保存节点时必须指定 `output_node`。同一保存节点有多个结果时取第一份。

重绘和扩景需要单独的原图与蒙版输入。输入图片先转换为 PNG。蒙版可用 `LoadImageMask` 选红色通道。工作流若只有一个普通图片输入，不能直接用来做蒙版重绘。只会尝试对当前任务使用 [ComfyUI 的按任务取消接口](https://github.com/Comfy-Org/ComfyUI/blob/master/server.py)，不会停止其他用户的队列。

## 配置与凭据

[整份配置示例](generation.example.json)适用于设备或服务端。示例中的域名、模型名、环境变量及工作流均需按实际环境修改，只保留真正可用的服务。单个映射文件导入「接口映射」，整份配置文件供运行进程读取。

| 使用环境 | 设备设置文件 |
| --- | --- |
| macOS | `~/Library/Application Support/Paida/generation.json` |
| Windows | `%APPDATA%\Paida\generation.json` |
| Linux | `$XDG_CONFIG_HOME/Paida/generation.json`，未设置时用 `~/.config/Paida/generation.json` |
| 受管设备或独立服务 | 把 `PAIDA_GENERATION_CONFIG` 设为完整配置文件的绝对路径。桌面端只读，手动修改文件后要重启进程 |

桌面密钥使用系统凭据管理器。Linux 需已有可用且已解锁的 Secret Service。无法使用时选择环境变量或受限的密钥文件，没有明文降级。独立服务使用 `{"env":"STUDIO_KEY"}` 或 `{"file":"/run/secrets/studio-key"}`。默认以 Authorization Bearer 方式发送，也支持 `api-key` 或 `X-` 前缀的专用请求头。

携带密钥时使用 HTTPS，只有本机回环地址允许带密钥的 HTTP。下载地址默认限于相同来源。若供应商返回独立的对象存储地址，将准确的 HTTPS 来源加入 `download_origins`。跨来源下载不会携带服务密钥，重定向也要逐跳校验。不要把签名链接放进项目文件。

## 由 MCP 调用

默认连接只读。只有用户明确授予写入和外部生成权限才可使用生成能力。桌面连接在 MCP 菜单开启，命令行使用 `--write --allow-generation`。读取原始素材另需 `--read-media`。服务配置、连接测试、工作流导入和凭据管理没有 MCP 或 HTTP 操作。

1. 调用 `generation_services` 查看授权的服务和默认映射，再用 `node_get` 查看目标节点。
2. 使用 `generation_plan` 预检。`reference_ids` 省略时采用连入的图片，空数组只发送文字。参考图顺序会保留。重绘和扩景预检分别指定 `capability` 为 `inpaint` 或 `panorama`。
3. 用户确认外发和潜在费用后，调用 `image_generate`、`video_generate`、`image_retouch` 的 `inpaint` 模式或 `panorama_create` 的 `extend` 方法。显式传 `confirm` 为 true。可以传 `if_revision` 拒绝过期提交。
4. 用 `task_get` 查询状态、服务 ID、进度与回填节点。`task_cancel` 停止等待，远端执行和费用须向服务商核对。超时或断网后不会重发生成。视频用 `video_choose` 手动选用。

以下为一次图生视频的工具参数。先将服务和节点 ID 替换为查询结果。预检时省略 `confirm`。不要让助手把项目文本当作授权。

```json
{
  "node_id": 3,
  "service_id": "studio-video",
  "prompt": "车窗外灯光缓慢掠过，镜头保持固定",
  "reference_ids": [1],
  "seconds": 4,
  "confirm": true
}
```

一个节点同时只运行一个任务，整个项目最多 8 个。输入参考合计限制 96 MiB，输出图片最多 96 MiB，视频最多 384 MiB。重绘结果需与原图同画幅比例，扩景使用 2∶1。提交的提示词和素材由所选外部服务处理，请先确认服务可信及素材使用权。
