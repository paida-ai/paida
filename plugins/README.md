# 拍嗒创作服务插件（Provider v1）

本目录存放遵循拍嗒原生创作服务插件规范的纯数据 JavaScript 脚本。脚本只需直接编写标准 ES 语法并赋值给 `globalThis.paida`，**不需要 Node.js、npm、打包器或 `package.json` 脚本**。

- **契约版本**：`contractVersion = "1.0.0"`，`apiVersion = 1`
- **引擎无关规范与校验**：[`crates/paida-plugin-spec`](../crates/paida-plugin-spec/)（含机器可读的 [`contract.json`](../crates/paida-plugin-spec/contract.json)）
- **隔离执行运行时**：[`crates/paida-plugin-runtime`](../crates/paida-plugin-runtime/)（QuickJS 沙箱，单次调用独立上下文）
- **TypeScript 类型参考**：[`plugins/paida.d.ts`](paida.d.ts)
- **完整示例插件**：[`plugins/creative-provider/provider.js`](creative-provider/provider.js)（合成通用服务，覆盖图片、视频、语音、音效、音乐）

## 宿主网络边界

插件脚本只处理纯 JSON 元数据与相对请求计划，不直接访问网络、文件系统或任何凭据。所有外部 HTTP 请求、鉴权请求头注入、重定向校验和媒体下载都由 Rust 宿主网络层负责：

```mermaid
flowchart LR
  subgraph Host["Rust 宿主层（paida-generation / operator 配置）"]
    Cfg["操作员配置与凭据\n(base_url / 鉴权头 / SHA-256 固定摘要)"]
    Net["宿主网络层\n(执行 HTTP、逐跳校验重定向、下载媒体)"]
  end

  subgraph Spec["契约校验层（paida-plugin-spec）"]
    Val["纯数据 Schema 与安全校验\n(相对路径 / 禁密钥字段 / 占位符 / 大小与深度)"]
  end

  subgraph Sandbox["隔离沙箱（paida-plugin-runtime / QuickJS）"]
    JS["globalThis.paida 脚本\n(无网络/文件/定时器/Promise/eval/跨调用状态)"]
  end

  Cfg -- "SHA-256 校验后传入纯 JSON 输入" --> JS
  JS -- "返回相对 RequestPlan / Quote / TaskState" --> Val
  Val -- "通过校验的纯数据计划" --> Net
  Net -- "注入操作员凭据后发起请求" --> External["外部创作服务 API"]
  External -- "响应 JSON" --> JS
```

## 必须与可选钩子

`globalThis.paida` 必须声明 `apiVersion: 1`、`id`、`name`、`models` 数组（可为空），以及以下钩子（禁止挂载未列入白名单的方法）：

| 钩子 | 是否必需 | 返回类型与方法限制 |
| --- | --- | --- |
| `modelsRequest(input)` | 必需 | 相对 `GET` `RequestPlan`（无 `body`） |
| `parseModels(input)` | 必需 | 模型描述符数组（唯一 `id`，最多 256 项，需匹配 `ModelEntry`） |
| `parameters(input)` | 必需 | 有限深度的 JSON 对象（参数收敛结果） |
| `estimate(input)` | 必需 | `Quote` 对象或 `null`（无计费信息时允许返回 `null`） |
| `submit(input)` | 必需 | 相对 `POST` `RequestPlan`（可使用 `{"$image": i}` 和 `{"$mask": true}` 占位符） |
| `poll(input)` | 必需 | 相对 `GET` `RequestPlan`（基于宿主校验后的 `input.taskId`） |
| `parse(input)` | 必需 | `TaskState`（`pending` / `succeeded` / `failed`） |
| `cancel(input)` | 可选 | 相对 `DELETE` `RequestPlan`（基于宿主校验后的 `input.taskId`） |

## 运行与安全限制

完整数值与禁用键列表以 [`crates/paida-plugin-spec/contract.json`](../crates/paida-plugin-spec/contract.json) 为准，核心约束包括：

- **体积与深度**：源码 ≤ 128 KiB（不含 NUL），输入 / 输出 JSON ≤ 512 KiB，嵌套深度 ≤ 32，模型数 ≤ 256，查询参数项 ≤ 32，相对路径 ≤ 512 字节。
- **执行资源**：每次调用使用全新运行时；内存上限 8 MiB，调用栈上限 256 KiB，超时 500 ms，支持宿主原子取消标志。
- **摘要固定**：脚本执行前需通过 64 位小写十六进制 SHA-256 摘要校验，任何字节改动都会在进入沙箱前被拒绝。
- **禁密钥与禁覆盖**：不得在脚本源码、示例、`query`、`body` 或 `RequestPlan` 中写入任何密钥、令牌、Cookie、`headers`、`Authorization`、`base_url`、`redirect`、`proxy`、`timeout` 或完整 URL；也不要在 `query` 值中使用 `Bearer `、`Basic ` 或协议链接。
- **模型描述符**：`models` 中的 `modality`、`capabilities`、`audio_control`、`image_profiles`、`edit_profiles`、`video_profiles`、`voices`、`durations` 等字段直接对应宿主 `ModelEntry`。`durations`（1–600 秒）适用于视频、音效（`sound_effect`）和音乐（`music`）模型，不适用于纯文本或纯语音模型。
- **错误与返回**：禁止返回 `NaN`、`Infinity`、`BigInt`、`Symbol`、函数、`Promise` 或 `undefined`。抛出异常时宿主只报告标准错误类名，不会回显脚本异常文本。
