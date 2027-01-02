use crate::assets::{decode_image_to_rgb8, resolve_best_export_path};
use crate::model::{
    BurnBleedMode, FrameItem, MarkerColor, MarkerKind, MarkerNote, NoteAnchor, NoteFontFamily,
    SheetSurface, SplitMarker, StripRenderMode, WsheetProject,
};
use crate::presets::{
    BarcodeStyle, ColorPatchStyle, FilmCategory, FilmStockPreset, PerfStyle, RebateFontStyle,
};
use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::{imageops::FilterType, ExtendedColorType, ImageEncoder, RgbImage};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, PathBuilder,
    Pattern, Pixmap, PixmapPaint, Point, PremultipliedColorU8, SpreadMode, Stroke, Transform,
};

static FONT_INTER: &[u8] = include_bytes!("../assets/fonts/Inter.ttf");
static FONT_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono.ttf");
static FONT_HAND: &[u8] = include_bytes!("../assets/fonts/Kalam-Bold.ttf");
static FONT_HAND_REG: &[u8] = include_bytes!("../assets/fonts/Kalam-Regular.ttf");
static CJK_FALLBACK_FONT_BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();

fn load_cjk_fallback_font_bytes() -> Option<Vec<u8>> {
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
        ]
    } else if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\malgun.ttf",
            r"C:\Windows\Fonts\malgunbd.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansKR-Regular.ttf",
        ]
    };

    for path_str in candidates {
        if let Ok(bytes) = fs::read(path_str) {
            if FontRef::try_from_slice_and_index(&bytes, 0).is_ok() {
                return Some(bytes);
            }
        }
    }
    None
}

fn get_cjk_fallback_font() -> Option<FontRef<'static>> {
    let bytes = CJK_FALLBACK_FONT_BYTES
        .get_or_init(load_cjk_fallback_font_bytes)
        .as_deref()?;
    FontRef::try_from_slice_and_index(bytes, 0).ok()
}

// Authentic 35mm (135 / ISO 1007 / KS-1870) physical film dimensions in millimeters:
//   0.00..2.00  Top outer margin (frame numbers, film stock label / secondary code — NO color patches)
//   2.00..4.80  Top sprockets (1.98mm × 2.80mm slim vertical rectangle, 4.75mm pitch = 8 perfs / 38mm, 14 perfs / 66.5mm XPan)
//   4.80..5.50  Top inner margin (0.70mm clean film base)
//   5.50..29.50 Image gate (36.0mm × 24.0mm, 2.0mm gap; XPan: 65.0mm × 24.0mm, 1.5mm gap)
//  29.50..30.20 Bottom inner margin (0.70mm clean film base)
//  30.20..33.00 Bottom sprockets (1.98mm × 2.80mm, 4.75mm pitch)
//  33.00..35.00 Bottom outer margin (strict 5-slot layout: frame #, DX comb / USS-128, half-frame + arrow / Keykode, color patch)
const MM135_FRAME_W: f32 = 36.0;
const MM135_FRAME_H: f32 = 24.0;
const MM135_FRAME_GAP: f32 = 2.0;
const MM135_PITCH: f32 = 38.0; // 36mm frame + 2mm gap
const MM135_XPAN_FRAME_W: f32 = 65.0;
const MM135_XPAN_FRAME_GAP: f32 = 1.5;
const MM135_XPAN_PITCH: f32 = 66.5; // 14 * 4.75mm — exact 14 sprockets per XPan frame
const MM135_REBATE_H: f32 = 5.5;
const MM135_STRIP_H: f32 = 35.0; // 5.5 + 24.0 + 5.5
const MM135_PERF_W: f32 = 1.98; // horizontal width along film travel (leaves 2.77mm web between holes)
const MM135_PERF_H: f32 = 2.80; // vertical height (slim ~1:1.41 vertical rectangle matching ISO 1007 / KS-1870)
const MM135_PERF_PITCH: f32 = 4.75; // 38.0 / 8 = exact 8 perfs per frame pitch (66.5 / 14 = 4.75 for XPan)
const MM135_TOP_OUTER_H: f32 = 2.00; // y: 0.00..2.00mm
const MM135_TOP_PERF_Y: f32 = MM135_TOP_OUTER_H; // 2.00..4.80mm (crisp 0.70mm inner rim before gate at 5.50mm)
const MM135_BOT_PERF_Y: f32 = MM135_STRIP_H - MM135_TOP_OUTER_H - MM135_PERF_H; // 30.20..33.00mm (crisp 0.70mm inner rim after gate at 29.50mm)

// Authentic 120 Medium Format (ISO 732) slim physical film dimensions in millimeters:
//   0.00..2.75   Top slim rebate (film stock label, right-aligned roll/batch number)
//   2.75..58.75  Image gate (56.0mm height; width = 56.0 × format aspect)
//  58.75..61.50  Bottom slim rebate (centered ▸ + frame number, inter-frame boundary ▸)
const MM120_FRAME_H: f32 = 56.0;
const MM120_REBATE_H: f32 = 2.75;
const MM120_STRIP_H: f32 = 61.5; // 56.0 + 2.75 * 2
const MM120_FRAME_GAP: f32 = 3.8;
const MM120_SIDE_PAD: f32 = 2.6;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Png,
    Jpeg,
    Pdf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportResolution {
    CatalogThumb,
    Web2400,
    Print300,
    Archival600,
}

impl ExportResolution {
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            ExportResolution::CatalogThumb => (600, 750),
            ExportResolution::Web2400 => (2400, 3000),
            ExportResolution::Print300 => (2550, 3300),
            ExportResolution::Archival600 => (5100, 6600),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportRequest {
    pub output_path: String,
    pub format: ExportFormat,
    pub resolution: ExportResolution,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub bytes_written: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportProgressEvent {
    pub stage: String,
    pub completed: usize,
    pub total: usize,
    pub percent: u8,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
pub struct RollBurnDetection {
    pub leader_ratio: f32,
    pub tail_ratio: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BurnEdge {
    Left,
    Right,
    Bottom,
    Top,
}

fn detect_edge_burn_core<F>(w: u32, h: u32, edge: BurnEdge, pixel_rgb: F) -> f32
where
    F: Fn(u32, u32) -> (f32, f32, f32),
{
    if w == 0 || h == 0 {
        return 0.0;
    }

    match edge {
        BurnEdge::Left | BurnEdge::Right => {
            let y_start = ((h as f32 * 0.20).floor() as u32).min(h.saturating_sub(1));
            let y_end = ((h as f32 * 0.80).ceil() as u32).max(y_start + 1).min(h);
            let sample_rows = (y_end - y_start) as f64;
            if sample_rows <= 0.0 {
                return 0.0;
            }

            let is_burned_col = |x: u32| -> bool {
                let mut burned_pixels = 0u32;
                let mut sum_chroma = 0.0f64;
                let mut sum_luma = 0.0f64;
                let mut sum_luma_sq = 0.0f64;

                for y in y_start..y_end {
                    let (r, g, b) = pixel_rgb(x, y);
                    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                    let chroma = r.max(g).max(b) - r.min(g).min(b);
                    if luma > 235.0 && chroma <= 32.0 {
                        burned_pixels += 1;
                    }
                    sum_chroma += chroma as f64;
                    sum_luma += luma as f64;
                    sum_luma_sq += (luma as f64) * (luma as f64);
                }

                let burned_frac = burned_pixels as f64 / sample_rows;
                let avg_chroma = sum_chroma / sample_rows;
                let mean_luma = sum_luma / sample_rows;
                let variance = (sum_luma_sq / sample_rows - mean_luma * mean_luma).max(0.0);
                let luma_std = variance.sqrt();

                burned_frac >= 0.75 && avg_chroma <= 26.0 && luma_std <= 28.0
            };

            let mut burned_cols = 0u32;
            if matches!(edge, BurnEdge::Left) {
                for x in 0..w {
                    if is_burned_col(x) {
                        burned_cols += 1;
                    } else {
                        break;
                    }
                }
            } else {
                for x in (0..w).rev() {
                    if is_burned_col(x) {
                        burned_cols += 1;
                    } else {
                        break;
                    }
                }
            }

            let burn_ratio = burned_cols as f32 / w as f32;
            if !(0.05..=0.95).contains(&burn_ratio) {
                0.0
            } else {
                burn_ratio
            }
        }
        BurnEdge::Bottom | BurnEdge::Top => {
            let x_start = ((w as f32 * 0.10).floor() as u32).min(w.saturating_sub(1));
            let x_end = ((w as f32 * 0.90).ceil() as u32).max(x_start + 1).min(w);
            let sample_cols = (x_end - x_start) as f64;
            if sample_cols <= 0.0 {
                return 0.0;
            }

            let is_burned_row = |y: u32| -> bool {
                let mut burned_pixels = 0u32;
                let mut sum_chroma = 0.0f64;
                let mut sum_luma = 0.0f64;
                let mut sum_luma_sq = 0.0f64;

                for x in x_start..x_end {
                    let (r, g, b) = pixel_rgb(x, y);
                    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                    let chroma = r.max(g).max(b) - r.min(g).min(b);
                    if luma > 235.0 && chroma <= 32.0 {
                        burned_pixels += 1;
                    }
                    sum_chroma += chroma as f64;
                    sum_luma += luma as f64;
                    sum_luma_sq += (luma as f64) * (luma as f64);
                }

                let burned_frac = burned_pixels as f64 / sample_cols;
                let avg_chroma = sum_chroma / sample_cols;
                let mean_luma = sum_luma / sample_cols;
                let variance = (sum_luma_sq / sample_cols - mean_luma * mean_luma).max(0.0);
                let luma_std = variance.sqrt();

                burned_frac >= 0.75 && avg_chroma <= 26.0 && luma_std <= 28.0
            };

            let mut burned_rows = 0u32;
            if matches!(edge, BurnEdge::Bottom) {
                for y in (0..h).rev() {
                    if is_burned_row(y) {
                        burned_rows += 1;
                    } else {
                        break;
                    }
                }
            } else {
                for y in 0..h {
                    if is_burned_row(y) {
                        burned_rows += 1;
                    } else {
                        break;
                    }
                }
            }

            let burn_ratio = burned_rows as f32 / h as f32;
            if !(0.05..=0.95).contains(&burn_ratio) {
                0.0
            } else {
                burn_ratio.min(0.85)
            }
        }
    }
}

fn detect_edge_burn_from_rgb_edge(rgb: &RgbImage, edge: BurnEdge) -> f32 {
    let (w, h) = rgb.dimensions();
    detect_edge_burn_core(w, h, edge, |x, y| {
        let p = rgb.get_pixel(x, y);
        (p[0] as f32, p[1] as f32, p[2] as f32)
    })
}

/// Smart edge-burn detector operating directly on an `RgbImage`.
pub fn detect_edge_burn_from_rgb(rgb: &RgbImage, from_left: bool) -> f32 {
    detect_edge_burn_from_rgb_edge(
        rgb,
        if from_left {
            BurnEdge::Left
        } else {
            BurnEdge::Right
        },
    )
}

fn detect_edge_burn_from_pixmap_edge(pm: &Pixmap, edge: BurnEdge) -> f32 {
    let w = pm.width();
    let h = pm.height();
    let pixels = pm.pixels();
    let stride = w as usize;
    detect_edge_burn_core(w, h, edge, |x, y| {
        let p = pixels[y as usize * stride + x as usize];
        let a = p.alpha();
        if a == 255 {
            (p.red() as f32, p.green() as f32, p.blue() as f32)
        } else if a == 0 {
            (0.0, 0.0, 0.0)
        } else {
            let inv = 255.0 / a as f32;
            (
                (p.red() as f32 * inv).min(255.0),
                (p.green() as f32 * inv).min(255.0),
                (p.blue() as f32 * inv).min(255.0),
            )
        }
    })
}

/// Smart edge-burn detector operating directly on a `tiny_skia::Pixmap`.
pub fn detect_edge_burn_from_pixmap(pm: &Pixmap, from_left: bool) -> f32 {
    detect_edge_burn_from_pixmap_edge(
        pm,
        if from_left {
            BurnEdge::Left
        } else {
            BurnEdge::Right
        },
    )
}

/// Downsamples high-resolution export frame pixmaps to at most 180px width before edge-burn
/// detection so thin outer 1-2px scanner mask borders match `detect_roll_burn_bleed` 1:1.
fn detect_edge_burn_for_export_pixmap_edge(pm: &Pixmap, edge: BurnEdge) -> f32 {
    const MAX_DETECT_W: u32 = 180;
    let w = pm.width();
    let h = pm.height();
    if w == 0 || h == 0 {
        return 0.0;
    }
    if w <= MAX_DETECT_W {
        return detect_edge_burn_from_pixmap_edge(pm, edge);
    }
    let target_w = MAX_DETECT_W;
    let target_h = ((h as f32 * (target_w as f32 / w as f32)).round() as u32).max(1);
    let rgb = pixmap_to_rgb_image(pm);
    let downsampled = image::imageops::resize(&rgb, target_w, target_h, FilterType::Triangle);
    detect_edge_burn_from_rgb_edge(&downsampled, edge)
}

/// Detects leader (first frame, left/bottom edge) and tail (last frame, right/top edge) burn ratios
/// using lightweight cropped previews matching each frame's current crop & format aspect ratio.
pub fn detect_roll_burn_bleed(project: &WsheetProject) -> RollBurnDetection {
    let total = project.frames.len();
    if total == 0 {
        return RollBurnDetection::default();
    }

    let (leader_edge, tail_edge) = if project.format.is_vertical_strip() {
        (BurnEdge::Bottom, BurnEdge::Top)
    } else {
        (BurnEdge::Left, BurnEdge::Right)
    };

    let proj_path = project.project_path.as_deref().map(Path::new);
    let aspect = project.format.frame_aspect_ratio().max(0.2);
    let target_w = 180u32;
    let target_h = (180.0 / aspect).round().clamp(32.0, 360.0) as u32;

    let decode_frame_cropped = |frame: &FrameItem| -> Option<Pixmap> {
        let img_path = frame
            .cached_preview_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| resolve_best_export_path(frame, proj_path))?;
        let (rgb, _, _) = decode_image_to_rgb8(&img_path).ok()?;
        render_cropped_frame_pixmap(
            &rgb,
            target_w,
            target_h,
            frame.crop.zoom,
            frame.crop.dx,
            frame.crop.dy,
        )
    };

    if total == 1 {
        if let Some(pm) = decode_frame_cropped(&project.frames[0]) {
            return RollBurnDetection {
                leader_ratio: detect_edge_burn_from_pixmap_edge(&pm, leader_edge),
                tail_ratio: detect_edge_burn_from_pixmap_edge(&pm, tail_edge),
            };
        }
        return RollBurnDetection::default();
    }

    let (leader_ratio, tail_ratio) = rayon::join(
        || {
            decode_frame_cropped(&project.frames[0])
                .map(|pm| detect_edge_burn_from_pixmap_edge(&pm, leader_edge))
                .unwrap_or(0.0)
        },
        || {
            decode_frame_cropped(&project.frames[total - 1])
                .map(|pm| detect_edge_burn_from_pixmap_edge(&pm, tail_edge))
                .unwrap_or(0.0)
        },
    );

    RollBurnDetection {
        leader_ratio,
        tail_ratio,
    }
}

#[derive(Debug, Clone, Copy)]
struct StripBurnParams {
    leader_base_x: Option<f32>,
    tail_base_x: Option<(f32, f32)>,
    fw: f32,
    mm_to_px: f32,
    strip_h: f32,
    rebate_h: f32,
    frame_h: f32,
    halation: f32,
    is_matte_paper: bool,
}

#[inline]
fn burn_wave_mm(yn: f32, seed: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    0.36 * (yn * tau * 1.7 + seed).sin()
        + 0.22 * (yn * tau * 3.9 + seed * 1.7).sin()
        + 0.12 * (yn * tau * 7.3 + seed * 0.5).cos()
}

impl StripBurnParams {
    fn is_active(&self) -> bool {
        self.leader_base_x.is_some() || self.tail_base_x.is_some()
    }

    fn eval_t(&self, x: f32, y: f32) -> f32 {
        let yn = y / self.strip_h.max(1.0);
        let inv_span = 1.0 / (self.fw * 1.30).max(1e-4);
        let mut t = 0.0f32;
        if let Some(base_x) = self.leader_base_x {
            let wave_px = burn_wave_mm(yn, 1.37) * self.mm_to_px;
            let u = ((x - (base_x + wave_px - self.fw * 0.65)) * inv_span).clamp(0.0, 1.0);
            let tl = 1.0 - (u * u * (3.0 - 2.0 * u));
            if tl > t {
                t = tl;
            }
        }
        if let Some((base_x, max_x)) = self.tail_base_x {
            if x <= max_x {
                let wave_px = burn_wave_mm(yn, 4.19) * self.mm_to_px;
                let u = (((base_x + wave_px + self.fw * 0.65) - x) * inv_span).clamp(0.0, 1.0);
                let tt = 1.0 - (u * u * (3.0 - 2.0 * u));
                if tt > t {
                    t = tt;
                }
            }
        }
        t
    }
}

/// Option A (Optical Contact Print) Leader / Tail burn bleed onto the strip rebate layer.
/// Drawn AFTER rebate markings (washing them out authentically) and BEFORE sprockets and camera frame gates.
fn apply_optical_burn_bleed(strip_pm: &mut Pixmap, params: &StripBurnParams) {
    if !params.is_active() {
        return;
    }
    let w = strip_pm.width() as usize;
    let h = strip_pm.height() as usize;
    if w == 0 || h == 0 {
        return;
    }

    let gate_white = (253.0f32, 251.0f32, 248.0f32);
    let outer_white = if params.is_matte_paper {
        (231.0f32, 228.0f32, 223.0f32)
    } else {
        (245.0f32, 242.0f32, 237.0f32)
    };
    let inv_span = 1.0 / (params.fw * 1.30).max(1e-4);
    let inv_strip_h = 1.0 / params.strip_h.max(1.0);
    let inv_rebate_h = 1.0 / params.rebate_h.max(1.0);
    let gate_bottom = params.rebate_h + params.frame_h;

    let pixels = strip_pm.pixels_mut();
    pixels.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        let y = py as f32;
        let yn = y * inv_strip_h;

        let leader_edge = params
            .leader_base_x
            .map(|bx| bx + burn_wave_mm(yn, 1.37) * params.mm_to_px - params.fw * 0.65);
        let tail_edge = params
            .tail_base_x
            .map(|(bx, max_x)| (bx + burn_wave_mm(yn, 4.19) * params.mm_to_px + params.fw * 0.65, max_x));

        let d_out = if y < params.rebate_h {
            ((params.rebate_h - y) * inv_rebate_h).clamp(0.0, 1.0)
        } else if y > gate_bottom {
            ((y - gate_bottom) * inv_rebate_h).clamp(0.0, 1.0)
        } else {
            0.35
        };
        let d_curve = d_out.powf(0.85);
        let tr = gate_white.0 + (outer_white.0 - gate_white.0) * d_curve;
        let tg = gate_white.1 + (outer_white.1 - gate_white.1) * d_curve;
        let tb = gate_white.2 + (outer_white.2 - gate_white.2) * d_curve;

        for (px, dst) in row.iter_mut().enumerate() {
            let x = px as f32;
            let mut t = 0.0f32;
            if let Some(edge) = leader_edge {
                let u = ((x - edge) * inv_span).clamp(0.0, 1.0);
                let tl = 1.0 - (u * u * (3.0 - 2.0 * u));
                if tl > t {
                    t = tl;
                }
            }
            if let Some((edge, max_x)) = tail_edge {
                if x <= max_x {
                    let u = ((edge - x) * inv_span).clamp(0.0, 1.0);
                    let tt = 1.0 - (u * u * (3.0 - 2.0 * u));
                    if tt > t {
                        t = tt;
                    }
                }
            }
            if t <= 0.001 {
                continue;
            }

            let a = dst.alpha();
            if a == 0 {
                continue;
            }
            let (sr, sg, sb) = if a == 255 {
                (dst.red() as f32, dst.green() as f32, dst.blue() as f32)
            } else {
                let inv_a = 255.0 / a as f32;
                (
                    (dst.red() as f32 * inv_a).min(255.0),
                    (dst.green() as f32 * inv_a).min(255.0),
                    (dst.blue() as f32 * inv_a).min(255.0),
                )
            };

            let edge_gate = (t / 0.15).clamp(0.0, 1.0);
            let hal = (-((t - 0.45) / 0.24).powi(2)).exp() * params.halation * edge_gate;
            let blend_alpha = (t * 0.96).clamp(0.0, 0.96);
            let inv_b = 1.0 - blend_alpha;
            let blended_r = sr * inv_b + tr * blend_alpha;
            let blended_g = sg * inv_b + tg * blend_alpha;
            let blended_b = sb * inv_b + tb * blend_alpha;

            let out_r = (blended_r + 34.0 * hal).clamp(0.0, 255.0);
            let out_g = (blended_g - 18.0 * hal).clamp(0.0, 255.0);
            let out_b = (blended_b - 42.0 * hal).clamp(0.0, 255.0);

            let out_a = if a == 255 {
                255u8
            } else {
                (a as f32 + (255.0 - a as f32) * blend_alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let af = out_a as f32 / 255.0;
            let pm_r = (out_r * af).round().clamp(0.0, out_a as f32) as u8;
            let pm_g = (out_g * af).round().clamp(0.0, out_a as f32) as u8;
            let pm_b = (out_b * af).round().clamp(0.0, out_a as f32) as u8;
            if let Some(pm) = PremultipliedColorU8::from_rgba(pm_r, pm_g, pm_b, out_a) {
                *dst = pm;
            }
        }
    });
}

#[derive(Debug, Clone, Copy)]
struct VerticalStripBurnParams {
    /// Bottom-to-top leader burn boundary Y (burn bleeds upward from bottom edge `row_strip_h` to `leader_base_y`).
    leader_base_y: Option<f32>,
    /// Top-to-bottom tail burn boundary `(tail_base_y, min_y)` (burn bleeds downward from `min_y` to `tail_base_y`).
    tail_base_y: Option<(f32, f32)>,
    fw: f32,
    mm_to_px: f32,
    strip_w: f32,
    rebate_w: f32,
    frame_w: f32,
    halation: f32,
    is_matte_paper: bool,
}

impl VerticalStripBurnParams {
    fn is_active(&self) -> bool {
        self.leader_base_y.is_some() || self.tail_base_y.is_some()
    }
}

/// Vertical-strip Optical Contact Print Leader (bottom edge upward) / Tail (top edge downward)
/// burn bleed onto the left & right 120 rebates, matching horizontal `apply_optical_burn_bleed` 1:1.
fn apply_optical_burn_bleed_vertical(strip_pm: &mut Pixmap, params: &VerticalStripBurnParams) {
    if !params.is_active() {
        return;
    }
    let w = strip_pm.width() as usize;
    let h = strip_pm.height() as usize;
    if w == 0 || h == 0 {
        return;
    }

    let gate_white = (253.0f32, 251.0f32, 248.0f32);
    let outer_white = if params.is_matte_paper {
        (231.0f32, 228.0f32, 223.0f32)
    } else {
        (245.0f32, 242.0f32, 237.0f32)
    };
    let inv_span = 1.0 / (params.fw * 1.30).max(1e-4);
    let inv_strip_w = 1.0 / params.strip_w.max(1.0);
    let inv_rebate_w = 1.0 / params.rebate_w.max(1.0);
    let gate_right = params.rebate_w + params.frame_w;

    // Precompute per-column outer rebate white tone and wavy leader/tail burn thresholds
    struct ColBurnData {
        tr: f32,
        tg: f32,
        tb: f32,
        leader_edge: Option<f32>,
        tail_edge: Option<(f32, f32)>,
    }

    let col_data: Vec<ColBurnData> = (0..w)
        .map(|px| {
            let x = px as f32;
            let xn = x * inv_strip_w;
            let d_out = if x < params.rebate_w {
                ((params.rebate_w - x) * inv_rebate_w).clamp(0.0, 1.0)
            } else if x > gate_right {
                ((x - gate_right) * inv_rebate_w).clamp(0.0, 1.0)
            } else {
                0.35
            };
            let d_curve = d_out.powf(0.85);
            let tr = gate_white.0 + (outer_white.0 - gate_white.0) * d_curve;
            let tg = gate_white.1 + (outer_white.1 - gate_white.1) * d_curve;
            let tb = gate_white.2 + (outer_white.2 - gate_white.2) * d_curve;

            let leader_edge = params
                .leader_base_y
                .map(|by| by + burn_wave_mm(xn, 1.37) * params.mm_to_px + params.fw * 0.65);
            let tail_edge = params.tail_base_y.map(|(by, min_y)| {
                (
                    by + burn_wave_mm(xn, 4.19) * params.mm_to_px - params.fw * 0.65,
                    min_y,
                )
            });

            ColBurnData {
                tr,
                tg,
                tb,
                leader_edge,
                tail_edge,
            }
        })
        .collect();

    let pixels = strip_pm.pixels_mut();
    pixels.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        let y = py as f32;
        for (px, dst) in row.iter_mut().enumerate() {
            let cd = &col_data[px];
            let mut t = 0.0f32;
            if let Some(edge) = cd.leader_edge {
                let u = ((edge - y) * inv_span).clamp(0.0, 1.0);
                let tl = 1.0 - (u * u * (3.0 - 2.0 * u));
                if tl > t {
                    t = tl;
                }
            }
            if let Some((edge, min_y)) = cd.tail_edge {
                if y >= min_y {
                    let u = ((y - edge) * inv_span).clamp(0.0, 1.0);
                    let tt = 1.0 - (u * u * (3.0 - 2.0 * u));
                    if tt > t {
                        t = tt;
                    }
                }
            }
            if t <= 0.001 {
                continue;
            }

            let a = dst.alpha();
            if a == 0 {
                continue;
            }
            let (sr, sg, sb) = if a == 255 {
                (dst.red() as f32, dst.green() as f32, dst.blue() as f32)
            } else {
                let inv_a = 255.0 / a as f32;
                (
                    (dst.red() as f32 * inv_a).min(255.0),
                    (dst.green() as f32 * inv_a).min(255.0),
                    (dst.blue() as f32 * inv_a).min(255.0),
                )
            };

            let edge_gate = (t / 0.15).clamp(0.0, 1.0);
            let hal = (-((t - 0.45) / 0.24).powi(2)).exp() * params.halation * edge_gate;
            let blend_alpha = (t * 0.96).clamp(0.0, 0.96);
            let inv_b = 1.0 - blend_alpha;
            let blended_r = sr * inv_b + cd.tr * blend_alpha;
            let blended_g = sg * inv_b + cd.tg * blend_alpha;
            let blended_b = sb * inv_b + cd.tb * blend_alpha;

            let out_r = (blended_r + 34.0 * hal).clamp(0.0, 255.0);
            let out_g = (blended_g - 18.0 * hal).clamp(0.0, 255.0);
            let out_b = (blended_b - 42.0 * hal).clamp(0.0, 255.0);

            let out_a = if a == 255 {
                255u8
            } else {
                (a as f32 + (255.0 - a as f32) * blend_alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let af = out_a as f32 / 255.0;
            let pm_r = (out_r * af).round().clamp(0.0, out_a as f32) as u8;
            let pm_g = (out_g * af).round().clamp(0.0, out_a as f32) as u8;
            let pm_b = (out_b * af).round().clamp(0.0, out_a as f32) as u8;
            if let Some(pm) = PremultipliedColorU8::from_rgba(pm_r, pm_g, pm_b, out_a) {
                *dst = pm;
            }
        }
    });
}

/// Lossless 90° CCW transpose of a transparent source pixmap (`src_w × src_h`) onto a destination
/// pixmap (`src_h × src_w`) using standard premultiplied `SourceOver` compositing:
/// `(u, v) -> (x = v, y = src_w - 1 - u)`.
fn composite_pixmap_ccw90(dst: &mut Pixmap, src: &Pixmap) {
    let src_w = src.width() as usize;
    let src_h = src.height() as usize;
    let dst_w = dst.width() as usize;
    let dst_h = dst.height() as usize;
    if src_w == 0 || src_h == 0 || dst_w != src_h || dst_h != src_w {
        return;
    }

    let src_pixels = src.pixels();
    let dst_pixels = dst.pixels_mut();
    for v in 0..src_h {
        let src_row = &src_pixels[v * src_w..(v + 1) * src_w];
        for (u, &sp) in src_row.iter().enumerate() {
            let sa = sp.alpha();
            if sa == 0 {
                continue;
            }
            let dy = dst_h - 1 - u;
            let dst_slot = &mut dst_pixels[dy * dst_w + v];
            if sa == 255 {
                *dst_slot = sp;
            } else {
                let dp = *dst_slot;
                let inv_a = 1.0 - (sa as f32 / 255.0);
                let out_a = (sa as f32 + dp.alpha() as f32 * inv_a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let max_c = out_a as f32;
                let out_r = (sp.red() as f32 + dp.red() as f32 * inv_a)
                    .round()
                    .clamp(0.0, max_c) as u8;
                let out_g = (sp.green() as f32 + dp.green() as f32 * inv_a)
                    .round()
                    .clamp(0.0, max_c) as u8;
                let out_b = (sp.blue() as f32 + dp.blue() as f32 * inv_a)
                    .round()
                    .clamp(0.0, max_c) as u8;
                if let Some(pm) = PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_a) {
                    *dst_slot = pm;
                }
            }
        }
    }
}

/// Returns a new pixmap containing the lossless 90° CCW rotation of `src`:
/// `(u, v) -> (x = v, y = src_w - 1 - u)`.
fn transpose_pixmap_ccw90(src: &Pixmap) -> Option<Pixmap> {
    let src_w = src.width() as usize;
    let src_h = src.height() as usize;
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let mut out = Pixmap::new(src.height(), src.width())?;
    let src_pixels = src.pixels();
    let dst_pixels = out.pixels_mut();
    let dst_w = src_h;
    let dst_h = src_w;
    for v in 0..src_h {
        let src_row = &src_pixels[v * src_w..(v + 1) * src_w];
        for (u, &sp) in src_row.iter().enumerate() {
            if sp.alpha() != 0 {
                let dy = dst_h - 1 - u;
                dst_pixels[dy * dst_w + v] = sp;
            }
        }
    }
    Some(out)
}

fn parse_hex_rgb(hex: &str) -> (u8, u8, u8) {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() >= 6 && clean.is_ascii() {
        let r = clean
            .get(0..2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .unwrap_or(20);
        let g = clean
            .get(2..4)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .unwrap_or(20);
        let b = clean
            .get(4..6)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .unwrap_or(24);
        (r, g, b)
    } else {
        (20, 20, 24)
    }
}

fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn hash_f32(seed: u32) -> f32 {
    (hash_u32(seed) & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn fnv1a_32(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    if r > 0.0 {
        pb.quad_to(x + w, y, x + w, y + r);
    }
    pb.line_to(x + w, y + h - r);
    if r > 0.0 {
        pb.quad_to(x + w, y + h, x + w - r, y + h);
    }
    pb.line_to(x + r, y + h);
    if r > 0.0 {
        pb.quad_to(x, y + h, x, y + h - r);
    }
    pb.line_to(x, y + r);
    if r > 0.0 {
        pb.quad_to(x, y, x + r, y);
    }
    pb.close();
    pb.finish()
}

/// Bell & Howell BH-1866 cinema perforation path (curved side arcs + flat top and bottom).
fn bh1866_perf_path(x: f32, y: f32, w: f32, h: f32) -> Option<tiny_skia::Path> {
    let inset = w * 0.22;
    let bulge = w * 0.08;
    let mut pb = PathBuilder::new();
    pb.move_to(x + inset, y);
    pb.line_to(x + w - inset, y);
    pb.cubic_to(
        x + w + bulge,
        y + h * 0.22,
        x + w + bulge,
        y + h * 0.78,
        x + w - inset,
        y + h,
    );
    pb.line_to(x + inset, y + h);
    pb.cubic_to(
        x - bulge,
        y + h * 0.78,
        x - bulge,
        y + h * 0.22,
        x + inset,
        y,
    );
    pb.close();
    pb.finish()
}

/// Small right-pointing filled triangle (`▸`) drawn cleanly as vector geometry for rebate tracks.
fn draw_filled_triangle(
    pixmap: &mut Pixmap,
    x: f32,
    y_center: f32,
    width: f32,
    height: f32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    let mut pb = PathBuilder::new();
    let half_h = height * 0.5;
    pb.move_to(x, y_center - half_h);
    pb.line_to(x + width, y_center);
    pb.line_to(x, y_center + half_h);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(rgb.0, rgb.1, rgb.2, alpha));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Hollow outline pen-nib arrow drawn immediately BEFORE `{frame_num}A` on E-6 Slide 135 strips.
/// Exact polygon (mm): `(x0, 33.58) -> (x0+1.25, 33.58) -> (x0+2.30, 34.00) -> (x0+1.25, 34.42) -> (x0, 34.42) -> close`.
fn draw_outline_pen_nib_arrow(
    pixmap: &mut Pixmap,
    x0: f32,
    cy: f32,
    mm_to_px: f32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    let body_w = 1.25 * mm_to_px;
    let total_w = 2.30 * mm_to_px;
    let half_h = 0.42 * mm_to_px;
    let mut pb = PathBuilder::new();
    pb.move_to(x0, cy - half_h);
    pb.line_to(x0 + body_w, cy - half_h);
    pb.line_to(x0 + total_w, cy);
    pb.line_to(x0 + body_w, cy + half_h);
    pb.line_to(x0, cy + half_h);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(rgb.0, rgb.1, rgb.2, alpha));
        paint.anti_alias = true;
        let mut stroke = Stroke::default();
        stroke.width = (0.16 * mm_to_px).max(0.9);
        stroke.line_join = LineJoin::Miter;
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

/// Thin long horizontal arrow (`───▶`) drawn directly BELOW `{frame_num}A` on Color Negative & B&W 135 strips.
/// For regular 135 (`slot3_fx_base = fx`): shaft spans `fx + 17.05..21.55mm`, arrowhead `(21.35..22.55mm)`.
/// For 135 XPan (`slot3_fx_base = fx + 13.7mm`): shaft spans `fx + 30.75..35.25mm`, arrowhead `(35.05..36.25mm)`.
fn draw_long_horizontal_arrow(
    pixmap: &mut Pixmap,
    slot3_fx_base: f32,
    mm_to_px: f32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    let col = Color::from_rgba8(rgb.0, rgb.1, rgb.2, alpha);
    let y_mid = 34.48 * mm_to_px;
    let thickness = (0.15 * mm_to_px).max(0.85);
    let shaft_x0 = slot3_fx_base + 17.05 * mm_to_px;
    let shaft_x1 = slot3_fx_base + 21.55 * mm_to_px;
    fill_rect_aa(
        pixmap,
        shaft_x0,
        y_mid - thickness * 0.5,
        shaft_x1 - shaft_x0,
        thickness,
        col,
        Transform::identity(),
    );

    let mut pb = PathBuilder::new();
    pb.move_to(slot3_fx_base + 21.35 * mm_to_px, 34.20 * mm_to_px);
    pb.line_to(slot3_fx_base + 22.55 * mm_to_px, y_mid);
    pb.line_to(slot3_fx_base + 21.35 * mm_to_px, 34.76 * mm_to_px);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color, xf: Transform) {
    let rw = w.max(1.0);
    let rh = h.max(1.0);
    if let Some(rect) = tiny_skia::Rect::from_xywh(x.floor(), y.floor(), rw.ceil(), rh.ceil()) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = !xf.is_identity();
        pixmap.fill_rect(rect, &paint, xf, None);
    }
}

/// Anti-aliased sub-pixel rectangle helper for fine micro-elements (barcodes & color patches).
/// Uses `fill_path` via `PathBuilder::from_rect` to avoid tiny-skia's `hairline_aa::fill_dot8`
/// debug assertion on thin sub-pixel rects at thumbnail resolutions.
fn fill_rect_aa(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color, xf: Transform) {
    let rw = w.max(0.75);
    let rh = h.max(0.75);
    if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, rw, rh) {
        let path = PathBuilder::from_rect(rect);
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, xf, None);
    }
}

/// Fills the sheet background with a 5000K milky-white lightbox surface and subtle edge vignette (parallelized by row).
fn fill_5000k_lightbox_surface(pixmap: &mut Pixmap) {
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let pixels = pixmap.pixels_mut();

    pixels.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        let ny = (py as f32 / hf - 0.5) * 2.0;
        let ny2 = ny * ny;
        for (px, dst) in row.iter_mut().enumerate() {
            let nx = (px as f32 / wf - 0.5) * 2.0;
            let r2 = (nx * nx + ny2).min(2.0);
            let vig = ((r2 - 0.22).max(0.0) / 1.78).powf(1.35);
            let r = (245.0 - vig * 20.0).clamp(210.0, 248.0) as u8;
            let g = (243.0 - vig * 21.0).clamp(206.0, 246.0) as u8;
            let b = (237.0 - vig * 23.0).clamp(196.0, 240.0) as u8;
            if let Some(pm) = PremultipliedColorU8::from_rgba(r, g, b, 255) {
                *dst = pm;
            }
        }
    });
}

fn measure_text_width(font: &FontRef<'_>, text: &str, px_size: f32, letter_spacing: f32) -> f32 {
    let scale = PxScale::from(px_size);
    let scaled_primary = font.as_scaled(scale);
    let fallback = get_cjk_fallback_font();
    let scaled_fallback = fallback.as_ref().map(|f| f.as_scaled(scale));

    let mut cursor_x = 0.0f32;
    let mut prev_glyph: Option<(bool, GlyphId)> = None;

    for ch in text.chars() {
        let primary_gid = font.glyph_id(ch);
        let (use_fb, gid) = if primary_gid == GlyphId(0) && !ch.is_whitespace() {
            if let Some(ref fb) = fallback {
                let fb_gid = fb.glyph_id(ch);
                if fb_gid != GlyphId(0) {
                    (true, fb_gid)
                } else {
                    (false, primary_gid)
                }
            } else {
                (false, primary_gid)
            }
        } else {
            (false, primary_gid)
        };

        if let Some((prev_fb, prev_gid)) = prev_glyph {
            if prev_fb == use_fb {
                if use_fb {
                    if let Some(ref sfb) = scaled_fallback {
                        cursor_x += sfb.kern(prev_gid, gid);
                    }
                } else {
                    cursor_x += scaled_primary.kern(prev_gid, gid);
                }
            }
        }
        prev_glyph = Some((use_fb, gid));

        if use_fb {
            if let Some(ref sfb) = scaled_fallback {
                cursor_x += sfb.h_advance(gid) + letter_spacing;
            }
        } else {
            cursor_x += scaled_primary.h_advance(gid) + letter_spacing;
        }
    }
    cursor_x
}

fn draw_text_pixmap(
    pixmap: &mut Pixmap,
    font: &FontRef<'_>,
    text: &str,
    x: f32,
    y_baseline: f32,
    px_size: f32,
    color: (u8, u8, u8, u8),
    letter_spacing: f32,
    tilt_deg: f32,
    jitter_seed: Option<u32>,
) -> f32 {
    let scale = PxScale::from(px_size);
    let scaled_primary = font.as_scaled(scale);
    let fallback = get_cjk_fallback_font();
    let scaled_fallback = fallback.as_ref().map(|f| f.as_scaled(scale));

    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let pixels = pixmap.pixels_mut();

    let rad = tilt_deg.to_radians();
    let cos_t = rad.cos();
    let sin_t = rad.sin();

    let mut cursor_x = 0.0f32;
    let mut prev_glyph: Option<(bool, GlyphId)> = None;

    for (idx, ch) in text.chars().enumerate() {
        let primary_gid = font.glyph_id(ch);
        let (use_fb, glyph_id) = if primary_gid == GlyphId(0) && !ch.is_whitespace() {
            if let Some(ref fb) = fallback {
                let fb_gid = fb.glyph_id(ch);
                if fb_gid != GlyphId(0) {
                    (true, fb_gid)
                } else {
                    (false, primary_gid)
                }
            } else {
                (false, primary_gid)
            }
        } else {
            (false, primary_gid)
        };

        if let Some((prev_fb, prev_gid)) = prev_glyph {
            if prev_fb == use_fb {
                if use_fb {
                    if let Some(ref sfb) = scaled_fallback {
                        cursor_x += sfb.kern(prev_gid, glyph_id);
                    }
                } else {
                    cursor_x += scaled_primary.kern(prev_gid, glyph_id);
                }
            }
        }
        prev_glyph = Some((use_fb, glyph_id));

        let y_jitter = if let Some(seed) = jitter_seed {
            (hash_f32(seed.wrapping_add(idx as u32 * 97)) - 0.5) * px_size * 0.09
        } else {
            0.0
        };

        let glyph = glyph_id.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
        let outlined_opt = if use_fb {
            fallback.as_ref().and_then(|fb| fb.outline_glyph(glyph))
        } else {
            font.outline_glyph(glyph)
        };

        if let Some(outlined) = outlined_opt {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                if cov <= 0.01 {
                    return;
                }
                let local_x = cursor_x + bounds.min.x + gx as f32;
                let local_y = y_jitter + bounds.min.y + gy as f32;

                let rx = if tilt_deg.abs() > 0.001 {
                    local_x * cos_t - local_y * sin_t
                } else {
                    local_x
                };
                let ry = if tilt_deg.abs() > 0.001 {
                    local_x * sin_t + local_y * cos_t
                } else {
                    local_y
                };

                let px = (x + rx).round() as i32;
                let py = (y_baseline + ry).round() as i32;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                let idx_p = (py * pw + px) as usize;
                let src_a = (color.3 as f32 / 255.0) * cov;
                if src_a <= 0.001 {
                    return;
                }
                let dst = pixels[idx_p];
                let dst_a = dst.alpha() as f32 / 255.0;
                let inv_a = 1.0 - src_a;
                let out_a = (src_a + dst_a * inv_a).clamp(0.0, 1.0);
                if out_a <= 0.0001 {
                    return;
                }
                let sr = color.0 as f32 * src_a;
                let sg = color.1 as f32 * src_a;
                let sb = color.2 as f32 * src_a;
                let out_r = (sr + dst.red() as f32 * inv_a).clamp(0.0, 255.0) as u8;
                let out_g = (sg + dst.green() as f32 * inv_a).clamp(0.0, 255.0) as u8;
                let out_b = (sb + dst.blue() as f32 * inv_a).clamp(0.0, 255.0) as u8;
                let out_au = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                if let Some(pm) = PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_au) {
                    pixels[idx_p] = pm;
                }
            });
        }

        if use_fb {
            if let Some(ref sfb) = scaled_fallback {
                cursor_x += sfb.h_advance(glyph_id) + letter_spacing;
            }
        } else {
            cursor_x += scaled_primary.h_advance(glyph_id) + letter_spacing;
        }
    }
    cursor_x
}

fn draw_glow_rebate_text(
    pixmap: &mut Pixmap,
    font: &FontRef<'_>,
    text: &str,
    x: f32,
    y_baseline: f32,
    px_size: f32,
    text_rgb: (u8, u8, u8),
    glow_rgb: (u8, u8, u8),
    glow_strength: f32,
    text_alpha: u8,
    letter_spacing: f32,
    bold_double_strike: bool,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    if glow_strength > 0.05 {
        let glow_alpha = (glow_strength * 42.0).clamp(6.0, 56.0) as u8;
        let offset = (px_size * 0.08).max(1.0);
        for &(dx, dy) in &[
            (-offset, 0.0),
            (offset, 0.0),
            (0.0, -offset),
            (0.0, offset),
            (-offset * 0.7, -offset * 0.7),
            (offset * 0.7, offset * 0.7),
        ] {
            draw_text_pixmap(
                pixmap,
                font,
                text,
                x + dx,
                y_baseline + dy,
                px_size,
                (glow_rgb.0, glow_rgb.1, glow_rgb.2, glow_alpha),
                letter_spacing,
                0.0,
                None,
            );
        }
    }

    let adv = draw_text_pixmap(
        pixmap,
        font,
        text,
        x,
        y_baseline,
        px_size,
        (text_rgb.0, text_rgb.1, text_rgb.2, text_alpha),
        letter_spacing,
        0.0,
        None,
    );
    if bold_double_strike {
        draw_text_pixmap(
            pixmap,
            font,
            text,
            x + (px_size * 0.035).max(0.7),
            y_baseline,
            px_size,
            (text_rgb.0, text_rgb.1, text_rgb.2, text_alpha.saturating_sub(15)),
            letter_spacing,
            0.0,
            None,
        );
    }
    adv
}

/// Draws compact manufacturer-authentic color control patches inside 35mm bottom outer margin Slot 5
/// (`fx + 32.6 .. fx + 35.6mm`, `cy = 34.00mm`, width `<= 3.0mm`).
fn draw_color_patch(
    pixmap: &mut Pixmap,
    style: ColorPatchStyle,
    fx: f32,
    y_center: f32,
    mm_to_px: f32,
    use_contact_print: bool,
    is_slide: bool,
) {
    match style {
        ColorPatchStyle::None => {}
        ColorPatchStyle::KodakRgbDots => {
            let (colors, alpha): ([(u8, u8, u8); 3], u8) = if use_contact_print {
                ([(140, 124, 114), (123, 133, 125), (120, 128, 140)], 176)
            } else {
                (
                    [(217, 74, 56), (76, 175, 98), (75, 139, 224)],
                    if is_slide { 215 } else { 228 },
                )
            };
            // r = 0.36mm (dia = 0.72mm), pitch = 1.04mm, start_x = fx + 32.70mm -> spans 32.70..35.50mm
            let start_x = fx + 32.70 * mm_to_px;
            let dia = (0.72 * mm_to_px).max(1.4);
            let r_draw = dia * 0.5;
            let nominal_r = 0.36 * mm_to_px;
            let pitch = 1.04 * mm_to_px;
            for (i, &(cr, cg, cb)) in colors.iter().enumerate() {
                let cx = start_x + nominal_r + i as f32 * pitch;
                let dx = cx - r_draw;
                let dy = y_center - r_draw;
                if let Some(path) = rounded_rect_path(dx, dy, dia, dia, r_draw) {
                    let mut paint = Paint::default();
                    paint.set_color(Color::from_rgba8(cr, cg, cb, alpha));
                    paint.anti_alias = true;
                    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        ColorPatchStyle::FujiColorBlocks => {
            let (colors, alpha): ([(u8, u8, u8); 4], u8) = if use_contact_print {
                (
                    [
                        (116, 136, 138),
                        (138, 118, 128),
                        (142, 136, 114),
                        (118, 136, 122),
                    ],
                    172,
                )
            } else {
                (
                    [
                        (50, 184, 198),
                        (212, 85, 152),
                        (224, 195, 65),
                        (72, 184, 106),
                    ],
                    if is_slide { 212 } else { 224 },
                )
            };
            // 4 rounded blocks: bw = 0.58mm, bh = 0.80mm, gap = 0.18mm, start_x = fx + 32.67mm -> spans 32.67..35.53mm
            let start_x = fx + 32.67 * mm_to_px;
            let bw = (0.58 * mm_to_px).max(1.1);
            let bh = (0.80 * mm_to_px).max(1.2);
            let step = (0.58 + 0.18) * mm_to_px;
            let corner = (0.09 * mm_to_px).max(0.4);
            for (i, &(cr, cg, cb)) in colors.iter().enumerate() {
                let bx = start_x + i as f32 * step;
                let by = y_center - bh * 0.5;
                if let Some(path) = rounded_rect_path(bx, by, bw, bh, corner) {
                    let mut paint = Paint::default();
                    paint.set_color(Color::from_rgba8(cr, cg, cb, alpha));
                    paint.anti_alias = true;
                    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        ColorPatchStyle::CinemaControlBars => {
            let (colors, alpha): ([(u8, u8, u8); 5], u8) = if use_contact_print {
                (
                    [
                        (134, 122, 118),
                        (120, 132, 124),
                        (118, 124, 134),
                        (138, 130, 116),
                        (118, 132, 134),
                    ],
                    162,
                )
            } else {
                (
                    [
                        (204, 82, 68),
                        (78, 168, 104),
                        (74, 128, 204),
                        (224, 164, 68),
                        (64, 178, 192),
                    ],
                    if is_slide { 196 } else { 208 },
                )
            };
            // 5 thin bars: bw = 0.44mm, bh = 0.96mm, gap = 0.16mm, start_x = fx + 32.68mm -> spans 32.68..35.52mm
            let start_x = fx + 32.68 * mm_to_px;
            let bw = (0.44 * mm_to_px).max(0.85);
            let bh = (0.96 * mm_to_px).max(1.4);
            let step = (0.44 + 0.16) * mm_to_px;
            for (i, &(cr, cg, cb)) in colors.iter().enumerate() {
                let bx = start_x + i as f32 * step;
                let by = y_center - bh * 0.5;
                fill_rect_aa(
                    pixmap,
                    bx,
                    by,
                    bw,
                    bh,
                    Color::from_rgba8(cr, cg, cb, alpha),
                    Transform::identity(),
                );
            }
        }
    }
}

/// Draws a single unified M-shape 2-notch anchor block (`1.65mm × 1.50mm`, top bridge `0.52mm`,
/// 3 vertical legs of `0.35mm` at `0.00`, `0.65`, `1.30mm`) as one closed polygon so semi-transparent
/// alpha never double-blends at leg/bridge intersections.
fn draw_dx_anchor_block(
    pixmap: &mut Pixmap,
    x_px: f32,
    top_y_mm: f32,
    mm_to_px: f32,
    color: Color,
) {
    let x0 = x_px;
    let x1 = x_px + 0.35 * mm_to_px;
    let x2 = x_px + 0.65 * mm_to_px;
    let x3 = x_px + 1.00 * mm_to_px;
    let x4 = x_px + 1.30 * mm_to_px;
    let x5 = x_px + 1.65 * mm_to_px;

    let y_top = top_y_mm * mm_to_px;
    let y_notch = (top_y_mm + 0.52) * mm_to_px;
    let y_bot = (top_y_mm + 1.50) * mm_to_px;

    let mut pb = PathBuilder::new();
    pb.move_to(x0, y_top);
    pb.line_to(x5, y_top);
    pb.line_to(x5, y_bot);
    pb.line_to(x4, y_bot);
    pb.line_to(x4, y_notch);
    pb.line_to(x3, y_notch);
    pb.line_to(x3, y_bot);
    pb.line_to(x2, y_bot);
    pb.line_to(x2, y_notch);
    pb.line_to(x1, y_notch);
    pb.line_to(x1, y_bot);
    pb.line_to(x0, y_bot);
    pb.close();

    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Authentic ISO 1007 unified comb-block DX film edge barcode inside the 35mm bottom outer margin
/// (`y: 33.24..34.74mm`, `full_h = 1.50mm`, `head_h = 0.52mm`, `half_h = 0.72mm`), matching `FilmStrip.tsx` 1:1.
fn draw_dx135_comb_barcode(
    pixmap: &mut Pixmap,
    x0_px: f32,
    x1_px: f32,
    mm_to_px: f32,
    rgb: (u8, u8, u8),
    alpha: u8,
    seed: u32,
) {
    if mm_to_px <= 0.0 {
        return;
    }
    let span_mm = (x1_px - x0_px) / mm_to_px;
    if span_mm < 4.0 {
        return;
    }

    let top_y_mm = 33.24f32;
    let full_h_mm = 1.50f32;
    let half_h_mm = 0.72f32;
    let anchor_w_mm = 1.65f32;
    let col = Color::from_rgba8(rgb.0, rgb.1, rgb.2, alpha);

    // Start & End M-shape 2-notch anchor blocks
    draw_dx_anchor_block(pixmap, x0_px, top_y_mm, mm_to_px, col);
    draw_dx_anchor_block(
        pixmap,
        x0_px + (span_mm - anchor_w_mm) * mm_to_px,
        top_y_mm,
        mm_to_px,
        col,
    );

    // Middle rhythmic comb teeth with occasional top spine connectors
    let inner_start = anchor_w_mm + 0.38;
    let inner_end = span_mm - anchor_w_mm - 0.36;
    let mut cx_mm = inner_start;
    let mut prev_end: Option<f32> = None;
    let mut idx = 0u32;

    while cx_mm < inner_end && idx < 128 {
        let bits = hash_u32(seed.wrapping_add(idx.wrapping_mul(73)));
        idx += 1;

        let is_full = (bits & 1) == 1;
        let bw = if is_full {
            [0.36f32, 0.56, 0.82][((bits >> 1) % 3) as usize]
        } else {
            [0.34f32, 0.52][((bits >> 1) & 1) as usize]
        };
        let bh = if is_full { full_h_mm } else { half_h_mm };
        let gap = [0.26f32, 0.36, 0.48][((bits >> 3) % 3) as usize];

        if cx_mm + bw <= inner_end {
            if let Some(pe) = prev_end {
                if ((bits >> 5) & 3) == 0 && cx_mm > pe {
                    fill_rect_aa(
                        pixmap,
                        x0_px + pe * mm_to_px,
                        top_y_mm * mm_to_px,
                        (cx_mm - pe) * mm_to_px,
                        0.36 * mm_to_px,
                        col,
                        Transform::identity(),
                    );
                }
            }
            fill_rect_aa(
                pixmap,
                x0_px + cx_mm * mm_to_px,
                top_y_mm * mm_to_px,
                bw * mm_to_px,
                bh * mm_to_px,
                col,
                Transform::identity(),
            );
            prev_end = Some(cx_mm + bw);
        } else {
            break;
        }
        cx_mm += bw + gap;
    }
}

/// Uniform-height fine USS-128 Keykode barcode inside the 35mm cinema bottom outer margin (`y: 33.24..34.76mm`).
fn draw_keykode_uss128_barcode(
    pixmap: &mut Pixmap,
    x0: f32,
    x1: f32,
    mm_to_px: f32,
    rgb: (u8, u8, u8),
    alpha: u8,
    seed: u32,
) {
    let span = x1 - x0;
    if span < 3.0 * mm_to_px {
        return;
    }

    let y = 33.24 * mm_to_px;
    let h = 1.52 * mm_to_px;
    let module = 0.19 * mm_to_px;
    let col = Color::from_rgba8(rgb.0, rgb.1, rgb.2, alpha);

    // Start guard (2m bar, 1m space, 1m bar, 2m space)
    let mut cx = x0;
    let start_guard = [(2.0f32, true), (1.0, false), (1.0, true), (2.0, false)];
    for &(mult, is_bar) in &start_guard {
        let w = mult * module;
        if is_bar && cx + w <= x1 {
            fill_rect_aa(pixmap, cx, y, w, h, col, Transform::identity());
        }
        cx += w;
    }

    // Reserve room for stop guard (2m bar, 1m space, 1m bar, 1m space, 2m bar = 7m)
    let stop_reserve = 7.0 * module;
    let body_end = x1 - stop_reserve;
    let mut idx = 0u32;
    let mut is_bar = true;
    while cx < body_end {
        let bits = hash_u32(seed.wrapping_add(idx.wrapping_mul(97)));
        idx += 1;
        let mult = match bits % 4 {
            0 | 1 => 1.0f32,
            2 => 2.0f32,
            _ => 3.0f32,
        };
        let w = (mult * module).min(body_end - cx);
        if is_bar && w > 0.05 {
            fill_rect_aa(pixmap, cx, y, w, h, col, Transform::identity());
        }
        cx += w;
        is_bar = !is_bar;
    }

    // Stop guard
    let stop_guard = [
        (2.0f32, true),
        (1.0, false),
        (1.0, true),
        (1.0, false),
        (2.0, true),
    ];
    for &(mult, draw_bar) in &stop_guard {
        let w = mult * module;
        if draw_bar && cx + w <= x1 + 0.1 * mm_to_px {
            fill_rect_aa(
                pixmap,
                cx,
                y,
                w.min((x1 - cx).max(0.75)),
                h,
                col,
                Transform::identity(),
            );
        }
        cx += w;
    }
}

/// Applies subtle procedural analog grain onto a rectangular region of the pixmap (parallelized by row).
fn apply_subtle_grain(
    pixmap: &mut Pixmap,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    amplitude: f32,
    seed: u32,
) {
    let pw = pixmap.width() as usize;
    let ph = pixmap.height() as usize;
    let sx = x0.max(0).min(pw as i32) as usize;
    let sy = y0.max(0).min(ph as i32) as usize;
    let ex = x1.max(0).min(pw as i32) as usize;
    let ey = y1.max(0).min(ph as i32) as usize;
    if sx >= ex || sy >= ey || pw == 0 {
        return;
    }

    let pixels = pixmap.pixels_mut();
    pixels[sy * pw..ey * pw]
        .par_chunks_mut(pw)
        .enumerate()
        .for_each(|(offset_y, row)| {
            let py = sy + offset_y;
            let row_seed = seed.wrapping_add((py as u32).wrapping_mul(2654435761));
            for px in sx..ex {
                let p = row[px];
                if p.alpha() == 0 {
                    continue;
                }
                let n = (hash_f32(row_seed.wrapping_add((px as u32).wrapping_mul(374761393)))
                    - 0.5)
                    * amplitude;
                let max_c = p.alpha() as f32;
                let r = (p.red() as f32 + n).clamp(0.0, max_c) as u8;
                let g = (p.green() as f32 + n).clamp(0.0, max_c) as u8;
                let b = (p.blue() as f32 + n).clamp(0.0, max_c) as u8;
                if let Some(pm) = PremultipliedColorU8::from_rgba(r, g, b, p.alpha()) {
                    row[px] = pm;
                }
            }
        });
}

/// Applies multi-scale matte fiber darkroom paper grain, subtle horizontal cellulose micro-fibers,
/// low-frequency tonal mottling (±2.5), and a gentle darkroom edge vignette (parallelized by row).
fn apply_darkroom_fiber_paper_texture(pixmap: &mut Pixmap, scale_f: f32, seed: u32) {
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    if w == 0 || h == 0 {
        return;
    }
    let wf = w as f32;
    let hf = h as f32;
    let fiber_step = (4.0 * scale_f.max(0.35)).max(1.5);
    let fiber_band_h = (1.8 * scale_f.max(0.5)).max(1.0);
    let pixels = pixmap.pixels_mut();

    pixels.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        let v = py as f32 / hf;
        let ny = (v - 0.5) * 2.0;
        let ny2 = ny * ny;
        let row_seed = seed.wrapping_add((py as u32).wrapping_mul(2_654_435_761));
        let fiber_band_y = (py as f32 / fiber_band_h).floor() as u32;
        let row_fiber_seed = seed
            .wrapping_mul(1_597_334_677)
            .wrapping_add(fiber_band_y.wrapping_mul(3_812_015_801));

        for (px, dst) in row.iter_mut().enumerate() {
            let a = dst.alpha();
            if a == 0 {
                continue;
            }
            let u = px as f32 / wf;
            let nx = (u - 0.5) * 2.0;
            let r2 = (nx * nx + ny2).min(2.0);

            // High-frequency fine fiber grain biased gently upward so peaks read visibly off #09090b
            let fine_h = hash_f32(row_seed.wrapping_add((px as u32).wrapping_mul(374_761_393)));
            let fine_grain = (fine_h - 0.44) * 13.5;

            // Subtle horizontal fiber micro-variation interpolated smoothly along X
            let fx = px as f32 / fiber_step;
            let ix = fx.floor() as u32;
            let frac = fx - ix as f32;
            let f0 = hash_f32(row_fiber_seed.wrapping_add(ix.wrapping_mul(2_246_822_519))) - 0.5;
            let f1 =
                hash_f32(row_fiber_seed.wrapping_add((ix + 1).wrapping_mul(2_246_822_519))) - 0.5;
            let horiz_fiber = (f0 + (f1 - f0) * frac) * 3.2;

            // Low-frequency smooth paper tone mottling (±2.5)
            let mottle = ((u * 11.3 + v * 7.1 + 0.4).sin() * (v * 9.7 - u * 4.3 + 1.1).cos()
                + 0.65 * (u * 23.1 - v * 17.9 + 2.3).sin()
                + 0.45 * (u * 5.7 + v * 15.3 + 0.9).cos())
                * (2.5 / 2.1);

            // Gentle darkroom edge vignette
            let vig = ((r2 - 0.28).max(0.0) / 1.72).powf(1.4) * 4.0;

            let delta = fine_grain + horiz_fiber + mottle - vig;
            let max_c = a as f32;
            let r = (dst.red() as f32 + delta).clamp(0.0, max_c) as u8;
            let g = (dst.green() as f32 + delta * 0.99).clamp(0.0, max_c) as u8;
            let b = (dst.blue() as f32 + delta * 0.96).clamp(0.0, max_c) as u8;
            if let Some(pm) = PremultipliedColorU8::from_rgba(r, g, b, a) {
                *dst = pm;
            }
        }
    });
}

/// Applies worn acrylic lightbox & matte diffusion plate texture:
/// Step A: parallelized 5000K center glow, edge vignetting, matte diffusion grain (amplitude 16.0),
/// and 3 soft radial usage smudges.
/// Step B: antialiased tiny-skia vector hairline scratches, micro dust speckles, and micro-lint threads.
fn apply_worn_lightbox_texture(pixmap: &mut Pixmap, scale_f: f32, is_slide: bool, seed: u32) {
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    if w == 0 || h == 0 {
        return;
    }
    let wf = w as f32;
    let hf = h as f32;

    // 3 soft radial usage smudges: (cx_norm, cy_norm, rx_norm, ry_norm, depth_luma)
    const SMUDGES: [(f32, f32, f32, f32, f32); 3] = [
        (0.22, 0.28, 0.145, 0.115, 8.5),
        (0.79, 0.64, 0.165, 0.125, 10.5),
        (0.42, 0.84, 0.180, 0.105, 6.8),
    ];

    // Step A: parallelized pixel pass
    let pixels = pixmap.pixels_mut();
    pixels.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        let v = py as f32 / hf;
        let ny = (v - 0.5) * 2.0;
        let ny2 = ny * ny;
        let row_seed = seed.wrapping_add((py as u32).wrapping_mul(2_654_435_761));

        for (px, dst) in row.iter_mut().enumerate() {
            let a = dst.alpha();
            if a == 0 {
                continue;
            }
            let u = px as f32 / wf;
            let nx = (u - 0.5) * 2.0;
            let r2 = (nx * nx + ny2).min(2.0);

            let (glow_r, glow_g, glow_b, vig_r, vig_g, vig_b) = if is_slide {
                // Subtle center 5000K polish + worn corner roll-off layered on fill_5000k_lightbox_surface
                let center = (1.0 - (r2 * 0.72).min(1.0)).powf(1.75) * 3.5;
                let edge = ((r2 - 0.30).max(0.0) / 1.70).powf(1.45) * 10.0;
                (
                    center,
                    center * 0.98,
                    center * 0.92,
                    edge * 0.86,
                    edge * 0.96,
                    edge * 1.12,
                )
            } else {
                // MattePaper: 5000K center diffusion glow + warm edge falloff
                let center = (1.0 - (r2 * 0.62).min(1.0)).powf(1.6) * 8.0;
                let edge = ((r2 - 0.22).max(0.0) / 1.78).powf(1.35) * 15.0;
                (
                    center,
                    center * 0.98,
                    center * 0.93,
                    edge * 0.90,
                    edge * 0.99,
                    edge * 1.14,
                )
            };

            let grain =
                (hash_f32(row_seed.wrapping_add((px as u32).wrapping_mul(374_761_393))) - 0.5)
                    * 16.0;

            let mut smudge = 0.0f32;
            for &(cx, cy, rx, ry, depth) in &SMUDGES {
                let du = (u - cx) / rx;
                let dv = (v - cy) / ry;
                let d2 = du * du + dv * dv;
                if d2 < 1.0 {
                    let falloff = 1.0 - d2;
                    smudge += falloff * falloff * depth;
                }
            }

            let max_c = a as f32;
            let r = (dst.red() as f32 + glow_r - vig_r - smudge * 0.92 + grain).clamp(0.0, max_c)
                as u8;
            let g = (dst.green() as f32 + glow_g - vig_g - smudge * 1.00 + grain)
                .clamp(0.0, max_c) as u8;
            let b = (dst.blue() as f32 + glow_b - vig_b - smudge * 1.12 + grain)
                .clamp(0.0, max_c) as u8;
            if let Some(pm) = PremultipliedColorU8::from_rgba(r, g, b, a) {
                *dst = pm;
            }
        }
    });

    // Step B: tiny_skia antialiased vector pass (8 hairline scratches, 14 dust speckles, 2 lint threads)
    let diag = (wf * wf + hf * hf).sqrt();

    // (x0_norm, y0_norm, angle_deg, len_norm, bend_ratio, stroke_w_base, alpha)
    const SCRATCHES: [(f32, f32, f32, f32, f32, f32, u8); 8] = [
        (0.07, 0.13, 24.0, 0.085, 0.07, 0.78, 24),
        (0.84, 0.11, 148.0, 0.095, -0.06, 0.70, 20),
        (0.24, 0.31, -18.0, 0.115, 0.05, 0.92, 28),
        (0.71, 0.38, 37.0, 0.075, -0.08, 0.65, 19),
        (0.12, 0.58, 14.0, 0.105, 0.06, 1.05, 31),
        (0.62, 0.67, -29.0, 0.125, -0.05, 0.85, 25),
        (0.31, 0.86, 9.0, 0.090, 0.07, 1.10, 32),
        (0.82, 0.89, 162.0, 0.080, -0.06, 0.72, 18),
    ];

    for &(sx, sy, angle_deg, len_norm, bend_ratio, w_base, alpha) in &SCRATCHES {
        let x0 = sx * wf;
        let y0 = sy * hf;
        let rad = angle_deg.to_radians();
        let len = len_norm * diag;
        let dx = rad.cos() * len;
        let dy = rad.sin() * len;
        let x1 = x0 + dx;
        let y1 = y0 + dy;
        let cx = (x0 + x1) * 0.5 - dy * bend_ratio;
        let cy = (y0 + y1) * 0.5 + dx * bend_ratio;

        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.quad_to(cx, cy, x1, y1);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(60, 56, 48, alpha));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = (w_base * scale_f).max(0.45);
            stroke.line_cap = LineCap::Round;
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    // 14 tiny micro dust speckles: (x_norm, y_norm, radius_base, alpha)
    const DUST_SPECKLES: [(f32, f32, f32, u8); 14] = [
        (0.055, 0.082, 0.85, 28),
        (0.185, 0.165, 1.15, 34),
        (0.390, 0.072, 0.65, 24),
        (0.645, 0.118, 1.25, 38),
        (0.915, 0.190, 0.90, 30),
        (0.088, 0.395, 1.35, 40),
        (0.285, 0.485, 0.72, 23),
        (0.535, 0.430, 0.95, 32),
        (0.875, 0.520, 1.10, 35),
        (0.140, 0.725, 0.60, 22),
        (0.460, 0.765, 1.20, 36),
        (0.755, 0.715, 0.80, 26),
        (0.225, 0.932, 1.05, 33),
        (0.892, 0.915, 0.75, 29),
    ];

    for &(dx, dy, r_base, alpha) in &DUST_SPECKLES {
        let r = (r_base * scale_f).max(0.45);
        if let Some(path) = PathBuilder::from_circle(dx * wf, dy * hf, r) {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(58, 54, 46, alpha));
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    // 2 tiny micro-lint threads: (x_norm, y_norm, angle_deg, len_base, curl_base, stroke_w_base, alpha)
    const LINT_THREADS: [(f32, f32, f32, f32, f32, f32, u8); 2] = [
        (0.162, 0.225, 42.0, 9.5, 3.2, 0.72, 34),
        (0.835, 0.785, 128.0, 11.0, -3.8, 0.68, 30),
    ];

    for &(lx, ly, angle_deg, len_base, curl_base, w_base, alpha) in &LINT_THREADS {
        let x0 = lx * wf;
        let y0 = ly * hf;
        let rad = angle_deg.to_radians();
        let len = (len_base * scale_f).max(2.5);
        let curl = curl_base * scale_f;
        let ux = rad.cos();
        let uy = rad.sin();
        let px_n = -uy;
        let py_n = ux;

        let c1x = x0 + ux * len * 0.35 + px_n * curl;
        let c1y = y0 + uy * len * 0.35 + py_n * curl;
        let c2x = x0 + ux * len * 0.70 - px_n * curl * 0.75;
        let c2y = y0 + uy * len * 0.70 - py_n * curl * 0.75;
        let x1 = x0 + ux * len;
        let y1 = y0 + uy * len;

        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.cubic_to(c1x, c1y, c2x, c2y, x1, y1);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(58, 54, 46, alpha));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = (w_base * scale_f).max(0.45);
            stroke.line_cap = LineCap::Round;
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
}

/// Computes the exact source crop rectangle `(cx, cy, cw, ch)` matching the frontend CSS transform 1:1.
/// `dx, dy` in `[-0.5 .. +0.5]` map linearly to `[-1.0 .. +1.0]` of the maximum allowable pan travel
/// without ever revealing empty borders.
pub fn compute_crop_rect(
    sw: u32,
    sh: u32,
    target_w: u32,
    target_h: u32,
    zoom: f32,
    dx: f32,
    dy: f32,
) -> (u32, u32, u32, u32) {
    let sw_f = sw.max(1) as f32;
    let sh_f = sh.max(1) as f32;
    let target_aspect = target_w.max(1) as f32 / target_h.max(1) as f32;
    let src_aspect = sw_f / sh_f;

    let (base_cw, base_ch) = if src_aspect > target_aspect {
        (sh_f * target_aspect, sh_f)
    } else {
        (sw_f, sw_f / target_aspect)
    };

    let z = zoom.clamp(1.0, 2.0);
    let crop_w = (base_cw / z).clamp(1.0, sw_f);
    let crop_h = (base_ch / z).clamp(1.0, sh_f);

    let max_pan_x = (sw_f - crop_w) * 0.5;
    let max_pan_y = (sh_f - crop_h) * 0.5;

    let norm_dx = dx.clamp(-0.5, 0.5) * 2.0;
    let norm_dy = dy.clamp(-0.5, 0.5) * 2.0;

    let cx_f = ((1.0 - norm_dx) * max_pan_x).clamp(0.0, (sw_f - crop_w).max(0.0));
    let cy_f = ((1.0 - norm_dy) * max_pan_y).clamp(0.0, (sh_f - crop_h).max(0.0));

    let cx = cx_f.round().clamp(0.0, sw.saturating_sub(1) as f32) as u32;
    let cy = cy_f.round().clamp(0.0, sh.saturating_sub(1) as f32) as u32;
    let cw = (crop_w.round() as u32).max(1).min(sw.saturating_sub(cx).max(1));
    let ch = (crop_h.round() as u32).max(1).min(sh.saturating_sub(cy).max(1));
    (cx, cy, cw, ch)
}

/// Crops and scales a decoded frame image using per-frame zoom (`1.0..2.0`) and pan (`dx`, `dy`).
fn render_cropped_frame_pixmap(
    rgb: &RgbImage,
    target_w: u32,
    target_h: u32,
    zoom: f32,
    dx: f32,
    dy: f32,
) -> Option<Pixmap> {
    let (sw, sh) = rgb.dimensions();
    if sw == 0 || sh == 0 || target_w == 0 || target_h == 0 {
        return None;
    }

    let (cx, cy, cw, ch) = compute_crop_rect(sw, sh, target_w, target_h, zoom, dx, dy);
    let cropped = image::imageops::crop_imm(rgb, cx, cy, cw, ch);
    let resized = image::imageops::resize(&*cropped, target_w, target_h, FilterType::Triangle);

    let mut pm = Pixmap::new(target_w, target_h)?;
    let dst = pm.pixels_mut();
    for (i, px) in resized.pixels().enumerate() {
        dst[i] = PremultipliedColorU8::from_rgba(px[0], px[1], px[2], 255)?;
    }
    Some(pm)
}

/// Converts a sequence of control points into a C1-continuous Catmull-Rom -> Cubic Bezier `tiny_skia::Path`.
/// Eliminates all polygonal kinks even at archival 600dpi magnification.
fn points_to_smooth_path(pts: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for i in 0..n - 1 {
        let p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[(i + 2).min(n - 1)];

        let cp1x = p1.0 + (p2.0 - p0.0) / 6.0;
        let cp1y = p1.1 + (p2.1 - p0.1) / 6.0;
        let cp2x = p2.0 - (p3.0 - p1.0) / 6.0;
        let cp2y = p2.1 - (p3.1 - p1.1) / 6.0;

        pb.cubic_to(cp1x, cp1y, cp2x, cp2y, p2.0, p2.1);
    }
    pb.finish()
}

/// Generates organic hand-drawn grease-pencil circle control points matching `GreasePencilOverlay.tsx` 1:1.
#[allow(clippy::too_many_arguments)]
fn build_organic_pick_loop_points(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    seed: u32,
    pass: u32,
    u_start: f32,
    u_end: f32,
) -> Vec<(f32, f32)> {
    let start_angle = -1.65 + (hash_f32(seed.wrapping_add(11)) - 0.5) * 0.9;
    let total_sweep = std::f32::consts::TAU * (1.07 + hash_f32(seed.wrapping_add(23)) * 0.08);
    let direction = if hash_f32(seed.wrapping_add(37)) > 0.18 {
        1.0f32
    } else {
        -1.0f32
    };

    let pass_drift = match pass {
        0 => 0.0f32,
        1 => 0.012,
        _ => -0.008,
    };
    let a2 = (0.022 + hash_f32(seed.wrapping_add(41)) * 0.022)
        * if hash_f32(seed.wrapping_add(43)) > 0.5 { 1.0 } else { -1.0 };
    let p2 = hash_f32(seed.wrapping_add(47)) * std::f32::consts::TAU + pass_drift * 2.2;
    let a3 = (0.014 + hash_f32(seed.wrapping_add(53)) * 0.016)
        * if hash_f32(seed.wrapping_add(59)) > 0.5 { 1.0 } else { -1.0 };
    let p3 = hash_f32(seed.wrapping_add(61)) * std::f32::consts::TAU - pass_drift * 1.8;
    let a4 = (0.006 + hash_f32(seed.wrapping_add(67)) * 0.008)
        * if hash_f32(seed.wrapping_add(71)) > 0.5 { 1.0 } else { -1.0 };
    let p4 = hash_f32(seed.wrapping_add(73)) * std::f32::consts::TAU;

    let radial_drift = (hash_f32(seed.wrapping_add(83)) - 0.35) * 0.075;
    let off_x = (hash_f32(seed.wrapping_add(97)) - 0.5) * rx * 0.045
        + if pass == 1 { rx * 0.012 } else { 0.0 };
    let off_y = (hash_f32(seed.wrapping_add(103)) - 0.5) * ry * 0.045
        + if pass == 1 { -ry * 0.01 } else { 0.0 };
    let pass_radius_scale = match pass {
        1 => 1.008f32,
        2 => 0.996,
        _ => 1.0,
    };

    let steps = 20usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let u = u_start + (u_end - u_start) * (i as f32 / steps as f32);
        let theta = start_angle + direction * u * total_sweep;
        let tail_lift = if u > 0.88 {
            ((u - 0.88) / 0.12).powi(2) * 0.035
        } else {
            0.0
        };
        let r_mod = pass_radius_scale
            * (1.0
                + a2 * (2.0 * theta + p2).cos()
                + a3 * (3.0 * theta + p3).cos()
                + a4 * (4.0 * theta + p4).cos()
                + (u - 0.5) * radial_drift
                + tail_lift);
        pts.push((
            cx + off_x + theta.cos() * rx * r_mod,
            cy + off_y + theta.sin() * ry * r_mod,
        ));
    }
    pts
}

/// Generates organic hand-drawn cross stroke control points with wrist-arc bowing
/// matching `GreasePencilOverlay.tsx` 1:1.
#[allow(clippy::too_many_arguments)]
fn build_organic_cross_stroke_points(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    seed: u32,
    line_idx: u32,
    pass: u32,
    t_start: f32,
    t_end: f32,
) -> Vec<(f32, f32)> {
    let s = seed.wrapping_add(line_idx.wrapping_mul(211));
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = dx.hypot(dy).max(1.0);
    let nx = -dy / len;
    let ny = dx / len;
    let ux = dx / len;
    let uy = dy / len;

    let start_shift_u = (hash_f32(s.wrapping_add(13)) - 0.5) * len * 0.06;
    let end_shift_u = (hash_f32(s.wrapping_add(19)) - 0.5) * len * 0.06;
    let start_shift_n = (hash_f32(s.wrapping_add(29)) - 0.5) * len * 0.045;
    let end_shift_n = (hash_f32(s.wrapping_add(31)) - 0.5) * len * 0.045;

    let sx = x0 + ux * start_shift_u + nx * start_shift_n;
    let sy = y0 + uy * start_shift_u + ny * start_shift_n;
    let ex = x1 + ux * end_shift_u + nx * end_shift_n;
    let ey = y1 + uy * end_shift_u + ny * end_shift_n;

    let bow_sign = if line_idx == 0 {
        if hash_f32(s.wrapping_add(41)) > 0.25 { -1.0 } else { 1.0 }
    } else if hash_f32(s.wrapping_add(43)) > 0.25 {
        1.0
    } else {
        -1.0
    };
    let bow_amp = len * (0.032 + hash_f32(s.wrapping_add(47)) * 0.036) * bow_sign;
    let s_curve_amp = len
        * (0.008 + hash_f32(s.wrapping_add(53)) * 0.014)
        * if hash_f32(s.wrapping_add(59)) > 0.5 { 1.0 } else { -1.0 };
    let pass_norm_off = match pass {
        1 => len * 0.009 * if line_idx == 0 { 1.0 } else { -1.0 },
        2 => -len * 0.004,
        _ => 0.0,
    };

    let steps = 10usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = t_start + (t_end - t_start) * (i as f32 / steps as f32);
        let arc = (std::f32::consts::PI * t).sin() * bow_amp;
        let s_wave = (std::f32::consts::TAU * t).sin() * s_curve_amp;
        let flick = if t > 0.8 {
            ((t - 0.8) / 0.2).powi(2) * bow_amp * 0.22
        } else {
            0.0
        };
        let offset_n = arc + s_wave + flick + pass_norm_off;
        pts.push((
            sx + (ex - sx) * t + nx * offset_n,
            sy + (ey - sy) * t + ny * offset_n,
        ));
    }
    pts
}

/// Renders hand-drawn grease-pencil marker (`○ PICK` or `✕ REJECT`) as smooth C1 cubic Bezier wax strokes.
fn draw_grease_pencil_marker(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: &MarkerKind,
    color: &MarkerColor,
    seed: u32,
    xf: Transform,
) {
    if matches!(kind, MarkerKind::None) {
        return;
    }
    let (r, g, b) = parse_hex_rgb(color.hex());
    let stroke_w = (w.min(h) * 0.039).clamp(2.0, 15.0);
    let effective_seed = if seed == 0 { 42 } else { seed };

    let draw_smooth_pass = |pixmap: &mut Pixmap, pts: &[(f32, f32)], width: f32, alpha: u8| {
        if let Some(path) = points_to_smooth_path(pts) {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(r, g, b, alpha));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = width;
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, xf, None);
        }
    };

    match kind {
        MarkerKind::Pick => {
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let rx = w * 0.51;
            let ry = h * 0.52;

            let p0 = build_organic_pick_loop_points(cx, cy, rx, ry, effective_seed, 0, 0.0, 1.0);
            let p1 = build_organic_pick_loop_points(cx, cy, rx, ry, effective_seed, 1, 0.04, 0.94);
            let p2 = build_organic_pick_loop_points(cx, cy, rx, ry, effective_seed, 2, 0.08, 0.64);

            draw_smooth_pass(pixmap, &p0, stroke_w, 196);
            draw_smooth_pass(pixmap, &p2, stroke_w * 1.30, 46);
            draw_smooth_pass(pixmap, &p1, stroke_w * 0.52, 74);
        }
        MarkerKind::Reject => {
            let lines = [
                (x + w * 0.14, y + h * 0.15, x + w * 0.86, y + h * 0.85),
                (x + w * 0.85, y + h * 0.14, x + w * 0.15, y + h * 0.86),
            ];
            for (li, &(x0, y0, x1, y1)) in lines.iter().enumerate() {
                let p0 = build_organic_cross_stroke_points(
                    x0, y0, x1, y1, effective_seed, li as u32, 0, 0.0, 1.0,
                );
                let p1 = build_organic_cross_stroke_points(
                    x0, y0, x1, y1, effective_seed, li as u32, 1, 0.04, 0.94,
                );
                let p2 = build_organic_cross_stroke_points(
                    x0, y0, x1, y1, effective_seed, li as u32, 2, 0.10, 0.72,
                );

                draw_smooth_pass(pixmap, &p0, stroke_w * 0.96, 194);
                draw_smooth_pass(pixmap, &p2, stroke_w * 1.24, 44);
                draw_smooth_pass(pixmap, &p1, stroke_w * 0.50, 72);
            }
        }
        MarkerKind::None => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutMarkingKind {
    Split,
    Tick,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedCutMarking {
    pub frame_id: String,
    pub frame_index: usize,
    pub kind: CutMarkingKind,
    pub label: String,
    pub color: MarkerColor,
    pub seed: u32,
    pub is_manual: bool,
    pub manual_marker_id: Option<String>,
}

fn extract_iso_year(date: &str) -> Option<&str> {
    let bytes = date.as_bytes();
    if bytes.len() >= 5 && bytes[0..4].iter().all(|b| b.is_ascii_digit()) && bytes[4] == b'-' {
        Some(&date[0..4])
    } else {
        None
    }
}

fn format_short_iso_date(iso: &str, multi_year: bool) -> String {
    let clean = iso.trim();
    let bytes = clean.as_bytes();
    if bytes.len() == 10
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(|b| b.is_ascii_digit())
    {
        if multi_year {
            format!("{}/{}/{}", &clean[2..4], &clean[5..7], &clean[8..10])
        } else {
            format!("{}/{}", &clean[5..7], &clean[8..10])
        }
    } else {
        clean.to_string()
    }
}

fn deterministic_seed_from_str(s: &str) -> u32 {
    let h = fnv1a_32(s);
    if h == 0 {
        1337
    } else {
        h
    }
}

fn truncate_date_note(raw: &str, max_chars: usize) -> String {
    let clean = raw.trim();
    if clean.is_empty() || max_chars == 0 {
        return String::new();
    }
    if clean.chars().count() <= max_chars {
        clean.to_string()
    } else {
        let mut out: String = clean.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

/// Smart Diff engine for analog split lines and single-cut exception ticks.
/// Matches `src/types.ts::computeCutMarkings` 1:1.
pub fn compute_cut_markings(project: &WsheetProject) -> Vec<ComputedCutMarking> {
    if !project.options.show_split_and_cut_marks || project.frames.is_empty() {
        return Vec::new();
    }

    let default_date = project
        .shot_dates
        .first()
        .map(|s| s.as_str())
        .unwrap_or(project.shot_date.as_str())
        .trim()
        .to_string();
    let default_camera = project
        .cameras
        .first()
        .map(|s| s.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let default_lens = project
        .lenses
        .first()
        .map(|s| s.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct EffMeta {
        date: String,
        camera: String,
        lens: String,
    }

    let default_meta = EffMeta {
        date: default_date.clone(),
        camera: default_camera.clone(),
        lens: default_lens.clone(),
    };

    let resolve_field = |opt: Option<&str>, default_val: &str| -> String {
        match opt.map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => default_val.to_string(),
        }
    };

    let eff: Vec<EffMeta> = project
        .frames
        .iter()
        .map(|f| EffMeta {
            date: resolve_field(f.shot_date.as_deref(), &default_date),
            camera: resolve_field(f.camera.as_deref(), &default_camera),
            lens: resolve_field(f.lens.as_deref(), &default_lens),
        })
        .collect();

    let mut year_set: HashSet<&str> = HashSet::new();
    for e in &eff {
        if let Some(y) = extract_iso_year(&e.date) {
            year_set.insert(y);
        }
    }
    let multi_year = year_set.len() > 1;

    let date_note_for = |date: &str| -> String {
        project
            .date_entries
            .get(date)
            .map(|e| truncate_date_note(&e.note, 18))
            .unwrap_or_default()
    };

    let diff_fields = |prev: &EffMeta, curr: &EffMeta, include_date_note: bool| -> Vec<String> {
        let mut out = Vec::new();
        if curr.date != prev.date && !curr.date.is_empty() {
            out.push(format_short_iso_date(&curr.date, multi_year));
            if include_date_note {
                let dn = date_note_for(&curr.date);
                if !dn.is_empty() {
                    out.push(dn);
                }
            }
        }
        if curr.camera != prev.camera && !curr.camera.is_empty() {
            out.push(curr.camera.clone());
        }
        if curr.lens != prev.lens && !curr.lens.is_empty() {
            out.push(curr.lens.clone());
        }
        out
    };

    let mut manual_by_frame: HashMap<&str, &SplitMarker> = HashMap::new();
    for sm in &project.split_markers {
        manual_by_frame
            .entry(sm.before_frame_id.as_str())
            .or_insert(sm);
    }

    let mut results: Vec<ComputedCutMarking> = Vec::new();
    let mut baseline: EffMeta = default_meta.clone();

    for (i, frame) in project.frames.iter().enumerate() {
        let curr = &eff[i];
        let manual = manual_by_frame.get(frame.id.as_str()).copied();
        let has_manual_label = manual.map(|sm| !sm.label.trim().is_empty()).unwrap_or(false);
        let is_run_start = i + 1 < project.frames.len() && curr == &eff[i + 1];

        if i == 0 {
            let changed_from_default = diff_fields(&default_meta, curr, !has_manual_label);
            if let Some(sm) = manual {
                let mut parts: Vec<String> = Vec::new();
                let clean_manual = sm.label.trim();
                if !clean_manual.is_empty() {
                    parts.push(clean_manual.to_string());
                }
                parts.extend(changed_from_default.iter().cloned());
                let mut label = parts.join(" · ");
                if !changed_from_default.is_empty() && !label.is_empty() && !label.contains('→') {
                    label.push_str(" →");
                }
                results.push(ComputedCutMarking {
                    frame_id: frame.id.clone(),
                    frame_index: i,
                    kind: CutMarkingKind::Split,
                    label,
                    color: sm.color.clone(),
                    seed: if sm.seed != 0 {
                        sm.seed
                    } else {
                        deterministic_seed_from_str(&sm.id)
                    },
                    is_manual: true,
                    manual_marker_id: Some(sm.id.clone()),
                });
                baseline = curr.clone();
            } else if curr != &default_meta {
                if is_run_start {
                    let label = if !changed_from_default.is_empty() {
                        format!("{} →", changed_from_default.join(" · "))
                    } else {
                        String::new()
                    };
                    results.push(ComputedCutMarking {
                        frame_id: frame.id.clone(),
                        frame_index: i,
                        kind: CutMarkingKind::Split,
                        label,
                        color: MarkerColor::Amber,
                        seed: deterministic_seed_from_str(&format!("auto-split-{}", frame.id)),
                        is_manual: false,
                        manual_marker_id: None,
                    });
                    baseline = curr.clone();
                } else {
                    results.push(ComputedCutMarking {
                        frame_id: frame.id.clone(),
                        frame_index: i,
                        kind: CutMarkingKind::Tick,
                        label: changed_from_default.join(" · "),
                        color: MarkerColor::Amber,
                        seed: deterministic_seed_from_str(&format!("auto-tick-{}", frame.id)),
                        is_manual: false,
                        manual_marker_id: None,
                    });
                    baseline = default_meta.clone();
                }
            } else {
                baseline = curr.clone();
            }
            continue;
        }

        let changed = diff_fields(&baseline, curr, !has_manual_label);

        if let Some(sm) = manual {
            let mut parts: Vec<String> = Vec::new();
            let clean_manual = sm.label.trim();
            if !clean_manual.is_empty() {
                parts.push(clean_manual.to_string());
            }
            parts.extend(changed.iter().cloned());
            let mut label = parts.join(" · ");
            if !changed.is_empty() && !label.is_empty() && !label.contains('→') {
                label.push_str(" →");
            }
            results.push(ComputedCutMarking {
                frame_id: frame.id.clone(),
                frame_index: i,
                kind: CutMarkingKind::Split,
                label,
                color: sm.color.clone(),
                seed: if sm.seed != 0 {
                    sm.seed
                } else {
                    deterministic_seed_from_str(&sm.id)
                },
                is_manual: true,
                manual_marker_id: Some(sm.id.clone()),
            });
            if curr != &baseline {
                baseline = curr.clone();
            }
            continue;
        }

        if curr == &baseline {
            continue;
        }

        if is_run_start {
            let label = if !changed.is_empty() {
                format!("{} →", changed.join(" · "))
            } else {
                String::new()
            };
            results.push(ComputedCutMarking {
                frame_id: frame.id.clone(),
                frame_index: i,
                kind: CutMarkingKind::Split,
                label,
                color: MarkerColor::Amber,
                seed: deterministic_seed_from_str(&format!("auto-split-{}", frame.id)),
                is_manual: false,
                manual_marker_id: None,
            });
            baseline = curr.clone();
        } else {
            // Single-cut isolated exception: draw mini tick and keep running baseline intact
            results.push(ComputedCutMarking {
                frame_id: frame.id.clone(),
                frame_index: i,
                kind: CutMarkingKind::Tick,
                label: changed.join(" · "),
                color: MarkerColor::Amber,
                seed: deterministic_seed_from_str(&format!("auto-tick-{}", frame.id)),
                is_manual: false,
                manual_marker_id: None,
            });
        }
    }

    results
}

fn marker_color_rgb_for_surface(color: &MarkerColor, is_light_surface: bool) -> (u8, u8, u8) {
    if is_light_surface {
        match color {
            MarkerColor::Red => (184, 36, 42),
            MarkerColor::Amber => (156, 91, 8),
            MarkerColor::White => (42, 42, 50),
            MarkerColor::Green => (30, 122, 72),
        }
    } else {
        match color {
            MarkerColor::Red => (229, 72, 77),
            MarkerColor::Amber => (224, 159, 62),
            MarkerColor::White => (242, 242, 238),
            MarkerColor::Green => (70, 195, 123),
        }
    }
}

/// Resolves font, point size, and vertical offset for each character in handwritten markings:
/// - `·` and `→` render in crisp monospace (`font_mono`)
/// - glyphs missing from `font_hand_reg` (e.g., `…` U+2026) fall back to `font_mono` if available,
///   and otherwise `draw_text_pixmap`/`measure_text_width` fall back to the OS CJK font.
fn resolve_marking_char_font<'a, 'f>(
    ch: char,
    font_hand_reg: &'a FontRef<'f>,
    font_mono: &'a FontRef<'f>,
    px_size: f32,
) -> (&'a FontRef<'f>, f32, f32) {
    if ch == '·' || ch == '→' || ch == '↑' {
        (font_mono, px_size * 0.84, -px_size * 0.02)
    } else if !ch.is_whitespace()
        && font_hand_reg.glyph_id(ch) == GlyphId(0)
        && font_mono.glyph_id(ch) != GlyphId(0)
    {
        (font_mono, px_size * 0.90, 0.0)
    } else {
        (font_hand_reg, px_size, 0.0)
    }
}

/// Measures Option B handwritten marking text (Kalam Regular + crisp monospace `·`/`→`/`…` fallback).
fn measure_marking_hand_width(
    font_hand_reg: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    text: &str,
    px_size: f32,
    letter_spacing: f32,
) -> f32 {
    let mut total = 0.0f32;
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        let s = ch.encode_utf8(&mut buf);
        let (font, ch_size, _) = resolve_marking_char_font(ch, font_hand_reg, font_mono, px_size);
        total += measure_text_width(font, s, ch_size, letter_spacing);
    }
    total
}

/// Draws Option B handwritten marking text (Kalam Regular, `-1.6°` right-hand slant + subtle
/// per-character baseline jitter, crisp monospace `·`/`→`/`…` fallback, automatic OS CJK fallback).
#[allow(clippy::too_many_arguments)]
fn draw_marking_hand_text(
    pixmap: &mut Pixmap,
    font_hand_reg: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    text: &str,
    x: f32,
    y_baseline: f32,
    px_size: f32,
    color: (u8, u8, u8, u8),
    letter_spacing: f32,
    tilt_deg: f32,
    jitter_seed: u32,
) {
    let rad = tilt_deg.to_radians();
    let cos_t = rad.cos();
    let sin_t = rad.sin();

    let mut cursor = 0.0f32;
    let mut buf = [0u8; 4];
    for (idx, ch) in text.chars().enumerate() {
        let s = ch.encode_utf8(&mut buf);
        let (font, ch_size, sym_y_adj) =
            resolve_marking_char_font(ch, font_hand_reg, font_mono, px_size);
        let y_jit = (hash_f32(jitter_seed.wrapping_add((idx as u32).wrapping_mul(97))) - 0.5)
            * px_size
            * 0.075;

        let local_x = cursor;
        let local_y = y_jit + sym_y_adj;
        let rx = x + local_x * cos_t - local_y * sin_t;
        let ry = y_baseline + local_x * sin_t + local_y * cos_t;

        let adv = draw_text_pixmap(
            pixmap,
            font,
            s,
            rx,
            ry,
            ch_size,
            color,
            letter_spacing,
            tilt_deg,
            None,
        );
        cursor += adv;
    }
}

/// Draws an organic 2-pass grease-pencil vertical split line spanning the film strip
/// into the outer gutters, plus a top right-turn elbow hook (`↱`) and Option B handwritten label.
#[allow(clippy::too_many_arguments)]
fn draw_cut_split_marking(
    pixmap: &mut Pixmap,
    font_hand_reg: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    split_x: f32,
    strip_y: f32,
    strip_h: f32,
    max_right_x: f32,
    min_left_x: f32,
    marking: &ComputedCutMarking,
    is_light_surface: bool,
    scale_f: f32,
    strip_xf: Transform,
    strip_tilt_deg: f32,
) {
    let rgb = marker_color_rgb_for_surface(&marking.color, is_light_surface);
    let y_top = strip_y - 18.0 * scale_f;
    let y_bot = strip_y + strip_h + 8.5 * scale_f;
    let seed = marking.seed;

    let primary_alpha = if is_light_surface { 214u8 } else { 208u8 };
    let secondary_alpha = 74u8;
    let primary_w = (2.95 * scale_f).max(1.25);
    let secondary_w = (1.65 * scale_f).max(0.75);

    // 2-pass organic hand-drawn grease pencil vertical line (±1.2 * scale_f horizontal wax jitter)
    let segs = 18u32;
    for pass in 0..2u32 {
        let mut pb = PathBuilder::new();
        let x_bias = if pass == 0 { 0.0 } else { 0.5 * scale_f };
        let jitter_amp = if pass == 0 {
            2.4 * scale_f
        } else {
            2.0 * scale_f
        };
        for s in 0..=segs {
            let t = s as f32 / segs as f32;
            let py = y_top + (y_bot - y_top) * t;
            // Pin the top vertex cleanly on pass 0 so the right-turn elbow joins seamlessly
            let jx = if s == 0 && pass == 0 {
                0.0
            } else {
                (hash_f32(
                    seed.wrapping_add(pass.wrapping_mul(7919))
                        .wrapping_add(s.wrapping_mul(31))
                        .wrapping_add(17),
                ) - 0.5)
                    * jitter_amp
            };
            let px = split_x + x_bias + jx;
            if s == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 { primary_w } else { secondary_w };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Crisp right-turn hook (`↱`) at top end in outer gutter
    let hook_len = 14.5 * scale_f;
    for pass in 0..2u32 {
        let mut pb = PathBuilder::new();
        let hook_segs = 4u32;
        let y_bias = if pass == 0 { 0.0 } else { 0.5 * scale_f };
        for s in 0..=hook_segs {
            let t = s as f32 / hook_segs as f32;
            let px = split_x + hook_len * t;
            let jy = if s == 0 && pass == 0 {
                0.0
            } else {
                (hash_f32(
                    seed.wrapping_add(pass.wrapping_mul(3571))
                        .wrapping_add(s.wrapping_mul(53))
                        .wrapping_add(41),
                ) - 0.5)
                    * 1.0
                    * scale_f
            };
            let py = y_top + y_bias + jy;
            if s == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 {
                (2.65 * scale_f).max(1.15)
            } else {
                (1.4 * scale_f).max(0.68)
            };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Option B handwritten label (Kalam Regular, -1.6° slant + subtle jitter);
    // top hook `↱` always stays pointing right, while label flips cleanly left of `split_x` if right space is tight
    if !marking.label.is_empty() {
        let base_size = (26.5 * scale_f).max(6.0);
        let base_track = 0.25 * scale_f;
        let raw_x = split_x + 18.5 * scale_f;

        let raw_w =
            measure_marking_hand_width(font_hand_reg, font_mono, &marking.label, base_size, base_track);
        let flip_left = raw_x + raw_w > max_right_x;

        let (label_x, label_y, label_size, label_track) = if flip_left {
            let avail_left = (split_x - 10.0 * scale_f - min_left_x).max(32.0 * scale_f);
            let fit_ratio = if raw_w > avail_left && raw_w > 0.0 {
                (avail_left / raw_w).clamp(0.74, 1.0)
            } else {
                1.0
            };
            let sz = (base_size * fit_ratio).max(4.5);
            let tr = base_track * fit_ratio;
            let fitted_w =
                measure_marking_hand_width(font_hand_reg, font_mono, &marking.label, sz, tr);
            let lx = (split_x - 10.0 * scale_f - fitted_w).max(min_left_x);
            (lx, y_top + 6.5 * scale_f, sz, tr)
        } else {
            (raw_x, y_top + 7.5 * scale_f, base_size, base_track)
        };

        let mut pt = Point::from_xy(label_x, label_y);
        strip_xf.map_point(&mut pt);
        let text_alpha = if is_light_surface { 222u8 } else { 218u8 };
        let hand_tilt = strip_tilt_deg - 1.6;

        draw_marking_hand_text(
            pixmap,
            font_hand_reg,
            font_mono,
            &marking.label,
            pt.x,
            pt.y,
            label_size,
            (rgb.0, rgb.1, rgb.2, text_alpha),
            label_track,
            hand_tilt,
            marking.seed.wrapping_add(501),
        );
        if scale_f >= 0.5 {
            draw_marking_hand_text(
                pixmap,
                font_hand_reg,
                font_mono,
                &marking.label,
                pt.x + 0.4 * scale_f,
                pt.y,
                label_size,
                (rgb.0, rgb.1, rgb.2, 58),
                label_track,
                hand_tilt,
                marking.seed.wrapping_add(501),
            );
        }
    }
}

/// Draws an organic single-cut exception tick mark descending from the top outer gutter
/// cleanly into the upper sprocket hole (35mm) or slim top rebate (120) without touching photo pixels,
/// paired with an Option B handwritten mini label in the outer gutter.
#[allow(clippy::too_many_arguments)]
fn draw_cut_tick_marking(
    pixmap: &mut Pixmap,
    font_hand_reg: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    cx: f32,
    strip_y: f32,
    tick_penetration_px: f32,
    max_right_x: f32,
    min_left_x: f32,
    marking: &ComputedCutMarking,
    is_light_surface: bool,
    scale_f: f32,
    strip_xf: Transform,
    strip_tilt_deg: f32,
) {
    let rgb = marker_color_rgb_for_surface(&marking.color, is_light_surface);
    let y_top = strip_y - 17.5 * scale_f;
    let y_bot = strip_y + tick_penetration_px;
    let seed = marking.seed;

    let primary_alpha = if is_light_surface { 214u8 } else { 208u8 };
    let secondary_alpha = 74u8;
    let primary_w = (2.75 * scale_f).max(1.2);
    let secondary_w = (1.5 * scale_f).max(0.7);

    let segs = 8u32;
    let mut tip_x = cx;
    for pass in 0..2u32 {
        let mut pb = PathBuilder::new();
        let x_bias = if pass == 0 { 0.0 } else { 0.55 * scale_f };
        for s in 0..=segs {
            let t = s as f32 / segs as f32;
            let py = y_top + (y_bot - y_top) * t;
            let jx = (hash_f32(
                seed.wrapping_add(pass.wrapping_mul(5381))
                    .wrapping_add(s.wrapping_mul(29))
                    .wrapping_add(11),
            ) - 0.5)
                * 1.65
                * scale_f;
            let px = cx + x_bias + jx;
            if pass == 0 && s == segs {
                tip_x = px;
            }
            if s == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 { primary_w } else { secondary_w };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Hand-drawn downward V arrowhead (`∨`) at the bottom tip inside the sprocket/rebate
    let wing_dy = (tick_penetration_px * 0.46).clamp(5.2 * scale_f, 11.5 * scale_f);
    let wing_dx = wing_dy * 0.76;
    for pass in 0..2u32 {
        let x_bias = if pass == 0 { 0.0 } else { 0.45 * scale_f };
        let w_scale = if pass == 0 { 1.0f32 } else { 0.92 };
        let p_seed = seed.wrapping_add(pass.wrapping_mul(71));
        let lx = tip_x - wing_dx * w_scale
            + x_bias
            + (hash_f32(p_seed.wrapping_add(409)) - 0.5) * wing_dx * 0.16;
        let ly = y_bot - wing_dy * w_scale
            + (hash_f32(p_seed.wrapping_add(419)) - 0.5) * wing_dy * 0.14;
        let rx = tip_x + wing_dx * w_scale
            + x_bias
            + (hash_f32(p_seed.wrapping_add(431)) - 0.5) * wing_dx * 0.16;
        let ry = y_bot - wing_dy * w_scale
            + (hash_f32(p_seed.wrapping_add(439)) - 0.5) * wing_dy * 0.14;
        let tx = tip_x + x_bias;

        let mut pb = PathBuilder::new();
        let c1x = (lx + tx) * 0.5 + wing_dx * 0.05;
        let c1y = (ly + y_bot) * 0.5 + wing_dy * 0.06;
        let c2x = (rx + tx) * 0.5 - wing_dx * 0.05;
        let c2y = (ry + y_bot) * 0.5 + wing_dy * 0.06;
        pb.move_to(lx, ly);
        pb.quad_to(c1x, c1y, tx, y_bot);
        pb.quad_to(c2x, c2y, rx, ry);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 {
                (2.55 * scale_f).max(1.1)
            } else {
                (1.35 * scale_f).max(0.65)
            };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    if !marking.label.is_empty() {
        let label_size = (24.5 * scale_f).max(5.5);
        let label_track = 0.22 * scale_f;
        let text_w = measure_marking_hand_width(
            font_hand_reg,
            font_mono,
            &marking.label,
            label_size,
            label_track,
        );
        let raw_x = cx + 8.5 * scale_f;
        let clamped_x = if raw_x + text_w > max_right_x {
            let left_of_tick = cx - 8.5 * scale_f - text_w;
            if left_of_tick >= min_left_x {
                left_of_tick
            } else {
                (max_right_x - text_w).max(min_left_x)
            }
        } else {
            raw_x
        };
        let raw_y = strip_y - 5.2 * scale_f;

        let mut pt = Point::from_xy(clamped_x, raw_y);
        strip_xf.map_point(&mut pt);
        let text_alpha = if is_light_surface { 222u8 } else { 218u8 };
        let hand_tilt = strip_tilt_deg - 1.6;

        draw_marking_hand_text(
            pixmap,
            font_hand_reg,
            font_mono,
            &marking.label,
            pt.x,
            pt.y,
            label_size,
            (rgb.0, rgb.1, rgb.2, text_alpha),
            label_track,
            hand_tilt,
            marking.seed.wrapping_add(909),
        );
        if scale_f >= 0.5 {
            draw_marking_hand_text(
                pixmap,
                font_hand_reg,
                font_mono,
                &marking.label,
                pt.x + 0.4 * scale_f,
                pt.y,
                label_size,
                (rgb.0, rgb.1, rgb.2, 58),
                label_track,
                hand_tilt,
                marking.seed.wrapping_add(909),
            );
        }
    }
}

/// Draws a horizontal organic 2-pass grease-pencil split line across a vertical 120 film strip
/// (`x: strip_x - 2.0mm .. strip_x + strip_w + 2.0mm`), a short upward hook on the left end (`↑`),
/// and a neatly fitted horizontal Option B handwritten label along the 3.8mm inter-frame gap
/// (or bottom outer gutter for Cut #1) so it never overlaps adjacent strips.
#[allow(clippy::too_many_arguments)]
fn draw_vertical_strip_split_marking(
    pixmap: &mut Pixmap,
    font_hand_reg: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    strip_x: f32,
    strip_y: f32,
    strip_w: f32,
    row_strip_h: f32,
    rebate_w: f32,
    split_y: f32,
    is_first_cut: bool,
    px_per_mm: f32,
    marking: &ComputedCutMarking,
    base_rgb: (u8, u8, u8),
    is_light_surface: bool,
    scale_f: f32,
    strip_xf: Transform,
    strip_tilt_deg: f32,
) {
    let rgb = marker_color_rgb_for_surface(&marking.color, is_light_surface);
    let x_left = strip_x - 2.0 * px_per_mm;
    let x_right = strip_x + strip_w + 2.0 * px_per_mm;
    let seed = marking.seed;

    let primary_alpha = if is_light_surface { 214u8 } else { 208u8 };
    let secondary_alpha = 74u8;
    let primary_w = (0.34 * px_per_mm).min(3.6 * scale_f).max(1.15);
    let secondary_w = (0.19 * px_per_mm).min(2.0 * scale_f).max(0.70);

    // 2-pass organic hand-drawn grease-pencil horizontal split line
    let segs = 18u32;
    for pass in 0..2u32 {
        let mut pb = PathBuilder::new();
        let y_bias = if pass == 0 { 0.0 } else { 0.45 * scale_f };
        let jitter_amp = if pass == 0 {
            (0.24 * px_per_mm).min(2.2 * scale_f)
        } else {
            (0.20 * px_per_mm).min(1.8 * scale_f)
        };
        for s in 0..=segs {
            let t = s as f32 / segs as f32;
            let px = x_left + (x_right - x_left) * t;
            let jy = if s == 0 && pass == 0 {
                0.0
            } else {
                (hash_f32(
                    seed.wrapping_add(pass.wrapping_mul(7919))
                        .wrapping_add(s.wrapping_mul(31))
                        .wrapping_add(17),
                ) - 0.5)
                    * jitter_amp
            };
            let py = split_y + y_bias + jy;
            if s == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 { primary_w } else { secondary_w };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Short upward hook on left end (`split_y -> split_y - 2.6mm`) indicating upward film travel
    let hook_len = 2.6 * px_per_mm;
    for pass in 0..2u32 {
        let mut pb = PathBuilder::new();
        let hook_segs = 4u32;
        let x_bias = if pass == 0 { 0.0 } else { 0.45 * scale_f };
        for s in 0..=hook_segs {
            let t = s as f32 / hook_segs as f32;
            let py = split_y - hook_len * t;
            let jx = if s == 0 && pass == 0 {
                0.0
            } else {
                (hash_f32(
                    seed.wrapping_add(pass.wrapping_mul(3571))
                        .wrapping_add(s.wrapping_mul(53))
                        .wrapping_add(41),
                ) - 0.5)
                    * (0.12 * px_per_mm).min(1.0 * scale_f)
            };
            let px = x_left + x_bias + jx;
            if s == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 {
                (0.30 * px_per_mm).min(3.2 * scale_f).max(1.05)
            } else {
                (0.16 * px_per_mm).min(1.7 * scale_f).max(0.65)
            };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Horizontal Option B handwritten label fitted neatly within [rebate_w + 1.4mm .. strip_w - rebate_w - 1.4mm]
    if !marking.label.is_empty() {
        let label_min_x = strip_x + rebate_w + 1.4 * px_per_mm;
        let label_max_x = strip_x + strip_w - rebate_w - 1.4 * px_per_mm;
        let pad_h = 0.8 * px_per_mm;
        let avail_w = (label_max_x - label_min_x - pad_h * 2.0).max(8.0 * px_per_mm);
        let base_size = (2.65 * px_per_mm).min(24.0 * scale_f).max(5.0);
        let base_track = (0.03 * px_per_mm).min(0.30 * scale_f);

        let raw_w =
            measure_marking_hand_width(font_hand_reg, font_mono, &marking.label, base_size, base_track);
        let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
            (avail_w / raw_w).clamp(0.55, 1.0)
        } else {
            1.0
        };
        let label_size = (base_size * fit_ratio).max(4.5);
        let label_track = base_track * fit_ratio;
        let fitted_w =
            measure_marking_hand_width(font_hand_reg, font_mono, &marking.label, label_size, label_track);

        let text_x = label_min_x + pad_h;
        let label_y = if is_first_cut {
            // Place below bottom edge of strip so Cut #1 photo gate stays completely untouched
            strip_y + row_strip_h + 2.2 * px_per_mm + label_size * 0.30
        } else {
            // Subtle film-base backing pill inside the 3.8mm gap so text reads crisply over the split line
            let pill_h = (label_size * 1.18).clamp(2.4 * px_per_mm, 3.4 * px_per_mm);
            let pill_w = (fitted_w + pad_h * 2.0).min((label_max_x - label_min_x).max(4.0));
            if let Some(pill_path) = rounded_rect_path(
                label_min_x,
                split_y - pill_h * 0.5,
                pill_w,
                pill_h,
                pill_h * 0.35,
            ) {
                let mut pill_paint = Paint::default();
                pill_paint.set_color(Color::from_rgba8(base_rgb.0, base_rgb.1, base_rgb.2, 224));
                pill_paint.anti_alias = true;
                pixmap.fill_path(&pill_path, &pill_paint, FillRule::Winding, strip_xf, None);
            }
            split_y + label_size * 0.30
        };

        let mut pt = Point::from_xy(text_x, label_y);
        strip_xf.map_point(&mut pt);
        let text_alpha = if is_light_surface { 222u8 } else { 218u8 };
        let hand_tilt = strip_tilt_deg - 1.6;

        draw_marking_hand_text(
            pixmap,
            font_hand_reg,
            font_mono,
            &marking.label,
            pt.x,
            pt.y,
            label_size,
            (rgb.0, rgb.1, rgb.2, text_alpha),
            label_track,
            hand_tilt,
            marking.seed.wrapping_add(501),
        );
        if scale_f >= 0.5 {
            draw_marking_hand_text(
                pixmap,
                font_hand_reg,
                font_mono,
                &marking.label,
                pt.x + 0.4 * scale_f,
                pt.y,
                label_size,
                (rgb.0, rgb.1, rgb.2, 58),
                label_track,
                hand_tilt,
                marking.seed.wrapping_add(501),
            );
        }
    }
}

/// Draws a horizontal organic single-cut exception tick arrow from the left outer gutter
/// (`strip_x - 2.8mm`) into the left 120 rebate (`strip_x + rebate_w - 0.45mm`) at `cy`,
/// paired with a `-90deg` rotated Option B handwritten label in the left gutter centered at `cy`.
#[allow(clippy::too_many_arguments)]
fn draw_vertical_strip_tick_marking(
    pixmap: &mut Pixmap,
    font_hand_reg: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    strip_x: f32,
    cy: f32,
    rebate_w: f32,
    frame_h: f32,
    px_per_mm: f32,
    marking: &ComputedCutMarking,
    is_light_surface: bool,
    scale_f: f32,
    strip_xf: Transform,
) {
    let rgb = marker_color_rgb_for_surface(&marking.color, is_light_surface);
    let x_start = strip_x - 2.8 * px_per_mm;
    let x_tip = strip_x + rebate_w - 0.45 * px_per_mm;
    let seed = marking.seed;

    let primary_alpha = if is_light_surface { 214u8 } else { 208u8 };
    let secondary_alpha = 74u8;
    let primary_w = (0.32 * px_per_mm).min(3.2 * scale_f).max(1.1);
    let secondary_w = (0.17 * px_per_mm).min(1.8 * scale_f).max(0.65);

    // 2-pass organic horizontal shaft pointing right into the left rebate
    let segs = 8u32;
    let mut tip_y = cy;
    for pass in 0..2u32 {
        let mut pb = PathBuilder::new();
        let y_bias = if pass == 0 { 0.0 } else { 0.45 * scale_f };
        for s in 0..=segs {
            let t = s as f32 / segs as f32;
            let px = x_start + (x_tip - x_start) * t;
            let jy = (hash_f32(
                seed.wrapping_add(pass.wrapping_mul(5381))
                    .wrapping_add(s.wrapping_mul(29))
                    .wrapping_add(11),
            ) - 0.5)
                * (0.18 * px_per_mm).min(1.5 * scale_f);
            let py = cy + y_bias + jy;
            if pass == 0 && s == segs {
                tip_y = py;
            }
            if s == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 { primary_w } else { secondary_w };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Hand-drawn rightward V arrowhead (`>`) inside the left rebate
    let wing_dx = (1.15 * px_per_mm).clamp(2.8 * scale_f, 10.5 * scale_f);
    let wing_dy = wing_dx * 0.78;
    for pass in 0..2u32 {
        let y_bias = if pass == 0 { 0.0 } else { 0.40 * scale_f };
        let w_scale = if pass == 0 { 1.0f32 } else { 0.92 };
        let p_seed = seed.wrapping_add(pass.wrapping_mul(71));
        let tx = x_tip;
        let ty = tip_y + y_bias;
        let ux = tx - wing_dx * w_scale
            + (hash_f32(p_seed.wrapping_add(409)) - 0.5) * wing_dx * 0.14;
        let uy = ty - wing_dy * w_scale
            + (hash_f32(p_seed.wrapping_add(419)) - 0.5) * wing_dy * 0.16;
        let bx = tx - wing_dx * w_scale
            + (hash_f32(p_seed.wrapping_add(431)) - 0.5) * wing_dx * 0.14;
        let by = ty + wing_dy * w_scale
            + (hash_f32(p_seed.wrapping_add(439)) - 0.5) * wing_dy * 0.16;

        let mut pb = PathBuilder::new();
        let c1x = (ux + tx) * 0.5 + wing_dx * 0.06;
        let c1y = (uy + ty) * 0.5 + wing_dy * 0.05;
        let c2x = (bx + tx) * 0.5 + wing_dx * 0.06;
        let c2y = (by + ty) * 0.5 - wing_dy * 0.05;
        pb.move_to(ux, uy);
        pb.quad_to(c1x, c1y, tx, ty);
        pb.quad_to(c2x, c2y, bx, by);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                rgb.0,
                rgb.1,
                rgb.2,
                if pass == 0 {
                    primary_alpha
                } else {
                    secondary_alpha
                },
            ));
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = if pass == 0 {
                (0.28 * px_per_mm).min(2.8 * scale_f).max(1.0)
            } else {
                (0.15 * px_per_mm).min(1.5 * scale_f).max(0.60)
            };
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, strip_xf, None);
        }
    }

    // Rotated -90deg handwritten label rendered to a tiny transparent Pixmap and 90° CCW transposed
    // into the left outer gutter centered vertically at `cy`
    if !marking.label.is_empty() {
        let base_size = (2.45 * px_per_mm).min(22.0 * scale_f).max(5.0);
        let base_track = (0.025 * px_per_mm).min(0.25 * scale_f);
        let max_len = (frame_h * 1.45).max(24.0 * px_per_mm);
        let raw_w = measure_marking_hand_width(
            font_hand_reg,
            font_mono,
            &marking.label,
            base_size,
            base_track,
        );
        let fit_ratio = if raw_w > max_len && raw_w > 0.0 {
            (max_len / raw_w).clamp(0.55, 1.0)
        } else {
            1.0
        };
        let label_size = (base_size * fit_ratio).max(4.5);
        let label_track = base_track * fit_ratio;
        let fitted_w = measure_marking_hand_width(
            font_hand_reg,
            font_mono,
            &marking.label,
            label_size,
            label_track,
        );

        let pad_x = (label_size * 0.45).ceil().max(4.0);
        let pad_y = (label_size * 0.55).ceil().max(4.0);
        let buf_w = (fitted_w + pad_x * 2.0).ceil().max(8.0) as u32;
        let buf_h = (label_size * 1.65 + pad_y).ceil().max(8.0) as u32;
        let baseline_y = (buf_h as f32) * 0.68;

        if let Some(mut label_h_pm) = Pixmap::new(buf_w, buf_h) {
            let text_alpha = if is_light_surface { 222u8 } else { 218u8 };
            draw_marking_hand_text(
                &mut label_h_pm,
                font_hand_reg,
                font_mono,
                &marking.label,
                pad_x,
                baseline_y,
                label_size,
                (rgb.0, rgb.1, rgb.2, text_alpha),
                label_track,
                -1.6,
                marking.seed.wrapping_add(909),
            );
            if scale_f >= 0.5 {
                draw_marking_hand_text(
                    &mut label_h_pm,
                    font_hand_reg,
                    font_mono,
                    &marking.label,
                    pad_x + 0.4 * scale_f,
                    baseline_y,
                    label_size,
                    (rgb.0, rgb.1, rgb.2, 58),
                    label_track,
                    -1.6,
                    marking.seed.wrapping_add(909),
                );
            }

            if let Some(label_v_pm) = transpose_pixmap_ccw90(&label_h_pm) {
                let u_mid = pad_x + fitted_w * 0.5;
                let y_mid = (buf_w as f32 - 1.0) - u_mid;
                let label_dst_x = strip_x - 3.6 * px_per_mm - baseline_y;
                let label_dst_y = cy - y_mid;
                let (tx, ty, quality) = if strip_xf.is_identity() {
                    (label_dst_x.round(), label_dst_y.round(), FilterQuality::Nearest)
                } else {
                    (label_dst_x, label_dst_y, FilterQuality::Bilinear)
                };
                let label_xf = Transform::from_translate(tx, ty).post_concat(strip_xf);
                let paint = PixmapPaint {
                    opacity: 1.0,
                    blend_mode: BlendMode::SourceOver,
                    quality,
                };
                pixmap.draw_pixmap(0, 0, label_v_pm.as_ref(), &paint, label_xf, None);
            }
        }
    }
}

/// Draws ISO 732 120 Medium Format slim top & bottom rebate markings onto a horizontal strip pixmap
/// (height = 61.5mm). Shared 1:1 between horizontal 120 strips and vertical 90° CCW 120 strips
/// (where it renders onto a transparent horizontal buffer that is losslessly transposed 90° CCW).
#[allow(clippy::too_many_arguments)]
fn draw_120_rebate_markings(
    target_pm: &mut Pixmap,
    row_cols: usize,
    row_start_idx: usize,
    row_frame_u: &[f32],
    frame_travel_px: f32,
    frame_travel_mm: f32,
    frame_gap: f32,
    mm_to_px: f32,
    frames: &[FrameItem],
    preset: &FilmStockPreset,
    effective_rebate_label: &str,
    rebate_font: &FontRef<'_>,
    rebate_text_size: f32,
    top_text_y: f32,
    bot_text_y: f32,
    label_size_mult: f32,
    label_tracking_px: f32,
    idx_tracking_px: f32,
    txt_rgb: (u8, u8, u8),
    glow_rgb: (u8, u8, u8),
    glow_strength: f32,
    text_alpha: u8,
    bold_rebate: bool,
    bold_indices: bool,
) {
    for col in 0..row_cols {
        let fx = row_frame_u[col];
        let frame_idx = row_start_idx + col;
        let frame_num_str = frames
            .get(frame_idx)
            .map(|f| f.frame_number.clone())
            .unwrap_or_else(|| format!("{}", frame_idx + 1));

        // Top slim rebate (y: 0.00..2.75mm): film name/code + right-aligned roll/batch # (41, 42, 43...)
        if frame_travel_mm < 34.0 {
            // Narrow 120 panoramic frames (e.g. P27 22×56mm / P27 CCW):
            // render top rebate in 2-cut spans (starting on even `col`) to match physical 120 pitch.
            if col % 2 == 0 {
                let pair_idx = frame_idx / 2;
                let batch_str = format!("{}", 41 + pair_idx);
                let batch_size = (rebate_text_size * 0.88).max(2.6);
                let batch_w =
                    measure_text_width(rebate_font, &batch_str, batch_size, idx_tracking_px);
                let batch_alpha = ((text_alpha as f32) * 0.82).round().clamp(1.0, 255.0) as u8;

                if col + 1 < row_cols {
                    let span_w = frame_travel_px * 2.0 + frame_gap;
                    let batch_x = fx + span_w - 2.2 * mm_to_px - batch_w;
                    draw_glow_rebate_text(
                        target_pm,
                        rebate_font,
                        &batch_str,
                        batch_x,
                        top_text_y,
                        batch_size,
                        txt_rgb,
                        glow_rgb,
                        glow_strength * 0.78,
                        batch_alpha,
                        idx_tracking_px,
                        false,
                    );

                    if !effective_rebate_label.is_empty() {
                        let base_label = effective_rebate_label.to_uppercase();
                        let label_x = fx + frame_travel_px * 0.14;
                        let avail_w = (batch_x - 2.4 * mm_to_px - label_x).max(4.0 * mm_to_px);
                        let label_size = rebate_text_size * label_size_mult;

                        let top_label = if pair_idx % 2 == 1 && !preset.secondary_code.is_empty() {
                            let sec_upper = preset.secondary_code.to_uppercase();
                            if !base_label.contains(&sec_upper) {
                                let combined = format!("{base_label}  {sec_upper}");
                                let combined_w = measure_text_width(
                                    rebate_font,
                                    &combined,
                                    label_size,
                                    label_tracking_px,
                                );
                                if combined_w <= avail_w {
                                    combined
                                } else {
                                    base_label
                                }
                            } else {
                                base_label
                            }
                        } else {
                            base_label
                        };

                        let raw_w = measure_text_width(
                            rebate_font,
                            &top_label,
                            label_size,
                            label_tracking_px,
                        );
                        let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
                            (avail_w / raw_w).clamp(0.70, 1.0)
                        } else {
                            1.0
                        };
                        draw_glow_rebate_text(
                            target_pm,
                            rebate_font,
                            &top_label,
                            label_x,
                            top_text_y,
                            label_size * fit_ratio,
                            txt_rgb,
                            glow_rgb,
                            glow_strength,
                            text_alpha,
                            label_tracking_px * fit_ratio,
                            bold_rebate,
                        );
                    }
                } else if row_cols == 1 {
                    // Single-cut narrow strip: draw film stock label fitted within 22mm frame span (omit batch #)
                    if !effective_rebate_label.is_empty() {
                        let top_label = effective_rebate_label.to_uppercase();
                        let label_x = fx + frame_travel_px * 0.10;
                        let avail_w = (frame_travel_px * 0.80).max(4.0 * mm_to_px);
                        let label_size = rebate_text_size * label_size_mult;
                        let raw_w = measure_text_width(
                            rebate_font,
                            &top_label,
                            label_size,
                            label_tracking_px,
                        );
                        let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
                            (avail_w / raw_w).clamp(0.55, 1.0)
                        } else {
                            1.0
                        };
                        draw_glow_rebate_text(
                            target_pm,
                            rebate_font,
                            &top_label,
                            label_x,
                            top_text_y,
                            label_size * fit_ratio,
                            txt_rgb,
                            glow_rgb,
                            glow_strength,
                            text_alpha,
                            label_tracking_px * fit_ratio,
                            bold_rebate,
                        );
                    }
                } else {
                    // Odd trailing single cut on multi-cut strip: right-aligned batch number only
                    let batch_x = fx + frame_travel_px - 2.2 * mm_to_px - batch_w;
                    draw_glow_rebate_text(
                        target_pm,
                        rebate_font,
                        &batch_str,
                        batch_x,
                        top_text_y,
                        batch_size,
                        txt_rgb,
                        glow_rgb,
                        glow_strength * 0.78,
                        batch_alpha,
                        idx_tracking_px,
                        false,
                    );
                }
            }
        } else {
            let batch_str = format!("{}", 41 + frame_idx);
            let batch_size = (rebate_text_size * 0.88).max(2.6);
            let batch_w = measure_text_width(rebate_font, &batch_str, batch_size, idx_tracking_px);
            let batch_x = fx + frame_travel_px - 2.2 * mm_to_px - batch_w;
            let batch_alpha = ((text_alpha as f32) * 0.82).round().clamp(1.0, 255.0) as u8;
            draw_glow_rebate_text(
                target_pm,
                rebate_font,
                &batch_str,
                batch_x,
                top_text_y,
                batch_size,
                txt_rgb,
                glow_rgb,
                glow_strength * 0.78,
                batch_alpha,
                idx_tracking_px,
                false,
            );

            if !effective_rebate_label.is_empty() {
                let base_label = effective_rebate_label.to_uppercase();
                let label_x = fx + frame_travel_px * 0.14;
                let avail_w = (batch_x - 2.4 * mm_to_px - label_x).max(4.0 * mm_to_px);
                let label_size = rebate_text_size * label_size_mult;

                let top_label = if frame_idx % 2 == 1 && !preset.secondary_code.is_empty() {
                    let sec_upper = preset.secondary_code.to_uppercase();
                    if !base_label.contains(&sec_upper) {
                        let combined = format!("{base_label}  {sec_upper}");
                        let combined_w = measure_text_width(
                            rebate_font,
                            &combined,
                            label_size,
                            label_tracking_px,
                        );
                        if combined_w <= avail_w {
                            combined
                        } else {
                            base_label
                        }
                    } else {
                        base_label
                    }
                } else {
                    base_label
                };

                let raw_w =
                    measure_text_width(rebate_font, &top_label, label_size, label_tracking_px);
                let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
                    (avail_w / raw_w).clamp(0.70, 1.0)
                } else {
                    1.0
                };
                draw_glow_rebate_text(
                    target_pm,
                    rebate_font,
                    &top_label,
                    label_x,
                    top_text_y,
                    label_size * fit_ratio,
                    txt_rgb,
                    glow_rgb,
                    glow_strength,
                    text_alpha,
                    label_tracking_px * fit_ratio,
                    bold_rebate,
                );
            }
        }

        // Bottom slim rebate (y: 58.75..61.50mm): centered sleek triangle + frame number (`▸ 1`, `▸ 2`, ...)
        let idx_size = rebate_text_size * if bold_indices { 1.06 } else { 1.0 };
        let num_w = measure_text_width(rebate_font, &frame_num_str, idx_size, idx_tracking_px);
        let tri_w = 0.92 * mm_to_px;
        let tri_h = 0.74 * mm_to_px;
        let tri_gap = 0.68 * mm_to_px;
        let total_w = tri_w + tri_gap + num_w;
        let start_x = fx + frame_travel_px * 0.5 - total_w * 0.5;
        draw_filled_triangle(
            target_pm,
            start_x,
            60.10 * mm_to_px,
            tri_w,
            tri_h,
            txt_rgb,
            text_alpha,
        );
        draw_glow_rebate_text(
            target_pm,
            rebate_font,
            &frame_num_str,
            start_x + tri_w + tri_gap,
            bot_text_y,
            idx_size,
            txt_rgb,
            glow_rgb,
            glow_strength,
            text_alpha,
            idx_tracking_px,
            bold_indices,
        );

        // Inter-frame boundary registration mark (`▸`) between adjacent frames
        if col + 1 < row_cols {
            let gap_cx = fx + frame_travel_px + frame_gap * 0.5;
            let b_w = 0.62 * mm_to_px;
            let b_h = 0.50 * mm_to_px;
            let b_alpha = ((text_alpha as f32) * 0.72).round().clamp(1.0, 255.0) as u8;
            draw_filled_triangle(
                target_pm,
                gap_cx - b_w * 0.5,
                60.10 * mm_to_px,
                b_w,
                b_h,
                txt_rgb,
                b_alpha,
            );
        }
    }
}

/// Resolves the fastest suitable image path for a frame:
/// - `CatalogThumb` (600x750): prefers the 1400px JPEG preview cache first for instant catalog saves
/// - Full exports (`Web2400`/`Print300`/`Archival600`): prefers full-resolution linked originals first
fn resolve_frame_source_for_resolution(
    frame: &FrameItem,
    project_path: Option<&Path>,
    resolution: &ExportResolution,
) -> Option<PathBuf> {
    if matches!(resolution, ExportResolution::CatalogThumb) {
        if let Some(prev) = frame.cached_preview_path.as_deref() {
            let p = PathBuf::from(prev);
            if p.is_file() {
                return Some(p);
            }
        }
        if let Some(cached_src) = frame.cached_source_path.as_deref() {
            let p = PathBuf::from(cached_src);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    resolve_best_export_path(frame, project_path)
}

/// Renders the entire WarmSheet contact sheet into an RGBA `Pixmap` at the requested resolution.
pub fn render_contact_sheet_pixmap(
    project: &WsheetProject,
    preset: &FilmStockPreset,
    resolution: &ExportResolution,
) -> Result<Pixmap, String> {
    render_contact_sheet_pixmap_with_progress(project, preset, resolution, |_| {})
}

/// Renders the entire WarmSheet contact sheet with parallel frame decoding (`rayon`) and progress callbacks.
pub fn render_contact_sheet_pixmap_with_progress<F>(
    project: &WsheetProject,
    preset: &FilmStockPreset,
    resolution: &ExportResolution,
    on_progress: F,
) -> Result<Pixmap, String>
where
    F: Fn(ExportProgressEvent) + Sync,
{
    let (width, height) = resolution.dimensions();
    let mut pixmap =
        Pixmap::new(width, height).ok_or_else(|| "Failed allocating export pixmap".to_string())?;

    let font_inter = FontRef::try_from_slice(FONT_INTER).map_err(|e| format!("Font error: {e}"))?;
    let font_mono = FontRef::try_from_slice(FONT_MONO).map_err(|e| format!("Font error: {e}"))?;
    let font_hand = FontRef::try_from_slice(FONT_HAND).map_err(|e| format!("Font error: {e}"))?;
    let font_hand_reg =
        FontRef::try_from_slice(FONT_HAND_REG).map_err(|e| format!("Font error: {e}"))?;

    let scale_f = width as f32 / 2400.0;
    let w_f = width as f32;
    let h_f = height as f32;

    let is_slide = matches!(preset.category, FilmCategory::ColorPositive);
    let use_contact_print =
        !is_slide && matches!(project.options.strip_render_mode, StripRenderMode::ContactPrint);

    // 1. Sheet Surface Background (5000K Lightbox for E-6 Slides vs Darkroom Contact Print vs Matte Paper)
    let (cutout_color, ink_primary, ink_muted, hairline_color) = if is_slide {
        fill_5000k_lightbox_surface(&mut pixmap);
        (
            Color::from_rgba8(244, 242, 236, 255),
            (28u8, 28u8, 32u8),
            (98u8, 96u8, 90u8),
            Color::from_rgba8(208, 204, 193, 255),
        )
    } else {
        match project.options.surface {
            SheetSurface::Darkroom => {
                // Deep darkroom photographic paper black (#09090B)
                let bg = Color::from_rgba8(9, 9, 11, 255);
                pixmap.fill(bg);
                (
                    bg,
                    (232u8, 232u8, 236u8),
                    (132u8, 134u8, 144u8),
                    Color::from_rgba8(34, 34, 40, 255),
                )
            }
            SheetSurface::MattePaper => {
                let bg = Color::from_rgba8(236, 232, 222, 255);
                pixmap.fill(bg);
                (
                    bg,
                    (28u8, 28u8, 32u8),
                    (108u8, 106u8, 102u8),
                    Color::from_rgba8(198, 194, 184, 255),
                )
            }
        }
    };

    if project.options.paper_texture {
        if !is_slide && matches!(project.options.surface, SheetSurface::Darkroom) {
            apply_darkroom_fiber_paper_texture(&mut pixmap, scale_f, 777);
        } else {
            apply_worn_lightbox_texture(&mut pixmap, scale_f, is_slide, 777);
        }
    }

    let margin_x = 120.0 * scale_f;
    let margin_top = 92.0 * scale_f;
    let margin_bottom = 86.0 * scale_f;
    let content_w = w_f - margin_x * 2.0;

    // 2. Header Archival Metadata Strip
    let header_h = if project.options.show_header_metadata {
        let title_y = margin_top + 38.0 * scale_f;
        draw_text_pixmap(
            &mut pixmap,
            &font_inter,
            &project.roll_title.to_uppercase(),
            margin_x,
            title_y,
            34.0 * scale_f,
            (ink_primary.0, ink_primary.1, ink_primary.2, 245),
            1.4 * scale_f,
            0.0,
            None,
        );

        let dates_str = project.dates_display();
        let dev_str = project.development_display();
        let mut line2_parts = Vec::new();
        if !dates_str.is_empty() {
            line2_parts.push(dates_str);
        }
        line2_parts.push(preset.name.to_uppercase());
        if !dev_str.is_empty() {
            line2_parts.push(dev_str);
        }
        line2_parts.push(format!(
            "{} CUTS ({} PICK / {} REJ)",
            project.cut_count, project.picked_count, project.rejected_count
        ));
        let right_meta = line2_parts.join("  ·  ");

        draw_text_pixmap(
            &mut pixmap,
            &font_mono,
            &right_meta,
            margin_x,
            title_y + 34.0 * scale_f,
            17.5 * scale_f,
            (ink_muted.0, ink_muted.1, ink_muted.2, 230),
            0.5 * scale_f,
            0.0,
            None,
        );

        let cam_lens_str = project.camera_lens_display();
        let sub_meta = format!(
            "CAM: {}   |   SCAN: {}   |   ENGINE: {}   |   LOOK: {}",
            cam_lens_str, project.scanner_model, project.negative_engine, project.lab_look
        );
        draw_text_pixmap(
            &mut pixmap,
            &font_mono,
            &sub_meta,
            margin_x,
            title_y + 62.0 * scale_f,
            14.5 * scale_f,
            (ink_muted.0, ink_muted.1, ink_muted.2, 195),
            0.3 * scale_f,
            0.0,
            None,
        );

        let line_y = title_y + 84.0 * scale_f;
        fill_rect(
            &mut pixmap,
            margin_x,
            line_y,
            content_w,
            (1.5 * scale_f).max(1.0),
            hairline_color,
            Transform::identity(),
        );
        140.0 * scale_f
    } else {
        0.0
    };

    // 3. Film Strips Layout Computation (AUTO flexible cut count & auto-expansion)
    let cut_markings = compute_cut_markings(project);
    let has_cut_markings = !cut_markings.is_empty();
    let markings_by_idx: HashMap<usize, &ComputedCutMarking> = cut_markings
        .iter()
        .map(|m| (m.frame_index, m))
        .collect();
    let is_light_surface = is_slide || matches!(project.options.surface, SheetSurface::MattePaper);

    let cols = project.layout.cols.max(1);
    let rows = project.layout.total_rows_for(project.frames.len());
    let is_vertical_strip = project.format.is_vertical_strip();

    let strips_top = margin_top
        + header_h
        + if has_cut_markings && !is_vertical_strip {
            52.0
        } else {
            18.0
        } * scale_f;
    let strips_avail_h = (h_f - strips_top - margin_bottom).max(400.0 * scale_f);
    let strip_gap = if has_cut_markings { 62.0 } else { 26.0 } * scale_f;
    let max_total_gap = strips_avail_h * 0.32;
    let effective_strip_gap = if rows > 1 {
        strip_gap.min(max_total_gap / (rows - 1) as f32)
    } else {
        0.0
    };
    let max_strip_h_by_height = ((strips_avail_h
        - effective_strip_gap * (rows.saturating_sub(1) as f32))
        / rows as f32)
        .max(16.0 * scale_f);

    let frame_aspect = project.format.frame_aspect_ratio();
    let is_120 = project.format.is_120();
    let is_xpan = project.format.is_xpan();
    let frame_w_mm_135 = if is_xpan {
        MM135_XPAN_FRAME_W
    } else {
        MM135_FRAME_W
    };
    let frame_gap_mm_135 = if is_xpan {
        MM135_XPAN_FRAME_GAP
    } else {
        MM135_FRAME_GAP
    };
    let pitch_mm_135 = if is_xpan {
        MM135_XPAN_PITCH
    } else {
        MM135_PITCH
    };
    let perfs_per_frame = if is_xpan { 14usize } else { 8usize };

    // Exact physical mm geometry for 135 (ISO 1007 / XPan), horizontal 120 (ISO 732 slim),
    // and vertical 90° CCW 120 strips (Format120P27Ccw: 61.5mm-wide strips standing side-by-side).
    let (
        strip_w,
        strip_h,
        rebate_h,
        frame_w,
        frame_h,
        frame_gap,
        side_pad,
        mm_to_px,
        v_strip_gap_px,
        v_frame_h_mm,
    ) = if is_vertical_strip {
        let strip_w_mm = MM120_STRIP_H;
        let frame_w_mm = MM120_FRAME_H;
        let frame_h_mm = MM120_FRAME_H / frame_aspect;
        let rebate_w_mm = MM120_REBATE_H;
        let strip_gap_mm = if has_cut_markings { 9.5 } else { 6.5 };
        let num_strips = rows.max(1) as f32;
        let total_w_mm = num_strips * strip_w_mm + (num_strips - 1.0).max(0.0) * strip_gap_mm;
        let max_h_mm = MM120_SIDE_PAD * 2.0
            + cols as f32 * frame_h_mm
            + (cols.saturating_sub(1) as f32) * MM120_FRAME_GAP;
        let px_per_mm = (content_w / total_w_mm).min(strips_avail_h / max_h_mm);
        (
            strip_w_mm * px_per_mm,
            max_h_mm * px_per_mm,
            rebate_w_mm * px_per_mm,
            frame_w_mm * px_per_mm,
            frame_h_mm * px_per_mm,
            MM120_FRAME_GAP * px_per_mm,
            MM120_SIDE_PAD * px_per_mm,
            px_per_mm,
            strip_gap_mm * px_per_mm,
            frame_h_mm,
        )
    } else if !is_120 {
        let strip_w_mm = cols as f32 * pitch_mm_135;
        let mm_scale = (content_w / strip_w_mm).min(max_strip_h_by_height / MM135_STRIP_H);
        (
            strip_w_mm * mm_scale,
            MM135_STRIP_H * mm_scale,
            MM135_REBATE_H * mm_scale,
            frame_w_mm_135 * mm_scale,
            MM135_FRAME_H * mm_scale,
            frame_gap_mm_135 * mm_scale,
            (frame_gap_mm_135 * 0.5) * mm_scale,
            mm_scale,
            0.0,
            0.0,
        )
    } else {
        let frame_w_mm = MM120_FRAME_H * frame_aspect;
        let strip_w_mm = MM120_SIDE_PAD * 2.0
            + cols as f32 * frame_w_mm
            + (cols.saturating_sub(1) as f32) * MM120_FRAME_GAP;
        let full_strip_w_mm = if cols == 1 {
            strip_w_mm.max(173.2)
        } else {
            strip_w_mm
        };
        let mm_scale = (content_w / full_strip_w_mm).min(max_strip_h_by_height / MM120_STRIP_H);
        (
            strip_w_mm * mm_scale,
            MM120_STRIP_H * mm_scale,
            MM120_REBATE_H * mm_scale,
            frame_w_mm * mm_scale,
            MM120_FRAME_H * mm_scale,
            MM120_FRAME_GAP * mm_scale,
            MM120_SIDE_PAD * mm_scale,
            mm_scale,
            0.0,
            0.0,
        )
    };

    let (strip_x_base, strips_y_start) = if is_vertical_strip {
        let num_strips = rows.max(1) as f32;
        let total_block_w = num_strips * strip_w + (num_strips - 1.0).max(0.0) * v_strip_gap_px;
        let block_x_start = margin_x + (content_w - total_block_w).max(0.0) * 0.5;
        let y_start = strips_top + (strips_avail_h - strip_h).max(0.0) * 0.5;
        (block_x_start, y_start)
    } else {
        let x_base = margin_x + (content_w - strip_w) * 0.5;
        let total_strips_h =
            rows as f32 * strip_h + (rows.saturating_sub(1) as f32) * effective_strip_gap;
        let y_start = strips_top + ((strips_avail_h - total_strips_h).max(0.0) * 0.35);
        (x_base, y_start)
    };

    let proj_path = project.project_path.as_deref().map(Path::new);
    let mut frame_rects: Vec<(String, f32, f32, f32, f32, Transform)> = Vec::new();

    // Pre-decode, crop, and resize all frames in parallel across CPU cores via Rayon
    let fw_u = frame_w.round().max(2.0) as u32;
    let fh_u = frame_h.round().max(2.0) as u32;
    let total_frames = project.frames.len();
    let decoded_counter = AtomicUsize::new(0);

    if total_frames > 0 {
        on_progress(ExportProgressEvent {
            stage: "frames".to_string(),
            completed: 0,
            total: total_frames,
            percent: 2,
            message: format!("RENDERING FRAMES 0/{total_frames}"),
        });
    }

    let prepared_frames: Vec<Option<Pixmap>> = project
        .frames
        .par_iter()
        .map(|frame| {
            let pm = resolve_frame_source_for_resolution(frame, proj_path, resolution)
                .and_then(|img_path| decode_image_to_rgb8(&img_path).ok())
                .and_then(|(rgb, _, _)| {
                    render_cropped_frame_pixmap(
                        &rgb,
                        fw_u,
                        fh_u,
                        frame.crop.zoom,
                        frame.crop.dx,
                        frame.crop.dy,
                    )
                });
            let done = decoded_counter.fetch_add(1, Ordering::Relaxed) + 1;
            let pct = ((done * 75) / total_frames.max(1)).clamp(2, 75) as u8;
            on_progress(ExportProgressEvent {
                stage: "frames".to_string(),
                completed: done,
                total: total_frames,
                percent: pct,
                message: format!("RENDERING FRAMES {done}/{total_frames}"),
            });
            pm
        })
        .collect();

    on_progress(ExportProgressEvent {
        stage: "compose".to_string(),
        completed: total_frames,
        total: total_frames,
        percent: 78,
        message: "COMPOSITING FILM STRIPS & MARKERS...".to_string(),
    });

    // Resolve strip base and edge marking palette according to Slide / ContactPrint / FilmBase rules
    let (base_r, base_g, base_b, base_alpha) = if is_slide {
        (8u8, 8u8, 10u8, 255u8)
    } else if use_contact_print {
        // Subtly distinct dark black (#111114) over #09090B darkroom paper
        (17u8, 17u8, 20u8, 255u8)
    } else {
        let (r, g, b) = parse_hex_rgb(&preset.base_color);
        (r, g, b, if preset.base_clear_pet { 224 } else { 255 })
    };

    let (txt_rgb, glow_rgb, glow_strength, text_alpha, barcode_alpha) = if is_slide {
        (
            parse_hex_rgb(&preset.text_color),
            parse_hex_rgb(&preset.glow_color),
            preset.glow_strength,
            232u8,
            195u8,
        )
    } else if use_contact_print {
        match preset.category {
            FilmCategory::ColorNegative => (
                (186u8, 176u8, 162u8), // low-contrast warm-white / very subtle amber
                (204u8, 186u8, 158u8),
                0.24f32,
                196u8,
                148u8,
            ),
            FilmCategory::BlackAndWhite => (
                (184u8, 188u8, 196u8), // low-contrast darkroom silver-white
                (212u8, 216u8, 224u8),
                0.20f32,
                192u8,
                145u8,
            ),
            FilmCategory::ColorPositive => (
                parse_hex_rgb(&preset.text_color),
                parse_hex_rgb(&preset.glow_color),
                preset.glow_strength,
                232u8,
                195u8,
            ),
        }
    } else {
        (
            parse_hex_rgb(&preset.text_color),
            parse_hex_rgb(&preset.glow_color),
            preset.glow_strength,
            232u8,
            190u8,
        )
    };

    let (rebate_font, bold_rebate, label_tracking_mm, label_size_mult) = match preset.font_style {
        RebateFontStyle::KodakGothic => (&font_inter, false, 0.06f32, 1.00f32),
        RebateFontStyle::FujiSlimSans => (&font_inter, false, 0.15f32, 0.95f32),
        RebateFontStyle::IlfordBoldSans => (&font_inter, true, 0.08f32, 1.03f32),
        RebateFontStyle::CinemaKeykode => (&font_mono, false, 0.04f32, 0.94f32),
        RebateFontStyle::CleanMono => (&font_mono, false, 0.06f32, 0.94f32),
    };
    let bold_indices = preset.bold_frame_indices || bold_rebate;
    let label_tracking_px = label_tracking_mm * mm_to_px;
    let idx_tracking_px = 0.04 * mm_to_px;

    let show_rebate_markings = !preset.blank_rebate || project.options.show_blank_rebate_numbers;
    let effective_rebate_label = if preset.blank_rebate {
        preset.fallback_label.as_deref().unwrap_or("")
    } else {
        preset.rebate_label.as_str()
    };

    // Resolve effective leader & tail burn bleed ratios
    let (leader_burn, tail_burn) = match project.options.burn_bleed_mode {
        BurnBleedMode::Off => (0.0f32, 0.0f32),
        BurnBleedMode::Auto => {
            let (leader_edge, tail_edge) = if is_vertical_strip {
                (BurnEdge::Bottom, BurnEdge::Top)
            } else {
                (BurnEdge::Left, BurnEdge::Right)
            };
            let lb = prepared_frames
                .first()
                .and_then(|o| o.as_ref())
                .map(|pm| detect_edge_burn_for_export_pixmap_edge(pm, leader_edge))
                .unwrap_or(0.0);
            let tb = prepared_frames
                .last()
                .and_then(|o| o.as_ref())
                .map(|pm| detect_edge_burn_for_export_pixmap_edge(pm, tail_edge))
                .unwrap_or(0.0);
            (lb, tb)
        }
        BurnBleedMode::Manual => (
            project
                .options
                .leader_burn_width
                .unwrap_or(0.0)
                .clamp(0.0, 0.85),
            project
                .options
                .tail_burn_width
                .unwrap_or(0.0)
                .clamp(0.0, 0.85),
        ),
    };
    let burn_feather = project.options.burn_feather.clamp(0.02, 0.35);
    let burn_halation = project.options.burn_halation.clamp(0.0, 1.0);
    let is_matte_paper = !is_slide && matches!(project.options.surface, SheetSurface::MattePaper);

    if is_vertical_strip {
        let rebate_w = rebate_h;
        let full_strip_h = strip_h;
        let strip_w_u = strip_w.ceil().max(4.0) as u32;

        for strip_idx in 0..rows {
            let (row_start_idx, row_cols) =
                project.layout.row_range_for(strip_idx, project.frames.len());
            let align_top = project
                .layout
                .row_align_right_for(strip_idx, project.frames.len());
            let is_truncated = row_cols < cols;
            let row_strip_h = side_pad * 2.0
                + row_cols as f32 * frame_h
                + (row_cols.saturating_sub(1) as f32) * frame_gap;
            let strip_x = strip_x_base + strip_idx as f32 * (strip_w + v_strip_gap_px);
            let strip_y = if align_top {
                strips_y_start
            } else {
                strips_y_start + (full_strip_h - row_strip_h)
            };

            let strip_tilt_deg = if project.options.analog_feel {
                let h = hash_f32(1009 + strip_idx as u32 * 37);
                let mag = 0.10 + h * 0.18;
                if strip_idx % 2 == 0 {
                    mag
                } else {
                    -mag
                }
            } else {
                0.0
            };

            let strip_cx = strip_x + strip_w * 0.5;
            let strip_cy = strip_y + row_strip_h * 0.5;
            let is_tilted = strip_tilt_deg.abs() > 0.001;
            let strip_xf = if is_tilted {
                Transform::from_translate(-strip_cx, -strip_cy)
                    .post_rotate(strip_tilt_deg)
                    .post_translate(strip_cx, strip_cy)
            } else {
                Transform::identity()
            };

            let row_strip_h_u = row_strip_h.ceil().max(4.0) as u32;
            let mut strip_pm = Pixmap::new(strip_w_u, row_strip_h_u)
                .ok_or_else(|| "Failed allocating vertical strip pixmap".to_string())?;

            // Layer 1: Film base + deterministic analog grain + left/right glass-contact edge highlights
            strip_pm.fill(Color::from_rgba8(base_r, base_g, base_b, base_alpha));
            apply_subtle_grain(
                &mut strip_pm,
                0,
                0,
                strip_w_u as i32,
                row_strip_h_u as i32,
                if is_slide {
                    4.5
                } else if use_contact_print {
                    6.5
                } else if preset.base_clear_pet {
                    5.5
                } else {
                    8.0
                },
                4200 + strip_idx as u32 * 131,
            );

            let left_edge_alpha_base: u8 = if is_slide {
                16
            } else if use_contact_print {
                26
            } else {
                20
            };
            let right_edge_alpha_base: u8 = if is_slide {
                12
            } else if use_contact_print {
                16
            } else {
                14
            };
            if is_tilted {
                let hl_w = (1.5 * scale_f).max(1.35);
                let left_edge_alpha = ((left_edge_alpha_base as f32) * 0.80)
                    .round()
                    .clamp(1.0, 255.0) as u8;
                let right_edge_alpha = ((right_edge_alpha_base as f32) * 0.80)
                    .round()
                    .clamp(1.0, 255.0) as u8;
                fill_rect_aa(
                    &mut strip_pm,
                    0.0,
                    0.0,
                    hl_w,
                    row_strip_h,
                    Color::from_rgba8(255, 255, 255, left_edge_alpha),
                    Transform::identity(),
                );
                fill_rect_aa(
                    &mut strip_pm,
                    (strip_w - hl_w).max(0.0),
                    0.0,
                    hl_w,
                    row_strip_h,
                    Color::from_rgba8(255, 255, 255, right_edge_alpha),
                    Transform::identity(),
                );
            } else {
                let hl_w = (1.1 * scale_f).max(1.0);
                fill_rect(
                    &mut strip_pm,
                    0.0,
                    0.0,
                    hl_w,
                    row_strip_h,
                    Color::from_rgba8(255, 255, 255, left_edge_alpha_base),
                    Transform::identity(),
                );
                fill_rect(
                    &mut strip_pm,
                    (strip_w - hl_w).max(0.0),
                    0.0,
                    hl_w,
                    row_strip_h,
                    Color::from_rgba8(255, 255, 255, right_edge_alpha_base),
                    Transform::identity(),
                );
            }

            // Truncated cut-edge highlight: bottom edge if top-aligned (End mode), else top edge (Start mode)
            if is_truncated {
                let cut_alpha_base: u8 = if is_slide { 56 } else { 42 };
                let (cut_h, cut_alpha) = if is_tilted {
                    (
                        (1.5 * scale_f).max(1.35),
                        ((cut_alpha_base as f32) * 0.80).round().clamp(1.0, 255.0) as u8,
                    )
                } else {
                    ((1.2 * scale_f).max(1.0), cut_alpha_base)
                };
                let cut_y = if align_top {
                    (row_strip_h - cut_h).max(0.0)
                } else {
                    0.0
                };
                fill_rect_aa(
                    &mut strip_pm,
                    0.0,
                    cut_y,
                    strip_w,
                    cut_h,
                    Color::from_rgba8(255, 255, 255, cut_alpha),
                    Transform::identity(),
                );
            }

            // Precompute film-travel positions (bottom-to-top) for upright 56×22 frames
            let mut cursor_u = side_pad;
            let mut row_frame_u: Vec<f32> = Vec::with_capacity(row_cols);
            let mut row_frame_fy: Vec<f32> = Vec::with_capacity(row_cols);
            for col in 0..row_cols {
                let micro_gap = if project.options.analog_feel && col > 0 {
                    (hash_f32(8800 + strip_idx as u32 * 41 + col as u32 * 13) - 0.5) * 2.4 * scale_f
                } else {
                    0.0
                };
                let u = cursor_u + micro_gap;
                row_frame_u.push(u);
                row_frame_fy.push(row_strip_h - u - frame_h);
                cursor_u += frame_h + frame_gap;
            }

            // Layer 2: Lossless 90° CCW 120 Rebates (left rebate = film stock + batch #, right rebate = ▴ N)
            if show_rebate_markings {
                if let Some(mut rebate_h_pm) = Pixmap::new(row_strip_h_u, strip_w_u) {
                    let rebate_text_size = (1.35 * 1.32 * mm_to_px).max(3.0);
                    let top_text_y = 1.96 * mm_to_px;
                    let bot_text_y = 60.66 * mm_to_px;
                    draw_120_rebate_markings(
                        &mut rebate_h_pm,
                        row_cols,
                        row_start_idx,
                        &row_frame_u,
                        frame_h,
                        v_frame_h_mm,
                        frame_gap,
                        mm_to_px,
                        &project.frames,
                        preset,
                        effective_rebate_label,
                        rebate_font,
                        rebate_text_size,
                        top_text_y,
                        bot_text_y,
                        label_size_mult,
                        label_tracking_px,
                        idx_tracking_px,
                        txt_rgb,
                        glow_rgb,
                        glow_strength,
                        text_alpha,
                        bold_rebate,
                        bold_indices,
                    );
                    composite_pixmap_ccw90(&mut strip_pm, &rebate_h_pm);
                }
            }

            // Layer 3: Vertical Optical Contact Print Leader (bottom upward) / Tail (top downward) Burn Bleed
            let leader_base_y =
                if total_frames > 0 && row_start_idx == 0 && row_cols > 0 && leader_burn > 0.0 {
                    Some(row_frame_fy[0] + frame_h - leader_burn * frame_h)
                } else {
                    None
                };
            let tail_base_y = if total_frames > 0 && tail_burn > 0.0 {
                let last_idx = total_frames - 1;
                if last_idx >= row_start_idx && last_idx < row_start_idx + row_cols {
                    let last_col = last_idx - row_start_idx;
                    let fy_last = row_frame_fy[last_col];
                    let base_y = fy_last + tail_burn * frame_h;
                    let min_y = if last_col + 1 == row_cols {
                        0.0
                    } else {
                        (fy_last - frame_gap * 0.5).max(0.0)
                    };
                    Some((base_y, min_y))
                } else {
                    None
                }
            } else {
                None
            };
            let v_burn_params = VerticalStripBurnParams {
                leader_base_y,
                tail_base_y,
                fw: (burn_feather * frame_h).max(1.4 * mm_to_px),
                mm_to_px,
                strip_w,
                rebate_w,
                frame_w,
                halation: burn_halation,
                is_matte_paper,
            };
            if v_burn_params.is_active() {
                apply_optical_burn_bleed_vertical(&mut strip_pm, &v_burn_params);
            }

            // Layer 5: Upright 56×22 Photo Gates (bottom-to-top, composited after burn bleed)
            let gate_radius = (2.0 * scale_f).max(1.5);
            let mut gate_mask = Mask::new(strip_w_u, row_strip_h_u);
            let mut gate_mask_dirty = false;
            for col in 0..row_cols {
                let fx = rebate_w;
                let fy = row_frame_fy[col];
                let frame_idx = row_start_idx + col;
                let frame_opt: Option<&FrameItem> = project.frames.get(frame_idx);

                if let Some(gate_path) = rounded_rect_path(fx, fy, frame_w, frame_h, gate_radius) {
                    let mut gate_bg = Paint::default();
                    gate_bg.set_color(Color::from_rgba8(6, 6, 8, 255));
                    gate_bg.anti_alias = true;
                    strip_pm.fill_path(
                        &gate_path,
                        &gate_bg,
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );

                    if let Some(frame) = frame_opt {
                        if let Some(frame_pm) =
                            prepared_frames.get(frame_idx).and_then(|o| o.as_ref())
                        {
                            if let Some(mask) = gate_mask.as_mut() {
                                if gate_mask_dirty {
                                    mask.data_mut().fill(0);
                                }
                                mask.fill_path(
                                    &gate_path,
                                    FillRule::Winding,
                                    true,
                                    Transform::identity(),
                                );
                                gate_mask_dirty = true;
                                strip_pm.draw_pixmap(
                                    fx.round() as i32,
                                    fy.round() as i32,
                                    frame_pm.as_ref(),
                                    &PixmapPaint::default(),
                                    Transform::identity(),
                                    Some(&*mask),
                                );
                            }
                        }

                        frame_rects.push((
                            frame.id.clone(),
                            strip_x + fx,
                            strip_y + fy,
                            frame_w,
                            frame_h,
                            strip_xf,
                        ));
                    }
                }
            }

            // Composite vertical strip onto sheet pixmap (Analytical AA + Bicubic shader when tilted)
            let draw_xf = Transform::from_translate(strip_x, strip_y).post_concat(strip_xf);
            if is_tilted {
                if let Some(strip_rect) =
                    tiny_skia::Rect::from_xywh(0.0, 0.0, strip_w, row_strip_h)
                {
                    let strip_path = PathBuilder::from_rect(strip_rect);
                    let strip_paint = Paint {
                        shader: Pattern::new(
                            strip_pm.as_ref(),
                            SpreadMode::Pad,
                            FilterQuality::Bicubic,
                            1.0,
                            Transform::identity(),
                        ),
                        blend_mode: BlendMode::SourceOver,
                        anti_alias: true,
                        ..Paint::default()
                    };
                    pixmap.fill_path(&strip_path, &strip_paint, FillRule::Winding, draw_xf, None);
                }
            } else {
                let paint = PixmapPaint {
                    opacity: 1.0,
                    blend_mode: BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                };
                pixmap.draw_pixmap(0, 0, strip_pm.as_ref(), &paint, draw_xf, None);
            }

            // Upright grease-pencil cut markers (`○` / `✕`) matching strip tilt
            for col in 0..row_cols {
                let frame_idx = row_start_idx + col;
                if let Some(frame) = project.frames.get(frame_idx) {
                    if !matches!(frame.marker.kind, MarkerKind::None) {
                        if let Some((_, sfx, sfy, fw, fh, _)) =
                            frame_rects.iter().find(|r| r.0 == frame.id)
                        {
                            draw_grease_pencil_marker(
                                &mut pixmap,
                                *sfx,
                                *sfy,
                                *fw,
                                *fh,
                                &frame.marker.kind,
                                &frame.marker.color,
                                frame.marker.seed,
                                strip_xf,
                            );
                        }
                    }
                }
            }

            // Vertical strip cut markings (horizontal splits & horizontal left-gutter ticks)
            if has_cut_markings {
                for col in 0..row_cols {
                    let frame_idx = row_start_idx + col;
                    if let Some(&marking) = markings_by_idx.get(&frame_idx) {
                        let fy = row_frame_fy[col];
                        match marking.kind {
                            CutMarkingKind::Split => {
                                let split_y = if col == 0 {
                                    strip_y + row_strip_h - side_pad * 0.45
                                } else {
                                    let prev_top = row_frame_fy[col - 1];
                                    strip_y + (fy + frame_h + prev_top) * 0.5
                                };
                                draw_vertical_strip_split_marking(
                                    &mut pixmap,
                                    &font_hand_reg,
                                    &font_mono,
                                    strip_x,
                                    strip_y,
                                    strip_w,
                                    row_strip_h,
                                    rebate_w,
                                    split_y,
                                    col == 0,
                                    mm_to_px,
                                    marking,
                                    (base_r, base_g, base_b),
                                    is_light_surface,
                                    scale_f,
                                    strip_xf,
                                    strip_tilt_deg,
                                );
                            }
                            CutMarkingKind::Tick => {
                                let cy = strip_y + fy + frame_h * 0.5;
                                draw_vertical_strip_tick_marking(
                                    &mut pixmap,
                                    &font_hand_reg,
                                    &font_mono,
                                    strip_x,
                                    cy,
                                    rebate_w,
                                    frame_h,
                                    mm_to_px,
                                    marking,
                                    is_light_surface,
                                    scale_f,
                                    strip_xf,
                                );
                            }
                        }
                    }
                }
            }
        }
    } else {
        for row in 0..rows {
        let (row_start_idx, row_cols) = project.layout.row_range_for(row, project.frames.len());
        let align_right = project.layout.row_align_right_for(row, project.frames.len());
        let is_truncated = row_cols < cols;
        let row_strip_w = if !is_120 {
            (row_cols as f32 * pitch_mm_135) * mm_to_px
        } else {
            side_pad * 2.0
                + row_cols as f32 * frame_w
                + (row_cols.saturating_sub(1) as f32) * frame_gap
        };
        let row_strip_x = if is_120 && cols == 1 && row_strip_w < content_w {
            margin_x + (content_w - row_strip_w) * 0.5
        } else if align_right {
            strip_x_base + (strip_w - row_strip_w)
        } else {
            strip_x_base
        };

        let strip_y = strips_y_start + row as f32 * (strip_h + effective_strip_gap);
        let strip_tilt_deg = if project.options.analog_feel {
            let h = hash_f32(1009 + row as u32 * 37);
            let mag = 0.10 + h * 0.18;
            if row % 2 == 0 { mag } else { -mag }
        } else {
            0.0
        };

        let strip_cx = row_strip_x + row_strip_w * 0.5;
        let strip_cy = strip_y + strip_h * 0.5;
        let strip_xf = if strip_tilt_deg.abs() > 0.001 {
            Transform::from_translate(-strip_cx, -strip_cy)
                .post_rotate(strip_tilt_deg)
                .post_translate(strip_cx, strip_cy)
        } else {
            Transform::identity()
        };

        // Strip-local pixmap sized strictly to `row_strip_w` so truncated strips expose sheet background
        let sw_u = row_strip_w.ceil().max(4.0) as u32;
        let sh_u = strip_h.ceil().max(4.0) as u32;
        let mut strip_pm =
            Pixmap::new(sw_u, sh_u).ok_or_else(|| "Failed allocating strip pixmap".to_string())?;

        // Layer 1: Film base + procedural grain + physical edge highlights
        strip_pm.fill(Color::from_rgba8(base_r, base_g, base_b, base_alpha));

        // Subtle film base grain on strip rebate
        apply_subtle_grain(
            &mut strip_pm,
            0,
            0,
            sw_u as i32,
            sh_u as i32,
            if is_slide {
                4.5
            } else if use_contact_print {
                6.5
            } else if preset.base_clear_pet {
                5.5
            } else {
                8.0
            },
            4200 + row as u32 * 131,
        );

        // Subtle 0.5-1px glass-contact physical edge highlight so #111114 strip reads cleanly on #09090B paper
        let is_tilted = strip_tilt_deg.abs() > 0.001;
        let top_edge_alpha_base: u8 = if is_slide { 16 } else if use_contact_print { 26 } else { 20 };
        let bot_edge_alpha_base: u8 = if is_slide { 12 } else if use_contact_print { 16 } else { 14 };
        if is_tilted {
            // Slightly wider & softer AA highlight when rotated so shallow tilt does not cause 1px Nyquist dot-flicker
            let edge_h = (1.5 * scale_f).max(1.35);
            let top_edge_alpha = ((top_edge_alpha_base as f32) * 0.80).round().clamp(1.0, 255.0) as u8;
            let bot_edge_alpha = ((bot_edge_alpha_base as f32) * 0.80).round().clamp(1.0, 255.0) as u8;
            fill_rect_aa(
                &mut strip_pm,
                0.0,
                0.0,
                row_strip_w,
                edge_h,
                Color::from_rgba8(255, 255, 255, top_edge_alpha),
                Transform::identity(),
            );
            fill_rect_aa(
                &mut strip_pm,
                0.0,
                (strip_h - edge_h).max(0.0),
                row_strip_w,
                edge_h,
                Color::from_rgba8(255, 255, 255, bot_edge_alpha),
                Transform::identity(),
            );
        } else {
            let edge_h = (1.1 * scale_f).max(1.0);
            fill_rect(
                &mut strip_pm,
                0.0,
                0.0,
                row_strip_w,
                edge_h,
                Color::from_rgba8(255, 255, 255, top_edge_alpha_base),
                Transform::identity(),
            );
            fill_rect(
                &mut strip_pm,
                0.0,
                strip_h - edge_h,
                row_strip_w,
                edge_h,
                Color::from_rgba8(255, 255, 255, bot_edge_alpha_base),
                Transform::identity(),
            );
        }

        // Subtle vertical cut-edge highlight on truncated film strip (left edge if right-aligned, else right edge)
        if is_truncated {
            let cut_alpha_base: u8 = if is_slide { 56 } else { 42 };
            let (cut_w, cut_alpha) = if is_tilted {
                (
                    (1.5 * scale_f).max(1.35),
                    ((cut_alpha_base as f32) * 0.80).round().clamp(1.0, 255.0) as u8,
                )
            } else {
                ((1.2 * scale_f).max(1.0), cut_alpha_base)
            };
            let cut_x = if align_right { 0.0 } else { (row_strip_w - cut_w).max(0.0) };
            fill_rect_aa(
                &mut strip_pm,
                cut_x,
                0.0,
                cut_w,
                strip_h,
                Color::from_rgba8(255, 255, 255, cut_alpha),
                Transform::identity(),
            );
        }

        // Precompute strip-local X position for each frame gate in this row
        let mut cursor_fx = side_pad;
        let mut row_frame_fx: Vec<f32> = Vec::with_capacity(row_cols);
        for col in 0..row_cols {
            let micro_gap = if project.options.analog_feel && col > 0 {
                (hash_f32(8800 + row as u32 * 41 + col as u32 * 13) - 0.5) * 2.4 * scale_f
            } else {
                0.0
            };
            row_frame_fx.push(cursor_fx + micro_gap);
            cursor_fx += frame_w + frame_gap;
        }

        // Typography sizing proportional to physical rebate band (unified mm_to_px for 135 & 120)
        let rebate_text_size = if !is_120 {
            (1.75 * mm_to_px).max(3.0)
        } else {
            (1.35 * 1.32 * mm_to_px).max(3.0)
        };
        let top_text_y = if !is_120 {
            1.62 * mm_to_px
        } else {
            1.96 * mm_to_px
        };
        let bot_text_y = if !is_120 {
            34.62 * mm_to_px
        } else {
            60.66 * mm_to_px
        };

        // ------------------------------------------------------------------
        // Layer 2: REBATE TRACKS (drawn before Burn Bleed so burned zones wash out edge markings)
        // ------------------------------------------------------------------
        if show_rebate_markings {
            if is_120 {
                draw_120_rebate_markings(
                    &mut strip_pm,
                    row_cols,
                    row_start_idx,
                    &row_frame_fx,
                    frame_w,
                    MM120_FRAME_H * frame_aspect,
                    frame_gap,
                    mm_to_px,
                    &project.frames,
                    preset,
                    effective_rebate_label,
                    rebate_font,
                    rebate_text_size,
                    top_text_y,
                    bot_text_y,
                    label_size_mult,
                    label_tracking_px,
                    idx_tracking_px,
                    txt_rgb,
                    glow_rgb,
                    glow_strength,
                    text_alpha,
                    bold_rebate,
                    bold_indices,
                );
            } else {
                for col in 0..row_cols {
                    let fx = row_frame_fx[col];
                    let frame_idx = row_start_idx + col;
                    let frame_opt: Option<&FrameItem> = project.frames.get(frame_idx);
                    let frame_num_str = frame_opt
                        .map(|f| f.frame_number.clone())
                        .unwrap_or_else(|| format!("{}", frame_idx + 1));

                    // ==============================================================
                    // 35mm (ISO 1007) TOP OUTER MARGIN (y: 0.00..2.00mm, ABOVE perfs)
                    // Clean frame number + film label / secondary code ONLY (NO color patches!)
                    // ==============================================================
                    let base_idx_size =
                        rebate_text_size * if bold_indices { 1.04 } else { label_size_mult };
                    let num_raw_w = measure_text_width(
                        rebate_font,
                        &frame_num_str,
                        base_idx_size,
                        idx_tracking_px,
                    );
                    let num_slot_max = 3.8 * mm_to_px;
                    let num_fit = if num_raw_w > num_slot_max && num_raw_w > 0.0 {
                        (num_slot_max / num_raw_w).clamp(0.65, 1.0)
                    } else {
                        1.0
                    };
                    let idx_size = (base_idx_size * num_fit).max(2.6);
                    let idx_track = idx_tracking_px * num_fit;

                    let top_num_x = fx + 0.6 * mm_to_px;
                    draw_glow_rebate_text(
                        &mut strip_pm,
                        rebate_font,
                        &frame_num_str,
                        top_num_x,
                        top_text_y,
                        idx_size,
                        txt_rgb,
                        glow_rgb,
                        glow_strength,
                        text_alpha,
                        idx_track,
                        bold_indices,
                    );

                    let base_label_size = rebate_text_size * label_size_mult;
                    if is_xpan {
                        // XPan (65mm wide frame): left half primary film stock label at fx + 6.0mm,
                        // right half ▸ + secondary code at fx + 37.5mm (+ optional cinema zero-frame dot)
                        if !effective_rebate_label.is_empty() {
                            let label_upper = effective_rebate_label.to_uppercase();
                            let top_label_x = fx + 6.0 * mm_to_px;
                            let primary_limit = if !preset.secondary_code.is_empty() {
                                fx + 35.5 * mm_to_px
                            } else {
                                fx + 64.4 * mm_to_px
                            };
                            let avail_w = (primary_limit - top_label_x).max(4.0 * mm_to_px);
                            let raw_w = measure_text_width(
                                rebate_font,
                                &label_upper,
                                base_label_size,
                                label_tracking_px,
                            );
                            let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
                                (avail_w / raw_w).clamp(0.70, 1.0)
                            } else {
                                1.0
                            };
                            draw_glow_rebate_text(
                                &mut strip_pm,
                                rebate_font,
                                &label_upper,
                                top_label_x,
                                top_text_y,
                                base_label_size * fit_ratio,
                                txt_rgb,
                                glow_rgb,
                                glow_strength,
                                text_alpha,
                                label_tracking_px * fit_ratio,
                                bold_rebate,
                            );
                        }

                        if !preset.secondary_code.is_empty() {
                            let sec_upper = preset.secondary_code.to_uppercase();
                            let tri_x = fx + 37.5 * mm_to_px;
                            draw_filled_triangle(
                                &mut strip_pm,
                                tri_x,
                                1.00 * mm_to_px,
                                0.72 * mm_to_px,
                                0.72 * mm_to_px,
                                txt_rgb,
                                text_alpha.saturating_sub(18),
                            );
                            let sec_x = fx + 38.9 * mm_to_px;
                            let sec_limit = if preset.has_zero_frame_dots {
                                fx + 60.2 * mm_to_px
                            } else {
                                fx + 64.4 * mm_to_px
                            };
                            let sec_avail = (sec_limit - sec_x).max(4.0 * mm_to_px);
                            let sec_base = base_label_size * 0.94;
                            let sec_track = label_tracking_px * 0.9;
                            let sec_raw_w =
                                measure_text_width(rebate_font, &sec_upper, sec_base, sec_track);
                            let sec_fit = if sec_raw_w > sec_avail && sec_raw_w > 0.0 {
                                (sec_avail / sec_raw_w).clamp(0.70, 1.0)
                            } else {
                                1.0
                            };
                            draw_glow_rebate_text(
                                &mut strip_pm,
                                rebate_font,
                                &sec_upper,
                                sec_x,
                                top_text_y,
                                sec_base * sec_fit,
                                txt_rgb,
                                glow_rgb,
                                glow_strength * 0.85,
                                text_alpha.saturating_sub(14),
                                sec_track * sec_fit,
                                false,
                            );
                        }

                        if preset.has_zero_frame_dots {
                            let dot_r = (0.28 * mm_to_px).max(0.85);
                            let dot_cx = fx + 61.6 * mm_to_px;
                            let dot_cy = 1.00 * mm_to_px;
                            if let Some(dot) = rounded_rect_path(
                                dot_cx - dot_r,
                                dot_cy - dot_r,
                                dot_r * 2.0,
                                dot_r * 2.0,
                                dot_r,
                            ) {
                                let mut dp = Paint::default();
                                dp.set_color(Color::from_rgba8(
                                    txt_rgb.0,
                                    txt_rgb.1,
                                    txt_rgb.2,
                                    text_alpha,
                                ));
                                dp.anti_alias = true;
                                strip_pm.fill_path(
                                    &dot,
                                    &dp,
                                    FillRule::Winding,
                                    Transform::identity(),
                                    None,
                                );
                            }
                        }
                    } else {
                        let top_label_x = fx + 5.8 * mm_to_px;
                        let top_max_right = fx + 35.4 * mm_to_px;
                        let is_primary_top = row_cols == 1 || col % 2 == 0;

                        if is_primary_top && !effective_rebate_label.is_empty() {
                            let label_upper = effective_rebate_label.to_uppercase();
                            let avail_w = (top_max_right - top_label_x).max(4.0 * mm_to_px);
                            let raw_w = measure_text_width(
                                rebate_font,
                                &label_upper,
                                base_label_size,
                                label_tracking_px,
                            );
                            let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
                                (avail_w / raw_w).clamp(0.70, 1.0)
                            } else {
                                1.0
                            };
                            draw_glow_rebate_text(
                                &mut strip_pm,
                                rebate_font,
                                &label_upper,
                                top_label_x,
                                top_text_y,
                                base_label_size * fit_ratio,
                                txt_rgb,
                                glow_rgb,
                                glow_strength,
                                text_alpha,
                                label_tracking_px * fit_ratio,
                                bold_rebate,
                            );
                        } else if !is_primary_top && !preset.secondary_code.is_empty() {
                            let sec_upper = preset.secondary_code.to_uppercase();
                            let tri_x = fx + 6.4 * mm_to_px;
                            draw_filled_triangle(
                                &mut strip_pm,
                                tri_x,
                                1.00 * mm_to_px,
                                0.72 * mm_to_px,
                                0.72 * mm_to_px,
                                txt_rgb,
                                text_alpha.saturating_sub(18),
                            );
                            let sec_x = fx + 7.8 * mm_to_px;
                            let sec_limit = if preset.has_zero_frame_dots {
                                fx + 26.8 * mm_to_px
                            } else {
                                top_max_right
                            };
                            let sec_avail = (sec_limit - sec_x).max(4.0 * mm_to_px);
                            let sec_base = base_label_size * 0.94;
                            let sec_track = label_tracking_px * 0.9;
                            let sec_raw_w =
                                measure_text_width(rebate_font, &sec_upper, sec_base, sec_track);
                            let sec_fit = if sec_raw_w > sec_avail && sec_raw_w > 0.0 {
                                (sec_avail / sec_raw_w).clamp(0.70, 1.0)
                            } else {
                                1.0
                            };
                            draw_glow_rebate_text(
                                &mut strip_pm,
                                rebate_font,
                                &sec_upper,
                                sec_x,
                                top_text_y,
                                sec_base * sec_fit,
                                txt_rgb,
                                glow_rgb,
                                glow_strength * 0.85,
                                text_alpha.saturating_sub(14),
                                sec_track * sec_fit,
                                false,
                            );
                            if preset.has_zero_frame_dots {
                                let dot_r = (0.28 * mm_to_px).max(0.85);
                                let dot_cx = fx + 27.8 * mm_to_px;
                                let dot_cy = 1.00 * mm_to_px;
                                if let Some(dot) = rounded_rect_path(
                                    dot_cx - dot_r,
                                    dot_cy - dot_r,
                                    dot_r * 2.0,
                                    dot_r * 2.0,
                                    dot_r,
                                ) {
                                    let mut dp = Paint::default();
                                    dp.set_color(Color::from_rgba8(
                                        txt_rgb.0,
                                        txt_rgb.1,
                                        txt_rgb.2,
                                        text_alpha,
                                    ));
                                    dp.anti_alias = true;
                                    strip_pm.fill_path(
                                        &dot,
                                        &dp,
                                        FillRule::Winding,
                                        Transform::identity(),
                                        None,
                                    );
                                }
                            }
                        } else if !effective_rebate_label.is_empty() {
                            let label_upper = effective_rebate_label.to_uppercase();
                            let avail_w = (top_max_right - top_label_x).max(4.0 * mm_to_px);
                            let raw_w = measure_text_width(
                                rebate_font,
                                &label_upper,
                                base_label_size,
                                label_tracking_px,
                            );
                            let fit_ratio = if raw_w > avail_w && raw_w > 0.0 {
                                (avail_w / raw_w).clamp(0.70, 1.0)
                            } else {
                                1.0
                            };
                            draw_glow_rebate_text(
                                &mut strip_pm,
                                rebate_font,
                                &label_upper,
                                top_label_x,
                                top_text_y,
                                base_label_size * fit_ratio,
                                txt_rgb,
                                glow_rgb,
                                glow_strength,
                                text_alpha,
                                label_tracking_px * fit_ratio,
                                bold_rebate,
                            );
                        }
                    }

                    // ==================================================================
                    // 35mm (ISO 1007) BOTTOM OUTER MARGIN (y: 33.00..35.00mm, BELOW perfs)
                    // Strict non-overlapping 5-slot layout across 1..38+ cuts & 65mm XPan
                    // ==================================================================
                    // Slot 1 (fx + 0.6 ~ fx + 4.4mm): Main frame number ONLY (no triangle!)
                    let bot_num_x = fx + 0.6 * mm_to_px;
                    draw_glow_rebate_text(
                        &mut strip_pm,
                        rebate_font,
                        &frame_num_str,
                        bot_num_x,
                        bot_text_y,
                        idx_size,
                        txt_rgb,
                        glow_rgb,
                        glow_strength,
                        text_alpha,
                        idx_track,
                        bold_indices,
                    );

                    let cut_seed = fnv1a_32(&preset.id)
                        ^ fnv1a_32(&frame_num_str).rotate_left(13)
                        ^ (frame_idx as u32).wrapping_mul(0x9e37_79b9);

                    if preset.barcode_style == BarcodeStyle::KeykodeUss128 {
                        // Cinema Keykode Barcode span (regular: fx+5.0..17.8mm; XPan: fx+5.0..24.0mm)
                        let kk_bc_end_mm = if is_xpan { 24.0 } else { 17.8 };
                        draw_keykode_uss128_barcode(
                            &mut strip_pm,
                            fx + 5.0 * mm_to_px,
                            fx + kk_bc_end_mm * mm_to_px,
                            mm_to_px,
                            txt_rgb,
                            barcode_alpha,
                            cut_seed,
                        );

                        // Keykode span (regular: dot 19.0mm, text 19.9/18.7..32.0mm; XPan: dot 25.2mm, text 26.2..58.0mm)
                        if preset.has_zero_frame_dots {
                            let dot_r = (0.28 * mm_to_px).max(0.85);
                            let dot_cx = fx + if is_xpan { 25.2 } else { 19.0 } * mm_to_px;
                            let dot_cy = 34.00 * mm_to_px;
                            if let Some(dot) = rounded_rect_path(
                                dot_cx - dot_r,
                                dot_cy - dot_r,
                                dot_r * 2.0,
                                dot_r * 2.0,
                                dot_r,
                            ) {
                                let mut dp = Paint::default();
                                dp.set_color(Color::from_rgba8(
                                    txt_rgb.0,
                                    txt_rgb.1,
                                    txt_rgb.2,
                                    text_alpha,
                                ));
                                dp.anti_alias = true;
                                strip_pm.fill_path(
                                    &dot,
                                    &dp,
                                    FillRule::Winding,
                                    Transform::identity(),
                                    None,
                                );
                            }
                        }

                        let footage = 4200 + frame_idx;
                        let kk_text = if let Some(kk) = preset.keykode_prefix.as_deref() {
                            format!("{kk} {footage:04}+00")
                        } else if !preset.secondary_code.is_empty() {
                            format!("{} {footage:04}+00", preset.secondary_code.to_uppercase())
                        } else {
                            format!("KK {footage:04}+00")
                        };
                        let kk_x = if is_xpan {
                            fx + if preset.has_zero_frame_dots { 26.2 } else { 25.2 } * mm_to_px
                        } else if preset.has_zero_frame_dots {
                            fx + 19.9 * mm_to_px
                        } else {
                            fx + 18.7 * mm_to_px
                        };
                        let kk_right_mm = if is_xpan { 58.0 } else { 32.0 };
                        let kk_avail_w = (fx + kk_right_mm * mm_to_px - kk_x).max(4.0 * mm_to_px);
                        let kk_base_size = (1.48 * mm_to_px).max(3.0);
                        let kk_base_track = 0.025 * mm_to_px;
                        let kk_raw_w = measure_text_width(
                            &font_mono,
                            &kk_text,
                            kk_base_size,
                            kk_base_track,
                        );
                        let kk_fit = if kk_raw_w > kk_avail_w && kk_raw_w > 0.0 {
                            (kk_avail_w / kk_raw_w).clamp(0.55, 1.0)
                        } else {
                            1.0
                        };
                        let kk_size = (kk_base_size * kk_fit).max(2.6);
                        let kk_y = bot_text_y - (rebate_text_size - kk_size).max(0.0) * 0.35;
                        draw_glow_rebate_text(
                            &mut strip_pm,
                            &font_mono,
                            &kk_text,
                            kk_x,
                            kk_y,
                            kk_size,
                            txt_rgb,
                            glow_rgb,
                            glow_strength * 0.85,
                            text_alpha.saturating_sub(8),
                            kk_base_track * kk_fit,
                            false,
                        );
                    } else {
                        // Non-Cinema 135 (Dx135 and None):
                        // Slot 2: 1st DX comb barcode block
                        // Regular 135: slide 6.4..14.4, half-frame 5.0..16.0, no-half-frame 5.0..31.8
                        // XPan:        slide 10.0..24.0, half-frame 5.0..29.5, no-half-frame 5.0..60.5
                        if preset.barcode_style == BarcodeStyle::Dx135 {
                            if is_slide {
                                let slide_bc_alpha =
                                    ((barcode_alpha as f32) * 0.68).round().clamp(1.0, 255.0) as u8;
                                let (s_x0, s_x1) = if is_xpan { (10.0, 24.0) } else { (6.4, 14.4) };
                                draw_dx135_comb_barcode(
                                    &mut strip_pm,
                                    fx + s_x0 * mm_to_px,
                                    fx + s_x1 * mm_to_px,
                                    mm_to_px,
                                    txt_rgb,
                                    slide_bc_alpha,
                                    cut_seed,
                                );
                            } else if preset.has_half_frame_indices {
                                let dx1_end_mm = if is_xpan { 29.5 } else { 16.0 };
                                draw_dx135_comb_barcode(
                                    &mut strip_pm,
                                    fx + 5.0 * mm_to_px,
                                    fx + dx1_end_mm * mm_to_px,
                                    mm_to_px,
                                    txt_rgb,
                                    barcode_alpha,
                                    cut_seed,
                                );
                            } else {
                                let dx_full_end_mm = if is_xpan { 60.5 } else { 31.8 };
                                draw_dx135_comb_barcode(
                                    &mut strip_pm,
                                    fx + 5.0 * mm_to_px,
                                    fx + dx_full_end_mm * mm_to_px,
                                    mm_to_px,
                                    txt_rgb,
                                    barcode_alpha,
                                    cut_seed,
                                );
                            }
                        }

                        // Slot 3: Half-frame number ({frame_num}A) + category-specific arrow
                        // Regular 135: fx + 16.8..22.8mm (center 19.8mm)
                        // XPan:        fx + 30.5..36.5mm (center 33.5mm, +13.7mm shift)
                        if preset.has_half_frame_indices {
                            let slot3_fx_base = fx + if is_xpan { 13.7 * mm_to_px } else { 0.0 };
                            let half = format!("{frame_num_str}A");
                            if is_slide {
                                // Slide: hollow outline pen-nib arrow immediately BEFORE {frame_num}A
                                draw_outline_pen_nib_arrow(
                                    &mut strip_pm,
                                    slot3_fx_base + 16.9 * mm_to_px,
                                    34.00 * mm_to_px,
                                    mm_to_px,
                                    txt_rgb,
                                    text_alpha,
                                );
                                let half_x = slot3_fx_base + 19.65 * mm_to_px;
                                let half_avail =
                                    (slot3_fx_base + 22.8 * mm_to_px - half_x).max(2.0 * mm_to_px);
                                let half_base = (1.62 * mm_to_px).max(3.0);
                                let half_raw_w = measure_text_width(
                                    rebate_font,
                                    &half,
                                    half_base,
                                    idx_tracking_px,
                                );
                                let half_fit = if half_raw_w > half_avail && half_raw_w > 0.0 {
                                    (half_avail / half_raw_w).clamp(0.68, 1.0)
                                } else {
                                    1.0
                                };
                                draw_glow_rebate_text(
                                    &mut strip_pm,
                                    rebate_font,
                                    &half,
                                    half_x,
                                    bot_text_y,
                                    (half_base * half_fit).max(2.6),
                                    txt_rgb,
                                    glow_rgb,
                                    glow_strength,
                                    text_alpha,
                                    idx_tracking_px * half_fit,
                                    bold_indices,
                                );
                            } else {
                                // Color Negative & B&W: {frame_num}A raised & centered in upper half + thin long arrow below
                                let half_base = (1.38 * mm_to_px).max(2.8);
                                let half_track = idx_tracking_px * 0.85;
                                let half_raw_w = measure_text_width(
                                    rebate_font,
                                    &half,
                                    half_base,
                                    half_track,
                                );
                                let half_max_w = 5.6 * mm_to_px;
                                let half_fit = if half_raw_w > half_max_w && half_raw_w > 0.0 {
                                    (half_max_w / half_raw_w).clamp(0.68, 1.0)
                                } else {
                                    1.0
                                };
                                let half_actual_w = half_raw_w * half_fit;
                                let half_x = slot3_fx_base + 19.8 * mm_to_px - half_actual_w * 0.5;
                                draw_glow_rebate_text(
                                    &mut strip_pm,
                                    rebate_font,
                                    &half,
                                    half_x,
                                    34.00 * mm_to_px,
                                    (half_base * half_fit).max(2.5),
                                    txt_rgb,
                                    glow_rgb,
                                    glow_strength * 0.9,
                                    text_alpha,
                                    half_track * half_fit,
                                    bold_indices,
                                );
                                draw_long_horizontal_arrow(
                                    &mut strip_pm,
                                    slot3_fx_base,
                                    mm_to_px,
                                    txt_rgb,
                                    text_alpha,
                                );
                            }
                        }

                        // Slot 4: 2nd DX comb barcode block (non-slide w/ half-frame only)
                        // Regular 135: fx + 23.6..32.0mm; XPan: fx + 37.5..60.5mm
                        if preset.barcode_style == BarcodeStyle::Dx135
                            && !is_slide
                            && preset.has_half_frame_indices
                        {
                            let (dx2_x0, dx2_x1) = if is_xpan { (37.5, 60.5) } else { (23.6, 32.0) };
                            draw_dx135_comb_barcode(
                                &mut strip_pm,
                                fx + dx2_x0 * mm_to_px,
                                fx + dx2_x1 * mm_to_px,
                                mm_to_px,
                                txt_rgb,
                                barcode_alpha,
                                cut_seed ^ 0x9e37_79b9,
                            );
                        }
                    }

                    // Slot 5 (regular: fx + 32.6..35.6mm; XPan: fx + 61.6..64.6mm, cy = 34.00mm): Manufacturer color patch
                    let patch_x_base = fx + (frame_w_mm_135 - 36.0) * mm_to_px;
                    draw_color_patch(
                        &mut strip_pm,
                        preset.color_patch_style,
                        patch_x_base,
                        34.00 * mm_to_px,
                        mm_to_px,
                        use_contact_print,
                        is_slide,
                    );
                }
            }
        }

        // ------------------------------------------------------------------
        // Layer 3: Optical Contact Print Leader / Tail Burn Rebate Bleed
        // ------------------------------------------------------------------
        let leader_base_x =
            if total_frames > 0 && row_start_idx == 0 && row_cols > 0 && leader_burn > 0.0 {
                Some(row_frame_fx[0] + leader_burn * frame_w)
            } else {
                None
            };
        let tail_base_x = if total_frames > 0 && tail_burn > 0.0 {
            let last_idx = total_frames - 1;
            if last_idx >= row_start_idx && last_idx < row_start_idx + row_cols {
                let last_col = last_idx - row_start_idx;
                let fx_last = row_frame_fx[last_col];
                let base_x = fx_last + (1.0 - tail_burn) * frame_w;
                let max_x = if last_col + 1 == row_cols {
                    row_strip_w
                } else {
                    fx_last + frame_w + frame_gap * 0.5
                };
                Some((base_x, max_x))
            } else {
                None
            }
        } else {
            None
        };
        let burn_params = StripBurnParams {
            leader_base_x,
            tail_base_x,
            fw: (burn_feather * frame_w).max(1.4 * mm_to_px),
            mm_to_px,
            strip_h,
            rebate_h,
            frame_h,
            halation: burn_halation,
            is_matte_paper,
        };
        if burn_params.is_active() {
            apply_optical_burn_bleed(&mut strip_pm, &burn_params);
        }

        // ------------------------------------------------------------------
        // Layer 4: Authentic KS-1870 / BH-1866 135 sprockets (drawn after Burn Bleed
        //          so surface-aware hole contrast & rim remain crisp)
        // ------------------------------------------------------------------
        if !is_120 {
            let total_perfs = row_cols * perfs_per_frame;
            let perf_w = MM135_PERF_W * mm_to_px;
            let perf_h = MM135_PERF_H * mm_to_px;
            let top_perf_y = MM135_TOP_PERF_Y * mm_to_px;
            let bot_perf_y = MM135_BOT_PERF_Y * mm_to_px;

            for pi in 0..total_perfs {
                let cx_mm = (pi as f32 + 0.5) * MM135_PERF_PITCH;
                let cx_px = cx_mm * mm_to_px;
                let px = (cx_mm - MM135_PERF_W * 0.5) * mm_to_px;
                for &py in &[top_perf_y, bot_perf_y] {
                    let cy_px = py + perf_h * 0.5;
                    let local_t = if burn_params.is_active() {
                        burn_params.eval_t(cx_px, cy_px)
                    } else {
                        0.0
                    };
                    let path_opt = match preset.perf_style {
                        PerfStyle::Ks => rounded_rect_path(px, py, perf_w, perf_h, 0.48 * mm_to_px),
                        PerfStyle::Bh1866 => bh1866_perf_path(px, py, perf_w, perf_h),
                    };
                    if let Some(path) = path_opt {
                        let mut cut_paint = Paint::default();
                        if is_slide || is_matte_paper {
                            cut_paint.set_color(cutout_color);
                        } else {
                            // Darkroom: smoothly retain dark hole contrast over burned rebates
                            let fill_alpha = (255.0 + (205.0 - 255.0) * local_t)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            cut_paint.set_color(Color::from_rgba8(9, 9, 11, fill_alpha));
                        }
                        cut_paint.anti_alias = true;
                        strip_pm.fill_path(
                            &path,
                            &cut_paint,
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );

                        let mut rim_paint = Paint::default();
                        if is_slide {
                            rim_paint.set_color(Color::from_rgba8(0, 0, 0, 48));
                        } else if is_matte_paper {
                            let rim_alpha = (26.0 + (58.0 - 26.0) * local_t)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            rim_paint.set_color(Color::from_rgba8(105, 98, 90, rim_alpha));
                        } else if local_t > 0.15 {
                            let rim_alpha = (local_t * 68.0).round().clamp(0.0, 255.0) as u8;
                            rim_paint.set_color(Color::from_rgba8(38, 34, 30, rim_alpha));
                        } else {
                            rim_paint.set_color(Color::from_rgba8(255, 255, 255, 26));
                        }
                        rim_paint.anti_alias = true;
                        let mut rim_stroke = Stroke::default();
                        rim_stroke.width = (1.3 * scale_f).max(1.2);
                        strip_pm.stroke_path(
                            &path,
                            &rim_paint,
                            &rim_stroke,
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
        }

        // ------------------------------------------------------------------
        // Layer 5: CAMERA FRAME GATES & PHOTO PIXMAPS (composited last so
        //          burn bleed never alters interior photo pixels)
        // ------------------------------------------------------------------
        let gate_radius = (2.0 * scale_f).max(1.5);
        let mut gate_mask = Mask::new(sw_u, sh_u);
        let mut gate_mask_dirty = false;
        for col in 0..row_cols {
            let fx = row_frame_fx[col];
            let fy = rebate_h;
            let frame_idx = row_start_idx + col;
            let frame_opt: Option<&FrameItem> = project.frames.get(frame_idx);

            if let Some(gate_path) = rounded_rect_path(fx, fy, frame_w, frame_h, gate_radius) {
                let mut gate_bg = Paint::default();
                gate_bg.set_color(Color::from_rgba8(6, 6, 8, 255));
                gate_bg.anti_alias = true;
                strip_pm.fill_path(
                    &gate_path,
                    &gate_bg,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );

                if let Some(frame) = frame_opt {
                    if let Some(frame_pm) = prepared_frames.get(frame_idx).and_then(|o| o.as_ref()) {
                        if let Some(mask) = gate_mask.as_mut() {
                            if gate_mask_dirty {
                                mask.data_mut().fill(0);
                            }
                            mask.fill_path(
                                &gate_path,
                                FillRule::Winding,
                                true,
                                Transform::identity(),
                            );
                            gate_mask_dirty = true;
                            strip_pm.draw_pixmap(
                                fx.round() as i32,
                                fy.round() as i32,
                                frame_pm.as_ref(),
                                &PixmapPaint::default(),
                                Transform::identity(),
                                Some(&*mask),
                            );
                        }
                    }

                    // Record sheet-space frame rect and row transform for frame-anchored notes and unclipped grease-pencil markers
                    frame_rects.push((
                        frame.id.clone(),
                        row_strip_x + fx,
                        strip_y + fy,
                        frame_w,
                        frame_h,
                        strip_xf,
                    ));
                }
            }
        }

        // Composite the finished strip onto the contact sheet with analog micro-tilt.
        // For rotated strips, use an analytically anti-aliased path + Bicubic pattern shader so shallow
        // 0.10°~0.28° edges blend smoothly without 1px stair-stepping; keep fast `draw_pixmap` when unrotated.
        let draw_xf = Transform::from_translate(row_strip_x, strip_y).post_concat(strip_xf);
        if is_tilted {
            if let Some(strip_rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, row_strip_w, strip_h) {
                let strip_path = PathBuilder::from_rect(strip_rect);
                let strip_paint = Paint {
                    shader: Pattern::new(
                        strip_pm.as_ref(),
                        SpreadMode::Pad,
                        FilterQuality::Bicubic,
                        1.0,
                        Transform::identity(),
                    ),
                    blend_mode: BlendMode::SourceOver,
                    anti_alias: true,
                    ..Paint::default()
                };
                pixmap.fill_path(&strip_path, &strip_paint, FillRule::Winding, draw_xf, None);
            }
        } else {
            let paint = PixmapPaint {
                opacity: 1.0,
                blend_mode: BlendMode::SourceOver,
                quality: FilterQuality::Bilinear,
            };
            pixmap.draw_pixmap(0, 0, strip_pm.as_ref(), &paint, draw_xf, None);
        }

        // Draw grease-pencil cut markers onto sheet pixmap (matching strip tilt) so ○ circles are never clipped at strip edges
        for col in 0..row_cols {
            let frame_idx = row_start_idx + col;
            if let Some(frame) = project.frames.get(frame_idx) {
                if !matches!(frame.marker.kind, MarkerKind::None) {
                    if let Some((_, sfx, sfy, fw, fh, _)) =
                        frame_rects.iter().find(|r| r.0 == frame.id)
                    {
                        draw_grease_pencil_marker(
                            &mut pixmap,
                            *sfx,
                            *sfy,
                            *fw,
                            *fh,
                            &frame.marker.kind,
                            &frame.marker.color,
                            frame.marker.seed,
                            strip_xf,
                        );
                    }
                }
            }
        }

        // Draw analog grease-pencil split lines and single-cut exception ticks onto sheet pixmap
        // so lines and labels extend cleanly into outer sheet gutters without clipping or touching photo gates
        if has_cut_markings {
            let max_label_right_x = w_f - margin_x * 0.65;
            let min_label_left_x = margin_x * 0.65;
            for col in 0..row_cols {
                let frame_idx = row_start_idx + col;
                if let Some(&marking) = markings_by_idx.get(&frame_idx) {
                    let fx = row_frame_fx[col];
                    match marking.kind {
                        CutMarkingKind::Split => {
                            let split_x = if col == 0 {
                                let offset = (side_pad * 0.45)
                                    .max(2.0 * scale_f)
                                    .min((fx - 1.5 * scale_f).max(0.0));
                                row_strip_x + offset
                            } else {
                                let prev_right = row_frame_fx[col - 1] + frame_w;
                                row_strip_x + (prev_right + fx) * 0.5
                            };
                            draw_cut_split_marking(
                                &mut pixmap,
                                &font_hand_reg,
                                &font_mono,
                                split_x,
                                strip_y,
                                strip_h,
                                max_label_right_x,
                                min_label_left_x,
                                marking,
                                is_light_surface,
                                scale_f,
                                strip_xf,
                                strip_tilt_deg,
                            );
                        }
                        CutMarkingKind::Tick => {
                            let cx = row_strip_x + fx + frame_w * 0.5;
                            let tick_penetration_px = if !is_120 {
                                (MM135_TOP_PERF_Y + MM135_PERF_H * 0.72) * mm_to_px
                            } else {
                                (MM120_REBATE_H * 0.82) * mm_to_px
                            };
                            draw_cut_tick_marking(
                                &mut pixmap,
                                &font_hand_reg,
                                &font_mono,
                                cx,
                                strip_y,
                                tick_penetration_px,
                                max_label_right_x,
                                min_label_left_x,
                                marking,
                                is_light_surface,
                                scale_f,
                                strip_xf,
                                strip_tilt_deg,
                            );
                        }
                    }
                }
            }
        }
        }
    }

    // 4. Free-Placement Right-Handed Slanted Marker Notes
    for note in &project.notes {
        draw_marker_note(
            &mut pixmap,
            &font_hand,
            &font_mono,
            &font_inter,
            note,
            w_f,
            h_f,
            scale_f,
            &frame_rects,
        );
    }

    // 5. Minimal Bottom-Right Archival Corner Stamp (PLAIN toggle)
    if project.options.plain_stamp {
        let stamp_text = "WARMSHEET";
        let stamp_size = 15.0 * scale_f;
        let stamp_x = w_f - margin_x - 122.0 * scale_f;
        let stamp_y = h_f - 40.0 * scale_f;
        draw_text_pixmap(
            &mut pixmap,
            &font_mono,
            stamp_text,
            stamp_x,
            stamp_y,
            stamp_size,
            (ink_muted.0, ink_muted.1, ink_muted.2, 165),
            2.4 * scale_f,
            0.0,
            None,
        );
    }

    Ok(pixmap)
}

fn draw_marker_note(
    pixmap: &mut Pixmap,
    font_hand: &FontRef<'_>,
    font_mono: &FontRef<'_>,
    font_inter: &FontRef<'_>,
    note: &MarkerNote,
    sheet_w: f32,
    sheet_h: f32,
    scale_f: f32,
    frame_rects: &[(String, f32, f32, f32, f32, Transform)],
) {
    let (nx, ny) = match &note.anchor {
        NoteAnchor::Sheet => (note.x * sheet_w, note.y * sheet_h),
        NoteAnchor::Frame { frame_id } => {
            let Some((_, fx, fy, fw, fh, strip_xf)) =
                frame_rects.iter().find(|r| &r.0 == frame_id)
            else {
                return;
            };
            let px = fx + note.x * fw;
            let py = fy + note.y * fh;
            let mut pt = tiny_skia::Point::from_xy(px, py);
            strip_xf.map_point(&mut pt);
            (pt.x, pt.y)
        }
    };

    // Match preview `.sheet-plate` (~1040px wide) CSS font-size 1:1 across all export resolutions
    let sheet_px_per_css_px = (sheet_w / 1040.0).max(0.2);
    let (font, font_cal, letter_spacing_em, jitter) = match note.font_family {
        NoteFontFamily::Hand => (font_hand, 1.20f32, 0.015f32, Some(note.seed)),
        NoteFontFamily::Mono => (font_mono, 1.02f32, 0.04f32, None),
        NoteFontFamily::Sans => (font_inter, 1.06f32, 0.01f32, None),
    };

    let (r, g, b) = parse_hex_rgb(note.color.hex());
    let px_size = (note.font_size.clamp(10.0, 64.0) * sheet_px_per_css_px * font_cal).max(6.0);
    let tracking = px_size * letter_spacing_em;
    let tilt = note.tilt_deg.clamp(-6.0, 4.0);

    // Match CSS `transform: translate(-4%, -50%)` vertical & slight horizontal centering
    let text_w = measure_text_width(font, &note.text, px_size, tracking);
    let start_x = nx - text_w * 0.04;
    let baseline_y = ny + px_size * 0.32;
    let glow_off = (0.95 * scale_f).max(0.5);

    draw_text_pixmap(
        pixmap,
        font,
        &note.text,
        start_x + glow_off,
        baseline_y + glow_off,
        px_size,
        (r, g, b, 64),
        tracking,
        tilt,
        jitter,
    );
    draw_text_pixmap(
        pixmap,
        font,
        &note.text,
        start_x,
        baseline_y,
        px_size,
        (r, g, b, 218),
        tracking,
        tilt,
        jitter,
    );
}

/// Converts RGBA `Pixmap` to packed RGB8 `RgbImage` in parallel across rows via Rayon.
fn pixmap_to_rgb_image(pixmap: &Pixmap) -> RgbImage {
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    let src_pixels = pixmap.pixels();
    let mut raw = vec![0u8; w * h * 3];

    raw.par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, dst_row)| {
            let src_row = &src_pixels[y * w..(y + 1) * w];
            for (x, src) in src_row.iter().enumerate() {
                let off = x * 3;
                let a = src.alpha();
                if a == 255 {
                    dst_row[off] = src.red();
                    dst_row[off + 1] = src.green();
                    dst_row[off + 2] = src.blue();
                } else if a == 0 {
                    dst_row[off] = 9;
                    dst_row[off + 1] = 9;
                    dst_row[off + 2] = 11;
                } else {
                    let af = 255.0 / a as f32;
                    dst_row[off] = (src.red() as f32 * af).min(255.0) as u8;
                    dst_row[off + 1] = (src.green() as f32 * af).min(255.0) as u8;
                    dst_row[off + 2] = (src.blue() as f32 * af).min(255.0) as u8;
                }
            }
        });

    RgbImage::from_raw(w as u32, h as u32, raw)
        .expect("RGB buffer size matches pixmap dimensions")
}

fn write_archival_pdf(rgb: &RgbImage, out_path: &Path) -> Result<u64, String> {
    let (w, h) = rgb.dimensions();
    let mut jpeg_bytes = Vec::with_capacity(((w * h) / 5).max(32_768) as usize);
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, 92);
    encoder
        .encode(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
        .map_err(|e| format!("Failed encoding PDF JPEG stream: {e}"))?;

    let page_w = 612.0f32;
    let page_h = page_w * (h as f32 / w.max(1) as f32);

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let page_id = Ref::new(3);
    let image_id = Ref::new(4);
    let content_id = Ref::new(5);

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id).kids([page_id]).count(1);

    let mut page = pdf.page(page_id);
    page.media_box(Rect::new(0.0, 0.0, page_w, page_h));
    page.parent(page_tree_id);
    page.contents(content_id);
    page.resources().x_objects().pair(Name(b"Im0"), image_id);
    page.finish();

    let mut image_xobj = pdf.image_xobject(image_id, &jpeg_bytes);
    image_xobj.filter(Filter::DctDecode);
    image_xobj.width(w as i32);
    image_xobj.height(h as i32);
    image_xobj.color_space().device_rgb();
    image_xobj.bits_per_component(8);
    image_xobj.finish();

    let mut content = Content::new();
    content.save_state();
    content.transform([page_w, 0.0, 0.0, page_h, 0.0, 0.0]);
    content.x_object(Name(b"Im0"));
    content.restore_state();
    pdf.stream(content_id, &content.finish());

    let bytes = pdf.finish();
    fs::write(out_path, &bytes).map_err(|e| format!("Failed writing PDF: {e}"))?;
    Ok(bytes.len() as u64)
}

/// Fast lightweight 600×750 JPEG thumbnail renderer for the catalog calendar and grid views.
pub fn render_catalog_thumbnail(
    project: &WsheetProject,
    preset: &FilmStockPreset,
    out_path: &Path,
) -> Result<String, String> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating thumbnail directory: {e}"))?;
        }
    }
    let pixmap = render_contact_sheet_pixmap(project, preset, &ExportResolution::CatalogThumb)?;
    let rgb = pixmap_to_rgb_image(&pixmap);
    drop(pixmap);
    let (w, h) = rgb.dimensions();
    let file = File::create(out_path)
        .map_err(|e| format!("Failed creating catalog thumbnail file: {e}"))?;
    let writer = BufWriter::new(file);
    let mut enc = JpegEncoder::new_with_quality(writer, 84);
    enc.encode(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
        .map_err(|e| format!("Failed encoding catalog thumbnail JPEG: {e}"))?;
    Ok(out_path.to_string_lossy().to_string())
}

/// High-level entry point for PNG / JPEG / PDF high-resolution Rust export.
pub fn export_contact_sheet(
    project: &WsheetProject,
    preset: &FilmStockPreset,
    req: &ExportRequest,
) -> Result<ExportResult, String> {
    export_contact_sheet_with_progress(project, preset, req, |_| {})
}

/// High-resolution Rust export with parallel rendering, fast zero-copy encoders, and live progress callbacks.
pub fn export_contact_sheet_with_progress<F>(
    project: &WsheetProject,
    preset: &FilmStockPreset,
    req: &ExportRequest,
    on_progress: F,
) -> Result<ExportResult, String>
where
    F: Fn(ExportProgressEvent) + Sync,
{
    let out_path = Path::new(&req.output_path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating export directory: {e}"))?;
        }
    }

    let pixmap =
        render_contact_sheet_pixmap_with_progress(project, preset, &req.resolution, &on_progress)?;
    let width = pixmap.width();
    let height = pixmap.height();

    let total_frames = project.frames.len();
    let format_label = match req.format {
        ExportFormat::Png => "PNG",
        ExportFormat::Jpeg => "JPEG",
        ExportFormat::Pdf => "PDF",
    };

    on_progress(ExportProgressEvent {
        stage: "encode".to_string(),
        completed: total_frames,
        total: total_frames,
        percent: 88,
        message: format!("ENCODING {format_label}..."),
    });

    let rgb = pixmap_to_rgb_image(&pixmap);
    drop(pixmap);

    let bytes_written = match req.format {
        ExportFormat::Png => {
            let file =
                File::create(out_path).map_err(|e| format!("Failed creating PNG file: {e}"))?;
            let writer = BufWriter::new(file);
            let encoder =
                PngEncoder::new_with_quality(writer, CompressionType::Fast, PngFilterType::Sub);
            encoder
                .write_image(rgb.as_raw(), width, height, ExtendedColorType::Rgb8)
                .map_err(|e| format!("Failed encoding PNG: {e}"))?;
            fs::metadata(out_path).map(|m| m.len()).unwrap_or(0)
        }
        ExportFormat::Jpeg => {
            let file =
                File::create(out_path).map_err(|e| format!("Failed creating JPEG file: {e}"))?;
            let writer = BufWriter::new(file);
            let mut enc = JpegEncoder::new_with_quality(writer, 92);
            enc.encode(rgb.as_raw(), width, height, ExtendedColorType::Rgb8)
                .map_err(|e| format!("Failed encoding JPEG: {e}"))?;
            fs::metadata(out_path).map(|m| m.len()).unwrap_or(0)
        }
        ExportFormat::Pdf => write_archival_pdf(&rgb, out_path)?,
    };

    on_progress(ExportProgressEvent {
        stage: "done".to_string(),
        completed: total_frames,
        total: total_frames,
        percent: 100,
        message: format!("EXPORTED {format_label} ({width}×{height}px)"),
    });

    Ok(ExportResult {
        output_path: req.output_path.clone(),
        width,
        height,
        bytes_written,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::import_disk_frame;
    use crate::model::{
        FrameCrop, FrameMarker, MarkerColor, MarkerKind, MarkerNote, NoteAnchor, SheetLayout,
        StripCutAnchor,
    };
    use crate::presets::builtin_presets;
    use image::{ImageBuffer, Rgb};

    #[test]
    fn crop_rect_clamps_without_black_borders_and_matches_frontend_formula() {
        // 3:2 image in 3:2 gate at zoom=1.0 -> full frame regardless of pan
        let (cx, cy, cw, ch) = compute_crop_rect(3600, 2400, 360, 240, 1.0, 0.5, -0.5);
        assert_eq!((cx, cy, cw, ch), (0, 0, 3600, 2400));

        // 16:9 wide image (1600x900) in 3:2 gate at zoom=1.0 -> crop width 1350, pan range [0..250]
        let (cx_left, cy_left, cw_left, ch_left) =
            compute_crop_rect(1600, 900, 360, 240, 1.0, 0.5, 0.5);
        assert_eq!((cx_left, cy_left, cw_left, ch_left), (0, 0, 1350, 900));

        let (cx_right, cy_right, cw_right, ch_right) =
            compute_crop_rect(1600, 900, 360, 240, 1.0, -0.5, -0.5);
        assert_eq!((cx_right, cy_right, cw_right, ch_right), (250, 0, 1350, 900));

        // 3:2 image zoomed 1.5x -> crop 2400x1600, dx=-0.25 -> norm=-0.5 -> cx = 1.5 * 600 = 900
        let (cx_z, cy_z, cw_z, ch_z) = compute_crop_rect(3600, 2400, 360, 240, 1.5, -0.25, 0.25);
        assert_eq!((cx_z, cy_z, cw_z, ch_z), (900, 200, 2400, 1600));
    }

    #[test]
    fn high_res_export_png_jpeg_and_pdf_succeeds() {
        let tmp = tempfile::tempdir().unwrap();
        let scan_path = tmp.path().join("frame01.png");
        let sample: RgbImage = ImageBuffer::from_fn(900, 600, |x, y| {
            Rgb([((x * 255) / 900) as u8, ((y * 255) / 600) as u8, 120])
        });
        sample.save(&scan_path).unwrap();

        let mut project = WsheetProject::default();
        project.roll_title = "DARKROOM TEST ROLL".into();
        let mut frame = import_disk_frame(&scan_path, None, tmp.path(), 0).unwrap();
        frame.crop = FrameCrop {
            zoom: 1.15,
            dx: 0.04,
            dy: -0.02,
        };
        frame.marker = FrameMarker {
            kind: MarkerKind::Pick,
            color: MarkerColor::Red,
            seed: 42,
        };
        let fid = frame.id.clone();
        project.frames.push(frame);
        project.notes.push(MarkerNote::new(
            "PRINT +1 GRADE".into(),
            0.12,
            0.88,
            NoteAnchor::Frame { frame_id: fid },
            MarkerColor::White,
        ));
        project.recompute_stats();

        let preset = builtin_presets()
            .into_iter()
            .find(|p| p.id == "kodak-double-x-5222")
            .unwrap();

        let png_out = tmp.path().join("sheet.png");
        let res_png = export_contact_sheet(
            &project,
            &preset,
            &ExportRequest {
                output_path: png_out.to_string_lossy().to_string(),
                format: ExportFormat::Png,
                resolution: ExportResolution::Web2400,
            },
        )
        .unwrap();
        assert_eq!(res_png.width, 2400);
        assert!(res_png.bytes_written > 10_000);
        assert!(png_out.is_file());

        let jpg_out = tmp.path().join("sheet.jpg");
        let res_jpg = export_contact_sheet(
            &project,
            &preset,
            &ExportRequest {
                output_path: jpg_out.to_string_lossy().to_string(),
                format: ExportFormat::Jpeg,
                resolution: ExportResolution::Web2400,
            },
        )
        .unwrap();
        assert!(res_jpg.bytes_written > 10_000);

        let pdf_out = tmp.path().join("sheet.pdf");
        let res_pdf = export_contact_sheet(
            &project,
            &preset,
            &ExportRequest {
                output_path: pdf_out.to_string_lossy().to_string(),
                format: ExportFormat::Pdf,
                resolution: ExportResolution::Web2400,
            },
        )
        .unwrap();
        assert!(res_pdf.bytes_written > 10_000);
        let pdf_raw = fs::read(&pdf_out).unwrap();
        assert!(pdf_raw.starts_with(b"%PDF-"));
    }

    #[test]
    fn overflow_cuts_and_slide_lightbox_render_completely() {
        let tmp = tempfile::tempdir().unwrap();
        let scan_bright = tmp.path().join("bright.png");
        let bright_img: RgbImage = ImageBuffer::from_fn(300, 200, |_, _| Rgb([230, 45, 45]));
        bright_img.save(&scan_bright).unwrap();

        // Layout is 6x4 (24 capacity), but we insert 26 frames (should render 5 rows including frame #26!)
        let mut project = WsheetProject::default();
        project.layout = SheetLayout {
            preset_id: "6x4".into(),
            cols: 6,
            rows: 4,
            target_frame_count: Some(24),
            cut_anchor: StripCutAnchor::Start,
        };
        project.film_stock_id = "fuji-velvia-50".into();
        for i in 0..26 {
            let f = import_disk_frame(&scan_bright, None, tmp.path(), i).unwrap();
            project.frames.push(f);
        }
        project.recompute_stats();

        let slide_preset = builtin_presets()
            .into_iter()
            .find(|p| p.id == "fuji-velvia-50")
            .unwrap();

        let pm = render_contact_sheet_pixmap(&project, &slide_preset, &ExportResolution::Web2400)
            .unwrap();

        // Verify 5000K lightbox milky-white background at sheet edge pixel (10, 10)
        let corner = pm.pixel(10, 10).unwrap();
        assert!(corner.red() > 210 && corner.green() > 205 && corner.blue() > 195);

        // Verify 5th strip (overflow frames 25 & 26) actually painted bright red frame pixels in lower sheet region
        let mut red_pixels_in_bottom_third = 0usize;
        for y in (pm.height() * 2 / 3)..pm.height() {
            for x in 0..pm.width() {
                let p = pm.pixel(x, y).unwrap();
                if p.red() > 180 && p.green() < 90 && p.blue() < 90 {
                    red_pixels_in_bottom_third += 1;
                }
            }
        }
        assert!(
            red_pixels_in_bottom_third > 5_000,
            "Overflow 5th row frames should be rendered in bottom third (found {red_pixels_in_bottom_third} red pixels)"
        );
    }

    #[test]
    fn korean_cjk_fallback_renders_gracefully() {
        let mut project = WsheetProject::default();
        project.roll_title = "서울 가을 테스트 롤".into();
        project.shot_dates = vec!["2026-12-10".into(), "2026-12-21".into()];
        project.cameras = vec!["Leica M6".into(), "Nikon FM2".into()];
        project.lenses = vec!["35mm f/2".into(), "50mm f/1.4".into()];
        project.development_process = "C-41".into();
        project.developer_or_lab = "충무로 현상소".into();
        project.notes.push(MarkerNote::new(
            "인화 8x10 +0.5".into(),
            0.2,
            0.25,
            NoteAnchor::Sheet,
            MarkerColor::White,
        ));
        let mut mono_note = MarkerNote::new(
            "PUSH +1 · 400->800".into(),
            0.2,
            0.35,
            NoteAnchor::Sheet,
            MarkerColor::Amber,
        );
        mono_note.font_family = NoteFontFamily::Mono;
        project.notes.push(mono_note);
        let mut sans_note = MarkerNote::new(
            "GALLERY PRINT SELECT".into(),
            0.2,
            0.45,
            NoteAnchor::Sheet,
            MarkerColor::Green,
        );
        sans_note.font_family = NoteFontFamily::Sans;
        project.notes.push(sans_note);
        project.recompute_stats();

        let preset = builtin_presets().remove(0);
        let pm =
            render_contact_sheet_pixmap(&project, &preset, &ExportResolution::Web2400).unwrap();
        assert_eq!(pm.width(), 2400);
        assert_eq!(pm.height(), 3000);
    }

    #[test]
    fn render_catalog_thumbnail_generates_600x750_jpeg() {
        let tmp = tempfile::tempdir().unwrap();
        let mut project = WsheetProject::default();
        project.roll_title = "THUMBNAIL TEST ROLL".into();
        project.recompute_stats();

        let preset = builtin_presets().remove(0);
        let thumb_path = tmp.path().join("thumbs").join("sheet_thumb.jpg");
        let saved_path = render_catalog_thumbnail(&project, &preset, &thumb_path).unwrap();
        assert_eq!(saved_path, thumb_path.to_string_lossy().to_string());
        assert!(thumb_path.is_file());

        let decoded = image::open(&thumb_path).unwrap();
        assert_eq!(decoded.width(), 600);
        assert_eq!(decoded.height(), 750);
    }

    #[test]
    fn export_with_progress_emits_all_stages() {
        let tmp = tempfile::tempdir().unwrap();
        let scan_path = tmp.path().join("f1.png");
        let sample: RgbImage = ImageBuffer::from_fn(400, 266, |_, _| Rgb([120, 140, 160]));
        sample.save(&scan_path).unwrap();

        let mut project = WsheetProject::default();
        let frame = import_disk_frame(&scan_path, None, tmp.path(), 0).unwrap();
        project.frames.push(frame);
        project.recompute_stats();

        let preset = builtin_presets().remove(0);
        let stages = std::sync::Mutex::new(Vec::<String>::new());
        let out_path = tmp.path().join("progress_sheet.png");

        export_contact_sheet_with_progress(
            &project,
            &preset,
            &ExportRequest {
                output_path: out_path.to_string_lossy().to_string(),
                format: ExportFormat::Png,
                resolution: ExportResolution::Web2400,
            },
            |ev| {
                stages.lock().unwrap().push(ev.stage);
            },
        )
        .unwrap();

        let recorded = stages.into_inner().unwrap();
        assert!(recorded.contains(&"frames".to_string()));
        assert!(recorded.contains(&"compose".to_string()));
        assert!(recorded.contains(&"encode".to_string()));
        assert_eq!(recorded.last().map(String::as_str), Some("done"));
    }

    #[test]
    fn truncated_last_strip_auto_14_frames_exposes_background_on_right() {
        let tmp = tempfile::tempdir().unwrap();
        let scan_path = tmp.path().join("cut.png");
        let sample: RgbImage = ImageBuffer::from_fn(240, 160, |_, _| Rgb([210, 60, 60]));
        sample.save(&scan_path).unwrap();

        let mut project = WsheetProject::default();
        // AUTO mode (target_frame_count = None) with 14 frames -> 6 + 6 + 2 cuts!
        project.layout.target_frame_count = None;
        project.film_stock_id = "fuji-velvia-50".into(); // Slide 5000K white lightbox makes truncated background unmistakable
        project.options.analog_feel = false;
        for i in 0..14 {
            let f = import_disk_frame(&scan_path, None, tmp.path(), i).unwrap();
            project.frames.push(f);
        }
        project.recompute_stats();

        assert_eq!(project.layout.total_rows_for(14), 3);
        assert_eq!(project.layout.row_cols_for(2, 14), 2);

        let slide_preset = builtin_presets()
            .into_iter()
            .find(|p| p.id == "fuji-velvia-50")
            .unwrap();
        let pm = render_contact_sheet_pixmap(&project, &slide_preset, &ExportResolution::Web2400)
            .unwrap();

        // Sample the 3rd strip row's vertical band:
        // Left side (cols 0..2, x ~ 20% of width) should contain dark slide strip / red frame pixels;
        // Right side (cols 4..6, x ~ 75% of width) should expose the bright 5000K lightbox background!
        let mut bright_right_pixels = 0usize;
        let mut dark_or_red_left_pixels = 0usize;
        // 3rd strip sits around the middle of the sheet vertically; scan y in [1500..2100] to cover row 2 cleanly
        for y in 1500..2050 {
            let p_left = pm.pixel(480, y).unwrap();
            if p_left.red() > 160 && p_left.green() < 100 || (p_left.red() < 40 && p_left.green() < 40) {
                dark_or_red_left_pixels += 1;
            }
            let p_right = pm.pixel(1850, y).unwrap();
            if p_right.red() > 210 && p_right.green() > 205 && p_right.blue() > 195 {
                bright_right_pixels += 1;
            }
        }
        assert!(
            dark_or_red_left_pixels > 80,
            "Expected truncated 3rd strip on left side (got {dark_or_red_left_pixels})"
        );
        assert!(
            bright_right_pixels > 500,
            "Expected exposed lightbox background on right of truncated 3rd strip (got {bright_right_pixels})"
        );
    }

    #[test]
    fn iso1007_35mm_outer_margins_render_markings_and_inner_margins_stay_clean() {
        let mut project = WsheetProject::default();
        project.options.analog_feel = false;
        project.options.show_header_metadata = false;
        project.options.strip_render_mode = StripRenderMode::FilmBase;
        project.layout = SheetLayout {
            preset_id: "6x1".into(),
            cols: 6,
            rows: 1,
            target_frame_count: Some(6),
            cut_anchor: StripCutAnchor::Start,
        };
        project.recompute_stats();

        let portra = builtin_presets()
            .into_iter()
            .find(|p| p.id == "kodak-portra-400")
            .unwrap();
        let pm =
            render_contact_sheet_pixmap(&project, &portra, &ExportResolution::Web2400).unwrap();

        // Reproduce exact strip coordinates for 2400x3000 with no header, 1 row of 6 cols
        let content_w = 2400.0 - 240.0;
        let strip_w_mm = 6.0 * MM135_PITCH;
        let mm_to_px = content_w / strip_w_mm;
        let strip_h = MM135_STRIP_H * mm_to_px;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let strip_y = strips_top + (strips_avail_h - strip_h) * 0.35;
        let strip_x = 120.0;

        let count_bright = |y_mm0: f32, y_mm1: f32| -> usize {
            let y0 = (strip_y + y_mm0 * mm_to_px).round() as u32;
            let y1 = (strip_y + y_mm1 * mm_to_px).round() as u32;
            let x0 = (strip_x + 2.0 * mm_to_px).round() as u32;
            let x1 = (strip_x + (strip_w_mm - 2.0) * mm_to_px).round() as u32;
            let mut count = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = pm.pixel(x, y).unwrap();
                    if p.red() > 90 || p.green() > 90 || p.blue() > 90 {
                        count += 1;
                    }
                }
            }
            count
        };

        // Top outer margin (0.25..1.80mm) should have frame numbers & KODAK PORTRA 400 (NO RGB color patches!)
        let top_outer = count_bright(0.25, 1.80);
        assert!(
            top_outer > 200,
            "Expected edge markings in top outer margin (got {top_outer})"
        );

        // Verify NO blue RGB dot pixels appear in the top outer margin (color patches moved to bottom Slot 5)
        let mut top_blue_dots = 0usize;
        let ty0 = (strip_y + 0.15 * mm_to_px).round() as u32;
        let ty1 = (strip_y + 1.90 * mm_to_px).round() as u32;
        let tx0 = (strip_x + 1.0 * mm_to_px).round() as u32;
        let tx1 = (strip_x + (strip_w_mm - 1.0) * mm_to_px).round() as u32;
        for y in ty0..ty1 {
            for x in tx0..tx1 {
                let p = pm.pixel(x, y).unwrap();
                if p.blue() > p.red().saturating_add(40) && p.blue() > 110 {
                    top_blue_dots += 1;
                }
            }
        }
        assert_eq!(
            top_blue_dots, 0,
            "Top outer margin must NOT contain RGB color patches (found {top_blue_dots} blue pixels)"
        );

        // Top inner margin (4.80..5.50mm, 0.70mm clean rim) must remain clean dark film base (no text or barcodes!)
        let top_inner = count_bright(5.05, 5.35);
        assert_eq!(
            top_inner, 0,
            "Top inner margin between sprockets and gate must stay clean (got {top_inner} bright pixels)"
        );

        // Bottom inner margin (29.50..30.20mm, 0.70mm clean rim) must remain clean dark film base
        let bot_inner = count_bright(29.65, 29.95);
        assert_eq!(
            bot_inner, 0,
            "Bottom inner margin between gate and sprockets must stay clean (got {bot_inner} bright pixels)"
        );

        // Bottom outer margin (33.20..34.80mm) should have frame numbers, comb DX barcodes, half-frames + arrows, and RGB dots
        let bot_outer = count_bright(33.20, 34.80);
        assert!(
            bot_outer > 400,
            "Expected frame numbers, comb DX barcode, arrows & RGB dots in bottom outer margin (got {bot_outer})"
        );
    }

    #[test]
    fn iso1007_135_five_slot_layout_slide_vs_negative_and_bottom_color_patches() {
        use crate::model::FilmFormat;

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();
        let hp5 = all.iter().find(|p| p.id == "ilford-hp5-plus-400").unwrap();
        let vision3 = all.iter().find(|p| p.id == "kodak-vision3-500t").unwrap();
        let e100d = all.iter().find(|p| p.id == "kodak-e100d").unwrap();
        let double_x = all.iter().find(|p| p.id == "kodak-double-x-5222").unwrap();

        // Helper for 1-row 6-col Web2400 strip geometry (no header, no analog feel)
        let make_6x1_proj = || {
            let mut p = WsheetProject::default();
            p.format = FilmFormat::Format135;
            p.options.analog_feel = false;
            p.options.show_header_metadata = false;
            p.options.strip_render_mode = StripRenderMode::FilmBase;
            p.layout = SheetLayout {
                preset_id: "6x1".into(),
                cols: 6,
                rows: 1,
                target_frame_count: Some(6),
                cut_anchor: StripCutAnchor::Start,
            };
            p
        };

        let strip_geom_6x1 = || {
            let content_w = 2400.0 - 240.0;
            let strip_w_mm = 6.0 * MM135_PITCH;
            let mm_to_px = content_w / strip_w_mm;
            let strip_h = MM135_STRIP_H * mm_to_px;
            let strips_top = 92.0 + 18.0;
            let strips_avail_h = 3000.0 - strips_top - 86.0;
            let strip_y = strips_top + (strips_avail_h - strip_h) * 0.35;
            (120.0f32, strip_y, mm_to_px)
        };

        let count_region = |pm: &Pixmap,
                            strip_x: f32,
                            strip_y: f32,
                            mm_to_px: f32,
                            x_mm0: f32,
                            x_mm1: f32,
                            y_mm0: f32,
                            y_mm1: f32,
                            pred: &dyn Fn(PremultipliedColorU8) -> bool|
         -> usize {
            let x0 = (strip_x + x_mm0 * mm_to_px).round() as u32;
            let x1 = (strip_x + x_mm1 * mm_to_px).round() as u32;
            let y0 = (strip_y + y_mm0 * mm_to_px).round() as u32;
            let y1 = (strip_y + y_mm1 * mm_to_px).round() as u32;
            let mut n = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    if pred(pm.pixel(x, y).unwrap()) {
                        n += 1;
                    }
                }
            }
            n
        };

        let is_bright = |p: PremultipliedColorU8| p.red() > 90 || p.green() > 90 || p.blue() > 90;

        // 1. Test 38 cuts (including 2-digit cuts 28, 36, 38 -> 38A) on Color Negative (Portra 400)
        //    across both Web2400 and CatalogThumb
        let mut proj38 = WsheetProject::default();
        proj38.format = FilmFormat::Format135;
        proj38.options.analog_feel = false;
        proj38.options.show_header_metadata = false;
        proj38.options.strip_render_mode = StripRenderMode::FilmBase;
        proj38.layout = SheetLayout {
            preset_id: "6x7".into(),
            cols: 6,
            rows: 7,
            target_frame_count: Some(38),
            cut_anchor: StripCutAnchor::Start,
        };
        for p in [portra, velvia, hp5, vision3, e100d, double_x] {
            let pm_web = render_contact_sheet_pixmap(&proj38, p, &ExportResolution::Web2400).unwrap();
            assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));
            let pm_thumb =
                render_contact_sheet_pixmap(&proj38, p, &ExportResolution::CatalogThumb).unwrap();
            assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
        }

        // Verify exact 5-slot non-overlapping coordinates on Portra 400 (with 2-digit frame numbers like "28", "36", "38")
        let mut neg_proj = make_6x1_proj();
        for (i, label) in ["2", "12", "24", "28", "36", "38"].iter().enumerate() {
            neg_proj.frames.push(FrameItem {
                id: format!("f-{i}"),
                index: i,
                frame_number: (*label).to_string(),
                original_filename: format!("f{i}.jpg"),
                source_rel_path: None,
                source_abs_path: None,
                cached_preview_path: None,
                cached_source_path: None,
                source_missing: false,
                is_live_ingested: false,
                width: 360,
                height: 240,
                crop: FrameCrop::default(),
                marker: FrameMarker::default(),
                shot_date: None,
                camera: None,
                lens: None,
            });
        }
        let (sx, sy, mm) = strip_geom_6x1();
        let pm_neg = render_contact_sheet_pixmap(&neg_proj, portra, &ExportResolution::Web2400).unwrap();

        for col in 0..6 {
            let fx_mm = MM135_FRAME_GAP * 0.5 + col as f32 * MM135_PITCH;
            // Clean gutters between all 5 slots (no text/barcode collision even on "36" / "38"!)
            assert_eq!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 4.45, fx_mm + 4.90, 33.15, 34.85, &is_bright),
                0,
                "Portra col {col}: Slot 1/2 gutter must be clean"
            );
            assert_eq!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 16.15, fx_mm + 16.65, 33.15, 34.85, &is_bright),
                0,
                "Portra col {col}: Slot 2/3 gutter must be clean"
            );
            assert_eq!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 22.95, fx_mm + 23.45, 33.15, 34.85, &is_bright),
                0,
                "Portra col {col}: Slot 3/4 gutter must be clean"
            );
            // Slot 2 & Slot 4 both have comb DX barcode pixels
            assert!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 5.0, fx_mm + 16.0, 33.20, 34.80, &is_bright) > 60,
                "Portra col {col}: Slot 2 comb DX barcode missing"
            );
            assert!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 23.6, fx_mm + 32.0, 33.20, 34.80, &is_bright) > 40,
                "Portra col {col}: Slot 4 comb DX barcode missing"
            );
            // Slot 3 has upper {N}A text AND lower long horizontal arrow (───▶)
            assert!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 16.8, fx_mm + 22.8, 33.05, 34.05, &is_bright) > 15,
                "Portra col {col}: Slot 3 upper half-frame text missing"
            );
            assert!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 17.0, fx_mm + 22.6, 34.25, 34.80, &is_bright) > 15,
                "Portra col {col}: Slot 3 lower long horizontal arrow missing"
            );
            // Slot 5 has Kodak RGB dots (verify bright blue dot pixels!)
            let is_blue = |p: PremultipliedColorU8| p.blue() > p.red().saturating_add(40) && p.blue() > 110;
            assert!(
                count_region(&pm_neg, sx, sy, mm, fx_mm + 32.6, fx_mm + 35.6, 33.4, 34.6, &is_blue) > 8,
                "Portra col {col}: Slot 5 Kodak RGB blue dot missing"
            );
        }

        // 2. Slide (Fuji Velvia 50): no top color blocks, subtle Slot 2 comb DX, hollow outline pen-nib
        //    before {N}A in Slot 3, EMPTY Slot 4, FujiColorBlocks in Slot 5
        let pm_slide = render_contact_sheet_pixmap(&neg_proj, velvia, &ExportResolution::Web2400).unwrap();
        let is_cyan_or_magenta = |p: PremultipliedColorU8| {
            (p.blue() > 130 && p.green() > 130 && p.red() < 90)
                || (p.red() > 150 && p.blue() > 110 && p.green() < 110)
        };
        assert_eq!(
            count_region(&pm_slide, sx, sy, mm, 1.0, 6.0 * MM135_PITCH - 1.0, 0.15, 1.90, &is_cyan_or_magenta),
            0,
            "Slide top outer margin must NOT contain Fuji color blocks"
        );
        for col in 0..6 {
            let fx_mm = MM135_FRAME_GAP * 0.5 + col as f32 * MM135_PITCH;
            // Slot 2 restrained comb DX present
            assert!(
                count_region(&pm_slide, sx, sy, mm, fx_mm + 6.4, fx_mm + 14.4, 33.20, 34.80, &is_bright) > 30,
                "Slide col {col}: Slot 2 restrained comb DX barcode missing"
            );
            // Slot 4 must stay completely EMPTY for slides
            assert_eq!(
                count_region(&pm_slide, sx, sy, mm, fx_mm + 23.8, fx_mm + 31.8, 33.15, 34.85, &is_bright),
                0,
                "Slide col {col}: Slot 4 must be empty"
            );
            // Slot 3 hollow outline pen-nib arrow: top & bottom strokes bright, interior dark (hollow!)
            let nib_top =
                count_region(&pm_slide, sx, sy, mm, fx_mm + 17.1, fx_mm + 18.0, 33.42, 33.74, &is_bright);
            let nib_bot =
                count_region(&pm_slide, sx, sy, mm, fx_mm + 17.1, fx_mm + 18.0, 34.26, 34.58, &is_bright);
            assert!(nib_top > 3 && nib_bot > 3, "Slide col {col}: pen-nib outline strokes missing");
            let interior_px = pm_slide
                .pixel(
                    (sx + (fx_mm + 17.55) * mm).round() as u32,
                    (sy + 34.00 * mm).round() as u32,
                )
                .unwrap();
            assert!(
                interior_px.red() < 30 && interior_px.green() < 30 && interior_px.blue() < 30,
                "Slide col {col}: pen-nib arrow interior must be hollow (got {:?})",
                interior_px
            );
            // Slot 5 Fuji color blocks present
            assert!(
                count_region(&pm_slide, sx, sy, mm, fx_mm + 32.6, fx_mm + 35.6, 33.4, 34.6, &is_cyan_or_magenta)
                    > 12,
                "Slide col {col}: Slot 5 Fuji color blocks missing"
            );
        }

        // 3. Cinema Keykode: Vision3 500T has USS-128 + Keykode + Slot 5 CinemaControlBars;
        //    Double-X 5222 has USS-128 + Keykode + EMPTY Slot 5
        let pm_v3 = render_contact_sheet_pixmap(&neg_proj, vision3, &ExportResolution::Web2400).unwrap();
        let pm_dx = render_contact_sheet_pixmap(&neg_proj, double_x, &ExportResolution::Web2400).unwrap();
        let fx0 = MM135_FRAME_GAP * 0.5;
        assert!(count_region(&pm_v3, sx, sy, mm, fx0 + 5.0, fx0 + 17.8, 33.20, 34.80, &is_bright) > 60);
        assert!(count_region(&pm_v3, sx, sy, mm, fx0 + 18.6, fx0 + 32.0, 33.20, 34.80, &is_bright) > 40);
        assert!(count_region(&pm_v3, sx, sy, mm, fx0 + 32.6, fx0 + 35.6, 33.4, 34.6, &is_bright) > 15);
        assert_eq!(
            count_region(&pm_dx, sx, sy, mm, fx0 + 32.6, fx0 + 35.6, 33.4, 34.6, &is_bright),
            0,
            "Double-X 5222 has ColorPatchStyle::None so Slot 5 must stay empty"
        );
    }

    #[test]
    fn iso732_120_slim_formats_render_cleanly_at_web_and_thumb() {
        use crate::model::FilmFormat;

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();
        let hp5 = all.iter().find(|p| p.id == "ilford-hp5-plus-400").unwrap();

        // Smoke-test all 4 120 formats across Web2400 & CatalogThumb and FilmBase & ContactPrint
        for fmt in [
            FilmFormat::Format120_6x6,
            FilmFormat::Format120_6x45,
            FilmFormat::Format120_6x7,
            FilmFormat::Format120_6x9,
        ] {
            for preset in [portra, velvia, hp5] {
                for mode in [StripRenderMode::FilmBase, StripRenderMode::ContactPrint] {
                    let mut proj = WsheetProject::default();
                    proj.format = fmt.clone();
                    proj.layout = fmt.default_layout();
                    proj.options.strip_render_mode = mode;

                    let pm_web =
                        render_contact_sheet_pixmap(&proj, preset, &ExportResolution::Web2400)
                            .unwrap();
                    assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));

                    let pm_thumb =
                        render_contact_sheet_pixmap(&proj, preset, &ExportResolution::CatalogThumb)
                            .unwrap();
                    assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
                }
            }
        }

        // Verify exact slim ISO 732 rebate proportions & minimal markings on 6x6 3x1 strip
        let mut proj = WsheetProject::default();
        proj.format = FilmFormat::Format120_6x6;
        proj.options.analog_feel = false;
        proj.options.show_header_metadata = false;
        proj.options.strip_render_mode = StripRenderMode::FilmBase;
        proj.layout = SheetLayout {
            preset_id: "3x1".into(),
            cols: 3,
            rows: 1,
            target_frame_count: Some(3),
            cut_anchor: StripCutAnchor::Start,
        };
        let pm = render_contact_sheet_pixmap(&proj, portra, &ExportResolution::Web2400).unwrap();

        let content_w = 2400.0 - 240.0;
        let frame_w_mm = MM120_FRAME_H * FilmFormat::Format120_6x6.frame_aspect_ratio(); // 56.0mm
        let strip_w_mm = MM120_SIDE_PAD * 2.0 + 3.0 * frame_w_mm + 2.0 * MM120_FRAME_GAP;
        let mm_to_px = content_w / strip_w_mm;
        let strip_h = MM120_STRIP_H * mm_to_px;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let strip_y = strips_top + (strips_avail_h - strip_h) * 0.35;
        let strip_x = 120.0;

        let count_bright = |x_mm0: f32, x_mm1: f32, y_mm0: f32, y_mm1: f32| -> usize {
            let x0 = (strip_x + x_mm0 * mm_to_px).round() as u32;
            let x1 = (strip_x + x_mm1 * mm_to_px).round() as u32;
            let y0 = (strip_y + y_mm0 * mm_to_px).round() as u32;
            let y1 = (strip_y + y_mm1 * mm_to_px).round() as u32;
            let mut n = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = pm.pixel(x, y).unwrap();
                    if p.red() > 90 || p.green() > 90 || p.blue() > 90 {
                        n += 1;
                    }
                }
            }
            n
        };

        for col in 0..3 {
            let fx_mm = MM120_SIDE_PAD + col as f32 * (frame_w_mm + MM120_FRAME_GAP);
            // Top slim rebate (0.35..2.40mm): film name + right-aligned batch number (41, 42, 43)
            assert!(
                count_bright(fx_mm + 6.0, fx_mm + 36.0, 0.35, 2.40) > 40,
                "120 col {col}: top slim rebate film label missing"
            );
            assert!(
                count_bright(fx_mm + frame_w_mm - 7.0, fx_mm + frame_w_mm - 1.5, 0.35, 2.40) > 10,
                "120 col {col}: top slim rebate right-aligned batch number missing"
            );
            // Bottom slim rebate (59.10..61.10mm): centered ▸ N ONLY
            assert!(
                count_bright(fx_mm + 24.0, fx_mm + 32.0, 59.10, 61.10) > 15,
                "120 col {col}: bottom slim rebate centered ▸ N missing"
            );
            // Outer bottom regions stay clean (NO DX barcodes, NO 1A half-frame indices, NO color patches)
            assert_eq!(
                count_bright(fx_mm + 3.0, fx_mm + 20.0, 59.10, 61.10),
                0,
                "120 col {col}: bottom left region must stay clean"
            );
            assert_eq!(
                count_bright(fx_mm + 36.0, fx_mm + 54.0, 59.10, 61.10),
                0,
                "120 col {col}: bottom right region must stay clean (no 1A / color patches)"
            );
            // Inter-frame boundary ▸ between adjacent frames
            if col + 1 < 3 {
                assert!(
                    count_bright(
                        fx_mm + frame_w_mm + 0.5,
                        fx_mm + frame_w_mm + MM120_FRAME_GAP - 0.5,
                        59.50,
                        60.70,
                    ) > 4,
                    "120 col {col}: inter-frame boundary triangle missing"
                );
            }
        }
    }

    #[test]
    fn blank_rebate_hides_markings_and_all_patch_and_barcode_styles_render() {
        let mut project = WsheetProject::default();
        project.options.analog_feel = false;
        project.options.show_header_metadata = false;
        project.options.show_blank_rebate_numbers = false;
        project.options.strip_render_mode = StripRenderMode::FilmBase;
        project.layout = SheetLayout {
            preset_id: "6x1".into(),
            cols: 6,
            rows: 1,
            target_frame_count: Some(6),
            cut_anchor: StripCutAnchor::Start,
        };
        project.recompute_stats();

        let all = builtin_presets();
        let aerocolor = all
            .iter()
            .find(|p| p.id == "kodak-aerocolor-iv-2460")
            .unwrap();
        let pm_blank =
            render_contact_sheet_pixmap(&project, aerocolor, &ExportResolution::Web2400).unwrap();

        let content_w = 2400.0 - 240.0;
        let strip_w_mm = 6.0 * MM135_PITCH;
        let mm_to_px = content_w / strip_w_mm;
        let strip_h = MM135_STRIP_H * mm_to_px;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let strip_y = strips_top + (strips_avail_h - strip_h) * 0.35;
        let strip_x = 120.0;

        let mut blank_bright = 0usize;
        for &(ym0, ym1) in &[(0.35f32, 1.75f32), (33.25f32, 34.70f32)] {
            let y0 = (strip_y + ym0 * mm_to_px).round() as u32;
            let y1 = (strip_y + ym1 * mm_to_px).round() as u32;
            let x0 = (strip_x + 2.0 * mm_to_px).round() as u32;
            let x1 = (strip_x + (strip_w_mm - 2.0) * mm_to_px).round() as u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = pm_blank.pixel(x, y).unwrap();
                    if p.red() > 80 || p.green() > 80 || p.blue() > 80 {
                        blank_bright += 1;
                    }
                }
            }
        }
        assert_eq!(
            blank_bright, 0,
            "Blank rebate with show_blank_rebate_numbers=false should not draw outer markings (got {blank_bright})"
        );

        // Smoke-test rendering across FujiColorBlocks, CinemaControlBars, IlfordBoldSans, and ContactPrint mode
        for id in [
            "fuji-superia-400",
            "kodak-vision3-500t",
            "ilford-hp5-plus-400",
            "kodak-e100d",
        ] {
            let p = all.iter().find(|x| x.id == id).unwrap();
            let pm1 = render_contact_sheet_pixmap(&project, p, &ExportResolution::CatalogThumb)
                .unwrap();
            assert_eq!((pm1.width(), pm1.height()), (600, 750));

            let mut cp_proj = project.clone();
            cp_proj.options.strip_render_mode = StripRenderMode::ContactPrint;
            let pm2 = render_contact_sheet_pixmap(&cp_proj, p, &ExportResolution::CatalogThumb)
                .unwrap();
            assert_eq!((pm2.width(), pm2.height()), (600, 750));
        }
    }

    fn make_test_frames(count: usize) -> Vec<FrameItem> {
        (0..count)
            .map(|i| FrameItem {
                id: format!("f-{}", i + 1),
                index: i,
                frame_number: format!("{}", i + 1),
                original_filename: format!("IMG_{:04}.jpg", i + 1),
                source_rel_path: None,
                source_abs_path: None,
                cached_preview_path: None,
                cached_source_path: None,
                source_missing: false,
                is_live_ingested: false,
                width: 360,
                height: 240,
                crop: FrameCrop::default(),
                marker: FrameMarker::default(),
                shot_date: None,
                camera: None,
                lens: None,
            })
            .collect()
    }

    #[test]
    fn compute_cut_markings_from_here_emits_single_split_without_duplicates() {
        let mut project = WsheetProject::default();
        project.shot_dates = vec!["2026-12-10".into()];
        project.shot_date = "2026-12-10".into();
        project.cameras = vec!["Leica M6".into()];
        project.lenses = vec!["35mm f/2 Summicron".into()];
        project.frames = make_test_frames(36);

        // Apply "FROM HERE →" change starting at 15th frame (index 14) through 36th frame (index 35)
        for frame in &mut project.frames[14..] {
            frame.shot_date = Some("2026-12-14".into());
            frame.camera = Some("Nikon FM2".into());
        }

        let markings = compute_cut_markings(&project);
        assert_eq!(markings.len(), 1, "Expected exactly 1 Split with zero duplicates on 15..35");
        assert_eq!(markings[0].frame_index, 14);
        assert_eq!(markings[0].frame_id, "f-15");
        assert_eq!(markings[0].kind, CutMarkingKind::Split);
        assert_eq!(markings[0].label, "12/14 · Nikon FM2 →");
        assert_eq!(markings[0].color, MarkerColor::Amber);
        assert!(!markings[0].is_manual);
        assert_eq!(markings[0].manual_marker_id, None);
    }

    #[test]
    fn compute_cut_markings_isolated_single_cut_emits_tick_without_false_split_on_return() {
        let mut project = WsheetProject::default();
        project.shot_dates = vec!["2026-12-10".into()];
        project.shot_date = "2026-12-10".into();
        project.cameras = vec!["Leica M6".into()];
        project.lenses = vec!["35mm f/2 Summicron".into()];
        project.frames = make_test_frames(36);

        // Single isolated override on 8th frame (index 7)
        project.frames[7].lens = Some("28mm".into());

        let markings = compute_cut_markings(&project);
        assert_eq!(
            markings.len(),
            1,
            "Expected exactly 1 Tick at index 7 and zero false split on index 8"
        );
        assert_eq!(markings[0].frame_index, 7);
        assert_eq!(markings[0].frame_id, "f-8");
        assert_eq!(markings[0].kind, CutMarkingKind::Tick);
        assert_eq!(markings[0].label, "28mm");
        assert_eq!(markings[0].color, MarkerColor::Amber);
        assert!(!markings[0].is_manual);

        // Multi-year dates switch to YY/MM/DD format
        let mut multi_yr = WsheetProject::default();
        multi_yr.shot_dates = vec!["2025-12-31".into()];
        multi_yr.shot_date = "2025-12-31".into();
        multi_yr.cameras = vec!["Leica M6".into()];
        multi_yr.lenses = vec!["35mm".into()];
        multi_yr.frames = make_test_frames(6);
        for f in &mut multi_yr.frames[3..] {
            f.shot_date = Some("2026-01-02".into());
        }
        let my_markings = compute_cut_markings(&multi_yr);
        assert_eq!(my_markings.len(), 1);
        assert_eq!(my_markings[0].kind, CutMarkingKind::Split);
        assert_eq!(my_markings[0].label, "26/01/02 →");
    }

    #[test]
    fn compute_cut_markings_effective_default_parity_and_return_to_default() {
        // 1. All-default roll (None on all cuts) emits 0 markings
        let mut project = WsheetProject::default();
        project.shot_dates = vec!["2026-12-10".into()];
        project.cameras = vec!["Leica M6".into()];
        project.lenses = vec!["35mm f/2 Summicron".into()];
        project.frames = make_test_frames(15);
        project.recompute_stats();

        assert!(
            compute_cut_markings(&project).is_empty(),
            "All-default roll should emit 0 markings"
        );

        // 2. Switching to override on cuts 5..10 (indices 4..=9) and returning to None (roll default)
        // on cuts 11..15 (indices 10..=14) emits exactly 2 Split markings (index 4 and index 10)
        for frame in &mut project.frames[4..10] {
            frame.shot_date = Some("2026-12-14".into());
            frame.camera = Some("Nikon FM2".into());
            frame.lens = Some("50mm f/1.4".into());
        }
        project.recompute_stats();

        let markings = compute_cut_markings(&project);
        assert_eq!(
            markings.len(),
            2,
            "Expected exactly 2 Split markings (override at index 4, return to default at index 10)"
        );
        assert_eq!(markings[0].frame_index, 4);
        assert_eq!(markings[0].frame_id, "f-5");
        assert_eq!(markings[0].kind, CutMarkingKind::Split);
        assert_eq!(markings[0].label, "12/14 · Nikon FM2 · 50mm f/1.4 →");
        assert!(!markings[0].is_manual);

        assert_eq!(markings[1].frame_index, 10);
        assert_eq!(markings[1].frame_id, "f-11");
        assert_eq!(markings[1].kind, CutMarkingKind::Split);
        assert_eq!(markings[1].label, "12/10 · Leica M6 · 35mm f/2 Summicron →");
        assert!(!markings[1].is_manual);

        // 3. Non-chronological default date at shot_dates[0] (["2026-12-14", "2026-12-10"])
        // uses "2026-12-14" as default baseline accurately
        let mut promoted = WsheetProject::default();
        promoted.shot_dates = vec!["2026-12-14".into(), "2026-12-10".into()];
        promoted.cameras = vec!["Leica M6".into()];
        promoted.lenses = vec!["35mm f/2 Summicron".into()];
        promoted.frames = make_test_frames(15);
        // Explicitly setting cuts 1..4 to "2026-12-14" normalizes to None (default baseline)
        for frame in &mut promoted.frames[0..4] {
            frame.shot_date = Some("2026-12-14".into());
        }
        for frame in &mut promoted.frames[4..10] {
            frame.shot_date = Some("2026-12-10".into());
        }
        promoted.recompute_stats();

        assert_eq!(promoted.shot_dates[0], "2026-12-14");
        let promoted_markings = compute_cut_markings(&promoted);
        assert_eq!(promoted_markings.len(), 2);
        assert_eq!(promoted_markings[0].frame_index, 4);
        assert_eq!(promoted_markings[0].kind, CutMarkingKind::Split);
        assert_eq!(promoted_markings[0].label, "12/10 →");
        assert_eq!(promoted_markings[1].frame_index, 10);
        assert_eq!(promoted_markings[1].kind, CutMarkingKind::Split);
        assert_eq!(promoted_markings[1].label, "12/14 →");
    }

    #[test]
    fn compute_cut_markings_toggle_off_hides_all_markings() {
        let mut project = WsheetProject::default();
        project.options.analog_feel = false;
        project.shot_dates = vec!["2026-12-10".into()];
        project.shot_date = "2026-12-10".into();
        project.cameras = vec!["Leica M6".into()];
        project.lenses = vec!["35mm".into()];
        project.frames = make_test_frames(18);
        let mut baseline_clean = project.clone();
        baseline_clean.options.show_split_and_cut_marks = true;

        project.frames[7].lens = Some("28mm".into());
        for frame in &mut project.frames[12..] {
            frame.shot_date = Some("2026-12-14".into());
        }
        project.split_markers.push(SplitMarker {
            id: "sm-ko".into(),
            before_frame_id: "f-4".into(),
            label: "성수동 → 을지로".into(),
            color: MarkerColor::Red,
            seed: 42,
        });

        assert_eq!(compute_cut_markings(&project).len(), 3);

        project.options.show_split_and_cut_marks = false;
        assert!(compute_cut_markings(&project).is_empty());

        // Rendering with toggle off must match a clean sheet without markings pixel-for-pixel
        let preset = builtin_presets()
            .into_iter()
            .find(|p| p.id == "kodak-portra-400")
            .unwrap();
        let pm_hidden =
            render_contact_sheet_pixmap(&project, &preset, &ExportResolution::CatalogThumb)
                .unwrap();
        let pm_clean =
            render_contact_sheet_pixmap(&baseline_clean, &preset, &ExportResolution::CatalogThumb)
                .unwrap();
        assert_eq!(pm_hidden.data(), pm_clean.data());
    }

    #[test]
    fn manual_korean_split_marker_and_tick_render_across_surfaces_and_resolutions() {
        let font_mono = FontRef::try_from_slice(FONT_MONO).unwrap();
        assert_ne!(
            font_mono.glyph_id('→'),
            GlyphId(0),
            "JetBrainsMono should include right arrow glyph U+2192"
        );

        let mut project = WsheetProject::default();
        project.shot_dates = vec!["2026-12-10".into()];
        project.shot_date = "2026-12-10".into();
        project.cameras = vec!["Leica M6".into()];
        project.lenses = vec!["35mm f/2 Summicron".into()];
        project.frames = make_test_frames(24);
        // Single-cut isolated tick on index 7
        project.frames[7].lens = Some("28mm".into());
        // From-here split on index 14..23
        for frame in &mut project.frames[14..] {
            frame.shot_date = Some("2026-12-14".into());
            frame.camera = Some("Nikon FM2".into());
        }
        // Manual Korean split marker on index 3 (mid-strip) and index 6 (col 0 of row 1)
        project.split_markers.push(SplitMarker {
            id: "sm-seoul".into(),
            before_frame_id: "f-4".into(),
            label: "성수동 → 을지로".into(),
            color: MarkerColor::Red,
            seed: 2026,
        });
        project.split_markers.push(SplitMarker {
            id: "sm-row1".into(),
            before_frame_id: "f-7".into(),
            label: "야간 스냅".into(),
            color: MarkerColor::White,
            seed: 777,
        });
        project.recompute_stats();

        let markings = compute_cut_markings(&project);
        assert_eq!(markings.len(), 4);
        assert_eq!(markings[0].label, "성수동 → 을지로");
        assert!(markings[0].is_manual);

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();

        // Darkroom surface (Portra 400) — Web2400 & CatalogThumb
        project.options.surface = SheetSurface::Darkroom;
        let pm_dark_web =
            render_contact_sheet_pixmap(&project, portra, &ExportResolution::Web2400).unwrap();
        assert_eq!((pm_dark_web.width(), pm_dark_web.height()), (2400, 3000));
        let pm_dark_thumb =
            render_contact_sheet_pixmap(&project, portra, &ExportResolution::CatalogThumb).unwrap();
        assert_eq!((pm_dark_thumb.width(), pm_dark_thumb.height()), (600, 750));

        // Verify red split line pixels actually appeared on Darkroom Web2400
        let mut red_wax_pixels = 0usize;
        for y in 200..2600 {
            for x in 100..2300 {
                let p = pm_dark_web.pixel(x, y).unwrap();
                if p.red() > 170 && p.green() < 110 && p.blue() < 110 {
                    red_wax_pixels += 1;
                }
            }
        }
        assert!(
            red_wax_pixels > 200,
            "Expected red grease-pencil split line & label pixels on Darkroom sheet (got {red_wax_pixels})"
        );

        // MattePaper surface (Portra 400) — Web2400 & CatalogThumb
        project.options.surface = SheetSurface::MattePaper;
        let pm_matte_web =
            render_contact_sheet_pixmap(&project, portra, &ExportResolution::Web2400).unwrap();
        assert_eq!((pm_matte_web.width(), pm_matte_web.height()), (2400, 3000));
        let pm_matte_thumb =
            render_contact_sheet_pixmap(&project, portra, &ExportResolution::CatalogThumb).unwrap();
        assert_eq!((pm_matte_thumb.width(), pm_matte_thumb.height()), (600, 750));

        // Slide 5000K Lightbox surface (Fuji Velvia 50) — Web2400 & CatalogThumb
        let pm_slide_web =
            render_contact_sheet_pixmap(&project, velvia, &ExportResolution::Web2400).unwrap();
        assert_eq!((pm_slide_web.width(), pm_slide_web.height()), (2400, 3000));
        let pm_slide_thumb =
            render_contact_sheet_pixmap(&project, velvia, &ExportResolution::CatalogThumb).unwrap();
        assert_eq!((pm_slide_thumb.width(), pm_slide_thumb.height()), (600, 750));
    }

    #[test]
    fn ks1870_sprockets_and_panoramic_xpan_6x12_6x17_render_cleanly() {
        use crate::model::FilmFormat;

        // Verify authentic KS-1870 slim vertical sprocket proportions
        assert_eq!(MM135_PERF_W, 1.98);
        assert_eq!(MM135_PERF_H, 2.80);
        assert_eq!(MM135_TOP_PERF_Y, 2.00);
        assert!((MM135_BOT_PERF_Y - 30.20).abs() < 1e-4);
        assert_eq!(MM135_XPAN_PITCH, 66.5);

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();
        let hp5 = all.iter().find(|p| p.id == "ilford-hp5-plus-400").unwrap();
        let vision3 = all.iter().find(|p| p.id == "kodak-vision3-500t").unwrap();

        // 1. Format135Xpan: full 21 frames (3x7) and truncated 10 frames (3+3+3+1)
        for frame_count in [21usize, 10usize] {
            for preset in [portra, velvia, hp5, vision3] {
                let mut proj = WsheetProject::default();
                proj.format = FilmFormat::Format135Xpan;
                proj.layout = FilmFormat::Format135Xpan.default_layout();
                proj.frames = make_test_frames(frame_count);
                proj.recompute_stats();

                if frame_count == 21 {
                    assert_eq!(proj.layout.total_rows_for(frame_count), 7);
                    assert_eq!(proj.layout.row_cols_for(6, frame_count), 3);
                } else {
                    assert_eq!(proj.layout.total_rows_for(frame_count), 4);
                    assert_eq!(proj.layout.row_cols_for(3, frame_count), 1);
                }

                let pm_web =
                    render_contact_sheet_pixmap(&proj, preset, &ExportResolution::Web2400).unwrap();
                assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));

                let pm_thumb =
                    render_contact_sheet_pixmap(&proj, preset, &ExportResolution::CatalogThumb)
                        .unwrap();
                assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
            }
        }

        // Verify XPan 65mm non-overlapping 5-slot layout & dual top rebate (Portra, Velvia, Vision3)
        let mut xpan_3x1 = WsheetProject::default();
        xpan_3x1.format = FilmFormat::Format135Xpan;
        xpan_3x1.options.analog_feel = false;
        xpan_3x1.options.show_header_metadata = false;
        xpan_3x1.options.strip_render_mode = StripRenderMode::FilmBase;
        xpan_3x1.layout = SheetLayout {
            preset_id: "3x1".into(),
            cols: 3,
            rows: 1,
            target_frame_count: Some(3),
            cut_anchor: StripCutAnchor::Start,
        };
        xpan_3x1.frames = make_test_frames(3);
        xpan_3x1.recompute_stats();

        let content_w = 2400.0 - 240.0;
        let strip_w_mm = 3.0 * MM135_XPAN_PITCH;
        let mm = content_w / strip_w_mm;
        let strip_h = MM135_STRIP_H * mm;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let sy = strips_top + (strips_avail_h - strip_h) * 0.35;
        let sx = 120.0f32;

        let count_region = |pm: &Pixmap,
                            x_mm0: f32,
                            x_mm1: f32,
                            y_mm0: f32,
                            y_mm1: f32,
                            pred: &dyn Fn(PremultipliedColorU8) -> bool|
         -> usize {
            let x0 = (sx + x_mm0 * mm).round() as u32;
            let x1 = (sx + x_mm1 * mm).round() as u32;
            let y0 = (sy + y_mm0 * mm).round() as u32;
            let y1 = (sy + y_mm1 * mm).round() as u32;
            let mut n = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    if pred(pm.pixel(x, y).unwrap()) {
                        n += 1;
                    }
                }
            }
            n
        };
        let is_bright = |p: PremultipliedColorU8| p.red() > 90 || p.green() > 90 || p.blue() > 90;
        let is_blue =
            |p: PremultipliedColorU8| p.blue() > p.red().saturating_add(40) && p.blue() > 110;

        let pm_xpan_neg =
            render_contact_sheet_pixmap(&xpan_3x1, portra, &ExportResolution::Web2400).unwrap();
        let pm_xpan_slide =
            render_contact_sheet_pixmap(&xpan_3x1, velvia, &ExportResolution::Web2400).unwrap();
        let pm_xpan_v3 =
            render_contact_sheet_pixmap(&xpan_3x1, vision3, &ExportResolution::Web2400).unwrap();

        for col in 0..3 {
            let fx_mm = MM135_XPAN_FRAME_GAP * 0.5 + col as f32 * MM135_XPAN_PITCH;
            // Top outer margin: left primary label AND right secondary code both present
            assert!(
                count_region(&pm_xpan_neg, fx_mm + 6.0, fx_mm + 34.0, 0.25, 1.80, &is_bright) > 40,
                "XPan col {col}: top left primary label missing"
            );
            assert!(
                count_region(&pm_xpan_neg, fx_mm + 37.5, fx_mm + 60.0, 0.25, 1.80, &is_bright) > 15,
                "XPan col {col}: top right secondary code missing"
            );
            // Bottom 5-slot gutters stay clean on XPan Color Negative
            assert_eq!(
                count_region(&pm_xpan_neg, fx_mm + 29.7, fx_mm + 30.3, 33.15, 34.85, &is_bright),
                0,
                "XPan col {col}: Slot 2/3 gutter must stay clean"
            );
            assert_eq!(
                count_region(&pm_xpan_neg, fx_mm + 36.7, fx_mm + 37.3, 33.15, 34.85, &is_bright),
                0,
                "XPan col {col}: Slot 3/4 gutter must stay clean"
            );
            // Slot 2, Slot 3, Slot 4, and Slot 5 (Kodak RGB blue dot) all present
            assert!(
                count_region(&pm_xpan_neg, fx_mm + 5.0, fx_mm + 29.5, 33.20, 34.80, &is_bright) > 100
            );
            assert!(
                count_region(&pm_xpan_neg, fx_mm + 30.5, fx_mm + 36.5, 33.05, 34.80, &is_bright) > 25
            );
            assert!(
                count_region(&pm_xpan_neg, fx_mm + 37.5, fx_mm + 60.5, 33.20, 34.80, &is_bright) > 100
            );
            assert!(
                count_region(&pm_xpan_neg, fx_mm + 61.6, fx_mm + 64.6, 33.4, 34.6, &is_blue) > 8
            );
            // Slide XPan: Slot 2 restrained DX (10..24), Slot 4 empty (37.5..60.5)
            assert!(
                count_region(&pm_xpan_slide, fx_mm + 10.0, fx_mm + 24.0, 33.20, 34.80, &is_bright)
                    > 40
            );
            assert_eq!(
                count_region(&pm_xpan_slide, fx_mm + 37.7, fx_mm + 60.3, 33.15, 34.85, &is_bright),
                0,
                "XPan slide col {col}: Slot 4 must stay empty"
            );
            // Cinema XPan: USS-128 (5..24), Keykode text (26.2..58.0), color bars (61.6..64.6)
            assert!(
                count_region(&pm_xpan_v3, fx_mm + 5.0, fx_mm + 24.0, 33.20, 34.80, &is_bright) > 80
            );
            assert!(
                count_region(&pm_xpan_v3, fx_mm + 26.0, fx_mm + 58.0, 33.20, 34.80, &is_bright) > 40
            );
            assert!(
                count_region(&pm_xpan_v3, fx_mm + 61.6, fx_mm + 64.6, 33.4, 34.6, &is_bright) > 15
            );
        }

        // 2. Format120_6x12 (6 frames / 1x6) & Format120_6x17 (4 frames / 1x4)
        for (fmt, frame_count, expected_rows) in [
            (FilmFormat::Format120_6x12, 6usize, 6usize),
            (FilmFormat::Format120_6x17, 4usize, 4usize),
        ] {
            for preset in [portra, velvia, hp5] {
                for mode in [StripRenderMode::FilmBase, StripRenderMode::ContactPrint] {
                    let mut proj = WsheetProject::default();
                    proj.format = fmt.clone();
                    proj.layout = fmt.default_layout();
                    proj.options.strip_render_mode = mode;
                    proj.frames = make_test_frames(frame_count);
                    proj.recompute_stats();

                    assert_eq!(proj.layout.cols, 1);
                    assert_eq!(proj.layout.total_rows_for(frame_count), expected_rows);

                    let pm_web =
                        render_contact_sheet_pixmap(&proj, preset, &ExportResolution::Web2400)
                            .unwrap();
                    assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));

                    let pm_thumb =
                        render_contact_sheet_pixmap(&proj, preset, &ExportResolution::CatalogThumb)
                            .unwrap();
                    assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
                }
            }
        }
    }

    #[test]
    fn compute_cut_markings_date_notes_truncation_manual_priority_and_render() {
        use crate::model::DateSessionEntry;

        // 1. Verify ellipsis U+2026 resolves cleanly to a non-missing glyph
        let font_hand_reg = FontRef::try_from_slice(FONT_HAND_REG).unwrap();
        let font_mono = FontRef::try_from_slice(FONT_MONO).unwrap();
        let (ellipsis_font, _, _) =
            resolve_marking_char_font('…', &font_hand_reg, &font_mono, 24.0);
        let has_ellipsis = ellipsis_font.glyph_id('…') != GlyphId(0)
            || get_cjk_fallback_font()
                .map(|fb| fb.glyph_id('…') != GlyphId(0))
                .unwrap_or(false);
        assert!(has_ellipsis, "Ellipsis glyph U+2026 must resolve cleanly");

        // 2. Unicode-safe truncation helper for Korean (> 18 chars)
        assert_eq!(truncate_date_note("  제주 협재  ", 18), "제주 협재");
        let long_korean = "제주 애월 한담해변 노을 산책과 바닷가 필름 기록";
        let truncated = truncate_date_note(long_korean, 18);
        assert_eq!(truncated.chars().count(), 18);
        assert!(truncated.ends_with('…'));
        assert_eq!(truncated, "제주 애월 한담해변 노을 산책과…");

        // 3. Auto split when date changes includes "12/14 · 제주 협재 →";
        //    isolated single cut includes truncated long note without arrow;
        //    manual SplitMarker with non-empty label prioritizes manual label without duplicating date note;
        //    manual SplitMarker with empty label keeps automatic date note.
        let mut project = WsheetProject::default();
        project.shot_dates = vec!["2026-12-10".into(), "2026-12-14".into(), "2026-12-16".into(), "2026-12-18".into(), "2026-12-20".into()];
        project.cameras = vec!["Leica M6".into()];
        project.lenses = vec!["35mm f/2 Summicron".into()];
        project.date_entries.insert(
            "2026-12-14".into(),
            DateSessionEntry {
                note: "제주 협재".into(),
                lat: None,
                lng: None,
            },
        );
        project.date_entries.insert(
            "2026-12-16".into(),
            DateSessionEntry {
                note: long_korean.into(),
                lat: None,
                lng: None,
            },
        );
        project.date_entries.insert(
            "2026-12-18".into(),
            DateSessionEntry {
                note: "성수동 자동메모".into(),
                lat: None,
                lng: None,
            },
        );
        project.date_entries.insert(
            "2026-12-20".into(),
            DateSessionEntry {
                note: "북촌 한옥마을".into(),
                lat: None,
                lng: None,
            },
        );
        project.frames = make_test_frames(24);

        // Auto split at index 4..=9 -> "12/14 · 제주 협재 →"
        for frame in &mut project.frames[4..10] {
            frame.shot_date = Some("2026-12-14".into());
        }
        // Single-cut isolated tick at index 10 -> "12/16 · 제주 애월 한담해변 노을 산책과…"
        project.frames[10].shot_date = Some("2026-12-16".into());
        // Return to 12/14 at index 11 so index 10 stays isolated
        project.frames[11].shot_date = Some("2026-12-14".into());
        // Manual SplitMarker with non-empty label at index 12..=17 (date changes to 12/18)
        for frame in &mut project.frames[12..18] {
            frame.shot_date = Some("2026-12-18".into());
        }
        project.split_markers.push(SplitMarker {
            id: "sm-manual-prio".into(),
            before_frame_id: "f-13".into(),
            label: "성수동 야간".into(),
            color: MarkerColor::Red,
            seed: 101,
        });
        // Manual SplitMarker with empty label at index 18..=23 (date changes to 12/20) -> keeps auto date note
        for frame in &mut project.frames[18..24] {
            frame.shot_date = Some("2026-12-20".into());
        }
        project.split_markers.push(SplitMarker {
            id: "sm-manual-empty".into(),
            before_frame_id: "f-19".into(),
            label: "   ".into(),
            color: MarkerColor::Amber,
            seed: 202,
        });
        project.recompute_stats();

        let markings = compute_cut_markings(&project);
        assert_eq!(markings.len(), 4);

        assert_eq!(markings[0].frame_index, 4);
        assert_eq!(markings[0].kind, CutMarkingKind::Split);
        assert_eq!(markings[0].label, "12/14 · 제주 협재 →");
        assert!(!markings[0].is_manual);

        assert_eq!(markings[1].frame_index, 10);
        assert_eq!(markings[1].kind, CutMarkingKind::Tick);
        assert_eq!(markings[1].label, "12/16 · 제주 애월 한담해변 노을 산책과…");
        assert!(!markings[1].is_manual);

        assert_eq!(markings[2].frame_index, 12);
        assert_eq!(markings[2].kind, CutMarkingKind::Split);
        assert_eq!(markings[2].label, "성수동 야간 · 12/18 →");
        assert!(!markings[2].label.contains("성수동 자동메모"));
        assert!(markings[2].is_manual);

        assert_eq!(markings[3].frame_index, 18);
        assert_eq!(markings[3].kind, CutMarkingKind::Split);
        assert_eq!(markings[3].label, "12/20 · 북촌 한옥마을 →");
        assert!(markings[3].is_manual);

        // 4. Rendering a contact sheet with Korean date note & truncated ellipsis split markings succeeds cleanly
        let preset = builtin_presets()
            .into_iter()
            .find(|p| p.id == "kodak-portra-400")
            .unwrap();
        let pm = render_contact_sheet_pixmap(&project, &preset, &ExportResolution::Web2400)
            .unwrap();
        assert_eq!((pm.width(), pm.height()), (2400, 3000));
    }

    #[test]
    fn paper_texture_renders_distinct_backgrounds_across_all_three_surfaces() {
        let presets = builtin_presets();
        let portra = presets
            .iter()
            .find(|p| p.id == "kodak-portra-400")
            .unwrap();
        let velvia = presets
            .iter()
            .find(|p| p.id == "fuji-velvia-50")
            .unwrap();

        let cases: [(&str, SheetSurface, &FilmStockPreset); 3] = [
            ("Darkroom", SheetSurface::Darkroom, portra),
            ("MattePaper", SheetSurface::MattePaper, portra),
            ("Slide Lightbox", SheetSurface::Darkroom, velvia),
        ];

        for (label, surface, preset) in cases {
            let mut clean_proj = WsheetProject::default();
            clean_proj.film_stock_id = preset.id.clone();
            clean_proj.options.surface = surface.clone();
            clean_proj.options.show_header_metadata = false;
            clean_proj.options.paper_texture = false;

            let mut textured_proj = clean_proj.clone();
            textured_proj.options.paper_texture = true;

            let pm_clean = render_contact_sheet_pixmap(
                &clean_proj,
                preset,
                &ExportResolution::CatalogThumb,
            )
            .unwrap();
            let pm_tex = render_contact_sheet_pixmap(
                &textured_proj,
                preset,
                &ExportResolution::CatalogThumb,
            )
            .unwrap();

            assert_eq!((pm_clean.width(), pm_clean.height()), (600, 750));
            assert_eq!((pm_tex.width(), pm_tex.height()), (600, 750));

            // Sample top margin band (y: 0..45) which is pure sheet surface background
            let w = pm_clean.width() as usize;
            let sample_count = w * 45;
            let mut diff_pixels = 0usize;
            let mut total_abs_delta = 0u64;
            for i in 0..sample_count {
                let c = pm_clean.pixels()[i];
                let t = pm_tex.pixels()[i];
                let d = (c.red() as i32 - t.red() as i32).abs()
                    + (c.green() as i32 - t.green() as i32).abs()
                    + (c.blue() as i32 - t.blue() as i32).abs();
                if d > 0 {
                    diff_pixels += 1;
                    total_abs_delta += d as u64;
                }
            }

            assert!(
                diff_pixels > sample_count / 2,
                "{label}: expected paper_texture=true to visibly modify background pixels (changed {diff_pixels}/{sample_count})"
            );
            assert!(
                total_abs_delta > sample_count as u64 * 2,
                "{label}: expected measurable tonal/grain variance (total_abs_delta={total_abs_delta})"
            );
        }
    }

    #[test]
    fn detect_edge_burn_accuracy_on_half_burned_dark_and_all_white_images() {
        let w = 360u32;
        let h = 240u32;
        let burn_w = (w as f32 * 0.45).round() as u32;

        // 1. Half-burned image: left 45% warm white (#FAF8F4), right 55% dark scene
        let half_burned: RgbImage = ImageBuffer::from_fn(w, h, |x, y| {
            if x < burn_w {
                Rgb([250, 248, 244])
            } else {
                Rgb([
                    (28 + (x % 17)) as u8,
                    (32 + (y % 15)) as u8,
                    (40 + ((x + y) % 13)) as u8,
                ])
            }
        });
        let leader_ratio = detect_edge_burn_from_rgb(&half_burned, true);
        let tail_ratio = detect_edge_burn_from_rgb(&half_burned, false);
        assert!(
            (0.40..=0.50).contains(&leader_ratio),
            "Expected leader_ratio in 0.40..=0.50, got {leader_ratio}"
        );
        assert_eq!(tail_ratio, 0.0, "Expected tail_ratio == 0.0 on left-burned image");

        // Verify detect_roll_burn_bleed end-to-end via cached preview / disk image
        let tmp = tempfile::tempdir().unwrap();
        let burned_path = tmp.path().join("frame_01_burned.png");
        let dark_path = tmp.path().join("frame_02_dark.png");
        half_burned.save(&burned_path).unwrap();

        // 2. Normal dark image -> 0.0 on both sides
        let dark_img: RgbImage = ImageBuffer::from_fn(w, h, |x, y| {
            Rgb([
                (26 + (x % 20)) as u8,
                (30 + (y % 20)) as u8,
                (36 + ((x + y) % 20)) as u8,
            ])
        });
        dark_img.save(&dark_path).unwrap();
        assert_eq!(detect_edge_burn_from_rgb(&dark_img, true), 0.0);
        assert_eq!(detect_edge_burn_from_rgb(&dark_img, false), 0.0);

        // 3. All-white (>95%) image -> protected, returns 0.0 on both sides
        let all_white: RgbImage = ImageBuffer::from_fn(w, h, |_, _| Rgb([250, 248, 244]));
        assert_eq!(detect_edge_burn_from_rgb(&all_white, true), 0.0);
        assert_eq!(detect_edge_burn_from_rgb(&all_white, false), 0.0);

        // 4. Thin white border (<5%) -> protected, returns 0.0
        let thin_border: RgbImage = ImageBuffer::from_fn(w, h, |x, _| {
            if x < 10 {
                Rgb([250, 248, 244])
            } else {
                Rgb([30, 32, 38])
            }
        });
        assert_eq!(detect_edge_burn_from_rgb(&thin_border, true), 0.0);

        // 5. End-to-end roll detection with 2 frames (frame 0 half-burned, frame 1 dark)
        let mut project = WsheetProject::default();
        let f0 = import_disk_frame(&burned_path, None, tmp.path(), 0).unwrap();
        let f1 = import_disk_frame(&dark_path, None, tmp.path(), 1).unwrap();
        project.frames = vec![f0, f1];
        project.recompute_stats();

        let detected = detect_roll_burn_bleed(&project);
        assert!(
            (0.40..=0.50).contains(&detected.leader_ratio),
            "Expected roll leader_ratio in 0.40..=0.50, got {}",
            detected.leader_ratio
        );
        assert_eq!(detected.tail_ratio, 0.0);
    }

    #[test]
    fn burn_bleed_brightens_rebate_pixels_and_end_anchor_right_aligns_first_strip() {
        let tmp = tempfile::tempdir().unwrap();
        let w = 360u32;
        let h = 240u32;
        let burn_w = (w as f32 * 0.45).round() as u32;

        // Synthetic left-45% half-burned frame (#FAF8F4 + dark right side)
        let half_burned: RgbImage = ImageBuffer::from_fn(w, h, |x, _| {
            if x < burn_w {
                Rgb([250, 248, 244])
            } else {
                Rgb([28, 30, 36])
            }
        });
        let burned_path = tmp.path().join("half_burned.png");
        half_burned.save(&burned_path).unwrap();

        let red_img: RgbImage = ImageBuffer::from_fn(240, 160, |_, _| Rgb([210, 55, 55]));
        let red_path = tmp.path().join("red_cut.png");
        red_img.save(&red_path).unwrap();

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();

        // Part A: Verify Optical Burn Bleed brightens cut 0's top-left rebate in both Darkroom & MattePaper,
        //         while BurnBleedMode::Off keeps the exact same pixel dark (< 50 luma).
        let mut base_proj = WsheetProject::default();
        base_proj.options.analog_feel = false;
        base_proj.options.show_header_metadata = false;
        base_proj.options.strip_render_mode = StripRenderMode::ContactPrint;
        base_proj.layout = SheetLayout {
            preset_id: "6x1".into(),
            cols: 6,
            rows: 1,
            target_frame_count: Some(6),
            cut_anchor: StripCutAnchor::Start,
        };
        let f0 = import_disk_frame(&burned_path, None, tmp.path(), 0).unwrap();
        base_proj.frames.push(f0);
        base_proj.recompute_stats();

        // Reproduce exact strip coordinates for 2400x3000 with no header, 1 row of 6 cols
        let content_w = 2400.0 - 240.0;
        let strip_w_mm = 6.0 * MM135_PITCH;
        let mm_to_px = content_w / strip_w_mm;
        let strip_h = MM135_STRIP_H * mm_to_px;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let strip_y = strips_top + (strips_avail_h - strip_h) * 0.35;
        let strip_x = 120.0f32;
        let fx0_mm = MM135_FRAME_GAP * 0.5;
        // Sample inside top inner rebate (y = 5.15mm, clear of sprockets & text) on the left burned side of frame 0 (fx0 + 4.5mm)
        let sample_x = (strip_x + (fx0_mm + 4.5) * mm_to_px).round() as u32;
        let sample_y = (strip_y + 5.15 * mm_to_px).round() as u32;
        let luma_of = |pm: &Pixmap, x: u32, y: u32| -> f32 {
            let p = pm.pixel(x, y).unwrap();
            0.299 * p.red() as f32 + 0.587 * p.green() as f32 + 0.114 * p.blue() as f32
        };

        for (label, surface) in [
            ("Darkroom", SheetSurface::Darkroom),
            ("MattePaper", SheetSurface::MattePaper),
        ] {
            let mut auto_proj = base_proj.clone();
            auto_proj.options.surface = surface.clone();
            auto_proj.options.burn_bleed_mode = BurnBleedMode::Auto;
            let pm_auto =
                render_contact_sheet_pixmap(&auto_proj, portra, &ExportResolution::Web2400)
                    .unwrap();
            let auto_luma = luma_of(&pm_auto, sample_x, sample_y);
            assert!(
                auto_luma > 180.0,
                "{label} BurnBleedMode::Auto should brighten top-left rebate (luma={auto_luma})"
            );

            let mut off_proj = base_proj.clone();
            off_proj.options.surface = surface;
            off_proj.options.burn_bleed_mode = BurnBleedMode::Off;
            let pm_off =
                render_contact_sheet_pixmap(&off_proj, portra, &ExportResolution::Web2400)
                    .unwrap();
            let off_luma = luma_of(&pm_off, sample_x, sample_y);
            assert!(
                off_luma < 50.0,
                "{label} BurnBleedMode::Off should keep top-left rebate dark (luma={off_luma})"
            );
        }

        // Part B: StripCutAnchor::End with 14 cuts, 6 cols -> Row 0 has 2 cuts aligned RIGHT,
        //         exposing sheet background on the left side of Row 0!
        let mut end_proj = WsheetProject::default();
        end_proj.layout = SheetLayout {
            preset_id: "6x6".into(),
            cols: 6,
            rows: 6,
            target_frame_count: None,
            cut_anchor: StripCutAnchor::End,
        };
        end_proj.film_stock_id = "fuji-velvia-50".into();
        end_proj.options.analog_feel = false;
        end_proj.options.show_header_metadata = false;
        for i in 0..14 {
            let f = import_disk_frame(&red_path, None, tmp.path(), i).unwrap();
            end_proj.frames.push(f);
        }
        end_proj.recompute_stats();

        assert_eq!(end_proj.layout.total_rows_for(14), 3);
        assert_eq!(end_proj.layout.row_range_for(0, 14), (0, 2));
        assert!(end_proj.layout.row_align_right_for(0, 14));

        let pm_end =
            render_contact_sheet_pixmap(&end_proj, velvia, &ExportResolution::Web2400).unwrap();

        // Compute exact vertical band of Row 0 for 3 rows (no header, no cut markings)
        let r3_strip_h = MM135_STRIP_H * mm_to_px;
        let r3_gap = 26.0f32;
        let r3_total_h = 3.0 * r3_strip_h + 2.0 * r3_gap;
        let row0_y = strips_top + (strips_avail_h - r3_total_h).max(0.0) * 0.35;
        let y0 = (row0_y + 6.0 * mm_to_px).round() as u32;
        let y1 = (row0_y + 28.0 * mm_to_px).round() as u32;

        // Left side of Row 0 (col 0..1 region, x = 450) should expose bright 5000K lightbox background
        // Right side of Row 0 (col 4..5 region, x = 1950) should show the right-aligned 2-cut strip (dark/red)
        let mut bright_left = 0usize;
        let mut strip_or_red_right = 0usize;
        for y in y0..y1 {
            let pl = pm_end.pixel(450, y).unwrap();
            if pl.red() > 210 && pl.green() > 205 && pl.blue() > 195 {
                bright_left += 1;
            }
            let pr = pm_end.pixel(1950, y).unwrap();
            if (pr.red() > 160 && pr.green() < 100) || (pr.red() < 40 && pr.green() < 40) {
                strip_or_red_right += 1;
            }
        }
        let sampled_h = (y1 - y0) as usize;
        assert_eq!(
            bright_left, sampled_h,
            "Row 0 left area must be completely empty sheet background under StripCutAnchor::End (got {bright_left}/{sampled_h})"
        );
        assert!(
            strip_or_red_right > sampled_h / 2,
            "Row 0 right area must contain the right-aligned 2-cut film strip (got {strip_or_red_right}/{sampled_h})"
        );
    }

    #[test]
    fn parse_hex_rgb_handles_non_ascii_korean_emoji_and_short_strings_without_panic() {
        assert_eq!(parse_hex_rgb("#E5484D"), (0xE5, 0x48, 0x4D));
        assert_eq!(parse_hex_rgb("  #46c37b  "), (0x46, 0xC3, 0x7B));
        assert_eq!(parse_hex_rgb("e09f3e"), (0xE0, 0x9F, 0x3E));

        // 6-byte and longer multibyte UTF-8 strings (must never slice mid-codepoint)
        assert_eq!(parse_hex_rgb("한글"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("#한글"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("#가나다라마바"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("🎞️📷"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("#🔥✨🎨"), (20, 20, 24));

        // Short, empty, or invalid hex inputs
        assert_eq!(parse_hex_rgb(""), (20, 20, 24));
        assert_eq!(parse_hex_rgb("#"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("#fff"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("12345"), (20, 20, 24));
        assert_eq!(parse_hex_rgb("#ZZZZZZ"), (20, 20, 24));
    }

    #[test]
    fn panoramic_120_6x12_50_cuts_with_markings_renders_without_negative_scale_and_centers_1col() {
        use crate::model::FilmFormat;

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();

        // 1. 50-cut 120_6x12 (50 rows in 1 column) with cut markings, tilted frame note, and orphan frame note
        let mut project = WsheetProject::default();
        project.format = FilmFormat::Format120_6x12;
        project.layout = FilmFormat::Format120_6x12.default_layout();
        project.options.analog_feel = true;
        project.shot_dates = vec!["2026-12-10".into(), "2026-12-14".into()];
        project.cameras = vec!["Linhof Technorama 612".into()];
        project.lenses = vec!["58mm f/5.6".into()];
        project.frames = make_test_frames(50);

        for frame in &mut project.frames[12..28] {
            frame.shot_date = Some("2026-12-14".into());
        }
        project.frames[35].lens = Some("135mm f/5.6".into());
        project.split_markers.push(SplitMarker {
            id: "sm-612-50".into(),
            before_frame_id: "f-42".into(),
            label: "파노라마 후반부".into(),
            color: MarkerColor::Amber,
            seed: 612,
        });
        project.notes.push(MarkerNote::new(
            "KEEP HORIZON".into(),
            0.5,
            0.5,
            NoteAnchor::Frame {
                frame_id: "f-1".into(),
            },
            MarkerColor::White,
        ));
        project.notes.push(MarkerNote::new(
            "ORPHAN NOTE".into(),
            0.5,
            0.5,
            NoteAnchor::Frame {
                frame_id: "deleted-frame-999".into(),
            },
            MarkerColor::Red,
        ));
        project.recompute_stats();

        assert_eq!(project.layout.cols, 1);
        assert_eq!(project.layout.total_rows_for(50), 50);
        assert!(!compute_cut_markings(&project).is_empty());

        let pm_thumb =
            render_contact_sheet_pixmap(&project, portra, &ExportResolution::CatalogThumb).unwrap();
        assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));

        let pm_web =
            render_contact_sheet_pixmap(&project, portra, &ExportResolution::Web2400).unwrap();
        assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));

        // 2. Verify 120_6x12 1-col horizontal centering (117.2 / 173.2 ≈ 67.7% of content_w)
        //    and 0-cut empty guide sheet manual leader-burn suppression
        let mut guide_612 = WsheetProject::default();
        guide_612.format = FilmFormat::Format120_6x12;
        guide_612.options.analog_feel = false;
        guide_612.options.show_header_metadata = false;
        guide_612.options.burn_bleed_mode = BurnBleedMode::Manual;
        guide_612.options.leader_burn_width = Some(0.50);
        guide_612.layout = SheetLayout {
            preset_id: "1x1".into(),
            cols: 1,
            rows: 1,
            target_frame_count: Some(1),
            cut_anchor: StripCutAnchor::Start,
        };

        let pm_guide =
            render_contact_sheet_pixmap(&guide_612, velvia, &ExportResolution::Web2400).unwrap();
        let mm_scale = (2400.0 - 240.0) / 173.2_f32;
        let strip_w = 117.2 * mm_scale;
        let strip_h = MM120_STRIP_H * mm_scale;
        let strip_x = 120.0 + (2160.0 - strip_w) * 0.5;
        let strip_y = 110.0 + (2804.0 - strip_h) * 0.35;
        let cy = (strip_y + strip_h * 0.5).round() as u32;

        // Left & right content gutters outside centered 6x12 strip expose 5000K lightbox background
        let left_gutter = pm_guide.pixel(200, cy).unwrap();
        let right_gutter = pm_guide.pixel(2200, cy).unwrap();
        let center_gate = pm_guide.pixel(1200, cy).unwrap();
        assert!(left_gutter.red() > 210 && left_gutter.green() > 205);
        assert!(right_gutter.red() > 210 && right_gutter.green() > 205);
        assert!(center_gate.red() < 30 && center_gate.green() < 30 && center_gate.blue() < 30);

        // Top-left 120 slim rebate stays unburned dark film base when total_frames == 0
        let rebate_px = pm_guide
            .pixel(
                (strip_x + 5.6 * mm_scale).round() as u32,
                (strip_y + 1.4 * mm_scale).round() as u32,
            )
            .unwrap();
        assert!(
            rebate_px.red() < 30 && rebate_px.green() < 30 && rebate_px.blue() < 30,
            "Empty 0-cut guide sheet must not apply manual leader burn (got {:?})",
            rebate_px
        );
    }

    #[test]
    fn tilted_strip_edge_is_antialiased_when_analog_feel_enabled() {
        let presets = builtin_presets();
        let velvia = presets
            .iter()
            .find(|p| p.id == "fuji-velvia-50")
            .expect("fuji-velvia-50 preset must exist");
        let portra = presets
            .iter()
            .find(|p| p.id == "kodak-portra-400")
            .expect("kodak-portra-400 preset must exist");

        let assert_smooth_top_edge = |pm: &Pixmap, label: &str| {
            // Find the top boundary y of the first strip across x = 220..2180 (inside margins, avoiding corners)
            let mut aa_columns = 0usize;
            let mut max_aa_run = 0usize;
            let mut cur_aa_run = 0usize;
            let mut distinct_mid_buckets = [false; 6]; // 6 brightness bands between dark strip and bright sheet
            let mut transition_ys: Vec<u32> = Vec::new();

            for x in 220..2180u32 {
                // Scan downwards from near top of sheet to find the first transition from bright sheet (>190) to dark strip (<60)
                let mut found_dark_y: Option<u32> = None;
                for y in 60..600u32 {
                    let px = pm.pixel(x, y).unwrap();
                    let luma = (px.red() as u32 * 299 + px.green() as u32 * 587 + px.blue() as u32 * 114) / 1000;
                    if luma < 60 {
                        found_dark_y = Some(y);
                        break;
                    }
                }
                let dark_y = found_dark_y.unwrap_or_else(|| {
                    panic!("{label}: failed to find dark strip edge at x={x}")
                });
                transition_ys.push(dark_y);

                // Check pixels just above the first dark pixel (dark_y - 2 .. dark_y) for intermediate AA blending
                let mut has_aa = false;
                for y in dark_y.saturating_sub(2)..dark_y {
                    let px = pm.pixel(x, y).unwrap();
                    let luma = (px.red() as u32 * 299 + px.green() as u32 * 587 + px.blue() as u32 * 114) / 1000;
                    if (60..=190).contains(&luma) {
                        has_aa = true;
                        let bucket = ((luma - 60) * 6 / 131).min(5) as usize;
                        distinct_mid_buckets[bucket] = true;
                    }
                }
                if has_aa {
                    aa_columns += 1;
                    cur_aa_run += 1;
                    if cur_aa_run > max_aa_run {
                        max_aa_run = cur_aa_run;
                    }
                } else {
                    cur_aa_run = 0;
                }
            }

            let min_y = *transition_ys.iter().min().unwrap();
            let max_y = *transition_ys.iter().max().unwrap();
            assert!(
                max_y - min_y >= 2,
                "{label}: expected tilted strip top edge to span >= 2px vertically (got min_y={min_y}, max_y={max_y})"
            );
            assert!(
                aa_columns >= 1200,
                "{label}: expected smooth analytical AA across most of the tilted top edge (got {aa_columns}/1960 columns)"
            );
            assert!(
                max_aa_run >= 150,
                "{label}: expected continuous run of AA blended pixels along the slope (got max_aa_run={max_aa_run})"
            );
            let filled_buckets = distinct_mid_buckets.iter().filter(|&&b| b).count();
            assert!(
                filled_buckets >= 5,
                "{label}: expected smooth multi-level subpixel AA gradation across brightness bands (got {filled_buckets}/6)"
            );
        };

        // Case 1: Slide 5000K Lightbox (fuji-velvia-50) + analog_feel = true
        let mut slide_proj = WsheetProject::default();
        slide_proj.film_stock_id = "fuji-velvia-50".into();
        slide_proj.options.analog_feel = true;
        slide_proj.options.show_header_metadata = false;
        slide_proj.options.paper_texture = false;
        let pm_slide =
            render_contact_sheet_pixmap(&slide_proj, velvia, &ExportResolution::Web2400).unwrap();
        assert_smooth_top_edge(&pm_slide, "Velvia 5000K Lightbox");

        // Case 2: Matte Archival Paper + analog_feel = true
        let mut matte_proj = WsheetProject::default();
        matte_proj.film_stock_id = "kodak-portra-400".into();
        matte_proj.options.surface = SheetSurface::MattePaper;
        matte_proj.options.analog_feel = true;
        matte_proj.options.show_header_metadata = false;
        matte_proj.options.paper_texture = false;
        let pm_matte =
            render_contact_sheet_pixmap(&matte_proj, portra, &ExportResolution::Web2400).unwrap();
        assert_smooth_top_edge(&pm_matte, "MattePaper Contact Sheet");
    }

    #[test]
    fn format_120_p27_27_cuts_truncated_and_rebate_markings() {
        use crate::model::FilmFormat;

        let presets = builtin_presets();
        let portra = presets
            .iter()
            .find(|p| p.id == "kodak-portra-400")
            .expect("kodak-portra-400 preset must exist");

        let make_p27_project = |count: usize, mode: StripRenderMode| {
            let mut proj = WsheetProject::default();
            proj.format = FilmFormat::Format120P27;
            proj.layout = FilmFormat::Format120P27.default_layout();
            proj.film_stock_id = portra.id.clone();
            proj.options.strip_render_mode = mode;
            proj.options.analog_feel = false;
            proj.options.paper_texture = false;
            proj.options.show_header_metadata = false;
            for i in 0..count {
                proj.frames.push(FrameItem {
                    id: format!("p27-f-{}", i + 1),
                    index: i,
                    frame_number: format!("{}", i + 1),
                    original_filename: format!("p27_{:02}.jpg", i + 1),
                    source_rel_path: None,
                    source_abs_path: None,
                    cached_preview_path: None,
                    cached_source_path: None,
                    source_missing: false,
                    is_live_ingested: false,
                    width: 1100,
                    height: 2800,
                    crop: FrameCrop::default(),
                    marker: FrameMarker::default(),
                    shot_date: None,
                    camera: None,
                    lens: None,
                });
            }
            proj.recompute_stats();
            proj
        };

        // 1. Render 27-cut (7+7+7+6) & 10-cut truncated (7+3) sheets across Web2400/CatalogThumb and ContactPrint/FilmBase
        for &cut_count in &[27usize, 10usize] {
            for mode in [StripRenderMode::ContactPrint, StripRenderMode::FilmBase] {
                let proj = make_p27_project(cut_count, mode);
                let pm_web =
                    render_contact_sheet_pixmap(&proj, portra, &ExportResolution::Web2400).unwrap();
                assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));
                let pm_thumb =
                    render_contact_sheet_pixmap(&proj, portra, &ExportResolution::CatalogThumb)
                        .unwrap();
                assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
            }
        }

        // 2. Verify single-row 7-cut P27 strip top 2-cut-span rebate markings & bottom ▸ 1..▸ 7 markings
        let proj7 = make_p27_project(7, StripRenderMode::ContactPrint);
        let pm = render_contact_sheet_pixmap(&proj7, portra, &ExportResolution::Web2400).unwrap();

        // Compute exact Web2400 7-cut 1-row P27 physical geometry (no header, no cut markings)
        let frame_w_mm = MM120_FRAME_H * FilmFormat::Format120P27.frame_aspect_ratio(); // 22.0mm
        let strip_w_mm = MM120_SIDE_PAD * 2.0 + 7.0 * frame_w_mm + 6.0 * MM120_FRAME_GAP; // 182.0mm
        let mm_scale = (2400.0 - 240.0) / strip_w_mm;
        let strip_h = MM120_STRIP_H * mm_scale;
        let strip_x = 120.0_f32;
        let strip_y = 110.0 + (2804.0 - strip_h) * 0.35;
        let frame_w = frame_w_mm * mm_scale;
        let frame_gap = MM120_FRAME_GAP * mm_scale;
        let side_pad = MM120_SIDE_PAD * mm_scale;

        let count_bright_pixels = |x0: f32, x1: f32, y0: f32, y1: f32| -> usize {
            let ix0 = (x0.floor().max(0.0) as u32).min(pm.width() - 1);
            let ix1 = (x1.ceil().max(0.0) as u32).min(pm.width());
            let iy0 = (y0.floor().max(0.0) as u32).min(pm.height() - 1);
            let iy1 = (y1.ceil().max(0.0) as u32).min(pm.height());
            let mut hits = 0usize;
            for y in iy0..iy1 {
                for x in ix0..ix1 {
                    let px = pm.pixel(x, y).unwrap();
                    let luma = (px.red() as u32 * 299 + px.green() as u32 * 587 + px.blue() as u32 * 114) / 1000;
                    if luma > 48 {
                        hits += 1;
                    }
                }
            }
            hits
        };

        // Top rebate (y: 0.3..2.5mm): 3 pairs (cols 0-1, 2-3, 4-5) each have label + batch #, and col 6 has right-aligned batch #
        let top_y0 = strip_y + 0.3 * mm_scale;
        let top_y1 = strip_y + 2.5 * mm_scale;
        for pair_col in [0usize, 2, 4] {
            let fx = strip_x + side_pad + pair_col as f32 * (frame_w + frame_gap);
            let span_w = frame_w * 2.0 + frame_gap;
            let label_hits = count_bright_pixels(
                fx + frame_w * 0.10,
                fx + span_w * 0.72,
                top_y0,
                top_y1,
            );
            let batch_hits = count_bright_pixels(
                fx + span_w - 8.0 * mm_scale,
                fx + span_w - 1.0 * mm_scale,
                top_y0,
                top_y1,
            );
            assert!(
                label_hits >= 30,
                "Expected P27 top rebate film label on 2-cut span starting at col={pair_col} (got {label_hits})"
            );
            assert!(
                batch_hits >= 8,
                "Expected P27 top rebate batch # on 2-cut span starting at col={pair_col} (got {batch_hits})"
            );
        }
        // 7th odd cut (col = 6): right-aligned batch # only (left side stays clean, right side has batch # 44)
        let fx6 = strip_x + side_pad + 6.0 * (frame_w + frame_gap);
        let col6_batch_hits = count_bright_pixels(
            fx6 + frame_w - 8.0 * mm_scale,
            fx6 + frame_w - 1.0 * mm_scale,
            top_y0,
            top_y1,
        );
        assert!(
            col6_batch_hits >= 8,
            "Expected P27 7th cut top rebate right-aligned batch # (got {col6_batch_hits})"
        );

        // Bottom rebate (y: 59.0..61.3mm): all 7 cuts (▸ 1 .. ▸ 7) must render bright markings centered under each frame
        let bot_y0 = strip_y + 59.0 * mm_scale;
        let bot_y1 = strip_y + 61.3 * mm_scale;
        for col in 0..7usize {
            let fx = strip_x + side_pad + col as f32 * (frame_w + frame_gap);
            let cx = fx + frame_w * 0.5;
            let hits = count_bright_pixels(
                cx - 4.5 * mm_scale,
                cx + 4.5 * mm_scale,
                bot_y0,
                bot_y1,
            );
            assert!(
                hits >= 10,
                "Expected P27 bottom rebate '▸ {}' marking under col={col} (got {hits})",
                col + 1
            );
        }
    }

    #[test]
    fn format_120_p27_ccw_vertical_strips_start_end_alignment_rebates_and_modes() {
        use crate::model::FilmFormat;

        let presets = builtin_presets();
        let portra = presets
            .iter()
            .find(|p| p.id == "kodak-portra-400")
            .expect("kodak-portra-400 preset must exist");
        let velvia = presets
            .iter()
            .find(|p| p.id == "fuji-velvia-50")
            .expect("fuji-velvia-50 preset must exist");

        let make_ccw_project = |count: usize, anchor: StripCutAnchor, mode: StripRenderMode| {
            let mut proj = WsheetProject::default();
            proj.format = FilmFormat::Format120P27Ccw;
            proj.layout = FilmFormat::Format120P27Ccw.default_layout();
            proj.layout.cut_anchor = anchor;
            proj.film_stock_id = portra.id.clone();
            proj.options.strip_render_mode = mode;
            proj.options.analog_feel = false;
            proj.options.paper_texture = false;
            proj.options.show_header_metadata = false;
            for i in 0..count {
                proj.frames.push(FrameItem {
                    id: format!("p27-ccw-f-{}", i + 1),
                    index: i,
                    frame_number: format!("{}", i + 1),
                    original_filename: format!("p27_ccw_{:02}.jpg", i + 1),
                    source_rel_path: None,
                    source_abs_path: None,
                    cached_preview_path: None,
                    cached_source_path: None,
                    source_missing: false,
                    is_live_ingested: false,
                    width: 2800,
                    height: 1100,
                    crop: FrameCrop::default(),
                    marker: FrameMarker::default(),
                    shot_date: None,
                    camera: None,
                    lens: None,
                });
            }
            proj.recompute_stats();
            proj
        };

        // Exact vertical strip layout geometry for 4 strips, 7 cols, Web2400, no header, no cut markings
        let margin_x = 120.0_f32;
        let content_w = 2400.0 - 240.0;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let frame_h_mm = MM120_FRAME_H / FilmFormat::Format120P27Ccw.frame_aspect_ratio(); // 22.0mm
        let strip_gap_mm = 6.5_f32;
        let total_w_mm = 4.0 * MM120_STRIP_H + 3.0 * strip_gap_mm; // 265.5mm
        let max_h_mm = MM120_SIDE_PAD * 2.0 + 7.0 * frame_h_mm + 6.0 * MM120_FRAME_GAP; // 182.0mm
        let row6_h_mm = MM120_SIDE_PAD * 2.0 + 6.0 * frame_h_mm + 5.0 * MM120_FRAME_GAP; // 156.2mm
        let px_per_mm = (content_w / total_w_mm).min(strips_avail_h / max_h_mm);
        let strip_w = MM120_STRIP_H * px_per_mm;
        let full_strip_h = max_h_mm * px_per_mm;
        let row6_strip_h = row6_h_mm * px_per_mm;
        let strip_gap_px = strip_gap_mm * px_per_mm;
        let frame_h = frame_h_mm * px_per_mm;
        let frame_gap = MM120_FRAME_GAP * px_per_mm;
        let side_pad = MM120_SIDE_PAD * px_per_mm;
        let total_block_w = 4.0 * strip_w + 3.0 * strip_gap_px;
        let block_x_start = margin_x + (content_w - total_block_w).max(0.0) * 0.5;
        let strips_y_start = strips_top + (strips_avail_h - full_strip_h).max(0.0) * 0.5;

        let is_lightbox_bg = |p: PremultipliedColorU8| p.red() > 210 && p.green() > 205 && p.blue() > 195;
        let is_dark_strip = |p: PremultipliedColorU8| p.red() < 35 && p.green() < 35 && p.blue() < 35;

        // 1. 27-cut Start mode (7+7+7+6): Strip 3 (6 cuts) must be BOTTOM-aligned
        let mut proj_start =
            make_ccw_project(27, StripCutAnchor::Start, StripRenderMode::ContactPrint);
        proj_start.film_stock_id = velvia.id.clone();
        assert_eq!(proj_start.layout.total_rows_for(27), 4);
        assert_eq!(proj_start.layout.row_range_for(3, 27), (21, 6));
        assert!(!proj_start.layout.row_align_right_for(3, 27));

        let pm_start =
            render_contact_sheet_pixmap(&proj_start, velvia, &ExportResolution::Web2400).unwrap();
        let strip3_cx = (block_x_start + 3.0 * (strip_w + strip_gap_px) + strip_w * 0.5).round() as u32;
        let gap_top_y0 = (strips_y_start + 12.0).round() as u32;
        let gap_top_y1 = (strips_y_start + (full_strip_h - row6_strip_h) - 12.0).round() as u32;
        let strip3_bot_y0 = (strips_y_start + full_strip_h - 140.0).round() as u32;
        let strip3_bot_y1 = (strips_y_start + full_strip_h - 20.0).round() as u32;

        for y in gap_top_y0..gap_top_y1 {
            let p = pm_start.pixel(strip3_cx, y).unwrap();
            assert!(
                is_lightbox_bg(p),
                "Start mode: top empty area above Strip 3 at y={y} must show lightbox background (got {:?})",
                p
            );
        }
        for y in strip3_bot_y0..strip3_bot_y1 {
            let p = pm_start.pixel(strip3_cx, y).unwrap();
            assert!(
                is_dark_strip(p),
                "Start mode: bottom area of Strip 3 at y={y} must contain dark film strip (got {:?})",
                p
            );
        }

        // 2. 27-cut End mode (6+7+7+7): Strip 0 (6 cuts) must be TOP-aligned
        let mut proj_end =
            make_ccw_project(27, StripCutAnchor::End, StripRenderMode::ContactPrint);
        proj_end.film_stock_id = velvia.id.clone();
        assert_eq!(proj_end.layout.row_range_for(0, 27), (0, 6));
        assert!(proj_end.layout.row_align_right_for(0, 27));

        let pm_end =
            render_contact_sheet_pixmap(&proj_end, velvia, &ExportResolution::Web2400).unwrap();
        let strip0_cx = (block_x_start + strip_w * 0.5).round() as u32;
        let strip0_top_y0 = (strips_y_start + 20.0).round() as u32;
        let strip0_top_y1 = (strips_y_start + 140.0).round() as u32;
        let gap_bot_y0 = (strips_y_start + row6_strip_h + 12.0).round() as u32;
        let gap_bot_y1 = (strips_y_start + full_strip_h - 12.0).round() as u32;

        for y in strip0_top_y0..strip0_top_y1 {
            let p = pm_end.pixel(strip0_cx, y).unwrap();
            assert!(
                is_dark_strip(p),
                "End mode: top area of Strip 0 at y={y} must contain dark film strip (got {:?})",
                p
            );
        }
        for y in gap_bot_y0..gap_bot_y1 {
            let p = pm_end.pixel(strip0_cx, y).unwrap();
            assert!(
                is_lightbox_bg(p),
                "End mode: bottom empty area below Strip 0 at y={y} must show lightbox background (got {:?})",
                p
            );
        }

        // 3. 28-cut full roll across Web2400 & CatalogThumb, FilmBase & ContactPrint, and analog_feel tilted AA check
        for mode in [StripRenderMode::FilmBase, StripRenderMode::ContactPrint] {
            let proj28 = make_ccw_project(28, StripCutAnchor::Start, mode);
            let pm_web =
                render_contact_sheet_pixmap(&proj28, portra, &ExportResolution::Web2400).unwrap();
            assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));
            let pm_thumb =
                render_contact_sheet_pixmap(&proj28, portra, &ExportResolution::CatalogThumb)
                    .unwrap();
            assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
        }

        // Tilted vertical edge analytical AA check on Velvia 5000K lightbox with analog_feel = true
        let mut tilted_proj =
            make_ccw_project(28, StripCutAnchor::Start, StripRenderMode::ContactPrint);
        tilted_proj.film_stock_id = velvia.id.clone();
        tilted_proj.options.analog_feel = true;
        let pm_tilted =
            render_contact_sheet_pixmap(&tilted_proj, velvia, &ExportResolution::Web2400).unwrap();

        let y_scan_start = (strips_y_start + 80.0).round() as u32;
        let y_scan_end = (strips_y_start + full_strip_h - 80.0).round() as u32;
        let x_scan_lo = (block_x_start - 30.0).max(0.0).round() as u32;
        let x_scan_hi = (block_x_start + 30.0).round() as u32;
        let mut aa_rows = 0usize;
        let mut transition_xs: Vec<u32> = Vec::new();
        let mut buckets = [false; 6];

        for y in y_scan_start..y_scan_end {
            let mut found_dark_x: Option<u32> = None;
            for x in x_scan_lo..x_scan_hi {
                let px = pm_tilted.pixel(x, y).unwrap();
                let luma = (px.red() as u32 * 299 + px.green() as u32 * 587 + px.blue() as u32 * 114) / 1000;
                if luma < 60 {
                    found_dark_x = Some(x);
                    break;
                }
            }
            let dark_x = found_dark_x.unwrap_or_else(|| {
                panic!("P27 CCW tilted: failed to find Strip 0 left edge at y={y}")
            });
            transition_xs.push(dark_x);

            let mut has_aa = false;
            for x in dark_x.saturating_sub(2)..dark_x {
                let px = pm_tilted.pixel(x, y).unwrap();
                let luma = (px.red() as u32 * 299 + px.green() as u32 * 587 + px.blue() as u32 * 114) / 1000;
                if (60..=190).contains(&luma) {
                    has_aa = true;
                    let b = ((luma - 60) * 6 / 131).min(5) as usize;
                    buckets[b] = true;
                }
            }
            if has_aa {
                aa_rows += 1;
            }
        }
        let min_x = *transition_xs.iter().min().unwrap();
        let max_x = *transition_xs.iter().max().unwrap();
        assert!(
            max_x - min_x >= 2,
            "Expected tilted vertical strip left edge to span >= 2px horizontally (min_x={min_x}, max_x={max_x})"
        );
        assert!(
            aa_rows >= 800,
            "Expected smooth analytical AA along tilted vertical strip left edge (got {aa_rows} rows)"
        );
        assert!(
            buckets.iter().filter(|&&b| b).count() >= 5,
            "Expected smooth multi-level subpixel AA gradation along vertical tilted edge"
        );

        // 4. Verify lossless 90° CCW rotated left & right 120 rebates on Strip 0 (Portra 400 ContactPrint)
        let proj_rebate =
            make_ccw_project(28, StripCutAnchor::Start, StripRenderMode::ContactPrint);
        let pm_reb =
            render_contact_sheet_pixmap(&proj_rebate, portra, &ExportResolution::Web2400).unwrap();

        let count_bright_pixels = |x0: f32, x1: f32, y0: f32, y1: f32| -> usize {
            let ix0 = (x0.floor().max(0.0) as u32).min(pm_reb.width() - 1);
            let ix1 = (x1.ceil().max(0.0) as u32).min(pm_reb.width());
            let iy0 = (y0.floor().max(0.0) as u32).min(pm_reb.height() - 1);
            let iy1 = (y1.ceil().max(0.0) as u32).min(pm_reb.height());
            let mut hits = 0usize;
            for y in iy0..iy1 {
                for x in ix0..ix1 {
                    let px = pm_reb.pixel(x, y).unwrap();
                    let luma = (px.red() as u32 * 299 + px.green() as u32 * 587 + px.blue() as u32 * 114) / 1000;
                    if luma > 48 {
                        hits += 1;
                    }
                }
            }
            hits
        };

        // Left rebate (x: 0.3..2.5mm of Strip 0): 2-cut span film name + batch # moving bottom-to-top
        let left_x0 = block_x_start + 0.3 * px_per_mm;
        let left_x1 = block_x_start + 2.5 * px_per_mm;
        for pair_col in [0usize, 2, 4] {
            let span_bot = strips_y_start + full_strip_h - side_pad - pair_col as f32 * (frame_h + frame_gap);
            let span_top = span_bot - (frame_h * 2.0 + frame_gap);
            let hits = count_bright_pixels(left_x0, left_x1, span_top, span_bot);
            assert!(
                hits >= 25,
                "Expected rotated left 120 rebate film label + batch # for 2-cut span col={pair_col} (got {hits})"
            );
        }
        // Odd 7th cut (col = 6) near top of Strip 0: batch # in left rebate
        let col6_top = strips_y_start + side_pad;
        let col6_bot = col6_top + frame_h;
        let col6_left_hits = count_bright_pixels(left_x0, left_x1, col6_top, col6_bot);
        assert!(
            col6_left_hits >= 6,
            "Expected rotated left 120 rebate batch # on 7th cut col=6 (got {col6_left_hits})"
        );

        // Right rebate (x: 59.0..61.3mm of Strip 0): all 7 cuts (▴ 1 .. ▴ 7) centered beside each frame
        let right_x0 = block_x_start + 59.0 * px_per_mm;
        let right_x1 = block_x_start + 61.3 * px_per_mm;
        for col in 0..7usize {
            let fy = strips_y_start + full_strip_h - side_pad - frame_h - col as f32 * (frame_h + frame_gap);
            let cy = fy + frame_h * 0.5;
            let hits = count_bright_pixels(
                right_x0,
                right_x1,
                cy - 4.5 * px_per_mm,
                cy + 4.5 * px_per_mm,
            );
            assert!(
                hits >= 8,
                "Expected rotated right 120 rebate '▴ {}' beside col={col} (got {hits})",
                col + 1
            );
        }
    }

    #[test]
    fn format_120_p27_ccw_vertical_burn_detection_bleed_and_cut_markings() {
        use crate::model::FilmFormat;

        let tmp = tempfile::tempdir().unwrap();
        let w = 560u32;
        let h = 220u32;

        // 1. Edge burn detection on BurnEdge::Bottom and BurnEdge::Top
        let bot_burn_start = (h as f32 * 0.55).round() as u32;
        let bottom_burned: RgbImage = ImageBuffer::from_fn(w, h, |_, y| {
            if y >= bot_burn_start {
                Rgb([250, 248, 244])
            } else {
                Rgb([28, 32, 38])
            }
        });
        let top_burn_end = (h as f32 * 0.40).round() as u32;
        let top_burned: RgbImage = ImageBuffer::from_fn(w, h, |_, y| {
            if y < top_burn_end {
                Rgb([250, 248, 244])
            } else {
                Rgb([28, 32, 38])
            }
        });
        let dark_scene: RgbImage = ImageBuffer::from_fn(w, h, |_, _| Rgb([26, 30, 36]));
        let all_white: RgbImage = ImageBuffer::from_fn(w, h, |_, _| Rgb([250, 248, 244]));

        let b_ratio = detect_edge_burn_from_rgb_edge(&bottom_burned, BurnEdge::Bottom);
        assert!(
            (0.40..=0.50).contains(&b_ratio),
            "Expected BurnEdge::Bottom ratio in 0.40..=0.50, got {b_ratio}"
        );
        assert_eq!(detect_edge_burn_from_rgb_edge(&bottom_burned, BurnEdge::Top), 0.0);

        let t_ratio = detect_edge_burn_from_rgb_edge(&top_burned, BurnEdge::Top);
        assert!(
            (0.35..=0.45).contains(&t_ratio),
            "Expected BurnEdge::Top ratio in 0.35..=0.45, got {t_ratio}"
        );
        assert_eq!(detect_edge_burn_from_rgb_edge(&top_burned, BurnEdge::Bottom), 0.0);

        assert_eq!(detect_edge_burn_from_rgb_edge(&dark_scene, BurnEdge::Bottom), 0.0);
        assert_eq!(detect_edge_burn_from_rgb_edge(&dark_scene, BurnEdge::Top), 0.0);
        assert_eq!(detect_edge_burn_from_rgb_edge(&all_white, BurnEdge::Bottom), 0.0);
        assert_eq!(detect_edge_burn_from_rgb_edge(&all_white, BurnEdge::Top), 0.0);

        let bot_path = tmp.path().join("leader_bottom_burn.png");
        let mid_path = tmp.path().join("mid_dark.png");
        let top_path = tmp.path().join("tail_top_burn.png");
        bottom_burned.save(&bot_path).unwrap();
        dark_scene.save(&mid_path).unwrap();
        top_burned.save(&top_path).unwrap();

        // Build a 27-cut Format120P27Ccw roll: Cut #1 bottom-burned, Cuts #2..#26 dark, Cut #27 top-burned
        let mut proj = WsheetProject::default();
        proj.format = FilmFormat::Format120P27Ccw;
        proj.layout = FilmFormat::Format120P27Ccw.default_layout();
        proj.options.analog_feel = false;
        proj.options.paper_texture = false;
        proj.options.show_header_metadata = false;
        proj.options.strip_render_mode = StripRenderMode::ContactPrint;
        proj.shot_dates = vec!["2026-12-10".into()];
        proj.cameras = vec!["Horizon 202 / P27".into()];
        proj.lenses = vec!["28mm".into()];

        for i in 0..27 {
            let p = if i == 0 {
                &bot_path
            } else if i == 26 {
                &top_path
            } else {
                &mid_path
            };
            let f = import_disk_frame(p, None, tmp.path(), i).unwrap();
            proj.frames.push(f);
        }
        proj.recompute_stats();

        // Verify roll-level burn bleed auto-detection uses Bottom (leader) and Top (tail)
        let detected = detect_roll_burn_bleed(&proj);
        assert!(
            (0.40..=0.50).contains(&detected.leader_ratio),
            "Expected P27 CCW roll leader_ratio (bottom edge) in 0.40..=0.50, got {}",
            detected.leader_ratio
        );
        assert!(
            (0.35..=0.45).contains(&detected.tail_ratio),
            "Expected P27 CCW roll tail_ratio (top edge) in 0.35..=0.45, got {}",
            detected.tail_ratio
        );

        let all = builtin_presets();
        let portra = all.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        let velvia = all.iter().find(|p| p.id == "fuji-velvia-50").unwrap();

        // 2. Verify vertical optical burn bleed brightens Strip 0 bottom left rebate (leader)
        //    and Strip 3 top right rebate (tail) under Auto, while Off keeps them dark.
        let content_w = 2400.0 - 240.0;
        let strips_top = 92.0 + 18.0;
        let strips_avail_h = 3000.0 - strips_top - 86.0;
        let frame_h_mm = MM120_FRAME_H / FilmFormat::Format120P27Ccw.frame_aspect_ratio();
        let strip_gap_mm = 6.5_f32;
        let total_w_mm = 4.0 * MM120_STRIP_H + 3.0 * strip_gap_mm;
        let max_h_mm = MM120_SIDE_PAD * 2.0 + 7.0 * frame_h_mm + 6.0 * MM120_FRAME_GAP;
        let row6_h_mm = MM120_SIDE_PAD * 2.0 + 6.0 * frame_h_mm + 5.0 * MM120_FRAME_GAP;
        let px_per_mm = (content_w / total_w_mm).min(strips_avail_h / max_h_mm);
        let strip_w = MM120_STRIP_H * px_per_mm;
        let full_strip_h = max_h_mm * px_per_mm;
        let row6_strip_h = row6_h_mm * px_per_mm;
        let strip_gap_px = strip_gap_mm * px_per_mm;
        let block_x_start = 120.0 + (content_w - (4.0 * strip_w + 3.0 * strip_gap_px)).max(0.0) * 0.5;
        let strips_y_start = strips_top + (strips_avail_h - full_strip_h).max(0.0) * 0.5;

        let luma_of = |pm: &Pixmap, x: u32, y: u32| -> f32 {
            let p = pm.pixel(x, y).unwrap();
            0.299 * p.red() as f32 + 0.587 * p.green() as f32 + 0.114 * p.blue() as f32
        };

        // Strip 0 bottom left rebate (just above bottom side_pad inside burned bottom 45% of Cut #1)
        let leader_sample_x = (block_x_start + 1.4 * px_per_mm).round() as u32;
        let leader_sample_y = (strips_y_start + full_strip_h - 4.0 * px_per_mm).round() as u32;

        // Strip 3 (6-cut bottom-aligned) top right rebate (inside burned top 40% of Cut #27)
        let strip3_x = block_x_start + 3.0 * (strip_w + strip_gap_px);
        let strip3_y = strips_y_start + (full_strip_h - row6_strip_h);
        let tail_sample_x = (strip3_x + (MM120_STRIP_H - 1.4) * px_per_mm).round() as u32;
        let tail_sample_y = (strip3_y + 4.0 * px_per_mm).round() as u32;

        let mut auto_proj = proj.clone();
        auto_proj.options.burn_bleed_mode = BurnBleedMode::Auto;
        let pm_auto =
            render_contact_sheet_pixmap(&auto_proj, portra, &ExportResolution::Web2400).unwrap();

        let mut off_proj = proj.clone();
        off_proj.options.burn_bleed_mode = BurnBleedMode::Off;
        let pm_off =
            render_contact_sheet_pixmap(&off_proj, portra, &ExportResolution::Web2400).unwrap();

        let leader_auto = luma_of(&pm_auto, leader_sample_x, leader_sample_y);
        let leader_off = luma_of(&pm_off, leader_sample_x, leader_sample_y);
        assert!(
            leader_auto > 180.0 && leader_off < 50.0,
            "Expected bottom leader burn on Strip 0 left rebate (auto={leader_auto}, off={leader_off})"
        );

        let tail_auto = luma_of(&pm_auto, tail_sample_x, tail_sample_y);
        let tail_off = luma_of(&pm_off, tail_sample_x, tail_sample_y);
        assert!(
            tail_auto > 180.0 && tail_off < 50.0,
            "Expected top tail burn on Strip 3 right rebate (auto={tail_auto}, off={tail_off})"
        );

        // 3. Horizontal cut split markings (col=0 and mid-strip), horizontal left-gutter tick markings
        //    with rotated -90deg Korean/English labels, grease-pencil Pick/Reject markers, and frame note
        let mut mark_proj = proj.clone();
        mark_proj.options.burn_bleed_mode = BurnBleedMode::Auto;
        mark_proj.options.analog_feel = true;
        mark_proj.frames[0].marker = FrameMarker {
            kind: MarkerKind::Pick,
            color: MarkerColor::Red,
            seed: 42,
        };
        mark_proj.frames[4].marker = FrameMarker {
            kind: MarkerKind::Reject,
            color: MarkerColor::Amber,
            seed: 99,
        };
        // Isolated single-cut tick on Cut #3 (Strip 0, col = 2) and Cut #10 (Strip 1, col = 2)
        mark_proj.frames[2].lens = Some("28mm".into());
        mark_proj.frames[9].lens = Some("을지로 스냅".into());
        // From-here date split starting at Cut #12 (Strip 1, col = 4)
        for f in &mut mark_proj.frames[11..] {
            f.shot_date = Some("2026-12-14".into());
        }
        // Manual red split on Cut #1 (col = 0) and Cut #18 (Strip 2, col = 3)
        let f0_id = mark_proj.frames[0].id.clone();
        let f17_id = mark_proj.frames[17].id.clone();
        mark_proj.split_markers.push(SplitMarker {
            id: "sm-ccw-first".into(),
            before_frame_id: f0_id.clone(),
            label: "롤 시작".into(),
            color: MarkerColor::Red,
            seed: 101,
        });
        mark_proj.split_markers.push(SplitMarker {
            id: "sm-ccw-mid".into(),
            before_frame_id: f17_id,
            label: "성수동 → 한강".into(),
            color: MarkerColor::Red,
            seed: 202,
        });
        mark_proj.notes.push(MarkerNote::new(
            "P27 HORIZON".into(),
            0.5,
            0.5,
            NoteAnchor::Frame { frame_id: f0_id },
            MarkerColor::White,
        ));
        mark_proj.recompute_stats();

        assert!(
            compute_cut_markings(&mark_proj).len() >= 4,
            "Expected both Split and Tick markings"
        );

        for (surface, preset) in [
            (SheetSurface::Darkroom, portra),
            (SheetSurface::MattePaper, portra),
            (SheetSurface::Darkroom, velvia),
        ] {
            let mut p = mark_proj.clone();
            p.options.surface = surface;
            let pm_web =
                render_contact_sheet_pixmap(&p, preset, &ExportResolution::Web2400).unwrap();
            assert_eq!((pm_web.width(), pm_web.height()), (2400, 3000));
            let pm_thumb =
                render_contact_sheet_pixmap(&p, preset, &ExportResolution::CatalogThumb).unwrap();
            assert_eq!((pm_thumb.width(), pm_thumb.height()), (600, 750));
        }

        // Verify red split wax pixels and amber tick wax pixels are actually rendered onto Darkroom Web2400
        let pm_marked =
            render_contact_sheet_pixmap(&mark_proj, portra, &ExportResolution::Web2400).unwrap();
        let mut red_wax_hits = 0usize;
        let mut amber_wax_hits = 0usize;
        for y in 200..2800 {
            for x in 40..2360 {
                let px = pm_marked.pixel(x, y).unwrap();
                if px.red() > 170 && px.green() < 105 && px.blue() < 105 {
                    red_wax_hits += 1;
                } else if px.red() > 170 && px.green() > 110 && px.green() < 175 && px.blue() < 90 {
                    amber_wax_hits += 1;
                }
            }
        }
        assert!(
            red_wax_hits > 300,
            "Expected visible red split & pick wax pixels on vertical strip sheet (got {red_wax_hits})"
        );
        assert!(
            amber_wax_hits > 200,
            "Expected visible amber tick & split wax pixels on vertical strip sheet (got {amber_wax_hits})"
        );
    }
}
