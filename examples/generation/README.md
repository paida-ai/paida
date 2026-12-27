# 在拍嗒中接入外部生成与对话服务

拍嗒所有对话、图像、视频与独立音频能力都通过外部 HTTP 服务完成。拍嗒不会下载模型权重，也不会启动本地推理进程。部署在同一台电脑上的独立服务同样通过 HTTP 访问。

**12.8 当前预览**　点击生成后，拍嗒会自动检查本次输入，通过后直接提交。服务没有提供报价时也会发单。实际费用由服务商结算。只想检查输入时，请先打开[生成参数与费用](#直接生成与接口调用)。

## 示例文件一览

本目录保留原有示例并新增面向当前多模型与插件流程的 `studio12.example.json`。所有示例中的域名、模型编号和环境变量名都是占位数据。实际使用时请全部替换为受信任服务商或自建服务的真实值。

| 文件 | 用途 | 适用方式 |
| --- | --- | --- |
| [studio12.example.json](studio12.example.json) | 完整 `version: 1` 配置示例，包含三条对话协议、图像与视频联动参数、语音合成、自定义 HTTP、Tela 与 ComfyUI | 设备配置文件或 `PAIDA_GENERATION_CONFIG` |
| [generation.example.json](generation.example.json) | 旧版 `version: 1` 完整示例，覆盖基础六项画面能力 | 设备配置文件或 `PAIDA_GENERATION_CONFIG`，保留兼容 |
| [custom-image.json](custom-image.json) | 嵌套 JSON 自定义图片映射 | 在「自定义 HTTP」下点击「导入映射文件」 |
| [custom-video.json](custom-video.json) | 表单上传与轮询取回的自定义图生视频映射 | 在「自定义 HTTP」下点击「导入映射文件」 |
| [comfy-models.example.json](comfy-models.example.json) | 可编辑的单模型草稿，含执行图、镜头规格和固定采样参数 | 媒体模型 → ComfyUI → 导入模型包 |
| [comfy-workflow.json](comfy-workflow.json) | 标准文生图 ComfyUI API 格式工作流 | 在「ComfyUI 工作流」下点击「导入 API 工作流」 |
| [provider.js](../../plugins/creative-provider/provider.js) | 原生 `v1` 受限 JS 插件示例，覆盖图片、视频、语音、音效与音乐 | 在「模型设置」界面点击「导入 JS 插件…」安装 |

`studio12.example.json` 没有内嵌 `provider.js` 脚本源码。接入音乐与音效时请按后文步骤通过界面导入该脚本文件。插件契约详见[插件说明](../../plugins/README.md)、[类型定义](../../plugins/paida.d.ts)与[契约文件](../../crates/paida-plugin-spec/contract.json)。

## 能力与驱动支持矩阵

拍嗒当前定义了五种驱动枚举（`openai`、`custom`、`comfyui`、`tela`、`plugin`）和十二项能力枚举。各驱动的真实支持范围如下表所示。

| 能力 | `openai` | `custom` | `comfyui` | `tela` | `plugin` |
| --- | --- | --- | --- | --- | --- |
| `chat` 文本对话 | 支持（见下方三条协议） | 不支持 | 不支持 | 不支持 | 不支持 |
| `speech` 语音合成 | 支持 | 不支持 | 不支持 | 不支持 | 支持 |
| `music` 音乐生成 | 不支持 | 不支持 | 不支持 | 不支持 | 支持 |
| `sound_effect` 音效生成 | 不支持 | 不支持 | 不支持 | 不支持 | 支持 |
| `image` 文生图 | 支持 | 支持 | 支持 | 支持 | 支持 |
| `edit` 参考图编辑 | 支持 | 支持（需绑定参考图） | 支持（需绑定参考图） | 支持 | 支持 |
| `inpaint` 局部重绘 | 支持 | 支持（需绑定参考图与蒙版） | 支持（需绑定参考图与蒙版） | 支持 | 支持 |
| `panorama` 全景扩展 | 支持 | 支持（需绑定参考图与蒙版） | 支持（需绑定参考图与蒙版） | 支持 | 支持 |
| `video` 文生视频 | 支持 | 支持 | 支持 | 支持 | 支持 |
| `image_to_video` 图生视频 | 支持 | 支持（需绑定首帧） | 支持（需绑定首帧） | 支持 | 支持 |
| `first_last_frame` 首尾帧视频 | 支持 | 支持（见下方占位符限制） | 支持（见下方工作流限制） | 支持 | 支持 |
| `reference_to_video` 全能参考 | 支持 | 支持（需绑定 `{{images}}` 或逐图占位符） | 按工作流选择图片、视频或音频 | 支持 | 支持 |

配置时有四项关键边界需要提前核对。

- `Driver` 枚举里没有单独的 `anthropic` 选项。使用 Anthropic Messages 协议时驱动字段仍填写 `"openai"`，再把模型 `text_model.protocol` 设为 `"anthropic_messages"`。
- 同一服务同时声明对话、独立音频与画面能力时，必须在 `models` 数组中逐个模型声明类型和能力。校验器拒绝没有 `models` 明细的混合服务。
- 音乐生成（`music`）和音效生成（`sound_effect`）目前只能通过 `plugin` 驱动接入。
- 模型目录导入和界面选择均遵循显式声明。拍嗒不会根据模型名称正则猜测生图、编辑、音频或工具能力。

## 配置文件位置、凭据与安全边界

整份配置文件由桌面端或独立服务进程读取，绝不会写入项目 JSON、日志、导出历史或 MCP 工具返回值。

| 运行环境 | 默认路径或环境变量 |
| --- | --- |
| macOS | `~/Library/Application Support/Paida/generation.json` |
| Windows | `%APPDATA%\Paida\generation.json` |
| Linux | `$XDG_CONFIG_HOME/Paida/generation.json`，未设置时使用 `~/.config/Paida/generation.json` |
| 受管设备或独立服务 | 将 `PAIDA_GENERATION_CONFIG` 设为配置文件绝对路径，桌面端进入只读模式，修改文件后需重启进程 |

异步任务回执默认写入同一配置目录下的 `receipts.json`，也可用 `PAIDA_RECEIPTS_PATH` 指定绝对路径。在 Unix 系统上该文件以 `0600` 权限原子写入，仅记录外部任务号、服务编号、模型编号、账户摘要、幂等键与状态，不记录地址、提示词或密钥。

凭据引用支持三种形式。桌面界面录入的密钥通过系统凭据管理器保存（`{"keychain": "..."}`）。Linux 环境需要已解锁的 Secret Service，不可用时请改用环境变量或文件。环境变量引用格式为 `{"env": "PAIDA_DEMO_MEDIA_KEY"}`，密钥文件引用格式为 `{"file": "/run/secrets/demo-key"}` 且必须是绝对路径。

鉴权请求头仅允许 `Authorization`、`api-key` 或 `X-` 前缀。请求头设为 `Authorization` 时，宿主会自动加上 `Bearer ` 前缀。设为 `api-key` 或 `X-` 前缀时，密钥按原文放入请求头。对话传输层在请求头留空时对 `anthropic_messages` 缺省使用 `x-api-key`，对另外两条对话协议缺省使用 `Authorization`。

携带凭据时必须使用 HTTPS。仅 `localhost`、`127.0.0.1` 与 `[::1]` 三个本机回环主机允许携带凭据使用 HTTP。示例里全部使用保留的 `.invalid` 域名与环境变量占位名，接入真实服务前务必替换。基础地址只能包含协议、主机、端口和路径前缀，不能包含查询参数、片段或内嵌账号密钥。

所有传输客户端都会禁用代理，并且不会自动重试已发出的生成 POST 请求。结果下载默认限定在与基础地址相同的来源。供应商返回独立对象存储地址时，需将确切的 HTTPS 来源（不含路径）加入 `download_origins`。跨来源下载不会携带服务密钥，常规驱动逐跳校验重定向且最多五跳，`plugin` 驱动全面拒绝重定向。

## 在桌面端添加文本或媒体模型

从整窗设置的「模型与连接」选择「文本模型」或「媒体模型」。部署人员通过 `PAIDA_GENERATION_CONFIG` 挂载的配置只供查看。设备配置下，由用户选择供应商，核对基础地址、鉴权和协议。供应商字段失焦后自动保存。模型弹窗里的草稿需要点「保存」才会生效。

**文本模型**　先选对话协议。可以点「拉取目录」勾选外部模型，也可点「添加模型」手动输入模型 ID 和可选的显示名称。在「编辑模型配置」中可以直接修改已有模型的 ID。点「保存」原位更新，默认模型选择随之更新。手动设置的显示名称保留，未单独命名的条目沿用新 ID。同一供应商的 ID 不得重复。部署配置仍为只读。「智能配置」根据地址、协议和模型 ID 给出推荐。手工改过的字段保留，其余字段仍能接收目录更新。关闭开关会保留当前值。「重置表单」保留模型 ID 并重新匹配推荐。缺少推荐时请按供应商说明填写，不会自动试调用服务。

| 弹窗中的参数 | 影响 |
| --- | --- |
| 上下文窗口、最大输出 Token | 都是可选正整数，最大输出不能大于窗口。导演助手估算输入开销并为本次输出留出空间，必要时移除请求中的整轮旧对话。本地历史保留。单轮默认输出上限为 4,096，使用自定义上限时最多为 16,384。 |
| 输入类型 | 文本固定勾选。可以声明图片、视频、PDF。导演助手当前能发送文字和明确授权的图片或视频封面，不发送原始视频、PDF 或音频。 |
| 模型能力 | 可声明结构化输出、原生联网搜索、对话中系统消息及工具调用。前三项是供选型与调用方读取的模型能力。工具提案还需开启「修改建议」。画布修改要点「应用提案」，媒体任务要点「生成」。 |
| 推理等级 | 从低到高添加，点名称修改，回车确认，点叉删除。最多 12 档，每档 1 到 32 个字符，不区分大小写判重。 |
| 推理参数映射 | 本地受限 CEL 表达式，用 `reasoningLevel` 取得当前等级，返回只含推理参数的对象。保存时会逐个等级校验。接口地址、认证、提示词、模型、工具和流式选项不可覆盖。 |

在文本节点或导演助手点模型名，打开「思考强度」选择档位。模型未声明推理等级时隐藏该入口。节点把档位和模型一起交给助手。点已勾选的档位，或在「对话偏好」选「默认」，恢复为省略推理参数。指定等级并留空映射时，Chat Completions 使用 `reasoning_effort`，Responses 使用 `reasoning.effort`，Messages 使用 `output_config.effort`。只应声明供应商支持的值。自定义映射可写成 `{"reasoning_effort": reasoningLevel}`，也可以用条件表达式转换枚举。映射限制为 4,096 字节，不支持任意函数、循环或外部变量。拉取目录不会安装外部表达式。

**媒体模型**　「接入方式」支持 OpenAI 媒体兼容、自定义 HTTP、ComfyUI 工作流、Tela 与受限 JS 插件。按该服务提供的能力添加图片、视频或独立音频模型，在弹窗内展开高级规格并保存。导入插件前需核对权限和摘要。点单个文本模型的「测试连接」会发起最小对话，可能产生费用。媒体连接测试只核对连通性和目录，不生成素材。

## 三条对话协议接入说明

三条对话协议共用 `driver: "openai"`，由每个模型的 `text_model.protocol` 区分。路径拼接会自动保留自定义前缀并防止重复追加 `/v1`。

| 协议值 | 界面简称 | 对话端点 | 模型发现端点 | 特有请求头或默认值 |
| --- | --- | --- | --- | --- |
| `chat_completions` | `Chat` | `POST {root}/chat/completions` | `GET {root}/models` | 无前缀时 `{root}` 取 `/v1` |
| `responses` | `Responses` | `POST {root}/responses` | `GET {root}/models` | 无前缀时 `{root}` 取 `/v1` |
| `anthropic_messages` | `Messages` | `POST {root}/v1/messages` | `GET {root}/v1/models?limit=1000` | 自动附带 `anthropic-version: 2023-06-01`，已有 `/v1` 会先去重再拼接 |

所有对话请求都会设置 `stream: true`，客户端同时兼容 SSE 流式响应与普通 JSON 响应。对话请求体上限为 32 MiB，图片只支持内嵌 PNG 或 JPEG 字节数据，单张上限 10 MiB，单请求合计上限 20 MiB，不接受外部图片 URL。工具调用在传输层仅作为数据提案返回，宿主永远不会在传输层自动执行工具。

`temperature` 在 `anthropic_messages` 协议下限定为 `0` 到 `1`，在另外两条协议下限定为 `0` 到 `2`。`anthropic_messages` 的首条消息必须来自用户角色，未指定 `max_output_tokens` 时发送 `max_tokens: 4096`，且会把工具结果归并到 `user` 角色消息以保持交替顺序。

下面展示 `chat_completions` 的发送体结构供对接网关核对。

```json
{
  "model": "demo-chat-v1",
  "stream": true,
  "stream_options": {
    "include_usage": true
  },
  "messages": [
    {
      "role": "system",
      "content": "你是分镜助手"
    },
    {
      "role": "user",
      "content": "给出三个雨夜镜头建议"
    }
  ],
  "max_tokens": 4096
}
```

下面展示 `responses` 的发送体结构。系统指令写入 `instructions`，消息文本使用 `input_text`，工具结果使用 `function_call_output`。

```json
{
  "model": "demo-responses-v1",
  "stream": true,
  "instructions": "你是分镜助手",
  "input": [
    {
      "role": "user",
      "content": [
        {
          "type": "input_text",
          "text": "给出三个雨夜镜头建议"
        }
      ]
    }
  ],
  "max_output_tokens": 8192
}
```

下面展示 `anthropic_messages` 的发送体结构。工具参数键名为 `input_schema`，图像使用 Base64 `source` 对象。

```json
{
  "model": "demo-messages-v1",
  "stream": true,
  "max_tokens": 4096,
  "system": "你是分镜助手",
  "messages": [
    {
      "role": "user",
      "content": [
        {
          "type": "text",
          "text": "给出三个雨夜镜头建议"
        }
      ]
    }
  ]
}
```

在导演助手中，先选择模型，按需在「对话偏好」调整附图和修改建议，点发送即可调用服务。续聊会带上同一会话的历史文字、引用摘要和已处理提案的相关信息。要隔离历史时，请新建会话。只想改文案时，可在文本节点打开「写作选项」选择参考，再点生成箭头。完整结果写回当前节点，可以撤销。

## 图像、视频路线与模型目录可选参数

旧版服务的 `seconds` 指定省略时长时的默认值。如果默认值为 4，用户仍能单次请求 5 秒。只有模型级 `durations` 或 `video_profiles` 明确限制时长时，才按这些选项检查。无论是否列出时长，提交的秒数都须在 1 至 600 之间。

在 `openai` 驱动下，图片与视频路由均按操作类型固定选择。

- 文生图使用 JSON 发送至 `POST /v1/images/generations`，固定携带 `n: 1`，可选携带 `size`、`aspect_ratio`、`resolution` 与 `seed`。
- 图片编辑、局部重绘与全景扩展使用 multipart 表单发送至 `POST /v1/images/edits`。单张参考图字段名为 `image`，多张参考图重复使用 `image[]`，重绘与全景附带 `mask`。蒙版请求在 `openai` 驱动下不发送 `seed`。
- 视频类请求使用 multipart 表单发送至 `POST /v1/videos`。`image_to_video` 的首帧字段名为 `input_reference`。`first_last_frame` 第一张使用 `input_reference`，第二张或额外尾帧使用 `last_frame`。`reference_to_video` 重复使用 `reference_images[]`。
- 兼容视频若声明 `image_to_video` 且未同时声明 `first_last_frame` 或 `reference_to_video`，默认参考上限为 `1`，校验器会拒绝把 `max_references` 设为大于 `1` 的值。
- `generate_audio` 开关仅在视频模型显式声明 `audio_control: "toggle"` 时写入请求体。
- `options` 扩展参数对象仅在 `openai` 与 `tela` 驱动的图像和视频请求中合并，不会进入 `custom`、`comfyui`、`plugin` 或独立语音请求。扩展参数禁止覆盖 `prompt`、`model`、`image`、`mask`、`inpaint_mask`、`image[]`、`ref`、`input_reference`、`refs`、`n`、`api_key`、`token`、`authorization`、`password`、`stream`、`generate_audio`、`last_frame`。
- 当 `options` 中设置了 `frames` 时，不能同时指定 `seconds`。视频任务返回任务号后轮询 `GET /v1/videos/{id}`，完成后若响应缺少媒体链接或 Base64，则继续请求 `GET /v1/videos/{id}/content`。`openai` 与 `tela` 驱动在停止等待时不会发送远端取消请求，请自行在供应商后台核对。

下面是一份符合 `parse_media_directory` 保守解析规则的目录响应示例。`durationResolutionMap` 会展开成绑定的 `video_profiles`，避免生成供应商不支持的时长与分辨率组合。缺少明确能力声明的条目不会被自动勾选导入。

```json
{
  "data": [
    {
      "id": "demo-video-v1",
      "label": "示例视频模型",
      "type": "video",
      "modelInfo": {
        "mode": ["text", "singleImage", "startEndRequired", ["imageReference:4", "videoReference:2"]],
        "audio": "optional",
        "durationResolutionMap": [
          { "duration": [5], "resolution": ["720p"], "ratio": ["16:9", "9:16", "1:1"] },
          { "duration": [5], "resolution": ["1080p"], "ratio": ["16:9", "9:16"] },
          { "duration": [10], "resolution": ["720p"], "ratio": ["16:9"] }
        ]
      }
    },
    {
      "id": "demo-image-v1",
      "type": "image",
      "modelInfo": {
        "capabilities": ["image", "edit", "inpaint"],
        "imageRatios": ["1:1", "16:9", "9:16"],
        "imageSizes": ["1K", "2K"],
        "max_input_images": 4
      }
    },
    {
      "id": "demo-speech-v1",
      "type": "audio",
      "modelInfo": {
        "capabilities": ["speech"],
        "voices": [
          { "title": "柔和旁白", "voice": "neutral_warm" },
          { "title": "沉稳播音", "voice": "calm_studio" }
        ]
      }
    }
  ]
}
```

手动配置 `studio12.example.json` 时，还可在图片模型上填写 `image_profiles` 与 `edit_profiles` 来绑定具体像素尺寸和 `max_inputs`，在视频模型上填写 `video_profiles` 与 `max_input_videos`。重新拉取目录时，手动条目会保留原有覆盖值，未出现在本次目录中的同模态模型仅会被标记 `unlisted: true`。

## 独立语音合成接入说明

当前代码里 `driver: "openai"` 原生支持 `speech` 能力，`music` 与 `sound_effect` 需要通过 `plugin` 驱动接入。`custom`、`comfyui` 和 `tela` 都不支持任何独立音频能力。

`openai` 驱动调用 `POST audio/speech`。该相对路径没有自带 `/v1/` 前缀。基础地址以 `/v1` 结尾时实际请求 `{base}/v1/audio/speech`，不带 `/v1` 时实际请求 `{base}/audio/speech`。请求体固定包含以下三个字段，不接受 `seconds`，也不会合并 `Profile.options`。

```json
{
  "model": "demo-speech-v1",
  "input": "请朗读这段旁白。",
  "voice": "neutral_warm"
}
```

未传入 `voice` 时，宿主默认选用模型 `voices` 列表的第一项，列表为空时使用 `alloy`。模型声明了非空 `voices` 列表时，传入的音色必须位于该列表内。响应必须是二进制音频数据，大小上限为 64 MiB，返回 JSON 会被判定为异常。音色编号需为 1 到 128 字节，不能包含控制字符、`..` 或 `://`。

在音频节点选模型和用途，按需调整音色或时长，填写台词或声音描述。点「生成音频」直接提交。发起服务调用时只发送提示词和参数，不上传已有音频。接口调用方可先用本地 `audio_plan` 查看限制和可用报价。

## 通过界面安装 `provider.js` 以接入音乐与音效

要接入 `music` 与 `sound_effect`，请把符合规范的受限 JS 脚本（例如 [plugins/creative-provider/provider.js](../../plugins/creative-provider/provider.js)）通过现有界面安装，无需在 `studio12.example.json` 中手动转义内嵌整段脚本。

1. 打开「模型设置」，点击右上「添加供应商」。
2. 在弹窗顶部点击「导入 JS 插件…」，选择本地 UTF-8 编码的 `.js` 文件（体积不超过 128 KiB）。导入步骤只在内存和 QuickJS 沙箱中离线解析，不会发起网络请求，也不会读取密钥。
3. 面板会出现「待确认导入」预览卡片，展示插件名称、短格式 `SHA-256` 指纹、声明的模型数量、三条「权限边界」以及网络策略说明。核对无误后点击「确认导入」，放弃则点击「取消预览」。
4. 回到表单后填写 `Base URL`，按服务要求选择「API Key」鉴权方式与请求头，最后点击右上「保存」。
5. 后续升级脚本时，在该供应商的「受限 JS 插件 · 沙箱与权限」区域点击「重新导入更新…」，核对「待应用更新」中的新摘要并点击「应用更新」。更新流程会保留原服务 ID、地址、凭据引用以及手动模型覆盖。若改动了 `Base URL`，保存前需要重新指定凭据。
6. 若服务支持动态模型目录，可在保存前后显式点击「刷新插件模型」触发一次元数据 GET 请求。

插件脚本运行在单次隔离的 QuickJS 沙箱内，内存上限 8 MiB，调用栈上限 256 KiB，单次超时 500 ms，输入与输出 JSON 各限 512 KiB，嵌套深度上限 32，模型数上限 256，查询参数上限 32 项，相对路径上限 512 字节。脚本必须向 `globalThis.paida` 声明 `apiVersion: 1`、`id`、`name`、`models` 与七个必需钩子（`modelsRequest`、`parseModels`、`parameters`、`estimate`、`submit`、`poll`、`parse`），可选提供 `cancel`。

执行前宿主会校验 64 位小写十六进制 SHA-256 摘要，任何字节改动都会在进入沙箱前被拒绝。所有 HTTP 请求与下载由宿主完成，并校验路径没有越出 `base_url` 前缀后才附带凭据。插件请求只发送 JSON（音频 POST 请求体上限 64 KiB，图像与视频上限 140 MiB），图像和蒙版通过 `{"$image": 0}` 与 `{"$mask": true}` 占位符绑定。插件侧 `estimate` 钩子返回 `null` 表示报价未知，与金额为 `0` 的免费报价严格区分。

还需留意一处当前实现细节。`plugin.rs` 在解析插件 `models` 构造 `ModelEntry` 时，会校验音频模型的 `durations` 处于 1 到 600 秒之间，然后从 `ModelEntry.durations` 中剔除该字段。实际提交前的时长校验由 `validate_audio_request` 调用插件的 `parameters` 钩子完成。因此编写自定义音频插件时，务必同时在 `parameters` 返回值中列出合法的 `durations` 数组。

`plugin` 驱动同样不会合并 `Profile.options`。如果需要在受管文件中静态部署插件，请填写 `"driver": "plugin"` 与 `"plugin": { "source": "<完整源码>", "sha256": "<64位小写SHA-256>" }`，并且保证 `source` 与 `sha256` 完全一致。

## 自定义 HTTP、ComfyUI 与 Tela

下面概括三种非兼容网关的接入要点，原有三份单文件示例保持不变。

### 自定义 HTTP 映射

[custom-image.json](custom-image.json) 使用 JSON 嵌套请求体，读取 `/result/image_base64` 或 `/result/url`（Base64 优先），也可直接接受二进制媒体。没有健康检查接口时删除 `check_path`。[custom-video.json](custom-video.json) 使用 `encoding: "multipart"` 上传首帧并轮询 `/api/jobs/{id}`，取消时默认发送 POST。`studio12.example.json` 中的 `custom-video` 进一步展示了通过 `content_path` 独立下载二进制结果以及设置 `cancel_delete: true` 使用 DELETE 取消任务。

请求体 `body` 必须是包含 `{{prompt}}` 的 JSON 对象，占位符必须作为完整字符串叶节点出现，替换只执行一次。可用占位符包括 `{{prompt}}`、`{{model}}`、`{{task}}`、`{{width}}`、`{{height}}`、`{{size}}`、`{{aspect_ratio}}`、`{{resolution}}`、`{{generate_audio}}`、`{{last_frame}}`、`{{seconds}}`、`{{seed}}`、`{{images}}`、`{{image}}`、`{{image_0}}`、`{{image_1}}`、`{{mask}}`、`{{image_base64}}`、`{{mask_base64}}`。在 `multipart` 模式下，顶层的 `{{image}}`、`{{images}}`、`{{mask}}` 和 `{{image_N}}` 作为 PNG 文件字段上传，其余占位符（含 `{{last_frame}}`）作为文本字段发送。`first_last_frame` 请求若把尾帧放在 `RequestExtras.last_frame` 中，在 JSON 模式下会写入数据 URL，在 `multipart` 模式下建议直接把两张图片作为参考图传入并绑定 `{{image_0}}` 与 `{{image_1}}`。

若请求体绑定了 `{{aspect_ratio}}`、`{{resolution}}` 或 `{{seed}}`，运行时必须显式提供对应参数。`poll_path`、`content_path`、`cancel_path` 都必须包含 `{id}`，后两项依赖 `poll_path`。`id`、`status`、`progress`、`result_url`、`result_base64` 均使用以 `/` 开头的 JSON Pointer。自定义映射同样不会合并 `Profile.options`。

### ComfyUI 工作流

[模型工作流与输入角色](comfy-models.md)介绍如何把固定的镜头请求交给不同服务。进入 ComfyUI 连接，点「添加模型」，在模型内管理工作流和参数。可导入 API 图或受支持的 SelfLift H3 编辑画布。无法可靠还原的画布保留为草稿，可另配 API 图。模型包内的每个模型各自携带 `workflows`。

[comfy-workflow.json](comfy-workflow.json) 保留旧版共享绑定的文生图示例。执行图最多 2500 个节点。拍嗒向 `/upload/image` 分别上传已核对的素材，提交一次 `/prompt`，通过 `/history/{id}` 查询并从 `/view` 取回指定节点的结果。多输出时显式指定 `output_node`。使用首尾帧时请核对实际锚点，视频素材的原声不会自动上传。

### Tela 图像与视频

Tela 驱动面向外部运行的 `tela serve` 服务，本机示例地址为 `http://127.0.0.1:8765`。图片与视频均使用 JSON 请求，模型 ID 可留空，非视频请求固定携带 `response_format: "b64_json"`。单张编辑图使用 `image`，蒙版使用 `mask`，蒙版请求可携带 `seed`。双图首尾帧分别使用 `first_frame`、`last_frame`，多图全能参考使用 `refs`。当前内置连接只传一张图时使用 `input_reference`，服务可能把它当作普通参考。需要明确指定首帧时，请核对所选模型和接口映射。该驱动只支持画面能力，不支持对话、独立音频及远端取消。

## 直接生成与接口调用

- **普通画布与短剧画布**　点图片或视频节点的生成箭头即可提交。要调整来源、模型或镜头参数，打开画幅参数中的「生成参数与费用」。点「参数与全文」核对实际发送内容。查看估价不发单，点「开始生成」才会提交。
- **独立生成页**　选好模型、规格和素材，填写提示词，点生成即可提交。
- **导演助手**　对话与媒体任务可能分别计费。在生成提案上可以直接点「生成」，也可先点「参数」调整提示词、模型和规格。点「刷新估价」只更新预检结果。画布修改仍须批准，预览或应用草稿不会自动提交生成。

MCP 默认处于只读模式。命令行开启生成权限需传入 `--write --allow-generation`，读取原始素材另需 `--read-media`，导演对话需要 `--allow-director` 且必须同时具备 `--write` 与 `--allow-generation`。服务配置、连接测试、工作流导入、插件导入和凭据管理均不提供 MCP 或 HTTP 工具。

已授权的 MCP 与 HTTP 客户端可省略 `confirm`，直接调用提交工具。兼容 `confirm: true`，显式传入 `confirm: false` 会阻止本次外发。当前版本的 `generation_services` 和 `audio_plan` 返回 `confirmation_required: false`。请先核对已部署的版本。

| 场景 | 查询或预检工具 | 提交工具 | 服务参数字段名 |
| --- | --- | --- | --- |
| 图像与编辑 | `generation_plan` | `image_generate`、`image_retouch` 的 `inpaint`、`panorama_create` 的 `extend` | `service_id` |
| 视频（文生视频、图生视频、首尾帧、全能参考） | `generation_plan` | `video_generate` | `service_id` |
| 独立音频 | `audio_plan` | `audio_generate` | `service` |
| 文本节点与导演对话 | `generation_services` 查看模型能力 | `text_generate`、`director_send` | `service`、`model` 和可选的 `reasoning_level` |
| 导演生成提案 | `director_generation_plan` | `director_generation_submit` | 预检可传 `service_id` 和 `model`，提交需使用预检返回的 `plan_id` |

文本节点和导演提案也要求 `--allow-director`。对话或文本节点要发送图片或视频封面，须有 `--read-media` 并显式传 `include_images: true`。导演生成提案含图片、封面、视频或音频时，预检与提交都需要 `--read-media`。默认允许提交无报价的生成提案，可传 `accept_unknown_cost: false` 拒绝此类任务。

注意音频工具使用的服务字段名是 `service`，图像与视频工具使用 `service_id`。调用前可先用 `generation_services` 查看授权服务和默认映射。下例假设图片 1 已直连视频 3。先用 `generation_plan` 检查下列参数。调用 `video_generate` 时沿用相同参数。若预检返回 `input_fingerprint`，提交时必须用 `if_input_fingerprint` 原样回传。还可传入 `if_revision` 拒绝版本已变化的请求。

```json
{
  "node_id": 3,
  "service_id": "openai-video",
  "prompt": "车窗外灯光缓慢掠过，镜头保持固定",
  "reference_ids": [1],
  "seconds": 5,
  "aspect_ratio": "16:9",
  "resolution": "1080p",
  "generate_audio": true
}
```

任务查询与恢复使用 `task_get`、`task_list`、`task_reconcile`、`task_dismiss` 与 `task_cancel`。`task_reconcile` 仅发送只读 GET 恢复查询。`task_cancel` 只请求停止等待，远端执行与计费仍需向供应商核对。视频候选使用 `video_choose` 手动切换。

一般节点同时运行一个任务。单个视频节点最多并发四份生成任务，相同参数的在途任务会阻止重复提交。任务队列上限为八项。输入参考合计限制 96 MiB，输出图片上限 96 MiB，输出视频上限 384 MiB，独立音频输出上限 64 MiB。重绘结果需要与原图同画幅比例，全景扩展需要 2∶1 比例且宽度在 256 到 8192 像素之间。

## 离线校验命令

修改配置示例或插件契约后，可在仓库根目录执行以下离线测试，全程无需网络或真实凭据。

```bash
cargo test --manifest-path crates/Cargo.toml -p paida-generation --test example_catalog
```
