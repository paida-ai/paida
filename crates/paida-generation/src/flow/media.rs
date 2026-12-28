//! Structural checks for files prepared by the project/media host. This layer
//! never loads a codec. Check every asset before sending even the first one.
use crate::{Input, RequestExtras, Result};

pub(super) const TOTAL_LIMIT: usize = 96 * 1024 * 1024;
const WAVE_LIMIT: usize = 64 * 1024 * 1024;
const WAV_ERROR: &str = "请提供有效的单声道或双声道 PCM WAV 参考音频";
const MP4_ERROR: &str = "请提供有效的纯画面 MP4 参考视频";

pub fn validate_reference_audio(bytes: &[u8]) -> Result<()> {
    if bytes.len() > WAVE_LIMIT
        || bytes.len() < 44
        || &bytes[..4] != b"RIFF"
        || &bytes[8..12] != b"WAVE"
        || le_u32(&bytes[4..8]) as u64 + 8 != bytes.len() as u64
    {
        return Err(WAV_ERROR.into());
    }
    let mut data = &bytes[12..];
    let mut alignment = None;
    let mut found_data = false;
    let mut chunks = 0;
    while !data.is_empty() {
        chunks += 1;
        if data.len() < 8 || chunks > 4096 {
            return Err(WAV_ERROR.into());
        }
        let len = le_u32(&data[4..8]) as usize;
        if len > data.len() - 8 {
            return Err(WAV_ERROR.into());
        }
        let chunk = data.get(8..8 + len).ok_or(WAV_ERROR)?;
        match &data[..4] {
            b"fmt " => {
                if chunk.len() < 16 || alignment.is_some() {
                    return Err(WAV_ERROR.into());
                }
                let tag = le_u16(chunk);
                let channels = le_u16(&chunk[2..]);
                let rate = le_u32(&chunk[4..]);
                let byte_rate = le_u32(&chunk[8..]);
                let block = le_u16(&chunk[12..]);
                let bits = le_u16(&chunk[14..]);
                const PCM_GUID: [u8; 16] =
                    [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
                let extended = tag == 0xfffe
                    && chunk.len() >= 40
                    && le_u16(&chunk[16..]) >= 22
                    && chunk[24..40] == PCM_GUID;
                if !(tag == 1 || extended)
                    || !(1..=2).contains(&channels)
                    || !(8000..=192000).contains(&rate)
                    || !matches!(bits, 8 | 16 | 24 | 32)
                    || block != channels * (bits / 8)
                    || byte_rate != rate * u32::from(block)
                {
                    return Err(WAV_ERROR.into());
                }
                alignment = Some(usize::from(block));
            }
            b"data" => {
                if found_data || len == 0 || !len.is_multiple_of(alignment.ok_or(WAV_ERROR)?) {
                    return Err(WAV_ERROR.into());
                }
                found_data = true;
            }
            _ => {}
        }
        data = data.get(8 + len + (len & 1)..).ok_or(WAV_ERROR)?;
    }
    if !found_data {
        return Err(WAV_ERROR.into());
    }
    Ok(())
}
fn le_u16(buf: &[u8]) -> u16 {
    u16::from_le_bytes([buf[0], buf[1]])
}
fn le_u32(buf: &[u8]) -> u32 {
    u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]])
}
fn be_u32(buf: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(
        buf.get(i..i + 4)
            .and_then(|b| b.try_into().ok())
            .ok_or(MP4_ERROR)?,
    ))
}
fn be_u64(buf: &[u8], i: usize) -> Result<u64> {
    Ok(u64::from_be_bytes(
        buf.get(i..i + 8)
            .and_then(|b| b.try_into().ok())
            .ok_or(MP4_ERROR)?,
    ))
}
/// Find exactly one matching box in a bounded, non-recursive sibling list.
fn mp4_box<'a>(mut buf: &'a [u8], key: &[u8; 4]) -> Result<&'a [u8]> {
    let mut hit = None;
    let mut count = 0;
    while !buf.is_empty() {
        count += 1;
        if buf.len() < 8 || count > 8192 {
            return Err(MP4_ERROR.into());
        }
        let (len, start) = match be_u32(buf, 0)? {
            0 => (buf.len(), 8),
            1 => (usize::try_from(be_u64(buf, 8)?).map_err(|_| MP4_ERROR)?, 16),
            n => (n as usize, 8),
        };
        let content = buf.get(start..len).ok_or(MP4_ERROR)?;
        if &buf[4..8] == key && hit.replace(content).is_some() {
            if key == b"trak" {
                return Err("参考视频只能包含一个视频轨道，请先移除原声及其他轨道".into());
            }
            return Err(MP4_ERROR.into());
        }
        buf = &buf[len..];
    }
    hit.ok_or_else(|| MP4_ERROR.into())
}
enum VideoCheck {
    PictureOnly,
    SelfLift,
    TelaH3,
}

pub fn validate_reference_video(bytes: &[u8], h3: bool) -> Result<()> {
    video_track(
        bytes,
        if h3 {
            VideoCheck::SelfLift
        } else {
            VideoCheck::PictureOnly
        },
    )
}

fn video_track(bytes: &[u8], contract: VideoCheck) -> Result<()> {
    if bytes.len() > TOTAL_LIMIT || mp4_box(bytes, b"ftyp")?.len() < 8 {
        return Err(MP4_ERROR.into());
    }
    let payload = mp4_box(bytes, b"mdat")?;
    if payload.is_empty() {
        return Err(MP4_ERROR.into());
    }
    let track = mp4_box(mp4_box(bytes, b"moov")?, b"trak")?;
    let mdia = mp4_box(track, b"mdia")?;
    if mp4_box(mdia, b"hdlr")?.get(8..12) != Some(&b"vide"[..]) {
        return Err(MP4_ERROR.into());
    }
    let mdhd = mp4_box(mdia, b"mdhd")?;
    let (scale, duration) = match mdhd.first() {
        Some(0) => (be_u32(mdhd, 12)? as u64, be_u32(mdhd, 16)? as u64),
        Some(1) => (be_u32(mdhd, 20)? as u64, be_u64(mdhd, 24)?),
        _ => return Err(MP4_ERROR.into()),
    };
    if scale == 0 || duration == 0 {
        return Err(MP4_ERROR.into());
    }
    let table = mp4_box(mp4_box(mdia, b"minf")?, b"stbl")?;
    let desc = mp4_box(table, b"stsd")?;
    if be_u32(desc, 4)? != 1
        || desc.len() < 44
        || be_u32(desc, 8)? as usize != desc.len() - 8
        || !matches!(
            &desc[12..16],
            b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"av01" | b"vp09" | b"mp4v"
        )
    {
        return Err(MP4_ERROR.into());
    }
    check_pixels(
        u16::from_be_bytes([desc[40], desc[41]]).into(),
        u16::from_be_bytes([desc[42], desc[43]]).into(),
    )
    .map_err(|_| MP4_ERROR)?;
    let stts = mp4_box(table, b"stts")?;
    let rows = be_u32(stts, 4)? as usize;
    if rows == 0 || rows > 65_536 || rows * 8 + 8 != stts.len() {
        return Err(MP4_ERROR.into());
    }
    let mut samples = 0_u64;
    let mut ticks = 0_u64;
    for part in stts[8..].as_chunks::<8>().0 {
        let n = u64::from(be_u32(part, 0)?);
        let delta = u64::from(be_u32(part, 4)?);
        if delta == 0 || n == 0 {
            return Err(MP4_ERROR.into());
        }
        ticks = ticks.checked_add(n * delta).ok_or(MP4_ERROR)?;
        samples += n;
    }
    if ticks != duration {
        return Err(MP4_ERROR.into());
    }
    let sizes = mp4_box(table, b"stsz")?;
    let fixed = u64::from(be_u32(sizes, 4)?);
    if u64::from(be_u32(sizes, 8)?) != samples || samples > 144_000 {
        return Err(MP4_ERROR.into());
    }
    let total = if fixed == 0 {
        if sizes.len() != 12 + 4 * samples as usize {
            return Err(MP4_ERROR.into());
        }
        let mut sum = 0;
        for chunk in sizes[12..].as_chunks::<4>().0 {
            let size = u64::from(be_u32(chunk, 0)?);
            if size == 0 {
                return Err(MP4_ERROR.into());
            }
            sum += size;
        }
        sum
    } else {
        fixed * samples
    };
    if total > payload.len() as u64 {
        return Err(MP4_ERROR.into());
    }
    // Native H3 accepts clips of five frames or more. SelfLift's declared
    // workflow interval is a different constraint and must not leak across.
    if matches!(contract, VideoCheck::TelaH3)
        && (samples < 5
            || (u128::from(samples) * u128::from(scale)).abs_diff(24 * u128::from(duration))
                > u128::from(duration) / 1000)
    {
        return Err("Tela H3 参考视频需要至少 5 帧、24 帧/秒的纯画面 MP4".into());
    }
    if matches!(contract, VideoCheck::SelfLift)
        && (!(2 * scale..=15 * scale).contains(&duration)
            || (u128::from(samples) * u128::from(scale)).abs_diff(24 * u128::from(duration))
                > u128::from(scale) / 20)
    {
        return Err("H3 参考视频需为 24 帧/秒、2 至 15 秒的纯画面 MP4".into());
    }
    Ok(())
}
pub(super) fn validate_extra(extras: &RequestExtras, h3: bool, final_run: bool) -> Result<()> {
    check_tracks(extras, final_run, |bytes| {
        validate_reference_video(bytes, h3)
    })
}
pub(super) fn validate_tela_media(extras: &RequestExtras, final_run: bool) -> Result<()> {
    check_tracks(extras, final_run, |bytes| {
        video_track(bytes, VideoCheck::TelaH3)
    })
}

fn check_tracks(
    extras: &RequestExtras,
    final_run: bool,
    check_video: impl Fn(&[u8]) -> Result<()>,
) -> Result<()> {
    let size = extras
        .videos
        .iter()
        .chain(&extras.audios)
        .map(Vec::len)
        .sum::<usize>();
    if size > TOTAL_LIMIT {
        return Err("参考素材总大小超过 96 MiB".into());
    }
    if extras.videos.len() > 3 || extras.audios.len() > 3 {
        return Err("每次最多使用三段参考视频和三段参考音频".into());
    }
    for bytes in &extras.videos {
        if final_run || !bytes.is_empty() {
            check_video(bytes)?;
        }
    }
    for bytes in &extras.audios {
        if final_run || !bytes.is_empty() {
            validate_reference_audio(bytes)?;
        }
    }
    Ok(())
}
pub(super) fn validate_images(input: &Input, extra: &RequestExtras) -> Result<()> {
    for bytes in input
        .images
        .iter()
        .chain(&input.mask)
        .chain(&extra.first_frame)
        .chain(&extra.last_frame)
    {
        image_media_type(bytes)?;
    }
    Ok(())
}
pub fn validate_reference_image(bytes: &[u8]) -> Result<()> {
    image_media_type(bytes).map(|_| ())
}
fn check_pixels(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 || w > 16_384 || h > 16_384 || u64::from(w) * u64::from(h) > 36_000_000 {
        return Err("参考素材画幅无效或超过 3600 万像素".into());
    }
    Ok(())
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let mut rest = &data[2..];
    while let Some(&0xff) = rest.first() {
        rest = &rest[1..];
        if rest.first() == Some(&0xff) {
            continue;
        }
        let tag = *rest.first()?;
        let size = u16::from_be_bytes([*rest.get(1)?, *rest.get(2)?]) as usize;
        if size < 2 {
            return None;
        }
        let value = rest.get(3..1 + size)?;
        if matches!(tag,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) && value.len() >= 6 {
            let h = u16::from_be_bytes([value[1], value[2]]);
            let w = u16::from_be_bytes([value[3], value[4]]);
            return Some((w.into(), h.into()));
        }
        rest = rest.get(size + 1..)?;
    }
    None
}

pub(super) fn image_media_type(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    if bytes.len() > TOTAL_LIMIT {
        return Err("参考图片超过 96 MiB".into());
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR")
        && bytes.len() >= 57
        && bytes.ends_with(b"IEND\xaeB\x60\x82")
    {
        check_pixels(be_u32(bytes, 16)?, be_u32(bytes, 20)?)?;
        Ok(("png", "image/png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff])
        && bytes.ends_with(&[0xff, 0xd9])
        && let Some((w, h)) = jpeg_dimensions(bytes)
    {
        check_pixels(w, h)?;
        Ok(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"RIFF")
        && bytes.get(8..12) == Some(b"WEBP")
        && bytes.len() >= 30
        && u64::from(le_u32(&bytes[4..])) + 8 == bytes.len() as u64
    {
        let (w, h) = match &bytes[12..16] {
            b"VP8X" => (
                (le_u32(&bytes[24..]) & 0xff_ffff) + 1,
                (le_u32(&bytes[26..]) >> 8) + 1,
            ),
            b"VP8L" if bytes[20] == 0x2f => {
                let packed = le_u32(&bytes[21..]);
                ((packed & 0x3fff) + 1, ((packed >> 14) & 0x3fff) + 1)
            }
            b"VP8 " if bytes[23..26] == [0x9d, 0x01, 0x2a] => (
                u32::from(le_u16(&bytes[26..]) & 0x3fff),
                u32::from(le_u16(&bytes[28..]) & 0x3fff),
            ),
            _ => return Err("请提供有效的 WebP 图片".into()),
        };
        check_pixels(w, h)?;
        Ok(("webp", "image/webp"))
    } else {
        Err("请提供有效的 PNG、JPEG 或 WebP 图片".into())
    }
}
