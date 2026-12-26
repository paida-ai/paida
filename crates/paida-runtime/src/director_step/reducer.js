(() => {
  "use strict";

  // Adapted from OpenCode Core packages/core/src/session/runner/
  // (live-text.ts, publish-stream-event.ts, step.ts) at revision
  // 9ecb40804f905bc62c8febb10c733ba8c504e871 (MIT License; see UPSTREAM_LICENSE.MIT).
  // Pure synchronous ES2020 only: no Effect, timers, reasoning, I/O, or eval.

  const MAX_CALLS_PER_TURN = 16;
  const MAX_DRAFT_NODES = 6;
  const MAX_INPUTS_PER_NODE = 32;
  const MAX_NODE_ID = 9007199254740991;
  const MAX_CALL_ID_BYTES = 128;
  const MAX_TITLE_BYTES = 512;
  const MAX_PROMPT_BYTES = 32768;
  const MAX_TEXT_DELTA_BYTES = 32768;
  const MAX_TOTAL_TEXT_BYTES = 131072;
  const MAX_TEXT_CHUNKS = 16384;
  const MAX_CALL_JSON_BYTES = 262144;
  const MAX_JSON_DEPTH = 8;

  const ASSISTANT_MESSAGE_ID = "director-assistant";
  const TEXT_PART_ID = "director-text";

  const hasOwn = Object.prototype.hasOwnProperty;
  const getOwnNames = Object.getOwnPropertyNames;
  const isArray = Array.isArray;
  const isSafeInteger = Number.isSafeInteger;
  const jsonParse = JSON.parse;
  const jsonStringify = JSON.stringify;
  const freeze = Object.freeze;
  const MapCtor = Map;
  const SetCtor = Set;
  const ErrorCtor = Error;

  // Adapted from step.ts terminal failure constants.
  const TOOLS_INTERRUPTED = freeze({ type: "aborted", message: "Tool execution interrupted" });
  const TOOLS_STOPPED = freeze({ type: "aborted", message: "Tool call discarded on stop finish" });
  const STEP_INTERRUPTED = freeze({ type: "aborted", message: "Step interrupted" });
  const STEP_FAILED = freeze({ type: "provider.error", message: "Step ended with error" });
  const RESULT_MISSING = freeze({
    type: "tool.result-missing",
    message: "Provider did not return a tool result",
  });

  // Adapted from publish-stream-event.ts INPUT_FAILURES (raw excerpts intentionally omitted).
  const INPUT_FAILURES = freeze({
    malformed: freeze({
      type: "tool.input-json",
      message: "The tool input could not be parsed as JSON, so the call was not executed.",
    }),
    length: freeze({
      type: "tool.input-incomplete",
      message:
        "The tool call was not executed because the output token limit (stop reason: length) was reached.",
    }),
    incomplete: freeze({
      type: "tool.input-incomplete",
      message: "Tool call arguments were not completed and were not executed.",
    }),
  });

  const ROLE_COMPAT = freeze({
    plain: freeze({ text: true, image: true, video: true }),
    character: freeze({ image: true }),
    scene: freeze({ image: true }),
    prop: freeze({ image: true }),
    script: freeze({ text: true }),
    dialogue: freeze({ text: true }),
    note: freeze({ text: true }),
    storyboard: freeze({ text: true }),
  });

  const FORBIDDEN_KEYS = new SetCtor(["__proto__", "constructor", "prototype"]);
  const DRAFT_NODES_KEYS = new SetCtor(["nodes"]);
  const DRAFT_NODE_KEYS = new SetCtor(["kind", "title", "prompt", "inputs", "role"]);
  const REVISE_PROMPT_KEYS = new SetCtor(["node_id", "prompt", "title"]);
  const STAGE_APPLY_KEYS = new SetCtor(["node_id", "summary", "ops"]);
  const MAX_STAGE_OPS = 32;
  const VALID_KINDS = new SetCtor(["text", "image", "video"]);
  const VALID_FINISH_REASONS = new SetCtor(["stop", "tool_calls", "length", "error"]);

  function findLastIndex(items, predicate) {
    for (let i = items.length - 1; i >= 0; i -= 1) {
      if (predicate(items[i])) return i;
    }
    return -1;
  }

  // Adapted from live-text.ts, scoped per turn instance instead of module global.
  function createLiveText() {
    const live = new MapCtor();

    function set(messageID, text) {
      live.set(messageID, text);
    }

    function append(messageID, delta) {
      const text = live.get(messageID);
      if (text === undefined) return;
      live.set(messageID, text + delta);
    }

    function clear(messageID) {
      live.delete(messageID);
    }

    function overlay(message) {
      if (message.type !== "assistant") return message;
      const text = live.get(message.id);
      if (text === undefined) return message;
      const index = findLastIndex(message.content, (part) => part.type === "text");
      if (index === -1) return message;
      return {
        type: message.type,
        id: message.id,
        content: message.content.map((part, position) =>
          position === index && part.type === "text" ? { type: "text", text } : part,
        ),
      };
    }

    return { set, append, clear, overlay };
  }

  // Adapted from publish-stream-event.ts beginsOutput (reasoning intentionally excluded).
  function beginsOutput(event) {
    return (
      event.type === "text-start" ||
      event.type === "tool-input-start" ||
      event.type === "tool-input-error" ||
      event.type === "tool-call"
    );
  }

  function inputFailure(length, reason) {
    const failure = INPUT_FAILURES[reason];
    if (!length) return failure;
    return {
      type: failure.type,
      message: `${failure.message} (input length: ${length} characters)`,
    };
  }

  function utf8ByteLength(value) {
    let bytes = 0;
    for (let i = 0; i < value.length; i += 1) {
      const code = value.charCodeAt(i);
      if (code <= 0x7f) {
        bytes += 1;
      } else if (code <= 0x7ff) {
        bytes += 2;
      } else if (code >= 0xd800 && code <= 0xdbff) {
        const next = i + 1 < value.length ? value.charCodeAt(i + 1) : 0;
        if (next >= 0xdc00 && next <= 0xdfff) {
          bytes += 4;
          i += 1;
        } else {
          throw new ErrorCtor("invalid UTF-16 surrogate in string");
        }
      } else if (code >= 0xdc00 && code <= 0xdfff) {
        throw new ErrorCtor("invalid UTF-16 surrogate in string");
      } else {
        bytes += 3;
      }
    }
    return bytes;
  }

  function hasForbiddenTitleChar(value) {
    for (let i = 0; i < value.length; i += 1) {
      const code = value.charCodeAt(i);
      if (
        code <= 0x1f ||
        (code >= 0x7f && code <= 0x9f) ||
        code === 0x2028 ||
        code === 0x2029
      ) {
        return true;
      }
    }
    return false;
  }

  function hasForbiddenPromptChar(value) {
    for (let i = 0; i < value.length; i += 1) {
      const code = value.charCodeAt(i);
      if (
        (code <= 0x1f && code !== 0x09 && code !== 0x0a && code !== 0x0d) ||
        (code >= 0x7f && code <= 0x9f)
      ) {
        return true;
      }
    }
    return false;
  }

  function isPlainObject(value) {
    return typeof value === "object" && value !== null && !isArray(value);
  }

  function validateJsonDepth(value, depth) {
    if (depth > MAX_JSON_DEPTH) {
      throw new ErrorCtor("tool arguments exceed maximum nesting depth");
    }
    if (isArray(value)) {
      for (let i = 0; i < value.length; i += 1) {
        validateJsonDepth(value[i], depth + 1);
      }
      return;
    }
    if (isPlainObject(value)) {
      const names = getOwnNames(value);
      for (let i = 0; i < names.length; i += 1) {
        const key = names[i];
        if (FORBIDDEN_KEYS.has(key)) {
          throw new ErrorCtor("tool arguments contain forbidden property name");
        }
        validateJsonDepth(value[key], depth + 1);
      }
    }
  }

  function validateObjectKeys(obj, allowed, required, label) {
    const names = getOwnNames(obj);
    for (let i = 0; i < names.length; i += 1) {
      const key = names[i];
      if (FORBIDDEN_KEYS.has(key) || !allowed.has(key)) {
        throw new ErrorCtor(`${label} contains unexpected field`);
      }
    }
    for (let i = 0; i < required.length; i += 1) {
      const key = required[i];
      if (!hasOwn.call(obj, key)) {
        throw new ErrorCtor(`${label} is missing required field '${key}'`);
      }
    }
  }

  function validateNodeId(value, field) {
    if (typeof value !== "number" || !isSafeInteger(value) || value < 1 || value > MAX_NODE_ID) {
      throw new ErrorCtor(`${field} is out of valid node ID range`);
    }
    return value;
  }

  function validateTitle(value, label) {
    if (typeof value !== "string") {
      throw new ErrorCtor(`${label}.title must be a string`);
    }
    if (hasForbiddenTitleChar(value)) {
      throw new ErrorCtor(`${label}.title contains forbidden control characters`);
    }
    const trimmed = value.trim();
    if (trimmed.length === 0) {
      throw new ErrorCtor(`${label}.title must not be empty`);
    }
    if (utf8ByteLength(trimmed) > MAX_TITLE_BYTES) {
      throw new ErrorCtor(`${label}.title exceeds ${MAX_TITLE_BYTES} UTF-8 bytes`);
    }
    return trimmed;
  }

  function validatePrompt(value, label) {
    if (typeof value !== "string") {
      throw new ErrorCtor(`${label}.prompt must be a string`);
    }
    if (hasForbiddenPromptChar(value)) {
      throw new ErrorCtor(`${label}.prompt contains forbidden control characters`);
    }
    if (value.trim().length === 0) {
      throw new ErrorCtor(`${label}.prompt must not be empty`);
    }
    if (utf8ByteLength(value) > MAX_PROMPT_BYTES) {
      throw new ErrorCtor(`${label}.prompt exceeds ${MAX_PROMPT_BYTES} UTF-8 bytes`);
    }
    return value;
  }

  function validateInputs(value, label) {
    if (!isArray(value)) {
      throw new ErrorCtor(`${label}.inputs must be an array of node IDs`);
    }
    if (value.length > MAX_INPUTS_PER_NODE) {
      throw new ErrorCtor(`${label}.inputs exceeds maximum of ${MAX_INPUTS_PER_NODE} references`);
    }
    const seen = new SetCtor();
    const out = [];
    for (let i = 0; i < value.length; i += 1) {
      const id = validateNodeId(value[i], `${label}.inputs[${i}]`);
      if (seen.has(id)) {
        throw new ErrorCtor(`${label}.inputs contains duplicate node ID`);
      }
      seen.add(id);
      out.push(id);
    }
    return out;
  }

  function validateRole(value, kind, label) {
    if (typeof value !== "string" || !hasOwn.call(ROLE_COMPAT, value)) {
      throw new ErrorCtor(`${label}.role is unrecognized`);
    }
    if (!hasOwn.call(ROLE_COMPAT[value], kind)) {
      throw new ErrorCtor(`${label}.role is incompatible with node kind`);
    }
    return value;
  }

  function validateCallId(id) {
    if (typeof id !== "string" || id.length === 0 || id.trim() !== id) {
      throw new ErrorCtor("tool call id must be non-empty without surrounding whitespace");
    }
    if (hasForbiddenTitleChar(id)) {
      throw new ErrorCtor("tool call id contains forbidden control characters");
    }
    if (utf8ByteLength(id) > MAX_CALL_ID_BYTES) {
      throw new ErrorCtor("tool call id exceeds maximum length");
    }
  }

  function validateToolCall(name, args, validateGeneration) {
    validateJsonDepth(args, 0);
    if (name === "propose_generation") return validateGeneration(args);
    if (name === "draft_nodes") {
      if (!isPlainObject(args)) {
        throw new ErrorCtor("draft_nodes arguments must be a JSON object");
      }
      validateObjectKeys(args, DRAFT_NODES_KEYS, ["nodes"], "draft_nodes");
      if (!isArray(args.nodes) || args.nodes.length === 0 || args.nodes.length > MAX_DRAFT_NODES) {
        throw new ErrorCtor(`draft_nodes.nodes must contain 1 to ${MAX_DRAFT_NODES} proposals`);
      }
      const nodes = [];
      for (let i = 0; i < args.nodes.length; i += 1) {
        const label = `draft_nodes.nodes[${i}]`;
        const item = args.nodes[i];
        if (!isPlainObject(item)) {
          throw new ErrorCtor(`${label} must be a JSON object`);
        }
        validateObjectKeys(item, DRAFT_NODE_KEYS, ["kind", "title", "prompt", "inputs"], label);
        if (typeof item.kind !== "string" || !VALID_KINDS.has(item.kind)) {
          throw new ErrorCtor(`${label}.kind must be 'text', 'image', or 'video'`);
        }
        const normalized = {
          kind: item.kind,
          title: validateTitle(item.title, label),
          prompt: validatePrompt(item.prompt, label),
          inputs: validateInputs(item.inputs, label),
        };
        if (hasOwn.call(item, "role")) {
          normalized.role = validateRole(item.role, item.kind, label);
        }
        nodes.push(normalized);
      }
      return { nodes };
    }
    if (name === "revise_prompt") {
      if (!isPlainObject(args)) {
        throw new ErrorCtor("revise_prompt arguments must be a JSON object");
      }
      validateObjectKeys(args, REVISE_PROMPT_KEYS, ["node_id", "prompt"], "revise_prompt");
      const normalized = {
        node_id: validateNodeId(args.node_id, "revise_prompt.node_id"),
        prompt: validatePrompt(args.prompt, "revise_prompt"),
      };
      if (hasOwn.call(args, "title")) {
        normalized.title = validateTitle(args.title, "revise_prompt");
      }
      return normalized;
    }
    if (name === "stage_apply") {
      if (!isPlainObject(args)) {
        throw new ErrorCtor("stage_apply arguments must be a JSON object");
      }
      validateObjectKeys(args, STAGE_APPLY_KEYS, ["node_id", "summary", "ops"], "stage_apply");
      const nodeId = validateNodeId(args.node_id, "stage_apply.node_id");
      const summary = validateTitle(args.summary, "stage_apply");
      if (!isArray(args.ops) || args.ops.length === 0 || args.ops.length > MAX_STAGE_OPS) {
        throw new ErrorCtor(`stage_apply.ops must contain 1 to ${MAX_STAGE_OPS} operations`);
      }
      for (let i = 0; i < args.ops.length; i += 1) {
        const item = args.ops[i];
        if (!isPlainObject(item) || typeof item.op !== "string" || item.op.length === 0 || item.op.length > 64) {
          throw new ErrorCtor(`stage_apply.ops[${i}].op is invalid`);
        }
      }
      return { node_id: nodeId, summary, ops: args.ops };
    }
    throw new ErrorCtor("unrecognized director tool name");
  }

  // Adapted synchronously from publish-stream-event.ts createStreamEventPublisher.
  function createStreamEventPublisher(assistantMessageID, liveText) {
    const tools = new MapCtor();
    const orderedCallIds = [];
    const committedTextParts = [];
    let stepStarted = false;
    let firstTokenPublished = false;
    let providerFailed = false;
    let outputStarted = false;
    let hasText = false;
    let stepFailure;
    let stepSettlement;

    function startAssistant() {
      if (stepStarted) return assistantMessageID;
      stepStarted = true;
      return assistantMessageID;
    }

    function firstToken() {
      if (firstTokenPublished) return;
      firstTokenPublished = true;
      startAssistant();
    }

    function fragments(name, ended, delta, single) {
      const chunks = new MapCtor();
      let nextOrdinal = 0;

      function start(id) {
        if (chunks.has(id)) throw new ErrorCtor(`Duplicate ${name} start`);
        if (single && chunks.size > 0) throw new ErrorCtor(`${name} start before end`);
        const ordinal = nextOrdinal;
        nextOrdinal += 1;
        chunks.set(id, { ordinal, values: [], pending: "" });
        return ordinal;
      }

      function publishDelta(id) {
        if (!delta) return;
        const current = chunks.get(id);
        if (!current) throw new ErrorCtor(`${name} delta before start`);
        if (!current.pending) return;
        const value = current.pending;
        current.pending = "";
        delta(id, value, current.ordinal);
      }

      function append(id, value) {
        const current = chunks.get(id);
        if (!current) throw new ErrorCtor(`${name} delta before start`);
        current.values.push(value);
        if (delta) current.pending += value;
        if (current.pending) publishDelta(id);
        return current.ordinal;
      }

      function end(id, value) {
        const current = chunks.get(id);
        if (!current) throw new ErrorCtor(`${name} end before start`);
        publishDelta(id);
        ended(id, value !== undefined ? value : current.values.join(""), current.ordinal);
        chunks.delete(id);
      }

      function flush() {
        for (const id of Array.from(chunks.keys())) {
          end(id);
        }
      }

      function publishPending() {
        for (const id of Array.from(chunks.keys())) {
          publishDelta(id);
        }
      }

      function clearAll() {
        chunks.clear();
      }

      return {
        start,
        append,
        end,
        flush,
        publishPending,
        clearAll,
        has: (id) => chunks.has(id),
      };
    }

    function contentFragments(name, published) {
      return fragments(
        name,
        (_id, value, ordinal) => {
          committedTextParts.push({ ordinal, text: value });
        },
        (_id, value) => {
          if (published) published(value);
        },
        true,
      );
    }

    const text = contentFragments("text", (value) => liveText.append(assistantMessageID, value));
    const toolInput = fragments("tool input", (id, value) => {
      const tool = tools.get(id);
      if (!tool) throw new ErrorCtor("Tool input end before start");
      tool.inputLength = value.length;
    });

    function publishPendingDeltas() {
      text.publishPending();
    }

    function flushFragments() {
      text.flush();
      toolInput.flush();
    }

    function startToolInput(event) {
      const open = tools.get(event.id);
      if (open) {
        if (open.name !== event.name) {
          throw new ErrorCtor("Tool input name changed");
        }
        if (!open.received && toolInput.has(event.id)) return open;
        throw new ErrorCtor("Duplicate tool input start");
      }
      startAssistant();
      const tool = {
        name: event.name,
        called: false,
        settled: false,
        providerExecuted: false,
        inputLength: 0,
        received: false,
        malformed: false,
        arguments: undefined,
        error: undefined,
      };
      tools.set(event.id, tool);
      toolInput.start(event.id);
      publishPendingDeltas();
      return tool;
    }

    function endToolInput(event, value) {
      const tool = tools.get(event.id);
      if (!tool) throw new ErrorCtor("Tool input end before start");
      if (tool.name !== event.name) throw new ErrorCtor("Tool input name changed");
      if (!toolInput.has(event.id)) throw new ErrorCtor("Duplicate tool input end");
      toolInput.end(event.id, value);
    }

    function failMalformedToolInput(event) {
      const tool = tools.get(event.id) || startToolInput(event);
      if (tool.called || tool.settled) {
        throw new ErrorCtor("Malformed tool input after call settlement");
      }
      if (tool.name !== event.name) throw new ErrorCtor("Tool input name changed");
      if (toolInput.has(event.id)) endToolInput(event, event.raw);
      tool.inputLength = event.raw.length;
      tool.malformed = true;
    }

    function failTool(id, error) {
      const tool = tools.get(id);
      if (!tool || tool.settled) return false;
      tool.settled = true;
      tool.error = error;
      tool.arguments = undefined;
      return true;
    }

    function failToolInput(id, tool, reason) {
      const effectiveReason =
        stepSettlement && stepSettlement.finish === "length" ? "length" : reason;
      return failTool(id, inputFailure(tool.inputLength, effectiveReason));
    }

    function flush() {
      flushFragments();
      liveText.clear(assistantMessageID);
      for (const [id, tool] of tools) {
        if (!tool.malformed || tool.settled) continue;
        failToolInput(id, tool, "malformed");
      }
    }

    function failTools(error, mode) {
      let failed = false;
      for (const [id, tool] of tools) {
        if (tool.settled || (mode === "uncalled" && tool.called)) continue;
        if (failTool(id, error)) failed = true;
      }
      return failed;
    }

    function failUnsettledTools(error, scope = "all") {
      return failTools(error, scope);
    }

    function failIncompleteTools() {
      for (const [id, tool] of tools) {
        if (tool.called || tool.settled) continue;
        failToolInput(id, tool, "incomplete");
      }
    }

    function failAssistant(error) {
      flush();
      failTools(error, "uncalled");
      startAssistant();
      if (stepFailure === undefined) stepFailure = error;
    }

    function publish(event) {
      if (beginsOutput(event)) firstToken();
      switch (event.type) {
        case "text-start":
          outputStarted = true;
          text.start(event.id);
          publishPendingDeltas();
          startAssistant();
          liveText.set(assistantMessageID, "");
          return;
        case "text-delta":
          if (event.text.trim() !== "") hasText = true;
          text.append(event.id, event.text);
          return;
        case "text-end":
          if (event.text !== undefined && event.text.trim() !== "") hasText = true;
          text.end(event.id, event.text);
          liveText.clear(assistantMessageID);
          return;
        case "tool-input-start":
          outputStarted = true;
          startToolInput(event);
          return;
        case "tool-input-delta": {
          const tool = tools.get(event.id);
          if (!tool) throw new ErrorCtor("Tool input delta before start");
          if (tool.name !== event.name) throw new ErrorCtor("Tool input name changed");
          if (!toolInput.has(event.id)) throw new ErrorCtor("Tool input delta after end");
          tool.received = true;
          toolInput.append(event.id, event.text);
          return;
        }
        case "tool-input-end":
          endToolInput(event);
          return;
        case "tool-input-error":
          outputStarted = true;
          failMalformedToolInput(event);
          return;
        case "tool-call": {
          outputStarted = true;
          const tool = tools.get(event.id) || startToolInput(event);
          if (toolInput.has(event.id)) endToolInput(event);
          if (tool.name !== event.name) throw new ErrorCtor("Tool call name changed");
          if (tool.called) throw new ErrorCtor("Duplicate tool call");
          tool.called = true;
          tool.providerExecuted = false;
          tool.arguments = event.input;
          orderedCallIds.push(event.id);
          return;
        }
        case "finish":
          startAssistant();
          flushFragments();
          if (stepSettlement) throw new ErrorCtor("Duplicate step finish");
          stepSettlement = {
            finish: event.reason,
            rawFinish: event.raw,
          };
          if (event.reason === "error") {
            providerFailed = true;
            failAssistant(STEP_FAILED);
          }
          return;
        default:
          throw new ErrorCtor("Unsupported stream event");
      }
    }

    function readText(includeLiveOverlay) {
      const base =
        committedTextParts.length > 0
          ? committedTextParts.map((part) => ({ type: "text", text: part.text }))
          : [{ type: "text", text: "" }];
      const message = includeLiveOverlay
        ? liveText.overlay({ type: "assistant", id: assistantMessageID, content: base })
        : { type: "assistant", id: assistantMessageID, content: base };
      let joined = "";
      for (let i = 0; i < message.content.length; i += 1) {
        if (message.content[i].type === "text") joined += message.content[i].text;
      }
      return joined;
    }

    function usableCalls() {
      const out = [];
      for (let i = 0; i < orderedCallIds.length; i += 1) {
        const id = orderedCallIds[i];
        const tool = tools.get(id);
        if (!tool || !tool.called || tool.settled || tool.malformed) continue;
        out.push({ id, name: tool.name, arguments: tool.arguments });
      }
      return out;
    }

    function record() {
      let needsContinuation = false;
      for (const tool of tools.values()) {
        if (!tool.providerExecuted && tool.called && !tool.settled) {
          needsContinuation = true;
          break;
        }
      }
      return {
        outputStarted,
        hasVisibleOutput: hasText || tools.size > 0,
        providerFailed,
        failure: stepFailure,
        finish: stepSettlement,
        needsContinuation,
      };
    }

    function clearAll() {
      liveText.clear(assistantMessageID);
      text.clearAll();
      toolInput.clearAll();
      tools.clear();
      orderedCallIds.length = 0;
      committedTextParts.length = 0;
      stepStarted = false;
      firstTokenPublished = false;
      providerFailed = false;
      outputStarted = false;
      hasText = false;
      stepFailure = undefined;
      stepSettlement = undefined;
    }

    function interruptAll() {
      failAssistant(STEP_INTERRUPTED);
      failUnsettledTools(TOOLS_INTERRUPTED, "all");
      clearAll();
    }

    return {
      publish,
      flush,
      failAssistant,
      failUnsettledTools,
      failIncompleteTools,
      readText,
      usableCalls,
      record,
      clearAll,
      interruptAll,
      hasTool: (id) => tools.has(id),
      callCount: () => orderedCallIds.length,
    };
  }

  // Adapted from step.ts terminal Outcome classification.
  function classifyFinishOutcome(publisher, reason, overlaidText) {
    const rec = publisher.record();
    if (reason === "error" || rec.failure) {
      publisher.failUnsettledTools(TOOLS_INTERRUPTED, "all");
      return { kind: "Failed", text: overlaidText, calls: [], needs_continuation: false };
    }
    if (reason === "length") {
      publisher.failIncompleteTools();
      publisher.failUnsettledTools(INPUT_FAILURES.length, "all");
      return { kind: "OutputLimit", text: overlaidText, calls: [], needs_continuation: false };
    }
    if (reason === "stop") {
      publisher.failUnsettledTools(TOOLS_STOPPED, "all");
      return {
        kind: rec.hasVisibleOutput ? "Completed" : "EmptyResponse",
        text: overlaidText,
        calls: [],
        needs_continuation: false,
      };
    }
    if (reason === "tool_calls") {
      const missing = publisher.failUnsettledTools(RESULT_MISSING, "uncalled");
      if (missing) {
        publisher.failIncompleteTools();
      }
      const calls = publisher.usableCalls();
      if (calls.length === 0) {
        throw new ErrorCtor("tool_calls finish reason requires at least one valid tool call");
      }
      const after = publisher.record();
      return {
        kind: "Completed",
        text: overlaidText,
        calls,
        needs_continuation: after.needsContinuation,
      };
    }
    throw new ErrorCtor("unrecognized step finish reason");
  }

  return function createDirectorTurn(makeGenerationValidator) {
    const validateGeneration = makeGenerationValidator({
      validateObjectKeys, validateNodeId, validatePrompt, hasForbiddenTitleChar, utf8ByteLength,
    });
    const liveText = createLiveText();
    const publisher = createStreamEventPublisher(ASSISTANT_MESSAGE_ID, liveText);
    let textOpen = false;
    let textBytes = 0;
    let chunkCount = 0;
    let terminal = undefined;

    function ensureOpen() {
      if (terminal === "finished") throw new ErrorCtor("step already finished");
      if (terminal === "interrupted") throw new ErrorCtor("step already interrupted");
    }

    function pushText(delta) {
      ensureOpen();
      if (typeof delta !== "string") throw new ErrorCtor("text delta must be a string");
      if (chunkCount >= MAX_TEXT_CHUNKS) throw new ErrorCtor("text delta chunk limit exceeded");
      if (delta.indexOf("\0") !== -1) throw new ErrorCtor("text delta contains NUL byte");
      const bytes = utf8ByteLength(delta);
      if (bytes > MAX_TEXT_DELTA_BYTES) {
        throw new ErrorCtor("text delta exceeds maximum chunk size");
      }
      if (textBytes + bytes > MAX_TOTAL_TEXT_BYTES) {
        throw new ErrorCtor("total streamed text exceeds turn limit");
      }
      if (!textOpen) {
        publisher.publish({ type: "text-start", id: TEXT_PART_ID });
        textOpen = true;
      }
      publisher.publish({ type: "text-delta", id: TEXT_PART_ID, text: delta });
      chunkCount += 1;
      textBytes += bytes;
    }

    function call(id, name, rawArgsJson) {
      ensureOpen();
      validateCallId(id);
      if (name !== "draft_nodes" && name !== "revise_prompt" &&
          name !== "stage_apply" && name !== "propose_generation") {
        throw new ErrorCtor("unrecognized director tool name");
      }
      if (typeof rawArgsJson !== "string") {
        throw new ErrorCtor("tool arguments payload must be a JSON string");
      }
      if (utf8ByteLength(rawArgsJson) > MAX_CALL_JSON_BYTES) {
        throw new ErrorCtor("tool arguments payload exceeds maximum size");
      }
      if (publisher.callCount() >= MAX_CALLS_PER_TURN) {
        throw new ErrorCtor("tool call count limit exceeded");
      }
      if (publisher.hasTool(id)) {
        throw new ErrorCtor("Duplicate tool call");
      }
      let parsed;
      try {
        parsed = jsonParse(rawArgsJson);
      } catch (_err) {
        throw new ErrorCtor("tool arguments could not be parsed as JSON");
      }
      const validated = validateToolCall(name, parsed, validateGeneration);
      publisher.publish({ type: "tool-input-start", id, name });
      publisher.publish({ type: "tool-input-delta", id, name, text: rawArgsJson });
      publisher.publish({ type: "tool-input-end", id, name });
      publisher.publish({ type: "tool-call", id, name, input: validated });
    }

    function finish(reason) {
      ensureOpen();
      if (typeof reason !== "string" || !VALID_FINISH_REASONS.has(reason)) {
        throw new ErrorCtor("unrecognized step finish reason");
      }
      const liveSnapshot = publisher.readText(true);
      publisher.publish({ type: "finish", reason, raw: reason });
      textOpen = false;
      const finalText = publisher.readText(false) || liveSnapshot;
      try {
        const outcome = classifyFinishOutcome(publisher, reason, finalText);
        const encoded = jsonStringify({
          text: outcome.text,
          calls: outcome.calls,
          needs_continuation: outcome.needs_continuation,
        });
        terminal = "finished";
        publisher.clearAll();
        textBytes = 0;
        chunkCount = 0;
        return encoded;
      } catch (err) {
        terminal = "finished";
        publisher.clearAll();
        textBytes = 0;
        chunkCount = 0;
        throw err;
      }
    }

    function interrupt() {
      ensureOpen();
      publisher.interruptAll();
      textOpen = false;
      textBytes = 0;
      chunkCount = 0;
      terminal = "interrupted";
    }

    return freeze({ pushText, call, finish, interrupt });
  };
})();
