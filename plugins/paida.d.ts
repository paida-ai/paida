// TypeScript reference contract for Paida native creative provider v1 plugins.
// Matches crates/paida-plugin-spec/contract.json (contractVersion: "1.0.0", apiVersion: 1).
// Reference-only declarations: no Node.js, bundler, or compiler is required at runtime.

export type PaidaApiVersion = 1;

export type PaidaHttpMethod = "GET" | "POST" | "DELETE";

export type PaidaModelModality = "text" | "audio" | "image" | "video";

export type PaidaModelSource = "manual" | "catalog";

export type PaidaAudioControl = "toggle" | "always_on" | "unsupported" | "unknown";

export type PaidaCapability =
  | "chat"
  | "speech"
  | "music"
  | "sound_effect"
  | "image"
  | "edit"
  | "inpaint"
  | "panorama"
  | "video"
  | "image_to_video"
  | "first_last_frame"
  | "reference_to_video";

export type PaidaParseKind = "submit" | "poll";

export type PaidaHookName =
  | "modelsRequest"
  | "parseModels"
  | "parameters"
  | "estimate"
  | "submit"
  | "poll"
  | "parse"
  | "cancel";

export interface PaidaDimensions {
  width: number;
  height: number;
}

export interface PaidaImageSizeProfile {
  ratio: string;
  resolution: string;
  dimensions: PaidaDimensions;
}

export interface PaidaEditSizeProfile {
  ratio: string;
  resolution: string;
  dimensions: PaidaDimensions;
  max_inputs?: number;
}

export interface PaidaVideoProfile {
  seconds: number;
  resolution: string;
  aspect_ratios?: string[];
}

export interface PaidaTextModel {
  protocol?: string;
  supports_vision?: boolean;
  supports_tools?: boolean;
  context_window?: number;
  max_output_tokens?: number;
}

/**
 * Model descriptor matching `paida_generation::ModelEntry` wire JSON.
 * `parseModels` and `manifest.models` require unique non-empty `id` strings
 * (at most 256 models).
 */
export interface PaidaModelDescriptor {
  id: string;
  label?: string;
  modality?: PaidaModelModality;
  source?: PaidaModelSource;
  capabilities?: PaidaCapability[];
  audio_control?: PaidaAudioControl;
  aspect_ratios?: string[];
  resolutions?: string[];
  image_profiles?: PaidaImageSizeProfile[];
  edit_profiles?: PaidaEditSizeProfile[];
  /** Discrete durations in seconds (1..=600) for video, sound_effect, or music models. */
  durations?: number[];
  max_input_images?: number;
  max_input_videos?: number;
  unlisted?: boolean;
  text_model?: PaidaTextModel;
  voices?: string[];
  video_profiles?: PaidaVideoProfile[];
}

export interface PaidaImagePlaceholder {
  $image: number;
}

export interface PaidaMaskPlaceholder {
  $mask: true;
}

export type PaidaBodyPlaceholder = PaidaImagePlaceholder | PaidaMaskPlaceholder;

export type PaidaJsonPrimitive = string | number | boolean | null;
export type PaidaJsonValue =
  | PaidaJsonPrimitive
  | PaidaBodyPlaceholder
  | PaidaJsonObject
  | PaidaJsonValue[];
export interface PaidaJsonObject {
  [key: string]: PaidaJsonValue;
}

/**
 * Relative HTTP request plan returned by `modelsRequest`, `submit`, `poll`, or `cancel`.
 * Paths must be strictly relative to the operator-configured base URL.
 * Headers, credentials, auth query keys, base URLs, redirects, and proxies are forbidden.
 */
export interface PaidaRequestPlan<M extends PaidaHttpMethod = PaidaHttpMethod> {
  path: string;
  method: M;
  query?: Record<string, string>;
  body?: M extends "POST" ? PaidaJsonObject : undefined;
}

export interface PaidaQuote {
  amount: number;
  unit: string;
  detail?: string;
}

export type PaidaTaskState =
  | { state: "pending"; taskId: string; progress?: number }
  | { state: "succeeded"; url: string; base64?: never }
  | { state: "succeeded"; base64: string; url?: never }
  | { state: "failed" };

export interface PaidaModelsRequestInput {
  modality?: PaidaModelModality;
  [key: string]: PaidaJsonValue | undefined;
}

export interface PaidaParseModelsInput {
  data: PaidaJsonValue;
}

export interface PaidaParametersInput {
  model?: string;
  capability?: PaidaCapability;
  aspect_ratio?: string;
  resolution?: string;
  seconds?: number;
  [key: string]: PaidaJsonValue | undefined;
}

export interface PaidaEstimateInput {
  model?: string;
  capability?: PaidaCapability;
  prompt?: string;
  chars?: number;
  count?: number;
  seconds?: number;
  resolution?: string;
  generate_audio?: boolean;
  [key: string]: PaidaJsonValue | undefined;
}

export interface PaidaSubmitInput {
  model?: string;
  capability?: PaidaCapability;
  prompt?: string;
  aspect_ratio?: string;
  resolution?: string;
  count?: number;
  seconds?: number;
  generate_audio?: boolean;
  image_count?: number;
  has_mask?: boolean;
  voice?: string;
  format?: string;
  [key: string]: PaidaJsonValue | undefined;
}

export interface PaidaTaskIdInput {
  taskId: string;
  [key: string]: PaidaJsonValue | undefined;
}

export interface PaidaParseInput {
  data: PaidaJsonValue;
  kind: PaidaParseKind;
  taskId?: string;
}

/**
 * Pure-data plugin interface assigned to `globalThis.paida`.
 * Runs in an isolated QuickJS sandbox per call with no network, filesystem,
 * timers, promises, clocks, eval, module loading, host callbacks, or credentials.
 */
export interface PaidaProvider {
  readonly apiVersion: PaidaApiVersion;
  readonly id: string;
  readonly name: string;
  readonly version?: string;
  readonly description?: string;
  readonly models: PaidaModelDescriptor[];

  modelsRequest(input: PaidaModelsRequestInput): PaidaRequestPlan<"GET">;
  parseModels(input: PaidaParseModelsInput): PaidaModelDescriptor[];
  parameters(input: PaidaParametersInput): PaidaJsonObject;
  /** May return `null` when pricing metadata is unavailable for the selected model/request. */
  estimate(input: PaidaEstimateInput): PaidaQuote | null;
  submit(input: PaidaSubmitInput): PaidaRequestPlan<"POST">;
  poll(input: PaidaTaskIdInput): PaidaRequestPlan<"GET">;
  parse(input: PaidaParseInput): PaidaTaskState;
  cancel?(input: PaidaTaskIdInput): PaidaRequestPlan<"DELETE">;
}

declare global {
  var paida: PaidaProvider;
}
