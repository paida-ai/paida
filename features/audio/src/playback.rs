//! Real decoded WAV playback engine backed by `rune::AudioClip` and
//! `rune::AudioClipPlayer`. Decodes once per active `(node_id, asset_id, path)`
//! and never launches external OS audio binaries or dummy timers.
use rune::{AudioClip, AudioClipPlayer, AudioEvent, AudioOutputError, AudioOutputState, Waker};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub const MAX_AUDIO_FILE_BYTES: u64 = 128 * 1024 * 1024;

/// Stable identity for one loaded project audio asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioTarget {
    pub node_id: u64,
    pub asset_id: u64,
    pub path: PathBuf,
}

/// Observable playback state for one audio target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioPlayState {
    Idle,
    Playing,
    Paused,
    Ended,
    Failed(String),
}

struct Loaded {
    target: AudioTarget,
    range: Option<(Option<u32>, Option<u32>, bool)>,
    player: AudioClipPlayer,
    duration_ms: u64,
    state: AudioPlayState,
    last_pos_ms: u64,
}

struct ScrubState {
    node_id: u64,
    asset_id: u64,
    origin_ratio: f32,
    current_ratio: f32,
    was_playing: bool,
}

/// Window-owned audio playback engine. Holds at most one active decoded clip
/// player so project tabs and videos never overlap audio.
pub struct AudioEngine {
    loaded: Option<Loaded>,
    error: Option<(u64, u64, String)>,
    muted: bool,
    scrub: Option<ScrubState>,
    hover: Option<(u64, u64, f32)>,
    silent_for_tests: bool,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            loaded: None,
            error: None,
            muted: false,
            scrub: None,
            hover: None,
            silent_for_tests: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_silent() -> Self {
        Self {
            silent_for_tests: true,
            ..Self::new()
        }
    }

    /// Switches playback to headless silent output (used by desktop UI tests).
    pub fn set_silent_output(&mut self, silent: bool) {
        self.silent_for_tests = silent;
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn active_target(&self) -> Option<&AudioTarget> {
        self.loaded.as_ref().map(|l| &l.target)
    }

    pub fn active_range(&self) -> Option<(Option<u32>, Option<u32>, bool)> {
        self.loaded.as_ref().and_then(|l| l.range)
    }

    pub fn is_playing_asset(&self, node_id: u64, asset_id: u64) -> bool {
        self.loaded.as_ref().is_some_and(|l| {
            l.target.node_id == node_id
                && l.target.asset_id == asset_id
                && matches!(l.state, AudioPlayState::Playing)
        })
    }

    pub fn is_playing_range(
        &self,
        node_id: u64,
        asset_id: u64,
        start_ms: Option<u32>,
        end_ms: Option<u32>,
        phone_filter: bool,
    ) -> bool {
        let want = if start_ms.is_none() && end_ms.is_none() && !phone_filter {
            None
        } else {
            Some((start_ms, end_ms, phone_filter))
        };
        self.loaded.as_ref().is_some_and(|l| {
            l.target.node_id == node_id
                && l.target.asset_id == asset_id
                && l.range == want
                && matches!(l.state, AudioPlayState::Playing)
        })
    }

    pub fn is_any_playing(&self) -> bool {
        self.loaded
            .as_ref()
            .is_some_and(|l| matches!(l.state, AudioPlayState::Playing))
    }

    pub fn hover_ratio(&self, node_id: u64, asset_id: u64) -> Option<f32> {
        self.hover
            .filter(|(n, a, _)| *n == node_id && *a == asset_id)
            .map(|(_, _, r)| r)
    }

    pub fn set_hover(&mut self, node_id: u64, asset_id: u64, ratio: Option<f32>) {
        match ratio {
            Some(r) if r.is_finite() => {
                self.hover = Some((node_id, asset_id, r.clamp(0., 1.)));
            }
            _ if self
                .hover
                .is_some_and(|(n, a, _)| n == node_id && a == asset_id) =>
            {
                self.hover = None;
            }
            _ => {}
        }
    }

    pub fn state_for(&self, node_id: u64, asset_id: u64) -> AudioPlayState {
        if let Some((n, a, msg)) = &self.error
            && *n == node_id
            && *a == asset_id
        {
            return AudioPlayState::Failed(msg.clone());
        }
        let Some(loaded) = &self.loaded else {
            return AudioPlayState::Idle;
        };
        if loaded.target.node_id == node_id && loaded.target.asset_id == asset_id {
            loaded.state.clone()
        } else {
            AudioPlayState::Idle
        }
    }

    pub fn position_ms(&self, node_id: u64, asset_id: u64, duration_ms: u64) -> u64 {
        if let Some(s) = &self.scrub
            && s.node_id == node_id
            && s.asset_id == asset_id
        {
            return ((duration_ms as f64) * f64::from(s.current_ratio)).round() as u64;
        }
        let Some(loaded) = &self.loaded else {
            return 0;
        };
        if loaded.target.node_id != node_id || loaded.target.asset_id != asset_id {
            return 0;
        }
        if matches!(loaded.state, AudioPlayState::Ended) {
            return duration_ms.max(loaded.duration_ms);
        }
        player_position_ms(&loaded.player, duration_ms.max(loaded.duration_ms))
    }

    pub fn progress_ratio(&self, node_id: u64, asset_id: u64, duration_ms: u64) -> f32 {
        if let Some(s) = &self.scrub
            && s.node_id == node_id
            && s.asset_id == asset_id
        {
            return s.current_ratio;
        }
        if duration_ms == 0 {
            return 0.;
        }
        let ms = self.position_ms(node_id, asset_id, duration_ms);
        (ms as f32 / duration_ms as f32).clamp(0., 1.)
    }

    pub fn record_error(&mut self, node_id: u64, asset_id: u64, msg: impl Into<String>) {
        if self
            .loaded
            .as_ref()
            .is_some_and(|l| l.target.node_id == node_id && l.target.asset_id == asset_id)
        {
            self.stop();
        }
        self.error = Some((node_id, asset_id, msg.into()));
    }

    pub fn clear_error(&mut self, node_id: u64, asset_id: u64) {
        if self
            .error
            .as_ref()
            .is_some_and(|(n, a, _)| *n == node_id && *a == asset_id)
        {
            self.error = None;
        }
    }

    pub fn stop(&mut self) {
        self.scrub = None;
        if let Some(loaded) = self.loaded.take() {
            loaded.player.stop();
        }
    }

    pub fn pause(&mut self) {
        if let Some(loaded) = &mut self.loaded
            && matches!(loaded.state, AudioPlayState::Playing)
        {
            loaded.player.pause();
            loaded.state = AudioPlayState::Paused;
            loaded.last_pos_ms = player_position_ms(&loaded.player, loaded.duration_ms);
        }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(loaded) = &self.loaded {
            loaded.player.set_muted(self.muted);
        }
    }

    /// Stops playback if the active node disappeared or its asset changed.
    pub fn retain_valid(&mut self, still_matches: impl FnOnce(&AudioTarget) -> bool) {
        if self
            .loaded
            .as_ref()
            .is_some_and(|l| !still_matches(&l.target))
        {
            self.stop();
        }
    }

    fn ensure_loaded(
        &mut self,
        target: AudioTarget,
        duration_hint_ms: u64,
        waker: Option<Waker>,
    ) -> Result<&mut Loaded, String> {
        let same = self
            .loaded
            .as_ref()
            .is_some_and(|l| l.target == target && l.range.is_none());
        if same {
            return Ok(self.loaded.as_mut().unwrap());
        }
        if let Some((n, a, msg)) = &self.error
            && *n == target.node_id
            && *a == target.asset_id
        {
            return Err(msg.clone());
        }
        self.stop();
        let clip = load_wav_checked(&target.path).inspect_err(|err| {
            self.error = Some((target.node_id, target.asset_id, err.clone()));
        })?;
        let duration_ms = (clip.duration().as_millis() as u64)
            .max(1)
            .max(duration_hint_ms.min(10 * 60 * 1000));
        let player = if self.silent_for_tests {
            AudioClipPlayer::open_silent(clip)
        } else {
            AudioClipPlayer::open(clip)
        }
        .map_err(|err| {
            let msg = format_output_error(err);
            self.error = Some((target.node_id, target.asset_id, msg.clone()));
            msg
        })?;
        player.set_looping(false);
        player.set_muted(self.muted);
        if let Some(w) = waker {
            player.set_waker(w);
        }
        self.error = None;
        self.loaded = Some(Loaded {
            target,
            range: None,
            player,
            duration_ms,
            state: AudioPlayState::Paused,
            last_pos_ms: 0,
        });
        Ok(self.loaded.as_mut().unwrap())
    }

    /// Slices `[start_ms, end_ms)` in memory and optionally applies a 2nd-order
    /// 300–3400 Hz telephony bandpass filter before playback.
    pub fn play_range(
        &mut self,
        target: AudioTarget,
        duration_hint_ms: u64,
        start_ms: Option<u32>,
        end_ms: Option<u32>,
        phone_filter: bool,
        waker: Option<Waker>,
    ) -> Result<(), String> {
        let range = if start_ms.is_none() && end_ms.is_none() && !phone_filter {
            None
        } else {
            Some((start_ms, end_ms, phone_filter))
        };
        self.clear_error(target.node_id, target.asset_id);
        self.stop();
        let (clip, sliced_ms) = if let Some((s, e, phone)) = range {
            crate::range::load_wav_range_checked(&target.path, s, e, phone).inspect_err(|err| {
                self.error = Some((target.node_id, target.asset_id, err.clone()));
            })?
        } else {
            let clip = load_wav_checked(&target.path).inspect_err(|err| {
                self.error = Some((target.node_id, target.asset_id, err.clone()));
            })?;
            let ms = (clip.duration().as_millis() as u64)
                .max(1)
                .max(duration_hint_ms.min(10 * 60 * 1000));
            (clip, ms)
        };
        let player = if self.silent_for_tests {
            AudioClipPlayer::open_silent(clip)
        } else {
            AudioClipPlayer::open(clip)
        }
        .map_err(|err| {
            let msg = format_output_error(err);
            self.error = Some((target.node_id, target.asset_id, msg.clone()));
            msg
        })?;
        player.set_looping(false);
        player.set_muted(self.muted);
        if let Some(w) = waker {
            player.set_waker(w);
        }
        player.play();
        self.error = None;
        self.loaded = Some(Loaded {
            target,
            range,
            player,
            duration_ms: sliced_ms.max(1),
            state: AudioPlayState::Playing,
            last_pos_ms: 0,
        });
        Ok(())
    }

    pub fn toggle(&mut self, target: AudioTarget, duration_hint_ms: u64, waker: Option<Waker>) {
        let is_active = self
            .loaded
            .as_ref()
            .is_some_and(|l| l.target == target && l.range.is_none());
        if is_active {
            let loaded = self.loaded.as_mut().unwrap();
            match loaded.state {
                AudioPlayState::Playing => {
                    loaded.player.pause();
                    loaded.state = AudioPlayState::Paused;
                    loaded.last_pos_ms = player_position_ms(&loaded.player, loaded.duration_ms);
                }
                AudioPlayState::Ended => {
                    loaded.player.seek(Duration::ZERO);
                    loaded.player.play();
                    loaded.state = AudioPlayState::Playing;
                    loaded.last_pos_ms = 0;
                }
                AudioPlayState::Paused | AudioPlayState::Idle => {
                    loaded.player.play();
                    loaded.state = AudioPlayState::Playing;
                }
                AudioPlayState::Failed(_) => {
                    let t = loaded.target.clone();
                    let d = loaded.duration_ms;
                    self.error = None;
                    self.stop();
                    if let Ok(next) = self.ensure_loaded(t, d, waker) {
                        next.player.play();
                        next.state = AudioPlayState::Playing;
                    }
                }
            }
            return;
        }
        self.clear_error(target.node_id, target.asset_id);
        if let Ok(loaded) = self.ensure_loaded(target, duration_hint_ms, waker) {
            loaded.player.play();
            loaded.state = AudioPlayState::Playing;
        }
    }

    pub fn seek_ratio(
        &mut self,
        target: AudioTarget,
        duration_hint_ms: u64,
        ratio: f32,
        waker: Option<Waker>,
    ) {
        let clamped = if ratio.is_finite() {
            ratio.clamp(0., 1.)
        } else {
            0.
        };
        let Ok(loaded) = self.ensure_loaded(target, duration_hint_ms, waker) else {
            return;
        };
        let target_ms = ((loaded.duration_ms as f64) * f64::from(clamped)).round() as u64;
        let max_frame = loaded.player.total_frames().saturating_sub(1);
        let frame = ((loaded.player.total_frames() as f64) * f64::from(clamped)).round() as u64;
        loaded.player.seek_frame(frame.min(max_frame));
        loaded.last_pos_ms = target_ms;
        if matches!(loaded.state, AudioPlayState::Ended) && clamped < 0.999 {
            loaded.state = AudioPlayState::Paused;
        }
    }

    pub fn begin_scrub(
        &mut self,
        target: AudioTarget,
        duration_hint_ms: u64,
        ratio: f32,
        waker: Option<Waker>,
    ) {
        let clamped = ratio.clamp(0., 1.);
        let origin_ratio = self.progress_ratio(target.node_id, target.asset_id, duration_hint_ms);
        let was_playing = self.is_playing_asset(target.node_id, target.asset_id);
        let node_id = target.node_id;
        let asset_id = target.asset_id;
        if was_playing {
            self.pause();
        }
        self.seek_ratio(target, duration_hint_ms, clamped, waker);
        if self.error.is_none() {
            self.scrub = Some(ScrubState {
                node_id,
                asset_id,
                origin_ratio,
                current_ratio: clamped,
                was_playing,
            });
        }
    }

    pub fn move_scrub(
        &mut self,
        target: AudioTarget,
        duration_hint_ms: u64,
        ratio: f32,
        waker: Option<Waker>,
    ) {
        let clamped = ratio.clamp(0., 1.);
        if let Some(s) = &mut self.scrub
            && s.node_id == target.node_id
            && s.asset_id == target.asset_id
        {
            s.current_ratio = clamped;
        }
        self.seek_ratio(target, duration_hint_ms, clamped, waker);
    }

    pub fn end_scrub(
        &mut self,
        target: AudioTarget,
        duration_hint_ms: u64,
        ratio: f32,
        cancelled: bool,
        waker: Option<Waker>,
    ) {
        let Some(scrub) = self.scrub.take() else {
            if !cancelled {
                self.seek_ratio(target, duration_hint_ms, ratio, waker);
            }
            return;
        };
        let land = if cancelled {
            scrub.origin_ratio
        } else {
            ratio.clamp(0., 1.)
        };
        self.seek_ratio(target, duration_hint_ms, land, waker);
        if scrub.was_playing
            && let Some(loaded) = &mut self.loaded
            && !matches!(loaded.state, AudioPlayState::Failed(_))
        {
            loaded.player.play();
            loaded.state = AudioPlayState::Playing;
        }
    }

    /// Drains audio output events and updates cached state.
    /// Returns `(changed, needs_next_frame)`.
    pub fn poll(&mut self) -> (bool, bool) {
        let Some(loaded) = &mut self.loaded else {
            return (false, false);
        };
        let mut changed = false;
        for event in loaded.player.take_events() {
            match event {
                AudioEvent::Ended => {
                    loaded.state = AudioPlayState::Ended;
                    loaded.last_pos_ms = loaded.duration_ms;
                    changed = true;
                }
                AudioEvent::DeviceLost(reason) => {
                    loaded.state = AudioPlayState::Failed(format!("音频输出设备断开：{reason}"));
                    changed = true;
                }
                AudioEvent::Interrupted => {
                    loaded.state = AudioPlayState::Paused;
                    changed = true;
                }
                _ => {}
            }
        }
        match loaded.player.state() {
            AudioOutputState::Ended if !matches!(loaded.state, AudioPlayState::Ended) => {
                loaded.state = AudioPlayState::Ended;
                loaded.last_pos_ms = loaded.duration_ms;
                changed = true;
            }
            AudioOutputState::DeviceLost(reason)
                if !matches!(loaded.state, AudioPlayState::Failed(_)) =>
            {
                loaded.state = AudioPlayState::Failed(format!("音频输出设备断开：{reason}"));
                changed = true;
            }
            _ => {}
        }
        let playing = matches!(loaded.state, AudioPlayState::Playing);
        if playing {
            let pos = player_position_ms(&loaded.player, loaded.duration_ms);
            if pos != loaded.last_pos_ms {
                loaded.last_pos_ms = pos;
                changed = true;
            }
        }
        (changed, playing)
    }
}

fn player_position_ms(player: &AudioClipPlayer, duration_ms: u64) -> u64 {
    let total = player.total_frames();
    let sr = player.sample_rate();
    if total == 0 || sr == 0 {
        return 0;
    }
    let frame = player.frame_position().min(total);
    let ms = ((u128::from(frame) * 1000) / u128::from(sr)) as u64;
    ms.min(duration_ms)
}

fn format_output_error(err: AudioOutputError) -> String {
    match err {
        AudioOutputError::Unsupported => "当前环境不支持音频输出".into(),
        AudioOutputError::DeviceNotFound(d) => format!("找不到音频输出设备：{d}"),
        AudioOutputError::InvalidSpec(s) => format!("音频输出参数无效：{s}"),
        AudioOutputError::OpenFailed(s) => format!("无法打开音频输出：{s}"),
        _ => "音频输出初始化失败".into(),
    }
}

pub(crate) fn read_wav_bytes_checked(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "音频文件不存在或无法读取".to_owned())?;
    if !meta.is_file() || meta.is_symlink() {
        return Err("音频文件必须是普通本地文件，不支持外部链接".into());
    }
    let len = meta.len();
    if len == 0 || len > MAX_AUDIO_FILE_BYTES {
        return Err("音频文件为空或超过 128 MiB 限制".into());
    }
    let mut bytes = Vec::with_capacity(len as usize);
    File::open(path)
        .and_then(|f| f.take(MAX_AUDIO_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "读取音频文件失败".to_owned())?;
    if bytes.len() as u64 > MAX_AUDIO_FILE_BYTES {
        return Err("音频文件超过 128 MiB 限制".into());
    }
    Ok(bytes)
}

/// Strictly validates a local regular non-symlink WAV file before pure-Rust decoding.
pub fn load_wav_checked(path: &Path) -> Result<AudioClip, String> {
    let bytes = read_wav_bytes_checked(path)?;
    AudioClip::from_wav_bytes(&bytes).map_err(|err| format!("WAV 解码失败：{err}"))
}

/// Formats milliseconds as `MM:SS` (or `HH:MM:SS` for long tracks).
pub fn format_time_ms(ms: u64) -> String {
    let secs = ms / 1000;
    let mins = secs / 60;
    let rem_s = secs % 60;
    if mins >= 60 {
        format!("{}:{:02}:{:02}", mins / 60, mins % 60, rem_s)
    } else {
        format!("{mins:02}:{rem_s:02}")
    }
}

/// Deterministically resamples `u8` peak bins (0..=255) into `bars` heights in `0.10..=1.0`.
pub fn resample_peaks(peaks: &[u8], bars: usize) -> Vec<f32> {
    if bars == 0 {
        return Vec::new();
    }
    if peaks.is_empty() {
        return vec![0.14; bars];
    }
    let mut out = Vec::with_capacity(bars);
    for i in 0..bars {
        let start = (i * peaks.len()) / bars;
        let end = (((i + 1) * peaks.len()) / bars)
            .max(start + 1)
            .min(peaks.len());
        let peak = peaks[start..end].iter().copied().max().unwrap_or(0);
        let norm = (f32::from(peak) / 255.).clamp(0., 1.);
        out.push(0.10 + norm * 0.90);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_path(name: &str) -> PathBuf {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("paida-audio-feat-{id}-{name}"))
    }

    fn make_pcm_wav(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
        let data_bytes = (frames * usize::from(channels) * 2) as u32;
        let riff_size = 36 + data_bytes;
        let byte_rate = sample_rate * u32::from(channels) * 2;
        let block_align = channels * 2;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..frames {
            let sample = ((i as f32 * 0.08).sin() * 12_000.) as i16;
            for _ in 0..channels {
                buf.extend_from_slice(&sample.to_le_bytes());
            }
        }
        buf
    }

    #[test]
    fn silent_engine_decodes_plays_seeks_mutes_and_stops() {
        let path = temp_path("tone.wav");
        let wav = make_pcm_wav(44_100, 1, 44_100);
        File::create(&path).unwrap().write_all(&wav).unwrap();

        let target = AudioTarget {
            node_id: 7,
            asset_id: 42,
            path: path.clone(),
        };
        let mut engine = AudioEngine::new_silent();
        engine.toggle(target.clone(), 1000, None);
        assert!(engine.is_playing_asset(7, 42));
        assert_eq!(engine.state_for(7, 42), AudioPlayState::Playing);

        engine.seek_ratio(target.clone(), 1000, 0.5, None);
        let pos = engine.position_ms(7, 42, 1000);
        assert!((480..=520).contains(&pos), "expected ~500ms, got {pos}");

        engine.toggle_mute();
        assert!(engine.muted());

        // Pause keeps cached decoded clip; resume does not re-decode.
        engine.toggle(target.clone(), 1000, None);
        assert_eq!(engine.state_for(7, 42), AudioPlayState::Paused);

        // Scrub cancel restores origin ratio.
        engine.begin_scrub(target.clone(), 1000, 0.8, None);
        engine.end_scrub(target.clone(), 1000, 0.9, true, None);
        let restored = engine.position_ms(7, 42, 1000);
        assert!((480..=520).contains(&restored), "got {restored}");

        engine.stop();
        assert!(!engine.is_any_playing());
        assert_eq!(engine.state_for(7, 42), AudioPlayState::Idle);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn corrupt_missing_and_symlink_files_report_errors() {
        let bad = temp_path("corrupt.wav");
        fs::write(&bad, b"not-a-wav").unwrap();
        let err = load_wav_checked(&bad).unwrap_err();
        assert!(err.contains("解码失败"), "unexpected error: {err}");
        let _ = fs::remove_file(&bad);

        let missing = temp_path("missing.wav");
        let err2 = load_wav_checked(&missing).unwrap_err();
        assert!(err2.contains("不存在"), "unexpected error: {err2}");

        #[cfg(unix)]
        {
            let real = temp_path("real.wav");
            fs::write(&real, make_pcm_wav(44_100, 1, 1000)).unwrap();
            let link = temp_path("link.wav");
            let _ = std::os::unix::fs::symlink(&real, &link);
            let err3 = load_wav_checked(&link).unwrap_err();
            assert!(err3.contains("普通本地文件"), "unexpected error: {err3}");
            let _ = fs::remove_file(link);
            let _ = fs::remove_file(real);
        }
    }

    #[test]
    fn time_formatting_and_peak_resampling_are_bounded() {
        assert_eq!(format_time_ms(0), "00:00");
        assert_eq!(format_time_ms(8_400), "00:08");
        assert_eq!(format_time_ms(65_000), "01:05");
        assert_eq!(format_time_ms(3_661_000), "1:01:01");

        let bars = resample_peaks(&[0, 255, 128, 0], 8);
        assert_eq!(bars.len(), 8);
        assert!(bars.iter().all(|v| (0.10..=1.0).contains(v)));
        assert!(bars[2] > bars[0]);
        assert_eq!(resample_peaks(&[], 4), vec![0.14; 4]);
    }
}
