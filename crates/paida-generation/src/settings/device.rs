//! The private device document owns executable settings at model scope.
//! The runtime keeps an index for fast selection. The public ModelEntry
//! can safely be serialized on its own without graph data or bindings.
use super::*;
use std::collections::BTreeSet;

// Keep a single strict serde field list, including defaults for legacy
// connections. Remote derive checks these against the runtime struct.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Profile", deny_unknown_fields)]
struct DeviceFields {
    id: String,
    name: String,
    driver: Driver,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<ProviderKind>,
    base_url: String,
    #[serde(default)]
    model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    models: Vec<ModelEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preset_id: Option<String>,
    capabilities: Vec<Capability>,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credential: Option<Credential>,
    #[serde(default = "header")]
    auth_header: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    http: Option<HttpMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workflow: Option<Workflow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    workflows: Vec<crate::flow::WorkflowPreset>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    options: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<Dimensions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_references: Option<usize>,
    #[serde(default = "timeout")]
    timeout_seconds: u64,
    #[serde(default = "poll")]
    poll_ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    download_origins: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin: Option<PluginSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat_protocol: Option<crate::chat::ChatProtocol>,
}

impl Serialize for Profile {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        if self.workflows.is_empty() {
            return DeviceFields::serialize(self, serializer);
        }
        check_owners(self).map_err(serde::ser::Error::custom)?;
        let mut raw = DeviceFields::serialize(self, serde_json::value::Serializer)
            .map_err(serde::ser::Error::custom)?;
        nest_routes(&mut raw, self).map_err(serde::ser::Error::custom)?;
        raw.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Profile {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let mut raw = Value::deserialize(deserializer)?;
        read_routes(&mut raw).map_err(serde::de::Error::custom)?;
        let profile = DeviceFields::deserialize(raw).map_err(serde::de::Error::custom)?;
        if !profile.workflows.is_empty() {
            check_owners(&profile).map_err(serde::de::Error::custom)?;
        }
        Ok(profile)
    }
}

/// A stale or duplicate association is an error; it cannot be silently
/// reassigned to the first model in the device or dropped during a save.
fn check_owners(p: &Profile) -> Result<()> {
    if p.driver != Driver::Comfyui || p.workflows.len() > 256 {
        return Err("模型工作流仅用于 ComfyUI，且每个连接不能超过 256 个版本".into());
    }
    let mut owners = BTreeSet::new();
    if p.models.is_empty() {
        owners.insert(p.model.trim());
    } else {
        for m in &p.models {
            if !owners.insert(m.id.as_str()) {
                return Err("模型编号重复，无法判断工作流归属".into());
            }
        }
    }
    let mut revisions = BTreeSet::new();
    for wf in &p.workflows {
        if wf.model_id.trim().is_empty() || !owners.contains(wf.model_id.as_str()) {
            return Err("工作流必须归属于当前连接中已声明的模型".into());
        }
        if !revisions.insert((&wf.model_id, &wf.variant_id, wf.version)) {
            return Err("同一模型的工作流标识和版本重复".into());
        }
    }
    Ok(())
}

fn nest_routes(raw: &mut Value, p: &Profile) -> Result<()> {
    let mut grouped = BTreeMap::<String, Vec<Value>>::new();
    let Some(Value::Array(rows)) = raw.as_object_mut().and_then(|o| o.remove("workflows")) else {
        return Err("设备设置缺少模型工作流".into());
    };
    for row in rows {
        let owner = row["model_id"].as_str().ok_or("工作流缺少模型归属")?;
        grouped.entry(owner.to_owned()).or_default().push(row);
    }
    if p.models.is_empty() {
        // Upgrade earlier single-model previews without guessing a new ID.
        let modality = if p.capabilities.iter().any(|cap| cap.video()) {
            ModelModality::Video
        } else {
            ModelModality::Image
        };
        let mut model = ModelEntry::new(p.model.trim().to_owned(), modality);
        model.capabilities = p.capabilities.clone();
        model.max_input_images = p.max_references;
        raw["models"] = json!([model]);
    }
    for model in raw["models"].as_array_mut().ok_or("设备设置缺少模型列表")? {
        let id = model["id"].as_str().ok_or("模型缺少标识")?;
        if let Some(rows) = grouped.remove(id) {
            model["workflows"] = Value::Array(rows);
        }
    }
    if !grouped.is_empty() {
        return Err("未能确认工作流的模型归属".into());
    }
    Ok(())
}

fn read_routes(raw: &mut Value) -> Result<()> {
    let Some(obj) = raw.as_object_mut() else {
        return Err("连接配置必须是对象".into());
    };
    let old_ids = obj
        .get("workflows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row["model_id"].as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>();
    let mut incoming = Vec::new();
    for model in obj
        .get_mut("models")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let Some(rows) = model.as_object_mut().and_then(|m| m.remove("workflows")) else {
            continue;
        };
        let Value::Array(rows) = rows else {
            return Err("模型内部的工作流必须是列表".into());
        };
        let owner = model["id"].as_str().ok_or("模型缺少标识")?;
        if !rows.is_empty() && old_ids.contains(owner) {
            return Err("同一模型不能同时在连接和模型内定义工作流".into());
        }
        for mut row in rows {
            let fields = row.as_object_mut().ok_or("工作流配置必须是对象")?;
            if let Some(id) = fields.get("model_id") {
                if id.as_str() != Some(owner) {
                    return Err("工作流与所属模型标识不一致".into());
                }
            } else {
                fields.insert("model_id".into(), Value::from(owner));
            }
            incoming.push(row);
        }
    }
    if !incoming.is_empty() {
        obj.entry("workflows")
            .or_insert_with(|| Value::Array(vec![]))
            .as_array_mut()
            .ok_or("工作流必须是列表")?
            .extend(incoming);
    }
    Ok(())
}
