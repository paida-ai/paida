use super::*;
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Workspace(PathBuf);
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn predict(
    src: RgbaImage,
    mask: GrayImage,
    prompt: &str,
    seed: u32,
    stop: &AtomicBool,
    panorama: bool,
    progress: &dyn Fn(&'static str),
) -> Result<RgbaImage> {
    let (python, base) = crate::model::model_paths()?;
    check(stop)?;
    let temp = std::env::temp_dir().join(format!(
        "paida-still-{}-{}",
        std::process::id(),
        project::uid()
    ));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&temp).map_err(|e| e.to_string())?;
    let _guard = Workspace(temp.clone());
    let dims = src.dimensions();
    write(DynamicImage::ImageRgba8(src), &temp.join("image.png"))?;
    write(DynamicImage::ImageLuma8(mask), &temp.join("mask.png"))?;
    let log = temp.join("worker.log");
    let mut cmd = Command::new(python);
    cmd.env_remove("PAIDA_ACCESS_TOKEN")
        .env_remove("PAIDA_TOKEN_FILE")
        .current_dir(&temp)
        .args([
            "-I",
            "-X",
            "utf8",
            "-c",
            include_str!("../../../../tools/still.py"),
        ])
        .arg(base)
        .arg(if panorama { "panorama" } else { "edit" })
        .arg(seed.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            File::create_new(&log).map_err(|e| e.to_string())?,
        ));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    check(stop)?;
    let mut child = cmd
        .spawn()
        .map_err(|_| "无法启动本机图像模型，请检查模型设置")?;
    let mut stdin = child.stdin.take().unwrap();
    let text = prompt.to_owned();
    thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    let begin = Instant::now();
    let mut seam = false;
    let exit = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if stop.load(Ordering::Acquire) || begin.elapsed() > Duration::from_secs(1200) {
            let _ = child.kill();
            let _ = child.wait();
            check(stop)?;
            return Err("本地模型运行超时，原图保留".into());
        }
        if panorama && !seam && temp.join("seam").exists() {
            progress("修复全景接缝");
            seam = true;
        }
        thread::sleep(Duration::from_millis(80));
    };
    check(stop)?;
    if !exit.success() {
        let msg = fs::read_to_string(&log).unwrap_or_default();
        if msg.contains("non-finite latents") {
            return Err("本地推理出现无效数值，请检查设备精度".into());
        }
        if msg.contains("请调整图片或提示词") {
            return Err("请调整图片或提示词后再试".into());
        }
        if msg.contains("out of memory") {
            return Err("本机显存不足，请关闭其他推理任务".into());
        }
        return Err("本地图像模型未完成，请检查推理环境和权重".into());
    }
    let output = load(&temp.join("result.png"))?;
    if output.dimensions() != dims {
        return Err("模型返回图片尺寸错误".into());
    }
    Ok(output)
}

pub(super) fn retouch(
    src: &RgbaImage,
    mask: &GrayImage,
    prompt: &str,
    seed: u32,
    stop: &AtomicBool,
) -> Result<(RgbaImage, u32, u32)> {
    if prompt.trim().is_empty() {
        return Err("请填写修改要求".into());
    }
    let [left, top, w, h] = mask::bounds(mask)?;
    let (sw, sh) = src.dimensions();
    let side = (w.max(h) * 3).max(512);
    let (cw, ch) = (side.min(sw), side.min(sh));
    let x = (left + w / 2).saturating_sub(cw / 2).min(sw - cw);
    let y = (top + h / 2).saturating_sub(ch / 2).min(sh - ch);
    let [tw, th] = display_size(cw, ch, 512.).map(|v| ((v / 8.).round() as u32 * 8).max(128));
    let patch = imageops::crop_imm(src, x, y, cw, ch).to_image();
    let area = imageops::crop_imm(mask, x, y, cw, ch).to_image();
    let patch = imageops::resize(&patch, tw, th, FilterType::Triangle);
    let area = imageops::resize(&area, tw, th, FilterType::Triangle);
    let mut expanded = GrayImage::new(tw, th);
    // Add a narrow context margin for the model only. The final composition
    // uses the unexpanded mask at the original image resolution.
    for (px, py, v) in imageops::fast_blur(&area, 3.0).enumerate_pixels() {
        if v[0] > 2 || area.get_pixel(px, py)[0] > 0 {
            expanded.get_pixel_mut(px, py)[0] = 255;
        }
    }
    let image = predict(patch, expanded, prompt, seed, stop, false, &|_| {})?;
    Ok((
        imageops::resize(&image, cw, ch, FilterType::CatmullRom),
        x,
        y,
    ))
}
pub(super) fn extend(
    src: &RgbaImage,
    placement: Lens,
    prompt: &str,
    seed: u32,
    stop: &AtomicBool,
    progress: &dyn Fn(&'static str),
) -> Result<RgbaImage> {
    progress("扩展全景");
    let (seed_image, mask) = panorama::place(src, placement, 1024, false);
    let generated = predict(seed_image, mask, prompt, seed, stop, true, progress)?;
    check(stop)?;
    progress("合成 360° 场景");
    let width = (src.width().saturating_mul(3).clamp(2048, 4096) / 2) * 2;
    let mut texture = imageops::resize(&generated, width, width / 2, FilterType::CatmullRom);
    panorama::blend_original(&mut texture, src, placement);
    panorama::finish(&mut texture);
    Ok(texture)
}
