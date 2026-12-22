//! Editable device configuration drafts for design review.
//! Uses the project's real profile format and validators. No provider is contacted.
use super::*;
use paida_generation::{Capability, Credential, Driver, Profile, Workflow, validate_profile};
use serde_json::{Value, from_str, to_string_pretty};

pub const DEFAULTS: [(usize, &str); 6] = [
    (0, "自定义图片接口"),
    (1, "自定义视频接口"),
    (4, "ComfyUI"),
    (5, "Tela"),
    (2, "自定义 HTTP 图片"),
    (3, "自定义 HTTP 视频"),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    New,
    Filter,
}
pub struct Registry {
    pub list: Vec<Entry>,
    pub current: usize,
    pub defaults: [usize; 2],
    pub search: TextEdit,
    pub settings_search: TextEdit,
    pub filter: usize,
    pub scroll: f32,
    pub form_scroll: f32,
    pub sheet: Option<Picker>,
    pub advanced: bool,
}
pub struct Entry {
    pub saved: Profile,
    pub name: TextEdit,
    pub address: TextEdit,
    pub model: TextEdit,
    pub key_ref: TextEdit,
    pub interval: TextEdit,
    pub timeout: TextEdit,
    pub definition: TextEdit,
    pub enabled: bool,
    pub feedback: Option<Result<String, String>>,
    pub fresh: bool,
}
impl Entry {
    fn from_template(profile: Profile) -> Self {
        let key = match &profile.credential {
            Some(Credential::Env(v)) => v.as_str(),
            _ => "",
        };
        let body = match profile.driver {
            Driver::Comfyui => to_string_pretty(&profile.workflow),
            Driver::Custom => to_string_pretty(&profile.http),
            _ => to_string_pretty(&profile.options),
        }
        .unwrap_or_default();
        Self {
            name: TextEdit::new(&profile.name),
            address: TextEdit::new(&profile.base_url),
            model: TextEdit::new(&profile.model),
            key_ref: TextEdit::new(key),
            interval: TextEdit::new(profile.poll_ms.to_string()),
            timeout: TextEdit::new(profile.timeout_seconds.to_string()),
            definition: TextEdit::new(body).with_return_inserts_newline(true),
            enabled: profile.enabled,
            saved: profile,
            feedback: None,
            fresh: false,
        }
    }
    pub fn supports(&self, video: bool) -> bool {
        self.saved.capabilities.iter().any(|c| c.video() == video)
    }
    fn checked(&self) -> Result<Profile, String> {
        let mut p = self.saved.clone();
        p.name = self.name.text.trim().to_owned();
        p.base_url = self.address.text.trim().trim_end_matches('/').to_owned();
        p.model = self.model.text.trim().to_owned();
        p.enabled = self.enabled;
        let var = self.key_ref.text.trim();
        if !var.is_empty()
            && (!var.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
                || !var
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit()))
        {
            return Err("请填写大写的环境变量名，不要填写密钥本身".into());
        }
        p.credential = (!var.is_empty()).then(|| Credential::Env(var.to_owned()));
        p.timeout_seconds = self
            .timeout
            .text
            .trim()
            .parse()
            .map_err(|_| "超时时间需为整数秒")?;
        p.poll_ms = self
            .interval
            .text
            .trim()
            .parse()
            .map_err(|_| "查询间隔需为整数毫秒")?;
        let parse_err =
            |e: serde_json::Error| format!("请检查 JSON 第 {} 行第 {} 列", e.line(), e.column());
        match p.driver {
            Driver::Comfyui => {
                p.workflow = Some(Workflow::import(
                    from_str::<Value>(&self.definition.text).map_err(parse_err)?,
                )?)
            }
            Driver::Custom => p.http = Some(from_str(&self.definition.text).map_err(parse_err)?),
            _ => p.options = from_str(&self.definition.text).map_err(parse_err)?,
        }
        validate_profile(&p)?;
        Ok(p)
    }
}
impl Default for Registry {
    fn default() -> Self {
        let base: paida_generation::Settings =
            from_str(include_str!("../generation/generation.example.json"))
                .expect("shipped profiles");
        let list = DEFAULTS
            .iter()
            .map(|&(i, name)| {
                let mut p = base.services[i].clone();
                p.name = name.to_owned();
                if i < 2 {
                    p.model = if i == 0 {
                        "studio-image"
                    } else {
                        "studio-video"
                    }
                    .into();
                }
                Entry::from_template(p)
            })
            .collect();
        Self {
            list,
            current: 0,
            defaults: [0, 1],
            search: TextEdit::default(),
            settings_search: TextEdit::default(),
            scroll: 0.,
            form_scroll: 0.,
            filter: 0,
            sheet: None,
            advanced: false,
        }
    }
}
impl Registry {
    pub fn entry(&self) -> &Entry {
        &self.list[self.current]
    }
    pub fn edit(&mut self) -> &mut Entry {
        self.list[self.current].feedback = None;
        &mut self.list[self.current]
    }
    pub fn name(&self, i: usize) -> &str {
        &self.list[i].saved.name
    }
    pub fn available(&self, i: usize, video: bool) -> bool {
        let entry = &self.list[i];
        entry.saved.enabled && !entry.fresh && entry.supports(video)
    }
    pub fn capable(&self, video: bool) -> impl Iterator<Item = usize> + '_ {
        (0..self.list.len()).filter(move |&i| self.available(i, video))
    }
    pub fn active(&self, preferred: usize, video: bool) -> usize {
        if self.available(preferred, video) {
            preferred
        } else {
            let def = self.defaults[usize::from(video)];
            if self.available(def, video) {
                def
            } else {
                self.capable(video).next().unwrap_or(def)
            }
        }
    }
    pub fn open(&mut self, i: usize) {
        self.current = i;
        self.form_scroll = 0.;
        self.sheet = None;
        self.advanced = false;
    }
    pub fn add(&mut self, i: usize) {
        let mut p = self.list[i].saved.clone();
        let index = self.list.len();
        p.id = format!("device-{}", index + 1);
        p.name = format!("新服务 {}", index - DEFAULTS.len() + 1);
        p.credential = None;
        p.enabled = true;
        let mut new = Entry::from_template(p);
        new.fresh = true;
        self.list.push(new);
        self.search = TextEdit::default();
        self.filter = 0;
        self.scroll = 99999.;
        self.open(index);
    }
    pub fn check(&mut self, save: bool) {
        let id = self.current;
        let result = self.entry().checked().and_then(|p| {
            if self
                .list
                .iter()
                .enumerate()
                .any(|(i, e)| i != id && e.saved.name == p.name)
            {
                return Err("这个名称已在使用，请换一个名称".into());
            }
            if save {
                let item = self.edit();
                item.saved = p;
                item.fresh = false;
                for video in [false, true] {
                    let k = usize::from(video);
                    self.defaults[k] = self.active(self.defaults[k], video);
                }
                Ok("已保存到本次预览".into())
            } else {
                Ok("格式检查通过，未连接服务".into())
            }
        });
        self.edit().feedback = Some(result);
    }
    pub fn pick_default(&mut self, video: bool) {
        let i = self.current;
        if !self.available(i, video) {
            self.edit().feedback = Some(Err("先保存并启用此服务".into()));
            return;
        }
        self.defaults[usize::from(video)] = i;
        self.edit().feedback = Some(Ok("后续新建时优先使用此服务".into()));
    }
    pub fn matches(&self, entry: &Entry) -> bool {
        let key = self.search.text.trim().to_lowercase();
        let p = &entry.saved;
        let matches = match self.filter {
            1 | 2 => entry.supports(self.filter == 2),
            3 => p.enabled,
            _ => true,
        };
        matches
            && [p.name.as_str(), p.driver.label(), p.model.as_str()]
                .into_iter()
                .any(|name| name.to_lowercase().contains(&key))
    }
}
pub fn medium(video: bool, reference: bool) -> Capability {
    match (video, reference) {
        (true, true) => Capability::ImageToVideo,
        (true, false) => Capability::Video,
        (false, true) => Capability::Edit,
        (false, false) => Capability::Image,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_profiles_use_the_generation_validators_without_connecting() {
        let mut r = Registry::default();
        for item in &r.list {
            if let Err(e) = item.checked() {
                panic!("{}: {e}", item.saved.name)
            }
        }
        let base = r.entry().saved.base_url.clone();
        r.edit().address = TextEdit::new("invalid");
        r.check(true);
        assert!(matches!(r.entry().feedback, Some(Err(_))));
        assert_eq!(base, r.entry().saved.base_url);
        r.add(0);
        assert!(!r.available(r.current, false));
        r.check(true);
        assert!(r.available(r.current, false));
        assert!(!r.available(r.current, true));
        r.pick_default(false);
        assert_eq!(r.defaults, [6, 1]);
        r.edit().enabled = false;
        r.check(true);
        assert_eq!(r.defaults, [0, 1]);
    }
}
