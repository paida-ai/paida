# OpenCode Core Turn Reducer Provenance

This module contains a slimmed, synchronous, pure-ECMAScript extraction and
adaptation of the OpenCode Core session runner state reducer for Paida's
director turn engine.

- Upstream repository: `opencode` (`packages/core/src/session/runner/`)
- Upstream revision: `9ecb40804f905bc62c8febb10c733ba8c504e871`
- License: MIT (see [`UPSTREAM_LICENSE.MIT`](./UPSTREAM_LICENSE.MIT))
- Embedded artifact: [`reducer.js`](./reducer.js), compiled into `paida-runtime`
  (re-exported via `paida_core::director_step`) via `include_str!` and
  executed in-process by pinned `rquickjs = "=0.15.0"`.

## Extracted Upstream Files and Function Mapping

| Upstream file | Upstream symbol | Adapted symbol in `reducer.js` | Notes |
| --- | --- | --- | --- |
| `live-text.ts` | `live`, `set`, `append`, `clear`, `overlay` | `createLiveText()` (`set`, `append`, `clear`, `overlay`) | Scoped per turn instance instead of module global `Map`, so `interrupt()` clears all state cleanly. Types stripped. `overlay` is used by `readMessage()` to project running assistant text. |
| `publish-stream-event.ts` | `beginsOutput` | `beginsOutput` | Retains `text-start`, `tool-input-start`, `tool-input-error`, `tool-call`. Reasoning events are intentionally cut. |
| `publish-stream-event.ts` | `INPUT_FAILURES`, `inputFailure` | `INPUT_FAILURES`, `inputFailure` | Keeps failure classification (`malformed`, `length`, `incomplete`) and character-length reporting while omitting raw argument excerpts from error messages. |
| `publish-stream-event.ts` | `createStreamEventPublisher` | `createStreamEventPublisher` | Types and `Effect`/`Bus`/`Fiber`/`Snapshot` stripped; synchronous state machine preserving `tools` `Map`, `orderedCallIds`, `stepStarted`, `providerFailed`, `outputStarted`, `hasText`, `stepFailure`, `stepSettlement`, `firstTokenPublished`. |
| `publish-stream-event.ts` | `fragments`, `contentFragments`, `text`, `toolInput` | `fragments`, `contentFragments`, `text`, `toolInput` | Synchronous fragment lifecycle (`start`, `append`, `end`, `flush`, `publishPending`, `has`) with `single` guard on text and duplicate/order invariants. Timer batching removed. |
| `publish-stream-event.ts` | `startAssistant`, `firstToken`, `startToolInput`, `endToolInput`, `failMalformedToolInput`, `failToolInput`, `flush`, `failTool`, `failTools`, `failIncompleteTools`, `failAssistant`, `failUnsettledTools`, `publish`, `record` | Same names inside `createStreamEventPublisher` | Enforces duplicate tool call rejection, name consistency, single terminal finish, `hasVisibleOutput`, `needsContinuation`, and ordered tool-call tracking. |
| `step.ts` | `TOOLS_INTERRUPTED`, `STEP_INTERRUPTED`, `RESULT_MISSING` | Same constants | Same failure descriptor tags and messages (plus Paida `STEP_FAILED` for `finish("error")`). |
| `step.ts` | `Outcome` (`Completed`, `OutputLimit`, `EmptyResponse`) and terminal finish classification | `classifyFinishOutcome` | Maps host finish reasons `"stop"`, `"tool_calls"`, `"length"`, `"error"` onto immutable outcome records. |

## Intentional Cuts and Paida Security Adaptations

Removed from upstream:
- `Effect`, `Stream`, `Fiber`, `Deferred`, `Clock`, `Context`, `Bus`, `Snapshot`,
  `ToolOutput` truncation service, OpenTelemetry spans, and usage/cost accounting.
- Timer-based delta batching (`deltaBatchInterval = 100`).
- Retry scheduling (`Retry`, `RecoverFull`, `Compacted`, `TrimMedia`,
  `RequireSignature`) and all automatic side effects.
- Reasoning streams (`reasoning-start`, `reasoning-delta`, `reasoning-end`) so
  hidden reasoning is neither retained nor emitted.
- Tool execution fibers, provider-hosted `tool-result`, `LiveToolMetadata`
  progress updates, `endsTurnTool`, `lastStep`, `subagent`, Code Mode handoff,
  daemon takeover, permission/question interaction flows, and `llm.ts` transport.
- Raw argument excerpts in `inputFailure` so malformed payloads are not echoed
  back through error strings.

Added for Paida:
- Strict JS-side validation gate (`validateToolCall`) matching
  [`schema.rs`](./schema.rs) for `draft_nodes`, `revise_prompt`, `stage_apply`
  and `propose_generation`. The local [generation gate](./generation.js) and
  [Rust validator](./schema/generation.rs) only accept proposal content. The
  project host owns reference authorization, cost review and confirmation.
  The gates check
  UTF-8 byte limits, exact key allowlists, explicit prototype-key rejection,
  safe integer node IDs (`1..=9007199254740991`), unique `inputs`, `AssetRole`
  compatibility with `Kind`, and bounded proposal/input/call counts.
- `finish("stop")`, `finish("error")`, and `finish("length")` settle unsettled
  calls as unusable so stopped, errored, or truncated turns never emit tool calls
  and never trigger continuation; `finish("tool_calls")` requires at least one
  valid tool call.
- `interrupt()` clears `LiveText`, fragments, assistant text, and tool maps,
  leaving the turn permanently terminal.
- Double terminal transitions and post-terminal mutations are rejected.
- No global `eval` / `Function` usage after initialization and no filesystem,
  command, network, credential, or host-path access.
