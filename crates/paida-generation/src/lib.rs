//! External generation protocols. UI, MCP and the headless host use the same
//! capability checks. The only inputs from projects are data, never URLs.
mod client;
mod comfy;
mod compatible;
mod custom;
mod secrets;
mod settings;
mod template;
pub use client::{generate, probe};
pub use comfy::Workflow;
pub use custom::{Encoding, HttpMapping};
use schemars::JsonSchema;
pub use secrets::Credential;
use serde::{Deserialize, Serialize};
pub use settings::{
    Capability, Catalogue, Driver, Profile, Settings, config_path, validate_profile,
};
use std::sync::atomic::{AtomicBool, Ordering};
pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}
impl Dimensions {
    pub fn checked(self) -> Result<Self> {
        if !(32..=16384).contains(&self.width)
            || !(32..=16384).contains(&self.height)
            || u64::from(self.width) * u64::from(self.height) > 36_000_000
        {
            return Err("画幅需为 32 至 16384 像素，总像素不超过 3600 万".into());
        }
        Ok(self)
    }
}
/// PNG bytes are always prepared by the project owner. Masks use white to edit.
pub struct Input {
    pub capability: Capability,
    pub prompt: String,
    pub dimensions: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub seed: Option<u32>,
    pub images: Vec<Vec<u8>>,
    pub mask: Option<Vec<u8>>,
}

#[derive(Default, Clone)]
pub struct Progress {
    pub stage: &'static str,
    pub percent: Option<u8>,
    pub external_id: Option<String>,
}
pub type Observer<'a> = dyn Fn(Progress) + Send + Sync + 'a;
pub(crate) fn check_stop(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err("已停止接收结果，外部服务可能仍在执行".into());
    }
    Ok(())
}
pub fn validate_inputs(
    service: &Profile,
    capability: Capability,
    prompt: &str,
    count: usize,
    size: Option<Dimensions>,
    seconds: Option<u32>,
) -> Result<()> {
    if !service.enabled || !service.capabilities.contains(&capability) {
        return Err(format!("此服务不支持{}", capability.label()));
    }
    if prompt.trim().is_empty() || prompt.len() > 8192 {
        return Err("请输入不超过 8192 字节的生成提示词".into());
    }
    if let Some(size) = size {
        size.checked()?;
    }
    if seconds.is_some_and(|s| !capability.video() || !(1..=600).contains(&s)) {
        return Err("视频时长应在 1 到 600 秒之间".into());
    }
    if count > service.reference_limit() {
        return Err(format!(
            "此服务最多接受 {} 张参考图，已选择 {count} 张",
            service.reference_limit()
        ));
    }
    let valid = match capability {
        Capability::Image | Capability::Video => count == 0,
        Capability::Edit | Capability::ImageToVideo => count > 0,
        Capability::Inpaint | Capability::Panorama => count == 1,
    };
    if !valid {
        return Err("参考图数量与生成方式不匹配".into());
    }

    if capability.video()
        && service.options.contains_key("frames")
        && seconds.or(service.seconds).is_some()
    {
        return Err("请在帧数和秒数中只指定一项".into());
    }
    // Resolve templates before reserving a task or sending any media. Values here
    // stand in for fields supplied later by the worker, never a real credential.
    if matches!(service.driver, Driver::Comfyui | Driver::Custom) {
        let test = Input {
            capability,
            prompt: prompt.into(),
            dimensions: size,
            seconds,
            seed: Some(0),
            images: vec![Vec::new(); count],
            mask: capability.mask().then(Vec::new),
        };
        let names = vec!["input".to_owned(); count];
        let dry = template::Bindings {
            profile: service,
            input: &test,
            images: &names,
            mask: test.mask.as_ref().map(|_| "mask"),
        };
        if service.driver == Driver::Comfyui {
            let flow = service.workflow.as_ref().ok_or("未指定 ComfyUI 工作流")?;
            let graph = flow.prepare(capability, count, true)?;
            comfy::fill(graph, &dry)?;
        } else {
            let mapping = service.http.as_ref().ok_or("未提供服务映射")?;
            let mut keys = Vec::new();
            template::variables(&mapping.body, &mut keys);
            if (0..count).any(|i| !template::uses_reference(&keys, i)) {
                return Err("接口未绑定全部参考图，未提交".into());
            }
            dry.fill(&mapping.body)?;
        }
    }
    Ok(())
}
