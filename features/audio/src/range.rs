//! In-memory WAV range slicing and 2nd-order 300–3400 Hz telephony biquad
//! bandpass preview for dialogue line auditioning. Zero external dependencies.
use rune::AudioClip;
use std::path::Path;

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn highpass(sample_rate: f64, cutoff_hz: f64) -> Self {
        let fc = cutoff_hz.clamp(20., sample_rate * 0.45);
        let w0 = std::f64::consts::TAU * fc / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 + cos_w0) * 0.5 / a0,
            b1: -(1.0 + cos_w0) / a0,
            b2: (1.0 + cos_w0) * 0.5 / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.,
            z2: 0.,
        }
    }

    fn lowpass(sample_rate: f64, cutoff_hz: f64) -> Self {
        let fc = cutoff_hz.clamp(40., sample_rate * 0.45);
        let w0 = std::f64::consts::TAU * fc / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - cos_w0) * 0.5 / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: (1.0 - cos_w0) * 0.5 / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.,
            z2: 0.,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Parses RIFF/WAVE PCM-16 (or IEEE-float-32) bytes, slices `[start_ms, end_ms)`
/// in memory, optionally runs a 2nd-order 300–3400 Hz telephony biquad bandpass,
/// and returns normalized PCM-16 WAV bytes with exact duration in milliseconds.
pub fn render_wav_range_bytes(
    bytes: &[u8],
    start_ms: Option<u32>,
    end_ms: Option<u32>,
    phone_filter: bool,
) -> Result<(Vec<u8>, u64), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("WAV 解码失败：文件头无效".into());
    }
    let mut offset = 12usize;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        offset += 8;
        if offset + size > bytes.len() {
            return Err("WAV 解码失败：数据块不完整".into());
        }
        let chunk = &bytes[offset..offset + size];
        if id == b"fmt " && chunk.len() >= 16 {
            let tag = u16::from_le_bytes([chunk[0], chunk[1]]);
            let ch = u16::from_le_bytes([chunk[2], chunk[3]]);
            let sr = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let bits = u16::from_le_bytes([chunk[14], chunk[15]]);
            fmt = Some((tag, ch, sr, bits));
        } else if id == b"data" {
            data = Some(chunk);
        }
        offset += size + (size & 1);
    }
    let (tag, channels, sample_rate, bits) =
        fmt.ok_or_else(|| "WAV 解码失败：缺少格式块".to_owned())?;
    let pcm = data.ok_or_else(|| "WAV 解码失败：缺少音频数据块".to_owned())?;
    if channels == 0 || channels > 8 || !(8_000..=192_000).contains(&sample_rate) {
        return Err("WAV 声道或采样率超出支持范围".into());
    }
    let bytes_per_sample = match (tag, bits) {
        (1, 16) => 2usize,
        (3, 32) => 4usize,
        _ => return Err("仅支持 16 位 PCM 或 32 位浮点 WAV 区间试听".into()),
    };
    let frame_stride = usize::from(channels) * bytes_per_sample;
    let total_frames = pcm.len() / frame_stride;
    if total_frames == 0 {
        return Err("音频数据为空".into());
    }
    let s_ms = start_ms.unwrap_or(0);
    if let Some(e_ms) = end_ms
        && e_ms <= s_ms
    {
        return Err("音频试听区间起点必须小于终点".into());
    }
    let start_frame = ((u64::from(s_ms) * u64::from(sample_rate)) / 1000) as usize;
    if start_frame >= total_frames {
        return Err("音频试听起点超出音频时长".into());
    }
    let end_frame = match end_ms {
        Some(e_ms) => (((u64::from(e_ms) * u64::from(sample_rate)) / 1000) as usize)
            .min(total_frames),
        None => total_frames,
    };
    if end_frame <= start_frame {
        return Err("裁剪后的音频试听区间为空".into());
    }
    let frames = end_frame - start_frame;
    let ch_count = usize::from(channels);
    let mut hp: Vec<Biquad> = (0..ch_count)
        .map(|_| Biquad::highpass(f64::from(sample_rate), 300.0))
        .collect();
    let mut lp: Vec<Biquad> = (0..ch_count)
        .map(|_| Biquad::lowpass(f64::from(sample_rate), 3400.0))
        .collect();
    let fade_frames = if start_ms.is_some() || end_ms.is_some() {
        ((sample_rate as usize) * 3 / 1000).min(frames / 4)
    } else {
        0
    };
    let out_data_bytes = (frames * ch_count * 2) as u32;
    let riff_size = 36u32.saturating_add(out_data_bytes);
    let byte_rate = sample_rate.saturating_mul(u32::from(channels) * 2);
    let block_align = channels * 2;
    let mut out = Vec::with_capacity(44 + out_data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&out_data_bytes.to_le_bytes());
    for i in 0..frames {
        let env = if fade_frames > 0 && i < fade_frames {
            (i as f64) / (fade_frames as f64)
        } else if fade_frames > 0 && i + fade_frames >= frames {
            ((frames - 1 - i) as f64) / (fade_frames as f64)
        } else {
            1.0
        };
        let base = (start_frame + i) * frame_stride;
        for ch in 0..ch_count {
            let pos = base + ch * bytes_per_sample;
            let mut v = if bytes_per_sample == 2 {
                f64::from(i16::from_le_bytes([pcm[pos], pcm[pos + 1]])) / 32_768.0
            } else {
                f64::from(f32::from_le_bytes([
                    pcm[pos],
                    pcm[pos + 1],
                    pcm[pos + 2],
                    pcm[pos + 3],
                ]))
            };
            if phone_filter {
                v = lp[ch].process(hp[ch].process(v));
            }
            let scaled = (v * env).clamp(-1.0, 1.0);
            let sample = (scaled * 32_767.0).round() as i16;
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }
    let duration_ms = ((frames as u64) * 1000 / u64::from(sample_rate)).max(1);
    Ok((out, duration_ms))
}

/// Strictly validates a local WAV, slices `[start_ms, end_ms)` in memory, and
/// optionally applies 300–3400 Hz telephony bandpass filtering.
pub fn load_wav_range_checked(
    path: &Path,
    start_ms: Option<u32>,
    end_ms: Option<u32>,
    phone_filter: bool,
) -> Result<(AudioClip, u64), String> {
    let bytes = crate::playback::read_wav_bytes_checked(path)?;
    let (sliced, duration_ms) = render_wav_range_bytes(&bytes, start_ms, end_ms, phone_filter)?;
    let clip = AudioClip::from_wav_bytes(&sliced).map_err(|err| format!("WAV 解码失败：{err}"))?;
    Ok((clip, duration_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::{AudioEngine, AudioTarget};
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_path(name: &str) -> PathBuf {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("paida-audio-range-{id}-{name}"))
    }

    fn make_sine_wav(sample_rate: u32, freq_hz: f32, frames: usize) -> Vec<u8> {
        let data_bytes = (frames * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..frames {
            let t = i as f32 / sample_rate as f32;
            let sample = ((std::f32::consts::TAU * freq_hz * t).sin() * 20_000.) as i16;
            buf.extend_from_slice(&sample.to_le_bytes());
        }
        buf
    }

    fn wav_rms(wav: &[u8]) -> f64 {
        let pcm = &wav[44..];
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for pair in pcm.as_chunks::<2>().0.iter().skip(400) {
            let s = f64::from(i16::from_le_bytes(*pair)) / 32_768.0;
            sum += s * s;
            count += 1;
        }
        (sum / count.max(1) as f64).sqrt()
    }

    #[test]
    fn play_range_slices_exact_frames_and_applies_telephony_biquad_bandpass() {
        let path = temp_path("range.wav");
        let wav = make_sine_wav(44_100, 1000.0, 44_100);
        File::create(&path).unwrap().write_all(&wav).unwrap();

        let (sliced, dur_ms) =
            render_wav_range_bytes(&wav, Some(200), Some(700), false).unwrap();
        assert_eq!(dur_ms, 500);
        let expected_frames = 44_100 * 500 / 1000;
        assert_eq!(sliced.len(), 44 + expected_frames * 2);
        assert!(render_wav_range_bytes(&wav, Some(700), Some(200), false).is_err());
        assert!(render_wav_range_bytes(&wav, Some(1500), Some(2000), false).is_err());

        // Telephony bandpass passes 1 kHz while strongly attenuating 100 Hz and 8 kHz.
        let low = make_sine_wav(44_100, 100.0, 22_050);
        let mid = make_sine_wav(44_100, 1000.0, 22_050);
        let high = make_sine_wav(44_100, 8000.0, 22_050);
        let low_f = render_wav_range_bytes(&low, None, None, true).unwrap().0;
        let mid_f = render_wav_range_bytes(&mid, None, None, true).unwrap().0;
        let high_f = render_wav_range_bytes(&high, None, None, true).unwrap().0;
        let db = |a: f64, b: f64| 20.0 * (a / b.max(1e-9)).log10();
        assert!(db(wav_rms(&mid_f), wav_rms(&mid)) > -1.5);
        assert!(db(wav_rms(&low_f), wav_rms(&low)) < -15.0);
        assert!(db(wav_rms(&high_f), wav_rms(&high)) < -12.0);

        let target = AudioTarget {
            node_id: 9,
            asset_id: 77,
            path: path.clone(),
        };
        let mut engine = AudioEngine::new_silent();
        engine
            .play_range(target.clone(), 1000, Some(200), Some(700), true, None)
            .unwrap();
        assert!(engine.is_playing_asset(9, 77));
        assert!(engine.is_playing_range(9, 77, Some(200), Some(700), true));
        assert!(!engine.is_playing_range(9, 77, Some(200), Some(700), false));
        assert_eq!(engine.active_range(), Some((Some(200), Some(700), true)));
        engine.stop();
        assert!(!engine.is_any_playing());
        let _ = fs::remove_file(path);
    }
}
