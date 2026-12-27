use crate::model::{FrameCrop, FrameItem, FrameMarker, WsheetProject};
use base64::Engine;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader, Limits, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;
use walkdir::WalkDir;

pub const PREVIEW_CACHE_MAX_EDGE: u32 = 1400;
pub const LIVE_INGEST_MAX_EDGE: u32 = 2000;
pub const LARGE_IMAGE_BYTES_THRESHOLD: u64 = 80 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct ImportProgressEvent {
    pub completed: usize,
    pub total: usize,
    pub filename: String,
    pub frame: Option<FrameItem>,
    pub error: Option<String>,
}

/// Strips Windows extended-length verbatim path prefixes returned by `fs::canonicalize`:
/// - `\\?\UNC\server\share\...` -> `\\server\share\...`
/// - `\\?\C:\...` -> `C:\...`
pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    if raw
        .get(..8)
        .map(|p| p.eq_ignore_ascii_case(r"\\?\UNC\"))
        .unwrap_or(false)
    {
        return PathBuf::from(format!(r"\\{}", &raw[8..]));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Resolves the `<project>_assets/` directory for a given `.wsheet` path or fallback workspace dir.
pub fn assets_dir_for_project(project_path: Option<&Path>, fallback_base_dir: &Path) -> PathBuf {
    if let Some(p) = project_path {
        let parent = p.parent().unwrap_or(fallback_base_dir);
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("warmsheet_project");
        parent.join(format!("{stem}_assets"))
    } else {
        fallback_base_dir.join("unsaved_session_assets")
    }
}

fn decode_image_primary(path: &Path) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::open(path)
        .map_err(|e| format!("Failed opening image '{}': {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("Failed guessing image format '{}': {e}", path.display()))?;
    reader.limits(Limits::no_limits());
    reader
        .decode()
        .map_err(|e| format!("Failed decoding image '{}': {e}", path.display()))
}

#[cfg(target_os = "macos")]
fn decode_image_via_macos_sips(path: &Path) -> Result<DynamicImage, String> {
    struct TempFileGuard(PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    let temp_jpg = std::env::temp_dir().join(format!("warmsheet_sips_{}.jpg", Uuid::new_v4()));
    let _guard = TempFileGuard(temp_jpg.clone());

    let output = std::process::Command::new("sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "92"])
        .arg(path)
        .arg("--out")
        .arg(&temp_jpg)
        .output()
        .map_err(|e| format!("Failed spawning macOS sips fallback: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!(
            "macOS sips exited with {}: {}",
            output.status,
            if detail.is_empty() {
                "unknown error"
            } else {
                &detail
            }
        ));
    }

    let mut reader = ImageReader::open(&temp_jpg)
        .map_err(|e| format!("Failed opening sips fallback JPEG: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Failed guessing sips fallback JPEG format: {e}"))?;
    reader.limits(Limits::no_limits());
    reader
        .decode()
        .map_err(|e| format!("Failed decoding sips fallback JPEG: {e}"))
}

/// Decodes JPEG, PNG, 8-bit or 16-bit TIFF (including 400MB+ large scans, and WebP/BMP)
/// into a clean 8-bit RGB image with decoding limits lifted and macOS `sips` fallback.
pub fn decode_image_to_rgb8(path: &Path) -> Result<(RgbImage, u32, u32), String> {
    let img = match decode_image_primary(path) {
        Ok(img) => img,
        Err(primary_err) => {
            #[cfg(target_os = "macos")]
            {
                if path.is_file() {
                    match decode_image_via_macos_sips(path) {
                        Ok(fallback_img) => fallback_img,
                        Err(sips_err) => {
                            return Err(format!("{primary_err} (sips fallback failed: {sips_err})"));
                        }
                    }
                } else {
                    return Err(primary_err);
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                return Err(primary_err);
            }
        }
    };
    let (w, h) = img.dimensions();
    let rgb = dynamic_to_rgb8_normalized(img);
    Ok((rgb, w, h))
}

pub fn decode_bytes_to_rgb8(bytes: &[u8]) -> Result<(RgbImage, u32, u32), String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed guessing in-memory image format: {e}"))?;
    reader.limits(Limits::no_limits());
    let img = reader
        .decode()
        .map_err(|e| format!("Failed decoding in-memory image bytes: {e}"))?;
    let (w, h) = img.dimensions();
    let rgb = dynamic_to_rgb8_normalized(img);
    Ok((rgb, w, h))
}

/// Safely normalizes 8-bit and 16-bit images (including 16-bit scanned TIFFs) to 8-bit sRGB.
pub fn dynamic_to_rgb8_normalized(img: DynamicImage) -> RgbImage {
    img.to_rgb8()
}

pub fn resize_max_edge(rgb: &RgbImage, max_edge: u32) -> RgbImage {
    let (w, h) = rgb.dimensions();
    let longest = w.max(h);
    if longest <= max_edge || longest == 0 {
        return rgb.clone();
    }
    let scale = max_edge as f32 / longest as f32;
    let new_w = ((w as f32 * scale).round() as u32).max(1);
    let new_h = ((h as f32 * scale).round() as u32).max(1);
    // Triangle filter is ~6x faster than Lanczos3 on 24MP+ scans while staying crisp for 1400-2000px previews
    image::imageops::resize(rgb, new_w, new_h, FilterType::Triangle)
}

pub fn write_jpeg(rgb: &RgbImage, out_path: &Path, quality: u8) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating directory '{}': {e}", parent.display()))?;
        }
    }
    let (w, h) = rgb.dimensions();
    let mut buf = Vec::with_capacity(((w * h) / 6).max(16_384) as usize);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("Failed encoding JPEG '{}': {e}", out_path.display()))?;
    fs::write(out_path, buf)
        .map_err(|e| format!("Failed writing JPEG '{}': {e}", out_path.display()))
}

/// Expands dropped file and folder paths into a clean, sorted list of supported image files.
pub fn expand_import_paths(paths: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for raw in paths {
        let p = PathBuf::from(raw);
        if p.is_file() {
            if is_supported_image_extension(&p) {
                out.push(p);
            }
        } else if p.is_dir() {
            let mut dir_files: Vec<PathBuf> = WalkDir::new(&p)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
                .map(|e| e.into_path())
                .filter(|fp| is_supported_image_extension(fp))
                .collect();
            dir_files.sort();
            out.extend(dir_files);
        }
    }
    out
}

#[cfg(not(windows))]
fn parse_windows_style_segments(raw: &str) -> Option<(String, Vec<&str>)> {
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        if bytes.len() > 2 && bytes[2] != b'\\' && bytes[2] != b'/' {
            return None;
        }
        let root = raw[..2].to_ascii_lowercase();
        let rest = if raw.len() > 2 { &raw[2..] } else { "" };
        let mut segs: Vec<&str> = Vec::new();
        for part in rest.split(['\\', '/']) {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." {
                segs.pop();
            } else {
                segs.push(part);
            }
        }
        return Some((root, segs));
    }
    if let Some(after_slashes) = raw.strip_prefix(r"\\") {
        if after_slashes.starts_with('?') || after_slashes.starts_with('.') {
            return None;
        }
        let mut iter = after_slashes.split(['\\', '/']).filter(|s| !s.is_empty());
        let server = iter.next()?.to_ascii_lowercase();
        let share = iter.next()?.to_ascii_lowercase();
        let root = format!(r"\\{server}\{share}");
        let mut segs: Vec<&str> = Vec::new();
        for part in iter {
            if part == "." {
                continue;
            }
            if part == ".." {
                segs.pop();
            } else {
                segs.push(part);
            }
        }
        return Some((root, segs));
    }
    None
}

/// Computes a portable relative path from `base_dir` to `target` without requiring symlinks.
pub fn compute_relative_path(base_dir: &Path, target: &Path) -> Option<String> {
    let base_clean = strip_windows_verbatim_prefix(base_dir.to_path_buf());
    let target_clean = strip_windows_verbatim_prefix(target.to_path_buf());

    #[cfg(not(windows))]
    {
        let base_str = base_clean.to_string_lossy();
        let target_str = target_clean.to_string_lossy();
        let base_win = parse_windows_style_segments(&base_str);
        let target_win = parse_windows_style_segments(&target_str);
        match (base_win, target_win) {
            (Some((b_root, b_segs)), Some((t_root, t_segs))) => {
                if b_root != t_root {
                    return None;
                }
                let mut common = 0;
                while common < b_segs.len()
                    && common < t_segs.len()
                    && b_segs[common].eq_ignore_ascii_case(t_segs[common])
                {
                    common += 1;
                }
                let mut parts: Vec<&str> = Vec::new();
                for _ in common..b_segs.len() {
                    parts.push("..");
                }
                for seg in &t_segs[common..] {
                    parts.push(seg);
                }
                return Some(parts.join("/"));
            }
            (Some(_), None) | (None, Some(_)) => return None,
            (None, None) => {}
        }
    }

    let base_comps: Vec<Component> = base_clean.components().collect();
    let target_comps: Vec<Component> = target_clean.components().collect();

    if base_comps.is_empty() || target_comps.is_empty() {
        return None;
    }
    // On Windows different drive prefixes cannot be relativized
    if base_comps[0] != target_comps[0] {
        return None;
    }

    let mut common = 0;
    while common < base_comps.len()
        && common < target_comps.len()
        && base_comps[common] == target_comps[common]
    {
        common += 1;
    }

    let mut rel = PathBuf::new();
    for _ in common..base_comps.len() {
        rel.push("..");
    }
    for comp in &target_comps[common..] {
        rel.push(comp.as_os_str());
    }
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// Imports a disk image (JPEG, PNG, 8/16-bit TIFF) using Tier-1 linked reference + Tier-2 1400px JPEG preview cache.
pub fn import_disk_frame(
    source_path: &Path,
    project_path: Option<&Path>,
    fallback_base_dir: &Path,
    frame_index: usize,
) -> Result<FrameItem, String> {
    let canonical_source = fs::canonicalize(source_path)
        .map(strip_windows_verbatim_prefix)
        .unwrap_or_else(|_| strip_windows_verbatim_prefix(source_path.to_path_buf()));
    let (rgb, width, height) = decode_image_to_rgb8(&canonical_source)?;
    let preview = resize_max_edge(&rgb, PREVIEW_CACHE_MAX_EDGE);

    let id = Uuid::new_v4().to_string();
    let assets_dir = assets_dir_for_project(project_path, fallback_base_dir);
    let preview_path = assets_dir.join("previews").join(format!("{id}.jpg"));
    write_jpeg(&preview, &preview_path, 88)?;

    let source_rel_path = project_path
        .and_then(|p| p.parent())
        .and_then(|base| compute_relative_path(base, &canonical_source));

    let original_filename = canonical_source
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("scan.jpg")
        .to_string();

    let seed = id
        .bytes()
        .fold(91u32, |acc, b| acc.wrapping_mul(33).wrapping_add(b as u32));

    Ok(FrameItem {
        id,
        index: frame_index,
        frame_number: format!("{}", frame_index + 1),
        original_filename,
        source_rel_path,
        source_abs_path: Some(canonical_source.to_string_lossy().to_string()),
        cached_preview_path: Some(preview_path.to_string_lossy().to_string()),
        cached_source_path: None,
        source_missing: false,
        is_live_ingested: false,
        width,
        height,
        crop: FrameCrop::default(),
        marker: FrameMarker {
            seed,
            ..FrameMarker::default()
        },
        shot_date: None,
        camera: None,
        lens: None,
    })
}

/// Batch-imports disk image files with progress callbacks, decoding regular (<80MB) images in parallel
/// and large (>=80MB) scans sequentially to prevent excessive peak RAM usage.
pub fn import_disk_batch_with_progress<F>(
    expanded: &[PathBuf],
    project_path: Option<&Path>,
    cache_root: &Path,
    start_idx: usize,
    on_progress: F,
) -> Result<Vec<FrameItem>, String>
where
    F: Fn(ImportProgressEvent) + Sync,
{
    if expanded.is_empty() {
        return Err("임포트할 지원 이미지 파일이 없습니다.".to_string());
    }

    // Pre-create previews directory once before spawning parallel Rayon workers
    let assets_dir = assets_dir_for_project(project_path, cache_root);
    let _ = fs::create_dir_all(assets_dir.join("previews"));

    let total = expanded.len();
    let mut regular: Vec<(usize, &PathBuf)> = Vec::new();
    let mut large: Vec<(usize, &PathBuf)> = Vec::new();
    for (offset, path) in expanded.iter().enumerate() {
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size >= LARGE_IMAGE_BYTES_THRESHOLD {
            large.push((offset, path));
        } else {
            regular.push((offset, path));
        }
    }

    let completed_counter = AtomicUsize::new(0);
    let process_one =
        |(offset, path): &(usize, &PathBuf)| -> Result<(usize, FrameItem), (usize, String, String)> {
            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("scan")
                .to_string();
            let res = import_disk_frame(path, project_path, cache_root, start_idx + *offset);
            let completed = completed_counter.fetch_add(1, Ordering::Relaxed) + 1;
            match res {
                Ok(frame) => {
                    on_progress(ImportProgressEvent {
                        completed,
                        total,
                        filename,
                        frame: Some(frame.clone()),
                        error: None,
                    });
                    Ok((*offset, frame))
                }
                Err(err_msg) => {
                    eprintln!(
                        "[WarmSheet] Import failed for '{}': {}",
                        path.display(),
                        err_msg
                    );
                    on_progress(ImportProgressEvent {
                        completed,
                        total,
                        filename: filename.clone(),
                        frame: None,
                        error: Some(err_msg.clone()),
                    });
                    Err((*offset, filename, err_msg))
                }
            }
        };

    let regular_outcomes: Vec<_> = regular.par_iter().map(&process_one).collect();
    let large_outcomes: Vec<_> = large.iter().map(&process_one).collect();

    let mut indexed_results: Vec<(usize, FrameItem)> = Vec::with_capacity(total);
    let mut failures: Vec<(usize, String, String)> = Vec::new();
    for outcome in regular_outcomes.into_iter().chain(large_outcomes.into_iter()) {
        match outcome {
            Ok(item) => indexed_results.push(item),
            Err(fail) => failures.push(fail),
        }
    }

    // Restore exact original input order across both buckets
    indexed_results.sort_by_key(|(offset, _)| *offset);
    let imported: Vec<FrameItem> = indexed_results.into_iter().map(|(_, f)| f).collect();

    if imported.is_empty() {
        failures.sort_by_key(|(offset, _, _)| *offset);
        if let Some((_, first_name, first_err)) = failures.first() {
            return Err(format!(
                "이미지 임포트에 실패했습니다 ({}/{} 실패). 첫 번째 오류 [{}]: {}",
                failures.len(),
                total,
                first_name,
                first_err
            ));
        }
        return Err("이미지 임포트에 실패했습니다.".to_string());
    }

    Ok(imported)
}

/// Decodes a live-ingested file with up to 5 attempts (200ms apart) to avoid read/write race
/// conditions when Warmscan has just created or is still flushing the image file to disk.
fn decode_live_file_with_retry(path: &Path) -> Result<(RgbImage, u32, u32), String> {
    const MAX_ATTEMPTS: usize = 5;
    const RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

    let mut last_err = String::new();
    let mut prev_len: Option<u64> = None;

    for attempt in 0..MAX_ATTEMPTS {
        let meta_len = fs::metadata(path).ok().map(|m| m.len());
        match meta_len {
            None => {
                last_err = format!("Live file not yet available: {}", path.display());
                prev_len = None;
            }
            Some(0) => {
                last_err = format!("Live file is empty (still writing): {}", path.display());
                prev_len = Some(0);
            }
            Some(len_before) => {
                let still_growing = prev_len.map(|p| p != len_before).unwrap_or(false);
                prev_len = Some(len_before);

                if still_growing && attempt + 1 < MAX_ATTEMPTS {
                    last_err = format!(
                        "Live file size still stabilizing ({len_before} bytes): {}",
                        path.display()
                    );
                } else {
                    match decode_image_to_rgb8(path) {
                        Ok(decoded) => {
                            let len_after = fs::metadata(path).ok().map(|m| m.len());
                            if len_after == Some(len_before) || attempt + 1 == MAX_ATTEMPTS {
                                return Ok(decoded);
                            }
                            prev_len = len_after;
                            last_err = format!(
                                "Live file size changed during decode: {}",
                                path.display()
                            );
                        }
                        Err(err) => {
                            last_err = err;
                        }
                    }
                }
            }
        }

        if attempt + 1 < MAX_ATTEMPTS {
            std::thread::sleep(RETRY_INTERVAL);
        }
    }

    Err(format!(
        "Failed decoding live frame after {MAX_ATTEMPTS} attempts: {last_err}"
    ))
}

/// Ingests a live-streamed cut from Warmscan (file_path or base64 JPEG), storing a 2000px JPEG directly in `<project>_assets/live/`.
pub fn ingest_live_frame(
    file_path: Option<&str>,
    image_base64: Option<&str>,
    filename: Option<&str>,
    frame_number: Option<&str>,
    project_path: Option<&Path>,
    fallback_base_dir: &Path,
    frame_index: usize,
) -> Result<FrameItem, String> {
    let (rgb, width, height, inferred_name, orig_abs) = if let Some(fp) = file_path {
        let p = strip_windows_verbatim_prefix(PathBuf::from(fp));
        let (rgb, w, h) = decode_live_file_with_retry(&p)?;
        let name = filename
            .map(|s| s.to_string())
            .or_else(|| p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| format!("warmscan_{:03}.jpg", frame_index + 1));
        (rgb, w, h, name, Some(p.to_string_lossy().to_string()))
    } else if let Some(b64) = image_base64 {
        let clean = b64
            .split_once(",")
            .map(|(_, rhs)| rhs)
            .unwrap_or(b64)
            .trim();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(clean)
            .map_err(|e| format!("Invalid base64 image payload: {e}"))?;
        let (rgb, w, h) = decode_bytes_to_rgb8(&bytes)?;
        let name = filename
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("warmscan_{:03}.jpg", frame_index + 1));
        (rgb, w, h, name, None)
    } else {
        return Err("Warmscan ingest requires either file_path or image_base64".to_string());
    };

    let live_img = resize_max_edge(&rgb, LIVE_INGEST_MAX_EDGE);
    let (live_w, live_h) = live_img.dimensions();

    let id = Uuid::new_v4().to_string();
    let assets_dir = assets_dir_for_project(project_path, fallback_base_dir);
    let live_path = assets_dir.join("live").join(format!("{id}.jpg"));
    write_jpeg(&live_img, &live_path, 92)?;

    let seed = id
        .bytes()
        .fold(173u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));

    let (stored_w, stored_h) = if orig_abs.is_some() {
        (width, height)
    } else {
        (live_w, live_h)
    };

    Ok(FrameItem {
        id,
        index: frame_index,
        frame_number: frame_number
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("{}", frame_index + 1)),
        original_filename: inferred_name,
        source_rel_path: None,
        source_abs_path: orig_abs,
        cached_preview_path: Some(live_path.to_string_lossy().to_string()),
        cached_source_path: Some(live_path.to_string_lossy().to_string()),
        source_missing: false,
        is_live_ingested: true,
        width: stored_w,
        height: stored_h,
        crop: FrameCrop::default(),
        marker: FrameMarker {
            seed,
            ..FrameMarker::default()
        },
        shot_date: None,
        camera: None,
        lens: None,
    })
}

/// Resolves the best existing full-res original path for a frame (checking relative path first, then absolute).
pub fn resolve_original_path(frame: &FrameItem, project_path: Option<&Path>) -> Option<PathBuf> {
    if let (Some(proj), Some(rel)) = (project_path, frame.source_rel_path.as_deref()) {
        if let Some(parent) = proj.parent() {
            let candidate = parent.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(abs) = frame.source_abs_path.as_deref() {
        let candidate = PathBuf::from(abs);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(cached_src) = frame.cached_source_path.as_deref() {
        let candidate = PathBuf::from(cached_src);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolves the best existing image path for export: full-res original when available, else cached preview.
pub fn resolve_best_export_path(frame: &FrameItem, project_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(orig) = resolve_original_path(frame, project_path) {
        return Some(orig);
    }
    if let Some(prev) = frame.cached_preview_path.as_deref() {
        let candidate = PathBuf::from(prev);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolves cached preview / live asset paths relative to the current `.wsheet` location
/// when a project folder was moved across directories or machines (Mac <-> Windows).
fn recover_portable_cache_paths(frame: &mut FrameItem, project_path: &Path) {
    let fallback = project_path.parent().unwrap_or_else(|| Path::new("."));
    let assets_dir = assets_dir_for_project(Some(project_path), fallback);

    let preview_candidate = assets_dir.join("previews").join(format!("{}.jpg", frame.id));
    let live_candidate = assets_dir.join("live").join(format!("{}.jpg", frame.id));

    let preview_ok = frame
        .cached_preview_path
        .as_deref()
        .map(|p| Path::new(p).is_file())
        .unwrap_or(false);

    if !preview_ok {
        let ordered = if frame.is_live_ingested {
            [&live_candidate, &preview_candidate]
        } else {
            [&preview_candidate, &live_candidate]
        };
        for cand in ordered {
            if cand.is_file() {
                frame.cached_preview_path = Some(cand.to_string_lossy().to_string());
                break;
            }
        }
    }

    let source_cache_ok = frame
        .cached_source_path
        .as_deref()
        .map(|p| Path::new(p).is_file())
        .unwrap_or(false);

    if !source_cache_ok && (frame.is_live_ingested || frame.cached_source_path.is_some()) {
        if live_candidate.is_file() {
            frame.cached_source_path = Some(live_candidate.to_string_lossy().to_string());
        } else if preview_candidate.is_file() && frame.is_live_ingested {
            frame.cached_source_path = Some(preview_candidate.to_string_lossy().to_string());
        }
    }
}

/// Checks every frame in a project, recovers moved `<stem>_assets/` cache paths,
/// and updates `source_missing` flags without touching existing cached previews.
pub fn refresh_source_links(project: &mut WsheetProject) {
    let proj_path_owned = project.project_path.clone().map(PathBuf::from);
    let proj_path = proj_path_owned.as_deref();

    for frame in &mut project.frames {
        if let Some(pp) = proj_path {
            recover_portable_cache_paths(frame, pp);
        }

        if frame.is_live_ingested {
            let live_ok = frame
                .cached_source_path
                .as_deref()
                .map(|p| Path::new(p).is_file())
                .unwrap_or(false)
                || frame
                    .cached_preview_path
                    .as_deref()
                    .map(|p| Path::new(p).is_file())
                    .unwrap_or(false);
            frame.source_missing = !live_ok;

            // Self-heal legacy live frames whose width/height were independently clamped to 2000x2000
            if let Some(dim_path) = resolve_best_export_path(frame, proj_path) {
                if let Ok((actual_w, actual_h)) = image::image_dimensions(&dim_path) {
                    if actual_w > 0 && actual_h > 0 {
                        let actual_aspect = actual_w as f64 / actual_h as f64;
                        let stored_aspect = if frame.width > 0 && frame.height > 0 {
                            frame.width as f64 / frame.height as f64
                        } else {
                            0.0
                        };
                        if (actual_aspect - stored_aspect).abs() > 0.02 {
                            frame.width = actual_w;
                            frame.height = actual_h;
                        }
                    }
                }
            }
        } else {
            let orig = resolve_original_path(frame, proj_path);
            frame.source_missing = orig.is_none();
        }
    }
}

/// Relinks a single frame to a newly selected file on disk and regenerates its 1400px preview cache.
pub fn relink_single_frame(
    project: &mut WsheetProject,
    frame_id: &str,
    new_source_path: &Path,
    fallback_base_dir: &Path,
) -> Result<bool, String> {
    let canonical = fs::canonicalize(new_source_path)
        .map(strip_windows_verbatim_prefix)
        .unwrap_or_else(|_| strip_windows_verbatim_prefix(new_source_path.to_path_buf()));
    if !canonical.is_file() {
        return Err(format!("Target file does not exist: {}", canonical.display()));
    }
    let proj_path = project.project_path.clone().map(PathBuf::from);
    let assets_dir = assets_dir_for_project(proj_path.as_deref(), fallback_base_dir);

    let frame = project
        .frames
        .iter_mut()
        .find(|f| f.id == frame_id)
        .ok_or_else(|| format!("Frame '{frame_id}' not found"))?;

    let (rgb, width, height) = decode_image_to_rgb8(&canonical)?;
    let preview = resize_max_edge(&rgb, PREVIEW_CACHE_MAX_EDGE);
    let preview_path = assets_dir.join("previews").join(format!("{}.jpg", frame.id));
    write_jpeg(&preview, &preview_path, 88)?;

    frame.source_abs_path = Some(canonical.to_string_lossy().to_string());
    frame.source_rel_path = proj_path
        .as_deref()
        .and_then(|p| p.parent())
        .and_then(|base| compute_relative_path(base, &canonical));
    frame.original_filename = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&frame.original_filename)
        .to_string();
    frame.cached_preview_path = Some(preview_path.to_string_lossy().to_string());
    frame.source_missing = false;
    frame.width = width;
    frame.height = height;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelinkReport {
    pub relinked_count: usize,
    pub still_missing_count: usize,
    pub matched_frame_ids: Vec<String>,
}

/// Batch-relinks missing frames by scanning `search_folder` recursively and matching by filename
/// (exact case-insensitive filename first, then unique file stem fallback for supported image extensions).
pub fn relink_folder_batch(
    project: &mut WsheetProject,
    search_folder: &Path,
    fallback_base_dir: &Path,
) -> Result<RelinkReport, String> {
    if !search_folder.is_dir() {
        return Err(format!("Folder does not exist: {}", search_folder.display()));
    }

    refresh_source_links(project);

    let mut by_exact_name: HashMap<String, PathBuf> = HashMap::new();
    let mut by_stem: HashMap<String, Vec<PathBuf>> = HashMap::new();

    for entry in WalkDir::new(search_folder)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let path = entry.into_path();
        if !is_supported_image_extension(&path) {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            by_exact_name
                .entry(name.to_lowercase())
                .or_insert_with(|| path.clone());
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            by_stem.entry(stem.to_lowercase()).or_default().push(path);
        }
    }

    let missing_ids: Vec<(String, String)> = project
        .frames
        .iter()
        .filter(|f| f.source_missing && !f.is_live_ingested)
        .map(|f| (f.id.clone(), f.original_filename.clone()))
        .collect();

    let mut matched_frame_ids = Vec::new();
    for (frame_id, orig_name) in missing_ids {
        let lower_name = orig_name.to_lowercase();
        let candidate = by_exact_name.get(&lower_name).cloned().or_else(|| {
            let stem = Path::new(&orig_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())?;
            let list = by_stem.get(&stem)?;
            if list.len() == 1 {
                Some(list[0].clone())
            } else {
                None
            }
        });

        if let Some(found_path) = candidate {
            if relink_single_frame(project, &frame_id, &found_path, fallback_base_dir).is_ok() {
                matched_frame_ids.push(frame_id);
            }
        }
    }

    refresh_source_links(project);
    let still_missing_count = project.frames.iter().filter(|f| f.source_missing).count();

    Ok(RelinkReport {
        relinked_count: matched_frame_ids.len(),
        still_missing_count,
        matched_frame_ids,
    })
}

pub fn is_supported_image_extension(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()).map(|s| s.to_lowercase()) {
        Some(ext) => matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "tif" | "tiff" | "webp" | "bmp"),
        None => false,
    }
}

fn is_unsaved_session_asset_path(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str() == "unsaved_session_assets")
}

/// Removes temporary preview/live assets accumulated under `<app_cache_dir>/unsaved_session_assets`.
pub fn cleanup_unsaved_session_assets(app_cache_dir: &Path) {
    let unsaved_dir = assets_dir_for_project(None, app_cache_dir);
    if unsaved_dir.exists() {
        let _ = fs::remove_dir_all(&unsaved_dir);
    }
}

/// Copies cached assets into `<new_project>_assets/` when saving a project to a new `.wsheet` path,
/// cleans up migrated `unsaved_session_assets` temp files, and updates relative source paths accordingly.
pub fn relocate_assets_for_project_save(
    project: &mut WsheetProject,
    new_project_path: &Path,
) -> Result<(), String> {
    let parent = new_project_path
        .parent()
        .ok_or_else(|| "Invalid project path without parent directory".to_string())?;
    let target_assets_dir = assets_dir_for_project(Some(new_project_path), parent);
    fs::create_dir_all(target_assets_dir.join("previews"))
        .map_err(|e| format!("Failed creating previews dir: {e}"))?;
    fs::create_dir_all(target_assets_dir.join("live"))
        .map_err(|e| format!("Failed creating live dir: {e}"))?;

    for frame in &mut project.frames {
        if let Some(abs) = frame.source_abs_path.as_deref() {
            frame.source_rel_path = compute_relative_path(parent, Path::new(abs));
        }
        if let Some(prev) = frame.cached_preview_path.clone() {
            let prev_path = Path::new(&prev);
            if prev_path.is_file() {
                let subdir = if frame.is_live_ingested { "live" } else { "previews" };
                let dest = target_assets_dir.join(subdir).join(format!("{}.jpg", frame.id));
                let copied_ok = if dest != prev_path {
                    if fs::copy(prev_path, &dest).is_ok() {
                        if is_unsaved_session_asset_path(prev_path) {
                            let _ = fs::remove_file(prev_path);
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    true
                };
                if copied_ok {
                    let dest_str = dest.to_string_lossy().to_string();
                    frame.cached_preview_path = Some(dest_str.clone());
                    if frame.is_live_ingested {
                        frame.cached_source_path = Some(dest_str);
                    }
                }
            }
        }
    }
    project.project_path = Some(new_project_path.to_string_lossy().to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, ImageFormat, Rgb};

    fn create_sample_image(path: &Path, w: u32, h: u32, r: u8, g: u8, b: u8) {
        let img: RgbImage = ImageBuffer::from_fn(w, h, |x, y| {
            let delta = ((x + y) % 30) as u8;
            Rgb([r.saturating_add(delta), g, b])
        });
        img.save(path).unwrap();
    }

    #[test]
    fn disk_import_and_folder_relink_matcher_works() {
        let tmp = tempfile::tempdir().unwrap();
        let orig_dir = tmp.path().join("orig_scans");
        let moved_dir = tmp.path().join("moved_archive").join("roll_a");
        fs::create_dir_all(&orig_dir).unwrap();
        fs::create_dir_all(&moved_dir).unwrap();

        let img1 = orig_dir.join("ROLL01_001.png");
        let img2 = orig_dir.join("ROLL01_002.tif");
        create_sample_image(&img1, 1800, 1200, 140, 80, 50);
        create_sample_image(&img2, 1600, 1066, 60, 110, 160);

        let proj_file = tmp.path().join("roll01.wsheet");
        let mut project = WsheetProject::default();
        project.project_path = Some(proj_file.to_string_lossy().to_string());

        let f1 = import_disk_frame(&img1, Some(&proj_file), tmp.path(), 0).unwrap();
        let f2 = import_disk_frame(&img2, Some(&proj_file), tmp.path(), 1).unwrap();
        assert!(Path::new(f1.cached_preview_path.as_ref().unwrap()).is_file());
        assert!(Path::new(f2.cached_preview_path.as_ref().unwrap()).is_file());

        project.frames.push(f1);
        project.frames.push(f2);

        // Move originals to another folder to simulate broken links
        fs::rename(&img1, moved_dir.join("ROLL01_001.png")).unwrap();
        fs::rename(&img2, moved_dir.join("roll01_002.tif")).unwrap();

        refresh_source_links(&mut project);
        assert!(project.frames[0].source_missing);
        assert!(project.frames[1].source_missing);
        // Cached preview must remain intact
        assert!(Path::new(project.frames[0].cached_preview_path.as_ref().unwrap()).is_file());

        // Batch folder relink (including case-insensitive match)
        let report = relink_folder_batch(&mut project, &tmp.path().join("moved_archive"), tmp.path()).unwrap();
        assert_eq!(report.relinked_count, 2);
        assert_eq!(report.still_missing_count, 0);
        assert!(!project.frames[0].source_missing);
        assert!(!project.frames[1].source_missing);
    }

    #[test]
    fn live_ingest_base64_creates_2000px_cached_asset() {
        let tmp = tempfile::tempdir().unwrap();
        let src_path = tmp.path().join("src.jpg");
        create_sample_image(&src_path, 2600, 1733, 180, 120, 90);
        let bytes = fs::read(&src_path).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);

        let frame = ingest_live_frame(
            None,
            Some(&b64),
            Some("warmscan_cut_01.jpg"),
            Some("1"),
            None,
            tmp.path(),
            0,
        )
        .unwrap();

        assert!(frame.is_live_ingested);
        let live_path = PathBuf::from(frame.cached_source_path.unwrap());
        assert!(live_path.is_file());
        let saved = image::open(&live_path).unwrap();
        let (sw, sh) = saved.dimensions();
        assert_eq!(sw.max(sh), 2000);
        // Must preserve true 3:2 aspect ratio instead of clamping both axes independently
        assert_eq!((frame.width, frame.height), (sw, sh));
        let stored_aspect = frame.width as f64 / frame.height as f64;
        assert!(
            (stored_aspect - 1.5).abs() < 0.01,
            "Expected ~1.5 aspect ratio, got {}x{} ({stored_aspect:.3})",
            frame.width,
            frame.height
        );
    }

    #[test]
    fn moved_wsheet_recovers_cached_previews_and_live_assets() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();

        let src_disk = dir_a.path().join("scan_01.png");
        let src_live = dir_a.path().join("live_02.jpg");
        create_sample_image(&src_disk, 1200, 800, 110, 90, 70);
        create_sample_image(&src_live, 1200, 800, 70, 110, 140);

        let proj_a = dir_a.path().join("trip_roll.wsheet");
        let mut project = WsheetProject::default();
        let f_disk = import_disk_frame(&src_disk, Some(&proj_a), dir_a.path(), 0).unwrap();
        let f_live = ingest_live_frame(
            Some(src_live.to_str().unwrap()),
            None,
            Some("live_02.jpg"),
            Some("2"),
            Some(&proj_a),
            dir_a.path(),
            1,
        )
        .unwrap();
        let f_disk_id = f_disk.id.clone();
        let f_live_id = f_live.id.clone();
        project.frames.push(f_disk);
        project.frames.push(f_live);
        relocate_assets_for_project_save(&mut project, &proj_a).unwrap();

        let serialized = serde_json::to_string_pretty(&project).unwrap();
        fs::write(&proj_a, &serialized).unwrap();

        // Simulate moving `.wsheet` + `trip_roll_assets/` to another machine/directory (`dir_b`)
        let proj_b = dir_b.path().join("trip_roll.wsheet");
        fs::write(&proj_b, &serialized).unwrap();

        let assets_a = dir_a.path().join("trip_roll_assets");
        let assets_b = dir_b.path().join("trip_roll_assets");
        fs::create_dir_all(assets_b.join("previews")).unwrap();
        fs::create_dir_all(assets_b.join("live")).unwrap();
        fs::copy(
            assets_a.join("previews").join(format!("{f_disk_id}.jpg")),
            assets_b.join("previews").join(format!("{f_disk_id}.jpg")),
        )
        .unwrap();
        fs::copy(
            assets_a.join("live").join(format!("{f_live_id}.jpg")),
            assets_b.join("live").join(format!("{f_live_id}.jpg")),
        )
        .unwrap();

        // Drop dir_a so ALL old absolute paths definitely do not exist anymore
        drop(dir_a);

        // Open moved project from dir_b and run refresh_source_links
        let raw_b = fs::read_to_string(&proj_b).unwrap();
        let mut moved_proj: WsheetProject = serde_json::from_str(&raw_b).unwrap();
        moved_proj.project_path = Some(proj_b.to_string_lossy().to_string());
        refresh_source_links(&mut moved_proj);

        let recovered_disk_preview = moved_proj.frames[0]
            .cached_preview_path
            .as_deref()
            .expect("Disk preview path should be recovered");
        assert!(Path::new(recovered_disk_preview).is_file());
        assert!(recovered_disk_preview.contains("trip_roll_assets"));
        // Disk original was in dir_a (deleted), so source_missing is true while preview is recovered
        assert!(moved_proj.frames[0].source_missing);

        let recovered_live_preview = moved_proj.frames[1]
            .cached_preview_path
            .as_deref()
            .expect("Live preview path should be recovered");
        let recovered_live_source = moved_proj.frames[1]
            .cached_source_path
            .as_deref()
            .expect("Live source path should be recovered");
        assert!(Path::new(recovered_live_preview).is_file());
        assert!(Path::new(recovered_live_source).is_file());
        assert!(!moved_proj.frames[1].source_missing);
    }

    #[test]
    fn decode_png_8bit_and_tiff_16bit_from_path_and_bytes() {
        let tmp = tempfile::tempdir().unwrap();

        // 8-bit PNG
        let png_path = tmp.path().join("sample_8bit.png");
        create_sample_image(&png_path, 320, 200, 120, 85, 60);
        let (png_rgb, pw, ph) = decode_image_to_rgb8(&png_path).unwrap();
        assert_eq!((pw, ph), (320, 200));
        assert_eq!(png_rgb.dimensions(), (320, 200));

        let png_bytes = fs::read(&png_path).unwrap();
        let (png_mem_rgb, mpw, mph) = decode_bytes_to_rgb8(&png_bytes).unwrap();
        assert_eq!((mpw, mph), (320, 200));
        assert_eq!(png_mem_rgb.dimensions(), (320, 200));

        // 16-bit TIFF
        let tiff_path = tmp.path().join("sample_16bit.tif");
        let img16: ImageBuffer<Rgb<u16>, Vec<u16>> = ImageBuffer::from_fn(240, 160, |x, y| {
            let r = ((x * 65535) / 240) as u16;
            let g = ((y * 65535) / 160) as u16;
            let b = 32768u16;
            Rgb([r, g, b])
        });
        DynamicImage::ImageRgb16(img16)
            .save_with_format(&tiff_path, ImageFormat::Tiff)
            .unwrap();

        let (tiff_rgb, tw, th) = decode_image_to_rgb8(&tiff_path).unwrap();
        assert_eq!((tw, th), (240, 160));
        assert_eq!(tiff_rgb.dimensions(), (240, 160));
        assert!(tiff_rgb.get_pixel(120, 80)[2] >= 120);

        let tiff_bytes = fs::read(&tiff_path).unwrap();
        let (tiff_mem_rgb, mtw, mth) = decode_bytes_to_rgb8(&tiff_bytes).unwrap();
        assert_eq!((mtw, mth), (240, 160));
        assert_eq!(tiff_mem_rgb.dimensions(), (240, 160));
        assert!(tiff_mem_rgb.get_pixel(120, 80)[2] >= 120);
    }

    #[test]
    fn decode_corrupted_file_returns_err_and_leaves_no_temp_files() {
        let tmp = tempfile::tempdir().unwrap();
        let corrupt_path = tmp.path().join("not_an_image.tif");
        fs::write(&corrupt_path, b"THIS IS NOT A VALID TIFF OR IMAGE FILE").unwrap();

        let count_sips_temps = || -> usize {
            fs::read_dir(std::env::temp_dir())
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .filter(|e| {
                            e.file_name()
                                .to_str()
                                .map(|n| n.starts_with("warmsheet_sips_") && n.ends_with(".jpg"))
                                .unwrap_or(false)
                        })
                        .count()
                })
                .unwrap_or(0)
        };

        let before = count_sips_temps();
        let err = decode_image_to_rgb8(&corrupt_path).unwrap_err();
        let after = count_sips_temps();

        assert!(
            err.contains("Failed decoding image") || err.contains("Failed guessing image format"),
            "Expected primary decode diagnostic in error, got: {err}"
        );
        assert!(
            after <= before,
            "Temp sips fallback file leaked: before={before}, after={after}"
        );

        let bytes_err = decode_bytes_to_rgb8(b"NOT IMAGE BYTES").unwrap_err();
        assert!(!bytes_err.is_empty());
    }

    #[test]
    fn ingest_live_frame_retries_until_file_finishes_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let target_path = tmp.path().join("delayed_scan_01.jpg");
        let cache_dir = tmp.path().join("cache");

        // Start with an empty/partial file simulating an in-progress writer
        fs::write(&target_path, b"").unwrap();

        let writer_path = target_path.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            // Write truncated garbage first to mimic mid-flush state
            let _ = fs::write(&writer_path, b"\xFF\xD8\xFF\xE0PARTIAL");
            std::thread::sleep(std::time::Duration::from_millis(150));
            // Finish writing valid image
            create_sample_image(&writer_path, 320, 200, 180, 110, 70);
        });

        let frame = ingest_live_frame(
            Some(target_path.to_str().unwrap()),
            None,
            None,
            None,
            None,
            &cache_dir,
            0,
        )
        .expect("ingest_live_frame should succeed once file finishes writing");

        writer.join().unwrap();

        assert_eq!(frame.original_filename, "delayed_scan_01.jpg");
        assert!(frame.is_live_ingested);
        assert!(Path::new(frame.cached_source_path.as_deref().unwrap()).is_file());
    }

    #[test]
    fn strip_windows_verbatim_and_compute_relative_path_handle_verbatim_prefixes() {
        assert_eq!(
            strip_windows_verbatim_prefix(PathBuf::from(r"\\?\C:\a\b")),
            PathBuf::from(r"C:\a\b")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share\roll\01.tif")),
            PathBuf::from(r"\\server\share\roll\01.tif")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(PathBuf::from("한글경로/테스트.jpg")),
            PathBuf::from("한글경로/테스트.jpg")
        );

        assert_eq!(
            compute_relative_path(Path::new(r"\\?\C:\a\b"), Path::new(r"C:\a\c")),
            Some("../c".to_string())
        );
        assert_eq!(
            compute_relative_path(Path::new(r"C:\a\b"), Path::new(r"\\?\C:\a\c")),
            Some("../c".to_string())
        );
        assert_eq!(
            compute_relative_path(
                Path::new(r"\\?\UNC\server\share\a\b"),
                Path::new(r"\\server\share\a\c")
            ),
            Some("../c".to_string())
        );
        assert_eq!(
            compute_relative_path(Path::new(r"\\?\C:\a\b"), Path::new(r"D:\a\c")),
            None
        );
    }

    #[test]
    fn relocate_cleans_unsaved_temp_files_and_cleanup_helper_removes_session_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = tmp.path().join("cache");
        let save_dir = tmp.path().join("saved");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&save_dir).unwrap();

        let src = tmp.path().join("cut_01.png");
        create_sample_image(&src, 640, 480, 140, 100, 80);

        let f1 = import_disk_frame(&src, None, &cache_dir, 0).unwrap();
        let temp_preview = PathBuf::from(f1.cached_preview_path.clone().unwrap());
        assert!(temp_preview.is_file());
        assert!(is_unsaved_session_asset_path(&temp_preview));

        let mut project = WsheetProject::default();
        project.frames.push(f1);

        let dest_wsheet = save_dir.join("roll_saved.wsheet");
        relocate_assets_for_project_save(&mut project, &dest_wsheet).unwrap();

        let relocated_preview =
            PathBuf::from(project.frames[0].cached_preview_path.as_deref().unwrap());
        assert!(relocated_preview.is_file());
        assert!(
            !temp_preview.exists(),
            "Migrated unsaved_session_assets temp file should be removed after copy"
        );

        // Populate another unsaved asset and verify cleanup_unsaved_session_assets removes the dir
        let f2 = import_disk_frame(&src, None, &cache_dir, 0).unwrap();
        let temp_preview_2 = PathBuf::from(f2.cached_preview_path.unwrap());
        assert!(temp_preview_2.is_file());
        cleanup_unsaved_session_assets(&cache_dir);
        assert!(!assets_dir_for_project(None, &cache_dir).exists());
    }
}
