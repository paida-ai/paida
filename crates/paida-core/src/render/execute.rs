use super::*;

impl Plan {
    pub(super) fn dimensions(&self) -> Option<Dimensions> {
        match &self.workflow {
            Some(wf) => wf.dimensions,
            None => self.options.size.or(self.profile.size),
        }
    }

    pub(super) fn seconds(&self) -> Option<u32> {
        match &self.workflow {
            Some(wf) => wf.seconds,
            None if self.capability.video() => self.options.seconds.or(self.profile.seconds),
            None => None,
        }
    }

    pub(crate) fn seed_for(&self, take: Id) -> Option<u32> {
        if let Some(plan) = &self.workflow
            && plan.seed_fixed
        {
            return plan.seed;
        }
        self.options.seed.or_else(|| {
            // Some models reserve zero for server-side randomization. Keep
            // the automatic value in the job identical to the submitted seed.
            let minimum = self.workflow.as_ref().and_then(|p| p.seed_min).unwrap_or(0);
            // Shift the whole range. Clamping zero to one would give
            // consecutive take IDs identical seeds at the wrap boundary.
            let span = (u64::from(u32::MAX - minimum) + 1).min(2_147_483_647);
            (self.profile.driver != generation::Driver::Openai)
                .then_some(minimum + (take % span) as u32)
        })
    }

    /// Binds approval to the same endpoint, model, graph version, asset
    /// bytes, local source order and effective prompt, independent of JS/UI.
    pub(crate) fn input_fingerprint(&self) -> Result<String> {
        if self.workflow.is_none() {
            return Ok(String::new());
        }
        let frozen = self.frozen.as_deref().ok_or("预检缺少已核对的图片列表")?;
        let ids = self.sources().map(|(id, _)| *id).collect::<Vec<_>>();
        let key = self.key_for(self.options.seed, frozen);
        let digest = serde_json::to_vec(&(
            "paida-shot-v1",
            self.node,
            &self.profile.id,
            &self.profile.base_url,
            &self.profile.auth_header,
            &self.profile.credential,
            self.options.video_mode,
            ids,
            (
                self.first_frame.as_ref().map(|(id, _)| *id),
                self.last_frame.as_ref().map(|(id, _)| *id),
                self.options.continuity_pack_id,
                self.options.anchor_strength,
                self.options.motion_guidance,
                &self.wire_negative_prompt,
                self.no_onscreen_text,
                &self.options.shot_scale,
                &self.image_roles,
                self.options.performance_mode.filter(|m| !m.is_default()),
                self.options.lip_sync_window,
            ),
            &self.options.text_reference_ids,
            &self.assets.source_fingerprints,
            key,
        ))
        .map_err(|_| "无法核对当前预检参数")?;
        Ok(generation::sha256_hex(&digest))
    }

    pub(crate) fn request_key(&self, root: &Path, seed: Option<u32>) -> Result<String> {
        if let Some(blobs) = &self.frozen {
            return Ok(self.key_for(seed, blobs));
        }
        let mut blobs = Vec::with_capacity(self.originals.len());
        let mut total = self.assets.bytes() as u64;
        for (_, rel) in &self.originals {
            let path = root.join(rel);
            let md = fs::metadata(&path).map_err(|_| "参考图片缺失，未提交")?;
            total = total.saturating_add(md.len());
            if total > 96 * 1024 * 1024 {
                return Err("参考图合计超过 96 MiB，请减少参考".into());
            }
            if self.workflow.is_some() {
                let file = crate::stage::check_safe_existing_file(root, rel)?
                    .ok_or("参考图片缺失，未提交")?;
                blobs.push(crate::stage::read_bounded(&file, references::MAX_BYTES)?);
            } else if md.len() <= 16 * 1024 * 1024 {
                blobs.push(fs::read(&path).map_err(|_| "参考图片不可读，未提交")?);
            } else {
                let sig = format!("{}:{}", rel.to_string_lossy(), md.len());
                blobs.push(sig.into_bytes());
            }
        }
        Ok(self.key_for(seed, &blobs))
    }

    fn key_for(&self, seed: Option<u32>, blobs: &[Vec<u8>]) -> String {
        let base = generation::idempotency_key_with_extras(
            &self.profile.id,
            &self.active_model,
            self.capability,
            &self.wire_prompt,
            self.dimensions(),
            if self.workflow.is_some() {
                self.seconds()
            } else {
                self.options.seconds.or(self.profile.seconds)
            },
            seed,
            blobs,
            self.options.aspect_ratio.as_deref(),
            self.options.resolution.as_deref(),
            self.options.generate_audio,
        );
        generation::workflow_idempotency_key_v3(
            &base,
            self.workflow.as_ref(),
            &self.assets.videos,
            &self.assets.audios,
            self.assets.first_frame.as_deref(),
            self.assets.last_frame.as_deref(),
            self.wire_negative_prompt.as_deref(),
            self.options.anchor_strength,
            self.options.motion_guidance,
            &self.image_roles,
            self.options.performance_mode,
            self.options.lip_sync_window,
        )
    }

    pub fn run(
        self,
        root: &Path,
        take: Id,
        seed: Option<u32>,
        idem_key: String,
        stop: &AtomicBool,
        observer: &Observer<'_>,
    ) -> Result<Generated> {
        if self.capability.video() {
            media::check_helpers()?;
        }
        let mut images = vec![];
        let mut total = self
            .assets
            .videos
            .iter()
            .chain(&self.assets.audios)
            .map(Vec::len)
            .sum::<usize>();
        for (index, (_, file)) in self.originals.iter().enumerate() {
            imagery::check(stop)?;
            let rgba = match &self.frozen {
                Some(files) => imagery::load_bytes(files.get(index).ok_or("审核的参考图不完整")?)?,
                None if self.workflow.is_some() => {
                    let file = crate::stage::check_safe_existing_file(root, file)?
                        .ok_or("参考图片缺失，未提交")?;
                    imagery::load(&file)?
                }
                None => imagery::load(&root.join(file))?,
            };
            let image = encode(&rgba)?;
            total += image.len();
            if total > 96 * 1024 * 1024 {
                return Err("参考图合计超过 96 MiB，请减少参考".into());
            }
            images.push(image);
        }
        let mut encode_anchor =
            |frozen: Option<&Vec<u8>>, slot: Option<&(Id, PathBuf)>| -> Result<Option<Vec<u8>>> {
                let Some((_, rel)) = slot else {
                    return Ok(None);
                };
                imagery::check(stop)?;
                let rgba = match frozen {
                    Some(raw) if !raw.is_empty() => imagery::load_bytes(raw)?,
                    _ => {
                        let file = crate::stage::check_safe_existing_file(root, rel)?
                            .ok_or("起收幅锚点图片缺失，未提交")?;
                        imagery::load(&file)?
                    }
                };
                let encoded = encode(&rgba)?;
                total += encoded.len();
                if total > 96 * 1024 * 1024 {
                    return Err("参考图合计超过 96 MiB，请减少参考".into());
                }
                Ok(Some(encoded))
            };
        let first_frame_png = encode_anchor(self.assets.first_frame.as_ref(), self.first_frame.as_ref())?;
        let anchored_last_png = encode_anchor(self.assets.last_frame.as_ref(), self.last_frame.as_ref())?;
        let model_override =
            (!self.active_model.trim().is_empty()).then(|| self.active_model.clone());
        let last_frame = if self.capability == Capability::FirstLastFrame && images.len() == 2 {
            images.pop()
        } else {
            anchored_last_png
        };
        let workflow = self.trace();
        let seconds = self.seconds();
        let extras = RequestExtras {
            flow: self.workflow.as_ref().map(|wf| wf.selection.clone()),
            videos: self.assets.videos,
            audios: self.assets.audios,
            model_override: model_override.clone(),
            aspect_ratio: self.options.aspect_ratio.clone(),
            resolution: self.options.resolution.clone(),
            generate_audio: self.options.generate_audio,
            first_frame: first_frame_png,
            last_frame,
            negative_prompt: self.wire_negative_prompt,
            anchor_strength: self.options.anchor_strength,
            motion_guidance: self.options.motion_guidance,
            image_roles: self.image_roles,
            performance_mode: self.options.performance_mode,
            lip_sync_window: self.options.lip_sync_window,
            idempotency_key: Some(idem_key),
        };
        let input = Input {
            capability: self.capability,
            prompt: self.wire_prompt,
            images,
            mask: None,
            seed,
            seconds,
            dimensions: self.options.size,
        };
        let prepare = |receipt: &generation::Receipt| {
            crate::jobs::journal::ownership::prepare(root, take, receipt);
        };
        let bytes = generation::generate_with_local_receipt(
            &self.profile,
            input,
            Some(&extras),
            stop,
            observer,
            if self.frozen.is_some() {
                Some(&prepare)
            } else {
                None
            },
        )
        .map_err(|e| e.message)?;
        let media = materialize_media(root, self.capability, &bytes, take, stop)?;
        let mut references: Vec<Id> = self.originals.iter().map(|(i, _)| *i).collect();
        if let Some((f, _)) = &self.first_frame {
            references.push(*f);
        }
        if let Some((l, _)) = &self.last_frame {
            references.push(*l);
        }
        let origin = Origin {
            service_id: self.profile.id,
            workflow,
            model: model_override,
            capability: self.capability,
            seed,
            references,
            text_reference_ids: self.options.text_reference_ids,
            continuity: self.continuity,
        };
        Ok(Generated {
            node: self.node,
            originals: self
                .originals
                .into_iter()
                .chain(self.first_frame)
                .chain(self.last_frame)
                .chain(self.assets.paths)
                .collect(),
            prior: self.prior,
            previous_prompt: self.previous_prompt,
            origin,
            prompt: self.prompt,
            media,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_id_at_the_modulus_boundary_cannot_choose_a_reserved_seed() {
        let mut entry =
            generation::ModelEntry::new("film".into(), generation::ModelModality::Video);
        entry.enable_tela_h3();
        let mut provider = Profile::new(generation::Driver::Tela, "local".into());
        provider.name = "Local studio".into();
        provider.models = vec![entry];
        provider.sync_capabilities_from_models();
        let mut s = Session::default();
        s.services = generation::Catalogue::new(generation::Settings {
            version: 1,
            services: vec![provider],
            defaults: [(Capability::Video, "local".into())].into(),
        })
        .unwrap();
        let id = s.create(Kind::Video, [0., 0.], "片段", "").unwrap();
        let plan = s
            .plan_from_inputs(id, Kind::Video, "推镜", Options::default())
            .unwrap();
        assert_eq!(plan.seed_for(2_147_483_647), Some(1));
        assert_eq!(plan.seed_for(2_147_483_648), Some(2));
    }
}
