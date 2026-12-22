//! Device preferences and a small list of explicit opens. No project data,
//! provider settings, authorization flags, credentials or job payloads.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Device {
    appearance: String,
    reduce_motion: bool,
    recent: Vec<PathBuf>,
}

fn file() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PAIDA_DESKTOP_STATE").map(PathBuf::from) {
        return path.is_absolute().then_some(path);
    }
    if cfg!(any(test, feature = "verify")) {
        return None;
    }
    #[cfg(target_os = "macos")]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let dir = PathBuf::from(std::env::var_os("APPDATA")?);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".config")))?;
    dir.is_absolute()
        .then(|| dir.join("Paida").join("desktop.json"))
}

fn write(path: &Path, state: &Device) -> io::Result<()> {
    let temp = path.with_extension(format!("tmp-{}", crate::project::uid()));
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("无效的偏好目录"))?,
    )?;
    let data = serde_json::to_vec_pretty(state)?;
    let mut stream = fs::File::create_new(&temp)?;
    let result = stream.write_all(&data).and_then(|_| stream.sync_all());
    drop(stream);
    if let Err(e) = result.and_then(|_| fs::rename(&temp, path)) {
        let _ = fs::remove_file(temp);
        return Err(e);
    }
    Ok(())
}

impl Shell {
    pub(crate) fn load_device(&mut self) {
        self.device = file();
        if let Some(device) = self.device.as_deref()
            && let Ok(raw) = fs::read(device)
            && let Ok(state) = serde_json::from_slice::<Device>(&raw)
        {
            self.appearance = Appearance::parse(&state.appearance);
            self.reduce = state.reduce_motion;
            self.recent = state
                .recent
                .into_iter()
                .filter(|p| p.is_absolute())
                .take(12)
                .collect();
        }
    }
    pub(super) fn save_device(&mut self) {
        let Some(path) = self.device.as_deref() else {
            return;
        };
        let state = Device {
            appearance: self.appearance.key().into(),
            reduce_motion: self.reduce,
            recent: self.recent.clone(),
        };
        self.save_error = write(path, &state).is_err();
    }
}
