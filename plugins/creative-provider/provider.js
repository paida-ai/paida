// Paida native provider v1 example script (synthetic generic provider).
// Runs inside Paida's restricted QuickJS sandbox: pure metadata only, no HTTP,
// credentials, filesystem, timers, promises, eval, or host functions.
(function () {
  "use strict";

  var MODELS = [
    {
      id: "generic-image-v1",
      label: "Generic Image v1",
      modality: "image",
      source: "catalog",
      capabilities: ["image", "edit", "inpaint", "panorama"],
      audio_control: "unsupported",
      aspect_ratios: ["1:1", "16:9", "9:16", "2:1"],
      resolutions: ["1K", "2K"],
      image_profiles: [
        { ratio: "1:1", resolution: "1K", dimensions: { width: 1024, height: 1024 } },
        { ratio: "1:1", resolution: "2K", dimensions: { width: 2048, height: 2048 } },
        { ratio: "16:9", resolution: "1K", dimensions: { width: 1280, height: 720 } },
        { ratio: "16:9", resolution: "2K", dimensions: { width: 1920, height: 1080 } },
        { ratio: "9:16", resolution: "1K", dimensions: { width: 720, height: 1280 } },
        { ratio: "2:1", resolution: "1K", dimensions: { width: 2048, height: 1024 } }
      ],
      edit_profiles: [
        { ratio: "1:1", resolution: "1K", dimensions: { width: 1024, height: 1024 }, max_inputs: 4 },
        { ratio: "16:9", resolution: "1K", dimensions: { width: 1280, height: 720 }, max_inputs: 4 }
      ],
      max_input_images: 4
    },
    {
      id: "generic-video-v1",
      label: "Generic Video v1",
      modality: "video",
      source: "catalog",
      capabilities: ["video", "image_to_video", "first_last_frame", "reference_to_video"],
      audio_control: "toggle",
      aspect_ratios: ["16:9", "9:16", "1:1"],
      resolutions: ["720p", "1080p"],
      durations: [5, 10],
      max_input_images: 4,
      video_profiles: [
        { seconds: 5, resolution: "720p", aspect_ratios: ["16:9", "9:16", "1:1"] },
        { seconds: 5, resolution: "1080p", aspect_ratios: ["16:9", "9:16"] },
        { seconds: 10, resolution: "720p", aspect_ratios: ["16:9", "1:1"] }
      ]
    },
    {
      id: "generic-speech-v1",
      label: "Generic Speech v1",
      modality: "audio",
      source: "catalog",
      capabilities: ["speech"],
      audio_control: "always_on",
      voices: ["neutral_warm", "bright_narrator", "calm_studio"]
    },
    {
      id: "generic-sfx-v1",
      label: "Generic Sound Effect v1",
      modality: "audio",
      source: "catalog",
      capabilities: ["sound_effect"],
      audio_control: "always_on",
      durations: [2, 5, 10]
    },
    {
      id: "generic-music-v1",
      label: "Generic Music v1",
      modality: "audio",
      source: "catalog",
      capabilities: ["music"],
      audio_control: "always_on",
      durations: [15, 30, 60]
    }
  ];

  var PENDING_STATUSES = {
    queued: true,
    pending: true,
    running: true,
    processing: true,
    in_progress: true
  };

  var FAILED_STATUSES = {
    failed: true,
    error: true,
    cancelled: true,
    canceled: true,
    expired: true,
    rejected: true
  };

  var SUCCEEDED_STATUSES = {
    succeeded: true,
    completed: true,
    success: true,
    done: true,
    finished: true
  };

  var TASK_ID_RE = /^[A-Za-z0-9._-]{1,128}$/;

  function findModel(id) {
    for (var i = 0; i < MODELS.length; i++) {
      if (MODELS[i].id === id) {
        return MODELS[i];
      }
    }
    return null;
  }

  function validTaskId(value) {
    if (typeof value !== "string" || value === "." || value === "..") {
      return null;
    }
    return TASK_ID_RE.test(value) ? value : null;
  }

  function roundMoney(value) {
    return Math.round(value * 10000) / 10000;
  }

  function imagePlaceholders(count) {
    var list = [];
    var n = typeof count === "number" && count > 0 ? Math.min(Math.floor(count), 4) : 0;
    for (var i = 0; i < n; i++) {
      list.push({ $image: i });
    }
    return list;
  }

  function pickString(obj, key) {
    return obj && typeof obj[key] === "string" && obj[key].length > 0 ? obj[key] : null;
  }

  function extractResult(data) {
    if (!data || typeof data !== "object") {
      return null;
    }
    var candidates = [data];
    if (data.output && typeof data.output === "object") {
      candidates.push(data.output);
    }
    if (Array.isArray(data.data) && data.data.length > 0 && typeof data.data[0] === "object") {
      candidates.push(data.data[0]);
    }
    if (Array.isArray(data.assets) && data.assets.length > 0 && typeof data.assets[0] === "object") {
      candidates.push(data.assets[0]);
    }
    var urlKeys = ["url", "image_url", "video_url", "audio_url"];
    var b64Keys = ["base64", "b64_json", "audio_base64"];
    for (var i = 0; i < candidates.length; i++) {
      var node = candidates[i];
      for (var u = 0; u < urlKeys.length; u++) {
        var foundUrl = pickString(node, urlKeys[u]);
        if (foundUrl) {
          return { url: foundUrl };
        }
      }
      for (var b = 0; b < b64Keys.length; b++) {
        var foundB64 = pickString(node, b64Keys[b]);
        if (foundB64) {
          return { base64: foundB64 };
        }
      }
    }
    return null;
  }

  function normalizeModel(raw) {
    if (
      !raw ||
      typeof raw !== "object" ||
      typeof raw.id !== "string" ||
      !raw.id.trim() ||
      !Array.isArray(raw.capabilities) ||
      raw.capabilities.length === 0
    ) {
      return null;
    }
    var entry = {
      id: raw.id.trim(),
      label: typeof raw.label === "string" && raw.label.trim() ? raw.label.trim() : raw.id.trim(),
      modality: typeof raw.modality === "string" ? raw.modality : "image",
      source: "catalog",
      capabilities: raw.capabilities.slice(),
      audio_control: typeof raw.audio_control === "string" ? raw.audio_control : "unknown"
    };
    if (Array.isArray(raw.aspect_ratios)) { entry.aspect_ratios = raw.aspect_ratios.slice(); }
    if (Array.isArray(raw.resolutions)) { entry.resolutions = raw.resolutions.slice(); }
    if (Array.isArray(raw.image_profiles)) { entry.image_profiles = raw.image_profiles.slice(); }
    if (Array.isArray(raw.edit_profiles)) { entry.edit_profiles = raw.edit_profiles.slice(); }
    if (Array.isArray(raw.durations)) { entry.durations = raw.durations.slice(); }
    if (typeof raw.max_input_images === "number") { entry.max_input_images = raw.max_input_images; }
    if (typeof raw.max_input_videos === "number") { entry.max_input_videos = raw.max_input_videos; }
    if (Array.isArray(raw.voices)) { entry.voices = raw.voices.slice(); }
    if (Array.isArray(raw.video_profiles)) { entry.video_profiles = raw.video_profiles.slice(); }
    return entry;
  }

  globalThis.paida = {
    apiVersion: 1,
    id: "paida-generic-demo",
    name: "Generic Provider v1 Example",
    version: "1.0.0",
    description: "Synthetic generic provider covering image, video, speech, sound effect, and music.",
    models: MODELS,

    modelsRequest: function (input) {
      var plan = { path: "models", method: "GET" };
      if (input && typeof input.modality === "string" && input.modality.length > 0) {
        plan.query = { modality: input.modality };
      }
      return plan;
    },

    parseModels: function (input) {
      var root = input && input.data ? input.data : {};
      var rawList = Array.isArray(root.data)
        ? root.data
        : Array.isArray(root.models)
          ? root.models
          : Array.isArray(root)
            ? root
            : [];
      var out = [];
      for (var i = 0; i < rawList.length; i++) {
        var norm = normalizeModel(rawList[i]);
        if (norm) {
          out.push(norm);
        }
      }
      return out;
    },

    parameters: function (input) {
      var sel = input && typeof input === "object" ? input : {};
      var model = findModel(sel.model) || MODELS[0];
      var result = {
        model: model.id,
        modality: model.modality,
        capabilities: model.capabilities.slice(),
        audio_control: model.audio_control
      };

      if (model.modality === "image") {
        var isEdit = sel.capability === "edit" || sel.capability === "inpaint" || sel.capability === "panorama";
        var profiles = isEdit && model.edit_profiles ? model.edit_profiles : (model.image_profiles || []);
        var filtered = profiles.filter(function (p) {
          if (sel.aspect_ratio && p.ratio !== sel.aspect_ratio) { return false; }
          if (sel.resolution && p.resolution !== sel.resolution) { return false; }
          return true;
        });
        result.aspect_ratios = model.aspect_ratios.slice();
        result.resolutions = model.resolutions.slice();
        result.profiles = filtered.length > 0 ? filtered : profiles.slice();
        result.max_input_images = isEdit ? model.max_input_images : 0;
        result.requires_mask = sel.capability === "inpaint" || sel.capability === "panorama";
      } else if (model.modality === "video") {
        var vProfiles = (model.video_profiles || []).filter(function (p) {
          if (typeof sel.seconds === "number" && p.seconds !== sel.seconds) { return false; }
          if (sel.resolution && p.resolution !== sel.resolution) { return false; }
          return true;
        });
        result.durations = model.durations.slice();
        result.resolutions = model.resolutions.slice();
        result.aspect_ratios = vProfiles.length > 0 ? vProfiles[0].aspect_ratios.slice() : model.aspect_ratios.slice();
        result.video_profiles = vProfiles.length > 0 ? vProfiles : model.video_profiles.slice();
        result.supports_audio_toggle = model.audio_control === "toggle";
        result.max_input_images = sel.capability === "first_last_frame"
          ? 2
          : (sel.capability === "video" ? 0 : model.max_input_images);
      } else if (model.modality === "audio") {
        if (model.voices) {
          result.voices = model.voices.slice();
        }
        if (model.durations) {
          result.durations = model.durations.slice();
        }
        result.formats = ["mp3", "wav"];
      }
      return result;
    },

    estimate: function (input) {
      var sel = input && typeof input === "object" ? input : {};
      var model = findModel(sel.model);
      if (!model) {
        return null;
      }
      var count = typeof sel.count === "number" && sel.count > 0 ? Math.min(Math.floor(sel.count), 8) : 1;
      if (model.modality === "image") {
        var unitPrice = sel.resolution === "2K" ? 0.06 : 0.03;
        return {
          amount: roundMoney(unitPrice * count),
          unit: "USD",
          detail: count + "x " + (sel.resolution || "1K") + " image"
        };
      }
      if (model.modality === "video") {
        var secs = typeof sel.seconds === "number" && sel.seconds > 0 ? sel.seconds : 5;
        var perSec = sel.resolution === "1080p" ? 0.12 : 0.07;
        if (sel.generate_audio === true) {
          perSec += 0.02;
        }
        return {
          amount: roundMoney(perSec * secs * count),
          unit: "USD",
          detail: secs + "s " + (sel.resolution || "720p") + (sel.generate_audio ? " + audio" : "")
        };
      }
      if (sel.capability === "speech" || model.id === "generic-speech-v1") {
        var chars = typeof sel.prompt === "string" ? sel.prompt.length : (typeof sel.chars === "number" ? sel.chars : 0);
        return {
          amount: roundMoney(Math.max(0.001, (chars / 1000) * 0.015)),
          unit: "USD",
          detail: chars + " chars speech synthesis"
        };
      }
      if (sel.capability === "music" || model.id === "generic-music-v1") {
        var mSecs = typeof sel.seconds === "number" && sel.seconds > 0 ? sel.seconds : 15;
        return {
          amount: roundMoney(mSecs * 0.005),
          unit: "USD",
          detail: mSecs + "s music track"
        };
      }
      var sSecs = typeof sel.seconds === "number" && sel.seconds > 0 ? sel.seconds : 5;
      return {
        amount: roundMoney(sSecs * 0.004),
        unit: "USD",
        detail: sSecs + "s sound effect"
      };
    },

    submit: function (input) {
      var req = input && typeof input === "object" ? input : {};
      var model = findModel(req.model) || MODELS[0];
      var cap = typeof req.capability === "string" ? req.capability : model.capabilities[0];
      var prompt = typeof req.prompt === "string" ? req.prompt : "";

      if (cap === "edit" || cap === "inpaint" || cap === "panorama") {
        var editBody = {
          model: model.id,
          prompt: prompt,
          images: imagePlaceholders(req.image_count || 1)
        };
        if (req.aspect_ratio) { editBody.aspect_ratio = req.aspect_ratio; }
        if (req.resolution) { editBody.resolution = req.resolution; }
        if (cap === "inpaint" || cap === "panorama" || req.has_mask === true) {
          editBody.mask = { $mask: true };
        }
        return { path: "images/edits", method: "POST", body: editBody };
      }

      if (cap === "image") {
        var imgBody = { model: model.id, prompt: prompt };
        if (req.aspect_ratio) { imgBody.aspect_ratio = req.aspect_ratio; }
        if (req.resolution) { imgBody.resolution = req.resolution; }
        if (typeof req.count === "number") { imgBody.n = req.count; }
        return { path: "images/generations", method: "POST", body: imgBody };
      }

      if (
        cap === "video" ||
        cap === "image_to_video" ||
        cap === "first_last_frame" ||
        cap === "reference_to_video"
      ) {
        var vidBody = {
          model: model.id,
          prompt: prompt,
          seconds: typeof req.seconds === "number" ? req.seconds : 5
        };
        if (req.aspect_ratio) { vidBody.aspect_ratio = req.aspect_ratio; }
        if (req.resolution) { vidBody.resolution = req.resolution; }
        if (typeof req.generate_audio === "boolean") {
          vidBody.generate_audio = req.generate_audio;
        }
        if (cap === "first_last_frame") {
          vidBody.first_frame = { $image: 0 };
          vidBody.last_frame = { $image: 1 };
        } else if (cap === "image_to_video" || cap === "reference_to_video") {
          vidBody.images = imagePlaceholders(req.image_count || 1);
        }
        return { path: "videos/generations", method: "POST", body: vidBody };
      }

      if (cap === "speech") {
        return {
          path: "audio/speech",
          method: "POST",
          body: {
            model: model.id,
            input: prompt,
            voice: typeof req.voice === "string" ? req.voice : "neutral_warm",
            format: typeof req.format === "string" ? req.format : "mp3"
          }
        };
      }

      if (cap === "sound_effect") {
        return {
          path: "audio/sound-effects",
          method: "POST",
          body: {
            model: model.id,
            prompt: prompt,
            seconds: typeof req.seconds === "number" ? req.seconds : 5,
            format: typeof req.format === "string" ? req.format : "mp3"
          }
        };
      }

      if (cap === "music") {
        return {
          path: "audio/music",
          method: "POST",
          body: {
            model: model.id,
            prompt: prompt,
            seconds: typeof req.seconds === "number" ? req.seconds : 30,
            format: typeof req.format === "string" ? req.format : "mp3"
          }
        };
      }

      throw new Error("unsupported capability");
    },

    poll: function (input) {
      var taskId = validTaskId(input && input.taskId);
      if (!taskId) {
        throw new Error("invalid taskId");
      }
      return { path: "tasks/" + taskId, method: "GET" };
    },

    parse: function (input) {
      var data = input && input.data && typeof input.data === "object" ? input.data : {};
      var status = typeof data.status === "string" ? data.status.toLowerCase() : "";
      if (FAILED_STATUSES[status]) {
        return { state: "failed" };
      }
      var result = extractResult(data);
      if (SUCCEEDED_STATUSES[status] && result) {
        return result.url
          ? { state: "succeeded", url: result.url }
          : { state: "succeeded", base64: result.base64 };
      }
      if (!status && result) {
        return result.url
          ? { state: "succeeded", url: result.url }
          : { state: "succeeded", base64: result.base64 };
      }
      var taskId = validTaskId(data.task_id || data.taskId || data.id || (input && input.taskId));
      if ((PENDING_STATUSES[status] || (!status && input && input.kind === "submit")) && taskId) {
        var out = { state: "pending", taskId: taskId };
        if (typeof data.progress === "number" && isFinite(data.progress)) {
          var p = Math.round(data.progress);
          if (p >= 0 && p <= 100) {
            out.progress = p;
          }
        }
        return out;
      }
      return { state: "failed" };
    },

    cancel: function (input) {
      var taskId = validTaskId(input && input.taskId);
      if (!taskId) {
        throw new Error("invalid taskId");
      }
      return { path: "tasks/" + taskId, method: "DELETE" };
    }
  };
})();
