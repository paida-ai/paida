//! A mask or projection lives in the local editor, outside the document
//! revision. Compare the exact editable inputs again before building a command.
use super::*;
use paida_generation::Capability;
use paida_service::{
    Operation as Command,
    operations::{Capture, Retouch, Scene},
};

pub(in crate::studio) struct FrozenPicture {
    id: Id,
    source: PathBuf,
    dims: [u32; 2],
    prompt: String,
    work: Work,
}

pub(in crate::studio) struct PictureApproval<'a> {
    pub picture: &'a FrozenPicture,
    pub service_id: String,
    pub model: Option<String>,
    pub input_fingerprint: String,
    pub revision: u64,
    pub seed: Option<u32>,
}

impl FrozenPicture {
    pub(in crate::studio) fn describes(&self, id: Id, op: Capability, prompt: &str) -> bool {
        self.id == id && self.work.service_capability() == Some(op) && self.prompt == prompt
    }

    fn matches(&self, sheet: &Sheet, work: &Work) -> bool {
        if self.id != sheet.id
            || self.source != sheet.source
            || self.dims != sheet.dims
            || self.prompt != sheet.prompt.text
        {
            return false;
        }
        match (&self.work, work) {
            (
                Work::Retouch {
                    mode: Edit::Inpaint,
                    strokes: saved,
                    base: None,
                    color: saved_color,
                    amount: saved_amount,
                },
                Work::Retouch {
                    mode: Edit::Inpaint,
                    strokes,
                    base: None,
                    color,
                    amount,
                },
            ) => {
                saved_color == color
                    && saved_amount == amount
                    && saved.len() == strokes.len()
                    && saved.iter().zip(strokes).all(|(a, b)| {
                        a.erase == b.erase && a.diameter == b.diameter && a.points == b.points
                    })
            }
            (
                Work::Scene {
                    method: Method::Extend,
                    placement: saved,
                },
                Work::Scene {
                    method: Method::Extend,
                    placement,
                },
            ) => saved == placement,
            _ => false,
        }
    }
}

impl Studio {
    pub(in crate::studio) fn freeze_picture(&self) -> Option<FrozenPicture> {
        let sheet = self.lab.sheet.as_ref()?;
        let work = sheet.work(false);
        work.service_capability()?;
        Some(FrozenPicture {
            id: sheet.id,
            source: sheet.source.clone(),
            dims: sheet.dims,
            prompt: sheet.prompt.text.clone(),
            work,
        })
    }

    /// Build the exact command without executing it. Local tools do not carry
    /// an authorization and cannot consume one left over from a previous edit.
    pub(in crate::studio) fn picture_command(
        &self,
        export: bool,
        approval: Option<&PictureApproval<'_>>,
    ) -> Result<Command, String> {
        let sheet = self.lab.sheet.as_ref().ok_or("请重新打开原图")?;
        if !Lab::valid(sheet, &self.session) {
            return Err("图片已经更换，请重新选择".into());
        }
        let work = sheet.work(export);
        if let Some(grant) = approval {
            if grant.revision != self.session.revision
                || grant.input_fingerprint.is_empty()
                || !grant.picture.matches(sheet, &work)
            {
                return Err("图片、提示词、选区或全景位置已变化，请返回编辑后重新预检".into());
            }
        } else if work.service_capability().is_some() {
            return Err("本次图片修改缺少有效参数，请重新生成".into());
        }
        if let Stage::Edit(p) = &sheet.view
            && p.mask.as_raw().iter().all(|v| *v == 0)
        {
            return Err("请先在图片上涂抹需要修改的区域".into());
        }
        let node_id = sheet.id;
        let service_id = approval.map(|a| a.service_id.clone());
        let model = approval.and_then(|a| a.model.clone());
        let if_input_fingerprint = approval.map(|a| a.input_fingerprint.clone());
        let prompt = Some(sheet.prompt.text.clone());
        let confirm = approval.is_some();
        let seed = approval.and_then(|a| a.seed);
        Ok(match work {
            Work::Retouch {
                mode,
                strokes,
                color,
                amount,
                base: None,
            } => Command::Retouch(Retouch {
                node_id,
                mode,
                strokes,
                color: Some(color),
                amount: Some(amount),
                mask_node_id: None,
                service_id,
                model,
                if_input_fingerprint,
                prompt,
                confirm,
                seed,
            }),
            Work::Retouch { base: Some(_), .. } => return Err("请通过项目节点引用蒙版".into()),
            Work::Scene { placement, method } => Command::Scene(Scene {
                node_id,
                method,
                placement: Some(placement),
                service_id,
                model,
                if_input_fingerprint,
                prompt,
                confirm,
                seed,
            }),
            Work::Photo { camera, aspect } => Command::Capture(Capture {
                node_id,
                camera: Some(camera),
                aspect: Some(aspect),
            }),
        })
    }
}
