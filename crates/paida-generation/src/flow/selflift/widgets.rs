//! Exact scalar layouts for supported editor nodes. Only recognized input
//! fields and links survive conversion. Never copy plugin metadata or previews.
use super::*;

fn reference(key: &str) -> bool {
    for (name, limit) in [("image", 9), ("video", 3), ("audio", 3)] {
        if let Some(index) = key.strip_prefix(&format!("ref_{name}s.ref_{name}_"))
            && index.len() == 1
            && index.parse::<usize>().is_ok_and(|i| i < limit)
        {
            return true;
        }
    }
    false
}

fn inputs(class: &str) -> &'static str {
    match class {
        "BasicScheduler"
        | "BlockSparseAttention"
        | "ModelAttentionBackend"
        | "MiniMaxChunkFeedForward"
        | "MiniMaxLowVRAMAttention"
        | "LoraLoaderModelOnly" => "model",
        "ComfyMathExpression" => "values.a",
        "MiniMaxH3ReferenceToVideo" => "clip prompt width height length vae audio_vae",
        "SelfLiftAvatarH3Sampler" => {
            "low_res_model positive negative vae latent_image sampler sigmas"
        }
        "H3SigmaRefiner" => "sigmas",
        "VAEDecode" | "VAEDecodeAudio" => "samples vae",
        "VHS_VideoCombine" => "images audio",
        _ => "",
    }
}

pub(super) fn socket(class: &str, key: &str) -> bool {
    inputs(class).split_whitespace().any(|k| k == key)
        || class == "MiniMaxH3ReferenceToVideo" && reference(key)
        || class == "SelfLiftAvatarH3Sampler" && key == "high_res_model"
}

fn scalar(value: &Value) -> bool {
    value.is_boolean()
        || value.is_number()
        || value.as_str().is_some_and(|s| {
            s.len() <= 512
                && !s.contains("..")
                && !s.contains(['{', '}', '\\', '\0', '\r', '\n'])
                && !s.contains("://")
                && !s.starts_with(['/', '~'])
                && !s.starts_with("data:")
        })
}

fn named(values: &Value, names: &str, args: &mut Fields) -> Option<()> {
    for k in names.split_whitespace() {
        let value = &values[k];
        if !scalar(value) || args.insert(k.into(), value.clone()).is_some() {
            return None;
        }
    }
    Some(())
}

fn widget_names(n: &Value) -> Option<Vec<&str>> {
    let mut names = vec![];
    for port in n["inputs"].as_array().into_iter().flatten() {
        if !port["widget"].is_null() {
            let key = port["name"].as_str()?;
            if key != port["widget"]["name"].as_str()? {
                return None;
            }
            names.push(key);
        }
    }
    Some(names)
}

fn regular(class: &str) -> Option<&'static str> {
    Some(match class {
        "CLIPLoader" => "clip_name type device",
        "VAELoader" => "vae_name",
        "UNETLoader" => "unet_name weight_dtype",
        "BasicScheduler" => "scheduler steps denoise",
        "KSamplerSelect" => "sampler_name",
        "PrimitiveFloat" => "value",
        "ComfyMathExpression" => "expression",
        "ModelAttentionBackend" => "attention",
        "MiniMaxLowVRAMAttention" => "head_chunks",
        "MiniMaxChunkFeedForward" => "chunks seq_threshold",
        "H3SigmaRefiner" => "extra_steps start_at_sigma end_at_sigma spacing",
        "VAEDecode" | "VAEDecodeAudio" => "",
        _ => return None,
    })
}

pub(super) fn decode(class: &str, n: &Value, args: &mut Fields) -> Option<()> {
    if inputs(class)
        .split_whitespace()
        .any(|k| !args.contains_key(k))
    {
        return None;
    }
    let v = &n["widgets_values"];
    match class {
        "VAEDecode" | "VAEDecodeAudio" if v.is_null() => return Some(()),
        "LoadImage" | "LoadAudio" | "PrimitiveStringMultiline" => {
            let key = match class {
                "LoadImage" => "image",
                "LoadAudio" => "audio",
                _ => "value",
            };
            args.insert(key.into(), json!(""));
            return Some(());
        }
        "VHS_LoadVideo" if v["force_size"] == "Disabled" => {
            args.insert("video".into(), json!(""));
            return named(
                v,
                "force_rate custom_width custom_height frame_load_cap skip_first_frames select_every_nth format",
                args,
            );
        }
        "VHS_VideoCombine"
            if v["save_output"] == true
                && v["pingpong"] == false
                && v["format"] == "video/h264-mp4"
                && v["loop_count"] == 0
                && v["frame_rate"].as_f64() == Some(24.) =>
        {
            args.insert("filename_prefix".into(), json!("Paida"));
            args.insert("save_metadata".into(), json!(false));
            return named(
                v,
                "frame_rate loop_count format pix_fmt crf trim_to_audio pingpong save_output",
                args,
            );
        }
        _ => {}
    }
    let mut names = widget_names(n)?;
    let values = v.as_array()?;
    let layout = match class {
        "SelfLiftAvatarH3Sampler"
            if values.len() == 18
                && values[16] == ""
                && values[17] == ""
                && matches!(
                    values[1].as_str(),
                    Some("fixed" | "randomize" | "increment" | "decrement")
                ) =>
        {
            names.insert(usize::min(1, names.len()), "_");
            names.extend(["_", "_"]);
            "seed _ cfg transition_step lowres_scale rho w_min w_max upscaler_model highres_tiling tiling_mode tiling_tiles tiling_axis highres_tiling_mode highres_token_chunk highres_weight_cache_gb _ _"
        }
        "BlockSparseAttention" if v[0] == "sol-attn" => {
            names.insert(usize::min(1, names.len()), "selection.tau");
            "selection selection.tau start_percent end_percent dense_blocks min_tokens extra_tokens sink_conditioning verbose"
        }
        "ResolutionSelector" if names.last() == Some(&"preview") => {
            names.pop();
            "aspect_ratio megapixels multiple"
        }
        "MiniMaxH3ReferenceToVideo" => "prompt width height length ref_image_size",
        "LoraLoaderModelOnly"
            if names.is_empty() && values.len() == 2 && v[0].is_string() && v[1].is_number() =>
        {
            // Version 0.4 legacy node without serialized widget descriptors.
            names.extend(["lora_name", "strength_model"]);
            "lora_name strength_model"
        }
        _ => regular(class)?,
    };
    if !layout.split_whitespace().eq(names.iter().copied()) || names.len() != values.len() {
        return None;
    }
    for (key, value) in names.into_iter().zip(values) {
        if key == "_" || (class == "MiniMaxH3ReferenceToVideo" && args.contains_key(key)) {
            continue;
        }
        if !scalar(value) || args.contains_key(key) {
            return None;
        }
        let field = if key == "seed" {
            // Use a small placeholder. The actual seed comes from the model
            // policy and is frozen with the paid request, never a prior take.
            json!(1)
        } else {
            value.clone()
        };
        args.insert(key.into(), field);
    }
    Some(())
}
