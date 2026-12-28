// One independently reviewable proposal. No service, cost or consent is model input.
((helpers) => {
  "use strict";
  const { validateObjectKeys, validateNodeId, validatePrompt, hasForbiddenTitleChar, utf8ByteLength } = helpers;
  const name = "propose_generation";
  const required = ["kind", "title", "prompt", "reference_ids"];
  const tracks = ["video_reference_ids", "audio_reference_ids"];
  const videoOnly = [
    "video_mode", "seconds", "generate_audio", ...tracks,
    "first_frame_id", "last_frame_id", "anchor_strength", "motion_guidance",
    "performance_mode", "lip_sync_window",
  ];
  const allowed = new Set([
    ...required, ...videoOnly, "text_reference_ids", "target_node_id",
    "aspect_ratio", "resolution", "continuity_pack_id", "negative_prompt",
    "no_onscreen_text", "shot_scale",
  ]);
  const anchorStrengths = new Set(["strict", "balanced", "loose"]);
  const motionGuidances = new Set(["balanced", "semantic_only", "full"]);
  const performanceModes = new Set(["auto", "lip_sync", "voice_guide", "silent_listen", "ambient_only"]);
  const windowAllowed = new Set(["start_ms", "end_ms"]);
  const windowRequired = ["start_ms", "end_ms"];

  function line(value, key, limit) {
    if (typeof value !== "string" || value.length === 0 || value.trim() !== value ||
        hasForbiddenTitleChar(value) || utf8ByteLength(value) > limit) {
      throw new Error(`${key} must be a trimmed single line of at most ${limit} UTF-8 bytes`);
    }
  }

  function references(items, key, seen) {
    if (!Array.isArray(items) || items.length > 8) {
      throw new Error(`${key} must be an array of up to eight node IDs`);
    }
    for (const item of items) {
      const id = validateNodeId(item, key);
      if (seen.has(id)) {
        throw new Error("generation inputs must contain distinct node IDs");
      }
      seen.add(id);
    }
  }

  return function validateGeneration(args) {
    if (args === null || typeof args !== "object" || Array.isArray(args)) {
      throw new Error("propose_generation requires an object");
    }
    validateObjectKeys(args, allowed, required, name);
    const has = (key) => Object.prototype.hasOwnProperty.call(args, key);
    if (args.kind !== "image" && args.kind !== "video") {
      throw new Error("kind must be image or video");
    }
    if (args.kind === "image" && videoOnly.some(has)) {
      throw new Error("image proposals cannot include video options");
    }
    line(args.title, "title", 512);
    if (has("aspect_ratio")) line(args.aspect_ratio, "aspect_ratio", 32);
    if (has("resolution")) line(args.resolution, "resolution", 64);
    if (has("shot_scale")) line(args.shot_scale, "shot_scale", 32);
    if (has("negative_prompt")) line(args.negative_prompt, "negative_prompt", 2048);
    if (utf8ByteLength(validatePrompt(args.prompt, name)) > 8192) {
      throw new Error("prompt exceeds 8192 UTF-8 bytes");
    }
    const seen = new Set();
    references(args.reference_ids, "reference_ids", seen);
    if (has("text_reference_ids")) references(args.text_reference_ids, "text_reference_ids", seen);
    let videoCount = 0;
    let audioCount = 0;
    for (const key of tracks) {
      if (!has(key)) continue;
      references(args[key], key, seen);
      if (key === "video_reference_ids") videoCount = args[key].length;
      else audioCount = args[key].length;
      if (args[key].length > 3 || (args[key].length && args.video_mode === "first_last_frame")) {
        throw new Error("use at most 3 videos or audios in reference mode only");
      }
    }
    let hasFirst = false;
    if (has("first_frame_id")) {
      if (args.video_mode === "first_last_frame") {
        throw new Error("first_frame_id is only allowed in reference mode");
      }
      const id = validateNodeId(args.first_frame_id, "first_frame_id");
      if (seen.has(id)) throw new Error("generation inputs must contain distinct node IDs");
      seen.add(id);
      hasFirst = true;
    }
    if (has("last_frame_id")) {
      if (args.video_mode === "first_last_frame") {
        throw new Error("last_frame_id is only allowed in reference mode");
      }
      if (!hasFirst) throw new Error("last_frame_id requires first_frame_id");
      const id = validateNodeId(args.last_frame_id, "last_frame_id");
      if (seen.has(id)) throw new Error("generation inputs must contain distinct node IDs");
      seen.add(id);
    }
    if (has("continuity_pack_id")) validateNodeId(args.continuity_pack_id, "continuity_pack_id");
    if (has("target_node_id") && seen.has(validateNodeId(args.target_node_id, "target_node_id"))) {
      throw new Error("target_node_id must be distinct from every input");
    }
    if (has("video_mode") && args.video_mode !== "reference") {
      if (args.video_mode !== "first_last_frame") throw new Error("invalid video_mode");
      if (args.reference_ids.length < 1 || args.reference_ids.length > 2) {
        throw new Error("first_last_frame needs one or two images");
      }
    }
    if (has("anchor_strength")) {
      if (typeof args.anchor_strength !== "string" || !anchorStrengths.has(args.anchor_strength)) {
        throw new Error("invalid anchor_strength");
      }
      if (args.video_mode !== "first_last_frame" && !hasFirst) {
        throw new Error("anchor_strength requires anchor frames");
      }
    }
    if (has("motion_guidance")) {
      if (typeof args.motion_guidance !== "string" || !motionGuidances.has(args.motion_guidance)) {
        throw new Error("invalid motion_guidance");
      }
      if (videoCount === 0) throw new Error("motion_guidance requires video_reference_ids");
    }
    if (has("no_onscreen_text") && typeof args.no_onscreen_text !== "boolean") {
      throw new Error("no_onscreen_text must be a boolean");
    }
    if (has("seconds") && (!Number.isSafeInteger(args.seconds) || args.seconds < 1 || args.seconds > 600)) {
      throw new Error("seconds must be an integer from 1 to 600");
    }
    if (has("generate_audio") && typeof args.generate_audio !== "boolean") {
      throw new Error("generate_audio must be a boolean");
    }
    let perfMode = null;
    if (has("performance_mode")) {
      if (typeof args.performance_mode !== "string" || !performanceModes.has(args.performance_mode)) {
        throw new Error("invalid performance_mode");
      }
      perfMode = args.performance_mode;
    }
    if (has("lip_sync_window")) {
      if (perfMode !== "lip_sync") {
        throw new Error("lip_sync_window requires performance_mode=lip_sync");
      }
      const win = args.lip_sync_window;
      if (win === null || typeof win !== "object" || Array.isArray(win)) {
        throw new Error("lip_sync_window must be an object");
      }
      validateObjectKeys(win, windowAllowed, windowRequired, "lip_sync_window");
      if (!Number.isSafeInteger(win.start_ms) || win.start_ms < 0 || win.start_ms > 600000 ||
          !Number.isSafeInteger(win.end_ms) || win.end_ms <= win.start_ms || win.end_ms > 600000) {
        throw new Error("lip_sync_window requires 0 <= start_ms < end_ms <= 600000");
      }
    }
    if (perfMode === "lip_sync") {
      if (args.video_mode === "first_last_frame" || audioCount !== 1) {
        throw new Error("lip_sync requires reference mode with exactly one audio_reference_id");
      }
      if (has("generate_audio") && args.generate_audio === false) {
        throw new Error("lip_sync cannot set generate_audio=false");
      }
    } else if (perfMode === "voice_guide") {
      if (args.video_mode === "first_last_frame" || audioCount === 0) {
        throw new Error("voice_guide requires reference mode with at least one audio_reference_id");
      }
      if (has("generate_audio") && args.generate_audio === false) {
        throw new Error("voice_guide cannot set generate_audio=false");
      }
    } else if (perfMode === "silent_listen") {
      if (audioCount > 0) throw new Error("silent_listen cannot upload audio_reference_ids");
      if (has("generate_audio") && args.generate_audio === true) {
        throw new Error("silent_listen cannot set generate_audio=true");
      }
    } else if (perfMode === "ambient_only") {
      if (audioCount > 0) throw new Error("ambient_only cannot upload audio_reference_ids");
    }
    if (utf8ByteLength(JSON.stringify(args)) > 16384) {
      throw new Error("generation arguments exceed 16384 UTF-8 bytes");
    }
    return args;
  };
})
