use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const WSHEET_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FilmFormat {
    #[serde(rename = "135")]
    Format135,
    #[serde(rename = "135_xpan")]
    Format135Xpan,
    #[serde(rename = "120_6x45")]
    Format120_6x45,
    #[serde(rename = "120_6x6")]
    Format120_6x6,
    #[serde(rename = "120_6x7")]
    Format120_6x7,
    #[serde(rename = "120_6x9")]
    Format120_6x9,
    #[serde(rename = "120_6x12")]
    Format120_6x12,
    #[serde(rename = "120_6x17")]
    Format120_6x17,
    #[serde(rename = "120_p27", alias = "p27", alias = "120_22x56")]
    Format120P27,
    #[serde(rename = "120_p27_ccw", alias = "p27_ccw", alias = "120_56x22")]
    Format120P27Ccw,
}

impl FilmFormat {
    pub fn is_120(&self) -> bool {
        !matches!(self, FilmFormat::Format135 | FilmFormat::Format135Xpan)
    }

    pub fn is_xpan(&self) -> bool {
        matches!(self, FilmFormat::Format135Xpan)
    }

    pub fn is_vertical_strip(&self) -> bool {
        matches!(self, FilmFormat::Format120P27Ccw)
    }

    /// Physical aspect ratio (width / height) of the exposed camera frame gate.
    pub fn frame_aspect_ratio(&self) -> f32 {
        match self {
            FilmFormat::Format135 => 36.0 / 24.0,
            FilmFormat::Format135Xpan => 65.0 / 24.0,
            FilmFormat::Format120_6x45 => 41.5 / 56.0,
            FilmFormat::Format120_6x6 => 1.0,
            FilmFormat::Format120_6x7 => 70.0 / 56.0,
            FilmFormat::Format120_6x9 => 84.0 / 56.0,
            FilmFormat::Format120_6x12 => 112.0 / 56.0,
            FilmFormat::Format120_6x17 => 168.0 / 56.0,
            FilmFormat::Format120P27 => 22.0 / 56.0,
            FilmFormat::Format120P27Ccw => 56.0 / 22.0,
        }
    }

    pub fn default_layout(&self) -> SheetLayout {
        match self {
            FilmFormat::Format135 => SheetLayout {
                preset_id: "6x6".to_string(),
                cols: 6,
                rows: 6,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format135Xpan => SheetLayout {
                preset_id: "3x7".to_string(),
                cols: 3,
                rows: 7,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120_6x45 => SheetLayout {
                preset_id: "4x4".to_string(),
                cols: 4,
                rows: 4,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120_6x6 => SheetLayout {
                preset_id: "3x4".to_string(),
                cols: 3,
                rows: 4,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120_6x7 => SheetLayout {
                preset_id: "2x5".to_string(),
                cols: 2,
                rows: 5,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120_6x9 => SheetLayout {
                preset_id: "2x4".to_string(),
                cols: 2,
                rows: 4,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120_6x12 => SheetLayout {
                preset_id: "1x6".to_string(),
                cols: 1,
                rows: 6,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120_6x17 => SheetLayout {
                preset_id: "1x4".to_string(),
                cols: 1,
                rows: 4,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120P27 => SheetLayout {
                preset_id: "7x4".to_string(),
                cols: 7,
                rows: 4,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
            FilmFormat::Format120P27Ccw => SheetLayout {
                preset_id: "7x4".to_string(),
                cols: 7,
                rows: 4,
                target_frame_count: None,
                cut_anchor: StripCutAnchor::Start,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StripCutAnchor {
    #[default]
    Start,
    End,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SheetLayout {
    pub preset_id: String,
    pub cols: usize,
    pub rows: usize,
    #[serde(default)]
    pub target_frame_count: Option<usize>,
    #[serde(default)]
    pub cut_anchor: StripCutAnchor,
}

impl SheetLayout {
    pub fn capacity(&self) -> usize {
        self.cols * self.rows
    }

    /// Computes effective total slots to render:
    /// - `None` (AUTO): `actual_frames` when > 0, else `cols * rows` empty guide
    /// - `Some(n)`: `n.max(actual_frames).max(1)` so incoming scans never truncate
    pub fn effective_slot_count(&self, actual_frames: usize) -> usize {
        match self.target_frame_count {
            None => {
                if actual_frames > 0 {
                    actual_frames
                } else {
                    self.cols.max(1) * self.rows.max(1)
                }
            }
            Some(n) => n.max(actual_frames).max(1),
        }
    }

    pub fn total_rows_for(&self, actual_frames: usize) -> usize {
        let cols = self.cols.max(1);
        self.effective_slot_count(actual_frames)
            .div_ceil(cols)
            .max(1)
    }

    pub fn row_range_for(&self, row: usize, actual_frames: usize) -> (usize, usize) {
        let cols = self.cols.max(1);
        let total_slots = self.effective_slot_count(actual_frames);
        let total_rows = self.total_rows_for(actual_frames);
        let rem = total_slots % cols;
        if matches!(self.cut_anchor, StripCutAnchor::End) && rem > 0 {
            if row == 0 {
                (0, rem)
            } else {
                (rem + (row - 1) * cols, cols)
            }
        } else {
            let count = if row + 1 < total_rows || rem == 0 {
                cols
            } else {
                rem
            };
            (row * cols, count)
        }
    }

    pub fn row_align_right_for(&self, row: usize, actual_frames: usize) -> bool {
        let cols = self.cols.max(1);
        let rem = self.effective_slot_count(actual_frames) % cols;
        matches!(self.cut_anchor, StripCutAnchor::End) && row == 0 && rem > 0
    }

    pub fn row_cols_for(&self, row: usize, actual_frames: usize) -> usize {
        self.row_range_for(row, actual_frames).1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FrameCrop {
    /// Zoom factor in [1.00 .. 2.00]
    pub zoom: f32,
    /// Horizontal normalized pan offset in [-0.5 .. 0.5]
    pub dx: f32,
    /// Vertical normalized pan offset in [-0.5 .. 0.5]
    pub dy: f32,
}

impl Default for FrameCrop {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            dx: 0.0,
            dy: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MarkerKind {
    None,
    Pick,
    Reject,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MarkerColor {
    Red,
    Amber,
    White,
    Green,
}

impl MarkerColor {
    pub fn hex(&self) -> &'static str {
        match self {
            MarkerColor::Red => "#E5484D",
            MarkerColor::Amber => "#E09F3E",
            MarkerColor::White => "#F2F2EE",
            MarkerColor::Green => "#46C37B",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FrameMarker {
    pub kind: MarkerKind,
    pub color: MarkerColor,
    pub seed: u32,
}

impl Default for FrameMarker {
    fn default() -> Self {
        Self {
            kind: MarkerKind::None,
            color: MarkerColor::Red,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FrameItem {
    pub id: String,
    pub index: usize,
    pub frame_number: String,
    pub original_filename: String,
    pub source_rel_path: Option<String>,
    pub source_abs_path: Option<String>,
    pub cached_preview_path: Option<String>,
    pub cached_source_path: Option<String>,
    pub source_missing: bool,
    pub is_live_ingested: bool,
    pub width: u32,
    pub height: u32,
    pub crop: FrameCrop,
    pub marker: FrameMarker,
    #[serde(default)]
    pub shot_date: Option<String>,
    #[serde(default)]
    pub camera: Option<String>,
    #[serde(default)]
    pub lens: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NoteAnchor {
    Sheet,
    Frame { frame_id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoteFontFamily {
    #[default]
    Hand,
    Mono,
    Sans,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MarkerNote {
    pub id: String,
    pub text: String,
    /// Normalized 0..1 coordinates on sheet (for Sheet anchor) or within frame (for Frame anchor)
    pub x: f32,
    pub y: f32,
    pub anchor: NoteAnchor,
    pub color: MarkerColor,
    /// Slant angle in degrees, default -2.5° (range -6.0 .. +4.0)
    pub tilt_deg: f32,
    pub font_size: f32,
    pub seed: u32,
    #[serde(default)]
    pub font_family: NoteFontFamily,
}

impl MarkerNote {
    pub fn new(text: String, x: f32, y: f32, anchor: NoteAnchor, color: MarkerColor) -> Self {
        let id = Uuid::new_v4().to_string();
        let seed = id.bytes().fold(1337u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
        Self {
            id,
            text,
            x,
            y,
            anchor,
            color,
            tilt_deg: -2.5,
            font_size: 20.0,
            seed,
            font_family: NoteFontFamily::Hand,
        }
    }
}

fn default_amber_color() -> MarkerColor {
    MarkerColor::Amber
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SplitMarker {
    pub id: String,
    pub before_frame_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_amber_color")]
    pub color: MarkerColor,
    #[serde(default)]
    pub seed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SheetSurface {
    Darkroom,
    MattePaper,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StripRenderMode {
    #[default]
    ContactPrint,
    FilmBase,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BurnBleedMode {
    #[default]
    Auto,
    Off,
    Manual,
}

fn default_burn_feather() -> f32 {
    0.09
}

fn default_burn_halation() -> f32 {
    0.60
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SheetOptions {
    pub analog_feel: bool,
    pub paper_texture: bool,
    /// Shows/hides the minimal bottom-right WARMSHEET archival corner stamp
    pub plain_stamp: bool,
    /// "블랭크 리베이트 번호 표시" (default false)
    pub show_blank_rebate_numbers: bool,
    pub show_header_metadata: bool,
    #[serde(default = "default_true")]
    pub show_split_and_cut_marks: bool,
    pub surface: SheetSurface,
    #[serde(default)]
    pub strip_render_mode: StripRenderMode,
    #[serde(default)]
    pub burn_bleed_mode: BurnBleedMode,
    #[serde(default)]
    pub leader_burn_width: Option<f32>,
    #[serde(default)]
    pub tail_burn_width: Option<f32>,
    #[serde(default = "default_burn_feather")]
    pub burn_feather: f32,
    #[serde(default = "default_burn_halation")]
    pub burn_halation: f32,
}

impl Default for SheetOptions {
    fn default() -> Self {
        Self {
            analog_feel: true,
            paper_texture: false,
            plain_stamp: true,
            show_blank_rebate_numbers: false,
            show_header_metadata: true,
            show_split_and_cut_marks: true,
            surface: SheetSurface::Darkroom,
            strip_render_mode: StripRenderMode::ContactPrint,
            burn_bleed_mode: BurnBleedMode::Auto,
            leader_burn_width: None,
            tail_burn_width: None,
            burn_feather: default_burn_feather(),
            burn_halation: default_burn_halation(),
        }
    }
}

fn default_development_process() -> String {
    "C-41".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct DateSessionEntry {
    #[serde(default)]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lng: Option<f64>,
}

impl DateSessionEntry {
    pub fn is_empty(&self) -> bool {
        self.note.trim().is_empty() && self.lat.is_none() && self.lng.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WsheetProject {
    #[serde(default)]
    pub id: String,
    pub schema_version: u32,
    pub roll_title: String,
    pub shot_date: String,
    #[serde(default)]
    pub shot_dates: Vec<String>,
    #[serde(default)]
    pub date_entries: BTreeMap<String, DateSessionEntry>,
    pub film_stock_id: String,
    pub format: FilmFormat,
    pub layout: SheetLayout,
    pub camera_lens: String,
    #[serde(default)]
    pub cameras: Vec<String>,
    #[serde(default)]
    pub lenses: Vec<String>,
    #[serde(default = "default_development_process")]
    pub development_process: String,
    #[serde(default)]
    pub developer_or_lab: String,
    pub scanner_model: String,
    pub negative_engine: String,
    pub lab_look: String,
    pub cut_count: usize,
    pub picked_count: usize,
    pub rejected_count: usize,
    pub frames: Vec<FrameItem>,
    pub notes: Vec<MarkerNote>,
    #[serde(default)]
    pub split_markers: Vec<SplitMarker>,
    pub options: SheetOptions,
    #[serde(default)]
    pub project_path: Option<String>,
}

impl Default for WsheetProject {
    fn default() -> Self {
        let format = FilmFormat::Format135;
        let layout = format.default_layout();
        let today = Utc::now().format("%Y-%m-%d").to_string();
        Self {
            id: Uuid::new_v4().to_string(),
            schema_version: WSHEET_SCHEMA_VERSION,
            roll_title: "ROLL 001 — UNTITLED".to_string(),
            shot_date: today.clone(),
            shot_dates: vec![today],
            date_entries: BTreeMap::new(),
            film_stock_id: "kodak-portra-400".to_string(),
            format,
            layout,
            camera_lens: "Leica M6 · 35mm f/2 Summicron".to_string(),
            cameras: vec!["Leica M6".to_string()],
            lenses: vec!["35mm f/2 Summicron".to_string()],
            development_process: default_development_process(),
            developer_or_lab: String::new(),
            scanner_model: "Nikon Coolscan 5000 ED".to_string(),
            negative_engine: "Warmscan Engine v2".to_string(),
            lab_look: "Frontier Neutral".to_string(),
            cut_count: 0,
            picked_count: 0,
            rejected_count: 0,
            frames: Vec::new(),
            notes: Vec::new(),
            split_markers: Vec::new(),
            options: SheetOptions::default(),
            project_path: None,
        }
    }
}

pub fn sanitize_identifier(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.contains("..")
        || trimmed.chars().any(|c| matches!(c, '/' | '\\' | ':' | '\0'))
    {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn push_unique_trimmed(list: &mut Vec<String>, raw: &str) {
    let clean = raw.trim();
    if clean.is_empty() {
        return;
    }
    if !list.iter().any(|existing| existing == clean) {
        list.push(clean.to_string());
    }
}

pub fn format_dates_summary(dates: &[String]) -> String {
    let mut sorted: Vec<String> = dates
        .iter()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(|d| d.to_string())
        .collect();
    sorted.sort();
    sorted.dedup();
    match sorted.len() {
        0 => String::new(),
        1 => sorted[0].clone(),
        2 => format!("{}, {}", sorted[0], sorted[1]),
        _ => format!("{} — {}", sorted[0], sorted[sorted.len() - 1]),
    }
}

pub fn format_camera_lens_summary(cameras: &[String], lenses: &[String]) -> String {
    let cam = cameras.join(", ");
    let lens = lenses.join(", ");
    match (cam.is_empty(), lens.is_empty()) {
        (false, false) => format!("{cam} · {lens}"),
        (false, true) => cam,
        (true, false) => lens,
        (true, true) => String::new(),
    }
}

pub fn format_development_summary(process: &str, developer_or_lab: &str) -> String {
    let proc_clean = process.trim();
    let lab_clean = developer_or_lab.trim();
    match (proc_clean.is_empty(), lab_clean.is_empty()) {
        (false, false) => format!("{proc_clean} · {lab_clean}"),
        (false, true) => proc_clean.to_string(),
        (true, false) => lab_clean.to_string(),
        (true, true) => String::new(),
    }
}

impl WsheetProject {
    /// Normalizes UUID, migrates legacy `shot_date`/`camera_lens` fields, merges per-frame
    /// overrides into sheet-level arrays, and keeps legacy summary strings synchronized.
    pub fn normalize_metadata(&mut self) {
        self.id = sanitize_identifier(&self.id).unwrap_or_else(|| Uuid::new_v4().to_string());

        for frame in &mut self.frames {
            match sanitize_identifier(&frame.id) {
                Some(clean_id) => {
                    frame.id = clean_id;
                }
                None => {
                    let new_id = Uuid::new_v4().to_string();
                    let old_id = std::mem::replace(&mut frame.id, new_id.clone());
                    if !old_id.is_empty() {
                        for note in &mut self.notes {
                            if let NoteAnchor::Frame { frame_id } = &mut note.anchor {
                                if *frame_id == old_id {
                                    *frame_id = new_id.clone();
                                }
                            }
                        }
                        for sm in &mut self.split_markers {
                            if sm.before_frame_id == old_id {
                                sm.before_frame_id = new_id.clone();
                            }
                        }
                    }
                }
            }
        }

        // Legacy shot_date migration when shot_dates is empty
        if self.shot_dates.is_empty() && !self.shot_date.trim().is_empty() {
            let normalized = self
                .shot_date
                .replace('—', ",")
                .replace('–', ",")
                .replace(" - ", ",");
            for part in normalized.split(',') {
                push_unique_trimmed(&mut self.shot_dates, part);
            }
        }

        // Legacy camera_lens migration when cameras & lenses are both empty
        if self.cameras.is_empty() && self.lenses.is_empty() && !self.camera_lens.trim().is_empty() {
            let parts: Vec<&str> = self.camera_lens.split('·').collect();
            if let Some(cam_part) = parts.first() {
                for c in cam_part.split(',') {
                    push_unique_trimmed(&mut self.cameras, c);
                }
            }
            if parts.len() > 1 {
                for lens_seg in &parts[1..] {
                    for l in lens_seg.split(',') {
                        push_unique_trimmed(&mut self.lenses, l);
                    }
                }
            }
        }

        // Clean existing sheet-level vectors
        let mut clean_dates = Vec::new();
        for d in std::mem::take(&mut self.shot_dates) {
            push_unique_trimmed(&mut clean_dates, &d);
        }
        let mut clean_cameras = Vec::new();
        for c in std::mem::take(&mut self.cameras) {
            push_unique_trimmed(&mut clean_cameras, &c);
        }
        let mut clean_lenses = Vec::new();
        for l in std::mem::take(&mut self.lenses) {
            push_unique_trimmed(&mut clean_lenses, &l);
        }

        // Merge per-cut overrides into sheet-level arrays
        for frame in &mut self.frames {
            if let Some(d) = frame.shot_date.as_deref() {
                let t = d.trim();
                if t.is_empty() {
                    frame.shot_date = None;
                } else {
                    push_unique_trimmed(&mut clean_dates, t);
                }
            }
            if let Some(c) = frame.camera.as_deref() {
                let t = c.trim();
                if t.is_empty() {
                    frame.camera = None;
                } else {
                    push_unique_trimmed(&mut clean_cameras, t);
                }
            }
            if let Some(l) = frame.lens.as_deref() {
                let t = l.trim();
                if t.is_empty() {
                    frame.lens = None;
                } else {
                    push_unique_trimmed(&mut clean_lenses, t);
                }
            }
        }

        // Preserve user-chosen ordering so [0] reliably stays the roll default (DEF)
        let default_date = clean_dates.first().cloned();
        let default_camera = clean_cameras.first().cloned();
        let default_lens = clean_lenses.first().cloned();

        // Normalize per-frame overrides: values matching roll[0] collapse to None, others are trimmed
        for frame in &mut self.frames {
            if let Some(d) = frame.shot_date.as_deref() {
                let t = d.trim();
                if t.is_empty() || default_date.as_deref() == Some(t) {
                    frame.shot_date = None;
                } else if t != d {
                    frame.shot_date = Some(t.to_string());
                }
            }
            if let Some(c) = frame.camera.as_deref() {
                let t = c.trim();
                if t.is_empty() || default_camera.as_deref() == Some(t) {
                    frame.camera = None;
                } else if t != c {
                    frame.camera = Some(t.to_string());
                }
            }
            if let Some(l) = frame.lens.as_deref() {
                let t = l.trim();
                if t.is_empty() || default_lens.as_deref() == Some(t) {
                    frame.lens = None;
                } else if t != l {
                    frame.lens = Some(t.to_string());
                }
            }
        }

        self.shot_dates = clean_dates;
        self.cameras = clean_cameras;
        self.lenses = clean_lenses;

        // Clean date_entries: trim keys & notes, skip empty keys, prune empty entries
        // (including orphaned empty dates not in shot_dates) while preserving non-empty note or lat/lng
        let mut clean_date_entries: BTreeMap<String, DateSessionEntry> = BTreeMap::new();
        for (raw_date, mut entry) in std::mem::take(&mut self.date_entries) {
            let clean_key = raw_date.trim();
            if clean_key.is_empty() {
                continue;
            }
            entry.note = entry.note.trim().to_string();
            if entry.is_empty() {
                continue;
            }
            clean_date_entries.insert(clean_key.to_string(), entry);
        }
        self.date_entries = clean_date_entries;

        // Sync backwards-compatible summary fields
        self.shot_date = format_dates_summary(&self.shot_dates);
        self.camera_lens = format_camera_lens_summary(&self.cameras, &self.lenses);
    }

    pub fn dates_display(&self) -> String {
        if !self.shot_dates.is_empty() {
            format_dates_summary(&self.shot_dates)
        } else {
            self.shot_date.clone()
        }
    }

    pub fn camera_lens_display(&self) -> String {
        if !self.cameras.is_empty() || !self.lenses.is_empty() {
            format_camera_lens_summary(&self.cameras, &self.lenses)
        } else {
            self.camera_lens.clone()
        }
    }

    pub fn development_display(&self) -> String {
        format_development_summary(&self.development_process, &self.developer_or_lab)
    }

    pub fn recompute_stats(&mut self) {
        self.normalize_metadata();
        for (i, frame) in self.frames.iter_mut().enumerate() {
            frame.index = i;
            if frame.frame_number.trim().is_empty() {
                frame.frame_number = format!("{}", i + 1);
            }
        }
        self.cut_count = self.frames.len();
        self.picked_count = self
            .frames
            .iter()
            .filter(|f| f.marker.kind == MarkerKind::Pick)
            .count();
        self.rejected_count = self
            .frames
            .iter()
            .filter(|f| f.marker.kind == MarkerKind::Reject)
            .count();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmscanSessionPayload {
    #[serde(default)]
    pub session_id: Option<String>,
    pub roll_title: Option<String>,
    pub shot_date: Option<String>,
    #[serde(default)]
    pub shot_dates: Option<Vec<String>>,
    pub film_stock_id: Option<String>,
    pub format: Option<FilmFormat>,
    pub camera_lens: Option<String>,
    #[serde(default)]
    pub cameras: Option<Vec<String>>,
    #[serde(default)]
    pub lenses: Option<Vec<String>>,
    #[serde(default)]
    pub development_process: Option<String>,
    #[serde(default)]
    pub developer_or_lab: Option<String>,
    pub scanner_model: Option<String>,
    pub negative_engine: Option<String>,
    pub lab_look: Option<String>,
    pub clear_existing: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmscanIngestPayload {
    pub file_path: Option<String>,
    pub image_base64: Option<String>,
    pub filename: Option<String>,
    pub frame_number: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmscanManifest {
    pub roll_title: Option<String>,
    pub shot_date: Option<String>,
    #[serde(default)]
    pub shot_dates: Option<Vec<String>>,
    pub film_stock_id: Option<String>,
    pub format: Option<FilmFormat>,
    pub camera_lens: Option<String>,
    #[serde(default)]
    pub cameras: Option<Vec<String>>,
    #[serde(default)]
    pub lenses: Option<Vec<String>>,
    #[serde(default)]
    pub development_process: Option<String>,
    #[serde(default)]
    pub developer_or_lab: Option<String>,
    pub scanner_model: Option<String>,
    pub negative_engine: Option<String>,
    pub lab_look: Option<String>,
    pub files: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsheet_v1_serialization_roundtrip_and_stats() {
        let mut project = WsheetProject::default();
        project.roll_title = "SEOUL AUTUMN 2026".to_string();
        project.film_stock_id = "kodak-double-x-5222".to_string();
        project.frames.push(FrameItem {
            id: "f-1".into(),
            index: 0,
            frame_number: "1".into(),
            original_filename: "IMG_0001.tif".into(),
            source_rel_path: Some("scans/IMG_0001.tif".into()),
            source_abs_path: Some("/tmp/scans/IMG_0001.tif".into()),
            cached_preview_path: Some("/tmp/proj_assets/previews/f-1.jpg".into()),
            cached_source_path: None,
            source_missing: false,
            is_live_ingested: false,
            width: 3600,
            height: 2400,
            crop: FrameCrop {
                zoom: 1.08,
                dx: 0.02,
                dy: -0.01,
            },
            marker: FrameMarker {
                kind: MarkerKind::Pick,
                color: MarkerColor::Red,
                seed: 7,
            },
            shot_date: None,
            camera: None,
            lens: None,
        });
        project.frames.push(FrameItem {
            id: "f-2".into(),
            index: 1,
            frame_number: "2".into(),
            original_filename: "IMG_0002.tif".into(),
            source_rel_path: None,
            source_abs_path: None,
            cached_preview_path: Some("/tmp/proj_assets/live/f-2.jpg".into()),
            cached_source_path: Some("/tmp/proj_assets/live/f-2.jpg".into()),
            source_missing: false,
            is_live_ingested: true,
            width: 2000,
            height: 1333,
            crop: FrameCrop::default(),
            marker: FrameMarker {
                kind: MarkerKind::Reject,
                color: MarkerColor::Amber,
                seed: 9,
            },
            shot_date: None,
            camera: None,
            lens: None,
        });
        project.notes.push(MarkerNote::new(
            "PRINT 8x10 +0.5".into(),
            0.25,
            0.82,
            NoteAnchor::Frame {
                frame_id: "f-1".into(),
            },
            MarkerColor::White,
        ));
        project.recompute_stats();

        assert_eq!(project.schema_version, 1);
        assert_eq!(project.cut_count, 2);
        assert_eq!(project.picked_count, 1);
        assert_eq!(project.rejected_count, 1);
        assert!(!project.options.show_blank_rebate_numbers);
        assert!(project.options.plain_stamp);

        let json = serde_json::to_string_pretty(&project).unwrap();
        let parsed: WsheetProject = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, project);
        assert_eq!(parsed.options.strip_render_mode, StripRenderMode::ContactPrint);
    }

    #[test]
    fn legacy_wsheet_without_strip_render_mode_defaults_to_contact_print() {
        let project = WsheetProject::default();
        let mut val = serde_json::to_value(&project).unwrap();
        val.get_mut("options")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("strip_render_mode");
        let legacy_json = serde_json::to_string(&val).unwrap();
        let loaded: WsheetProject = serde_json::from_str(&legacy_json).unwrap();
        assert_eq!(loaded.options.strip_render_mode, StripRenderMode::ContactPrint);
    }

    #[test]
    fn legacy_v1_metadata_migrates_and_merges_per_frame_overrides() {
        // Simulate an older v1 .wsheet file without id, shot_dates, cameras, lenses, development fields
        let legacy_json = r#"{
            "schema_version": 1,
            "roll_title": "OLD ROLL",
            "shot_date": "2026-12-10",
            "film_stock_id": "kodak-portra-400",
            "format": "135",
            "layout": { "preset_id": "6x6", "cols": 6, "rows": 6 },
            "camera_lens": "Leica M6 · 35mm f/2 Summicron",
            "scanner_model": "Nikon Coolscan 5000 ED",
            "negative_engine": "Warmscan Engine v2",
            "lab_look": "Frontier Neutral",
            "cut_count": 1,
            "picked_count": 0,
            "rejected_count": 0,
            "frames": [{
                "id": "f-legacy-1",
                "index": 0,
                "frame_number": "1",
                "original_filename": "01.jpg",
                "source_rel_path": null,
                "source_abs_path": null,
                "cached_preview_path": null,
                "cached_source_path": null,
                "source_missing": false,
                "is_live_ingested": false,
                "width": 3600,
                "height": 2400,
                "crop": { "zoom": 1.0, "dx": 0.0, "dy": 0.0 },
                "marker": { "kind": "none", "color": "red", "seed": 1 }
            }],
            "notes": [],
            "options": {
                "analog_feel": true,
                "paper_texture": false,
                "plain_stamp": true,
                "show_blank_rebate_numbers": false,
                "show_header_metadata": true,
                "surface": "darkroom"
            }
        }"#;

        let mut loaded: WsheetProject = serde_json::from_str(legacy_json).unwrap();
        assert!(loaded.id.is_empty());
        assert_eq!(loaded.development_process, "C-41");

        // Add per-cut override with a second date, camera & lens and normalize
        loaded.frames[0].shot_date = Some("2026-12-14".into());
        loaded.frames[0].camera = Some("Nikon FM2".into());
        loaded.frames[0].lens = Some("50mm f/1.4".into());
        loaded.recompute_stats();

        assert!(!loaded.id.is_empty(), "Missing UUID should be auto-generated");
        assert_eq!(loaded.shot_dates, vec!["2026-12-10", "2026-12-14"]);
        assert_eq!(loaded.shot_date, "2026-12-10, 2026-12-14");
        assert_eq!(loaded.cameras, vec!["Leica M6", "Nikon FM2"]);
        assert_eq!(loaded.lenses, vec!["35mm f/2 Summicron", "50mm f/1.4"]);
        assert_eq!(
            loaded.camera_lens,
            "Leica M6, Nikon FM2 · 35mm f/2 Summicron, 50mm f/1.4"
        );

        // Adding a 3rd date should format as a sorted date range
        loaded.shot_dates.push("2026-12-21".into());
        loaded.recompute_stats();
        assert_eq!(loaded.shot_date, "2026-12-10 — 2026-12-21");
        // Legacy v1 layout without target_frame_count defaults to AUTO (None)
        assert_eq!(loaded.layout.target_frame_count, None);
        assert_eq!(loaded.layout.effective_slot_count(14), 14);
        assert_eq!(loaded.layout.total_rows_for(14), 3);
        assert_eq!(loaded.layout.row_cols_for(0, 14), 6);
        assert_eq!(loaded.layout.row_cols_for(1, 14), 6);
        assert_eq!(loaded.layout.row_cols_for(2, 14), 2);
    }

    #[test]
    fn legacy_wsheet_note_without_font_family_defaults_to_hand() {
        let mut project = WsheetProject::default();
        project.notes.push(MarkerNote::new(
            "LEGACY NOTE".into(),
            0.3,
            0.4,
            NoteAnchor::Sheet,
            MarkerColor::Red,
        ));
        let mut val = serde_json::to_value(&project).unwrap();
        val.get_mut("notes")
            .unwrap()
            .as_array_mut()
            .unwrap()[0]
            .as_object_mut()
            .unwrap()
            .remove("font_family");
        let legacy_json = serde_json::to_string(&val).unwrap();
        let loaded: WsheetProject = serde_json::from_str(&legacy_json).unwrap();
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].text, "LEGACY NOTE");
        assert_eq!(loaded.notes[0].font_family, NoteFontFamily::Hand);
    }

    #[test]
    fn legacy_wsheet_lacking_split_markers_and_toggle_defaults_cleanly_and_roundtrips() {
        let mut project = WsheetProject::default();
        let mut val = serde_json::to_value(&project).unwrap();
        val.as_object_mut().unwrap().remove("split_markers");
        val.get_mut("options")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("show_split_and_cut_marks");

        let legacy_json = serde_json::to_string(&val).unwrap();
        let loaded: WsheetProject = serde_json::from_str(&legacy_json).unwrap();
        assert!(loaded.split_markers.is_empty());
        assert!(loaded.options.show_split_and_cut_marks);

        // Minimal SplitMarker JSON defaults label, color (Amber), and seed
        let minimal_marker_json = r#"{ "id": "sm-min", "before_frame_id": "f-10" }"#;
        let parsed_min: SplitMarker = serde_json::from_str(minimal_marker_json).unwrap();
        assert_eq!(parsed_min.id, "sm-min");
        assert_eq!(parsed_min.before_frame_id, "f-10");
        assert_eq!(parsed_min.label, "");
        assert_eq!(parsed_min.color, MarkerColor::Amber);
        assert_eq!(parsed_min.seed, 0);

        // Full SplitMarker roundtrip inside WsheetProject
        let marker = SplitMarker {
            id: "sm-1".into(),
            before_frame_id: "f-15".into(),
            label: "성수동 → 을지로".into(),
            color: MarkerColor::Red,
            seed: 90210,
        };
        project.split_markers.push(marker.clone());
        project.options.show_split_and_cut_marks = false;

        let json = serde_json::to_string_pretty(&project).unwrap();
        let roundtripped: WsheetProject = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped.split_markers, vec![marker]);
        assert!(!roundtripped.options.show_split_and_cut_marks);
    }

    #[test]
    fn normalize_metadata_collapses_default_overrides_and_preserves_promoted_default_date_order() {
        let mut project = WsheetProject::default();
        project.shot_dates = vec!["2026-12-14".into(), "2026-12-10".into()];
        project.cameras = vec!["Leica M6".into(), "Nikon FM2".into()];
        project.lenses = vec!["35mm f/2 Summicron".into(), "50mm f/1.4".into()];
        project.frames = vec![
            FrameItem {
                id: "f-1".into(),
                index: 0,
                frame_number: "1".into(),
                original_filename: "01.jpg".into(),
                source_rel_path: None,
                source_abs_path: None,
                cached_preview_path: None,
                cached_source_path: None,
                source_missing: false,
                is_live_ingested: false,
                width: 3600,
                height: 2400,
                crop: FrameCrop::default(),
                marker: FrameMarker::default(),
                // Matches roll[0] defaults (with whitespace) -> should collapse to None
                shot_date: Some(" 2026-12-14 ".into()),
                camera: Some("Leica M6".into()),
                lens: Some("  35mm f/2 Summicron  ".into()),
            },
            FrameItem {
                id: "f-2".into(),
                index: 1,
                frame_number: "2".into(),
                original_filename: "02.jpg".into(),
                source_rel_path: None,
                source_abs_path: None,
                cached_preview_path: None,
                cached_source_path: None,
                source_missing: false,
                is_live_ingested: false,
                width: 3600,
                height: 2400,
                crop: FrameCrop::default(),
                marker: FrameMarker::default(),
                // Non-default overrides with surrounding whitespace -> preserved & trimmed
                shot_date: Some(" 2026-12-10 ".into()),
                camera: Some(" Nikon FM2 ".into()),
                lens: Some(" 50mm f/1.4 ".into()),
            },
        ];

        project.recompute_stats();

        // Roll default overrides collapse to None; non-default overrides stay trimmed
        assert_eq!(project.frames[0].shot_date, None);
        assert_eq!(project.frames[0].camera, None);
        assert_eq!(project.frames[0].lens, None);
        assert_eq!(project.frames[1].shot_date.as_deref(), Some("2026-12-10"));
        assert_eq!(project.frames[1].camera.as_deref(), Some("Nikon FM2"));
        assert_eq!(project.frames[1].lens.as_deref(), Some("50mm f/1.4"));

        // Promoted default date stays at shot_dates[0], while display & summary stay chronological
        assert_eq!(project.shot_dates, vec!["2026-12-14", "2026-12-10"]);
        assert_eq!(project.shot_dates[0], "2026-12-14");
        assert_eq!(project.shot_date, "2026-12-10, 2026-12-14");
        assert_eq!(project.dates_display(), "2026-12-10, 2026-12-14");

        // Adding a 3rd date still preserves shot_dates[0] while formatting min — max chronologically
        project.shot_dates.push("2026-12-21".into());
        project.recompute_stats();
        assert_eq!(project.shot_dates, vec!["2026-12-14", "2026-12-10", "2026-12-21"]);
        assert_eq!(project.shot_date, "2026-12-10 — 2026-12-21");
        assert_eq!(project.dates_display(), "2026-12-10 — 2026-12-21");
    }

    #[test]
    fn date_entries_legacy_load_skip_serializing_and_normalization() {
        // 1. Legacy .wsheet JSON without date_entries loads cleanly with empty map
        let project = WsheetProject::default();
        let mut val = serde_json::to_value(&project).unwrap();
        val.as_object_mut().unwrap().remove("date_entries");
        let legacy_json = serde_json::to_string(&val).unwrap();
        let loaded: WsheetProject = serde_json::from_str(&legacy_json).unwrap();
        assert!(loaded.date_entries.is_empty());

        // 2. DateSessionEntry with note only omits lat/lng during serialization;
        //    entry with lat/lng roundtrips cleanly
        let note_only = DateSessionEntry {
            note: "제주 협재".into(),
            lat: None,
            lng: None,
        };
        let note_only_val = serde_json::to_value(&note_only).unwrap();
        let note_only_obj = note_only_val.as_object().unwrap();
        assert_eq!(note_only_obj.get("note").and_then(|v| v.as_str()), Some("제주 협재"));
        assert!(!note_only_obj.contains_key("lat"), "lat=None should be skipped");
        assert!(!note_only_obj.contains_key("lng"), "lng=None should be skipped");

        let with_coords = DateSessionEntry {
            note: "성수동 카페".into(),
            lat: Some(37.5445),
            lng: Some(127.0561),
        };
        let coords_json = serde_json::to_string(&with_coords).unwrap();
        let parsed_coords: DateSessionEntry = serde_json::from_str(&coords_json).unwrap();
        assert_eq!(parsed_coords, with_coords);

        // 3. normalize_metadata drops empty date_entries (including orphaned empty dates)
        //    while trimming and preserving entries with non-empty note or lat/lng
        let mut proj = WsheetProject::default();
        proj.shot_dates = vec!["2026-12-10".into(), "2026-12-14".into()];
        proj.date_entries.insert(
            " 2026-12-10 ".into(),
            DateSessionEntry {
                note: "  제주 협재  ".into(),
                lat: None,
                lng: None,
            },
        );
        proj.date_entries.insert(
            "2026-12-14".into(),
            DateSessionEntry {
                note: "   ".into(),
                lat: None,
                lng: None,
            },
        );
        proj.date_entries.insert(
            "2026-12-20".into(), // orphaned date with empty entry -> must be pruned
            DateSessionEntry::default(),
        );
        proj.date_entries.insert(
            "   ".into(), // empty key with note -> must be skipped
            DateSessionEntry {
                note: "무시될 메모".into(),
                lat: None,
                lng: None,
            },
        );
        proj.date_entries.insert(
            "2026-12-22".into(), // orphaned date with coords -> must be preserved
            DateSessionEntry {
                note: "  ".into(),
                lat: Some(33.3941),
                lng: Some(126.2397),
            },
        );

        proj.normalize_metadata();

        assert_eq!(proj.date_entries.len(), 2);
        assert_eq!(
            proj.date_entries.get("2026-12-10"),
            Some(&DateSessionEntry {
                note: "제주 협재".into(),
                lat: None,
                lng: None,
            })
        );
        assert!(!proj.date_entries.contains_key("2026-12-14"));
        assert!(!proj.date_entries.contains_key("2026-12-20"));
        assert_eq!(
            proj.date_entries.get("2026-12-22"),
            Some(&DateSessionEntry {
                note: String::new(),
                lat: Some(33.3941),
                lng: Some(126.2397),
            })
        );
    }

    #[test]
    fn strip_cut_anchor_start_and_end_ranges_and_alignment() {
        // 39 cuts, 6 cols with End anchor: Row 0 -> (0, 3) align_right=true, Rows 1..=6 -> 6 cuts each
        let layout_6_end = SheetLayout {
            preset_id: "6x6".into(),
            cols: 6,
            rows: 6,
            target_frame_count: None,
            cut_anchor: StripCutAnchor::End,
        };
        assert_eq!(layout_6_end.total_rows_for(39), 7);
        assert_eq!(layout_6_end.row_range_for(0, 39), (0, 3));
        assert_eq!(layout_6_end.row_cols_for(0, 39), 3);
        assert!(layout_6_end.row_align_right_for(0, 39));
        for row in 1..=6 {
            assert_eq!(layout_6_end.row_range_for(row, 39), (3 + (row - 1) * 6, 6));
            assert_eq!(layout_6_end.row_cols_for(row, 39), 6);
            assert!(!layout_6_end.row_align_right_for(row, 39));
        }
        assert_eq!(layout_6_end.row_range_for(6, 39), (33, 6));

        // 36 cuts, 6 cols with End anchor: rem == 0 -> all rows full 6 cuts, align_right=false
        assert_eq!(layout_6_end.total_rows_for(36), 6);
        for row in 0..6 {
            assert_eq!(layout_6_end.row_range_for(row, 36), (row * 6, 6));
            assert_eq!(layout_6_end.row_cols_for(row, 36), 6);
            assert!(!layout_6_end.row_align_right_for(row, 36));
        }

        // 14 cuts, 5 cols with End anchor: Row 0 -> (0, 4) align_right=true, Row 1 -> (4, 5), Row 2 -> (9, 5)
        let layout_5_end = SheetLayout {
            preset_id: "5x7".into(),
            cols: 5,
            rows: 7,
            target_frame_count: None,
            cut_anchor: StripCutAnchor::End,
        };
        assert_eq!(layout_5_end.total_rows_for(14), 3);
        assert_eq!(layout_5_end.row_range_for(0, 14), (0, 4));
        assert!(layout_5_end.row_align_right_for(0, 14));
        assert_eq!(layout_5_end.row_range_for(1, 14), (4, 5));
        assert!(!layout_5_end.row_align_right_for(1, 14));
        assert_eq!(layout_5_end.row_range_for(2, 14), (9, 5));
        assert!(!layout_5_end.row_align_right_for(2, 14));

        // Start anchor preserves existing left-aligned behavior
        let layout_6_start = SheetLayout {
            preset_id: "6x6".into(),
            cols: 6,
            rows: 6,
            target_frame_count: None,
            cut_anchor: StripCutAnchor::Start,
        };
        assert_eq!(layout_6_start.total_rows_for(39), 7);
        for row in 0..6 {
            assert_eq!(layout_6_start.row_range_for(row, 39), (row * 6, 6));
            assert!(!layout_6_start.row_align_right_for(row, 39));
        }
        assert_eq!(layout_6_start.row_range_for(6, 39), (36, 3));
        assert!(!layout_6_start.row_align_right_for(6, 39));

        let layout_5_start = SheetLayout {
            preset_id: "5x7".into(),
            cols: 5,
            rows: 7,
            target_frame_count: None,
            cut_anchor: StripCutAnchor::Start,
        };
        assert_eq!(layout_5_start.row_range_for(0, 14), (0, 5));
        assert_eq!(layout_5_start.row_range_for(1, 14), (5, 5));
        assert_eq!(layout_5_start.row_range_for(2, 14), (10, 4));
        assert!(!layout_5_start.row_align_right_for(0, 14));
        assert!(!layout_5_start.row_align_right_for(2, 14));
    }

    #[test]
    fn legacy_wsheet_defaults_cut_anchor_and_burn_bleed_options() {
        let mut project = WsheetProject::default();
        let mut val = serde_json::to_value(&project).unwrap();
        val.get_mut("layout")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("cut_anchor");
        let opts = val.get_mut("options").unwrap().as_object_mut().unwrap();
        opts.remove("burn_bleed_mode");
        opts.remove("leader_burn_width");
        opts.remove("tail_burn_width");
        opts.remove("burn_feather");
        opts.remove("burn_halation");

        let legacy_json = serde_json::to_string(&val).unwrap();
        let loaded: WsheetProject = serde_json::from_str(&legacy_json).unwrap();
        assert_eq!(loaded.layout.cut_anchor, StripCutAnchor::Start);
        assert_eq!(loaded.options.burn_bleed_mode, BurnBleedMode::Auto);
        assert_eq!(loaded.options.leader_burn_width, None);
        assert_eq!(loaded.options.tail_burn_width, None);
        assert!((loaded.options.burn_feather - 0.09).abs() < 1e-6);
        assert!((loaded.options.burn_halation - 0.60).abs() < 1e-6);

        // Full roundtrip with custom End anchor & Manual burn bleed settings
        project.layout.cut_anchor = StripCutAnchor::End;
        project.options.burn_bleed_mode = BurnBleedMode::Manual;
        project.options.leader_burn_width = Some(0.45);
        project.options.tail_burn_width = Some(0.30);
        project.options.burn_feather = 0.14;
        project.options.burn_halation = 0.75;

        let rt_json = serde_json::to_string(&project).unwrap();
        let rt: WsheetProject = serde_json::from_str(&rt_json).unwrap();
        assert_eq!(rt.layout.cut_anchor, StripCutAnchor::End);
        assert_eq!(rt.options.burn_bleed_mode, BurnBleedMode::Manual);
        assert_eq!(rt.options.leader_burn_width, Some(0.45));
        assert_eq!(rt.options.tail_burn_width, Some(0.30));
        assert!((rt.options.burn_feather - 0.14).abs() < 1e-6);
        assert!((rt.options.burn_halation - 0.75).abs() < 1e-6);
    }

    #[test]
    fn sanitize_identifier_and_normalize_metadata_replace_unsafe_ids() {
        assert_eq!(sanitize_identifier("f-01"), Some("f-01".to_string()));
        assert_eq!(sanitize_identifier("  sheet-abc  "), Some("sheet-abc".to_string()));
        for bad in ["", "   ", ".", "..", "../evil", "a/b", "a\\b", "C:id", "bad\0id"] {
            assert_eq!(sanitize_identifier(bad), None, "Expected None for '{bad}'");
        }

        let mut proj = WsheetProject::default();
        proj.id = "../escape-sheet".to_string();
        proj.frames = vec![
            FrameItem {
                id: "safe-frame-1".into(),
                index: 0,
                frame_number: "1".into(),
                original_filename: "01.jpg".into(),
                source_rel_path: None,
                source_abs_path: None,
                cached_preview_path: None,
                cached_source_path: None,
                source_missing: false,
                is_live_ingested: false,
                width: 1200,
                height: 800,
                crop: FrameCrop::default(),
                marker: FrameMarker::default(),
                shot_date: None,
                camera: None,
                lens: None,
            },
            FrameItem {
                id: "sub/dir:bad".into(),
                index: 1,
                frame_number: "2".into(),
                original_filename: "02.jpg".into(),
                source_rel_path: None,
                source_abs_path: None,
                cached_preview_path: None,
                cached_source_path: None,
                source_missing: false,
                is_live_ingested: false,
                width: 1200,
                height: 800,
                crop: FrameCrop::default(),
                marker: FrameMarker::default(),
                shot_date: None,
                camera: None,
                lens: None,
            },
        ];
        proj.notes.push(MarkerNote::new(
            "Check".into(),
            0.5,
            0.5,
            NoteAnchor::Frame {
                frame_id: "sub/dir:bad".into(),
            },
            MarkerColor::Red,
        ));

        proj.normalize_metadata();

        assert!(Uuid::parse_str(&proj.id).is_ok(), "Unsafe project.id should become UUID v4");
        assert_eq!(proj.frames[0].id, "safe-frame-1");
        assert!(
            Uuid::parse_str(&proj.frames[1].id).is_ok(),
            "Unsafe frame.id should become UUID v4"
        );
        assert_eq!(
            proj.notes[0].anchor,
            NoteAnchor::Frame {
                frame_id: proj.frames[1].id.clone()
            }
        );
    }

    #[test]
    fn format_120_p27_serde_aliases_and_27_cut_start_end_layouts() {
        // Serialization & Warmscan alias deserialization
        let json = serde_json::to_string(&FilmFormat::Format120P27).unwrap();
        assert_eq!(json, "\"120_p27\"");
        assert_eq!(
            serde_json::from_str::<FilmFormat>("\"120_p27\"").unwrap(),
            FilmFormat::Format120P27
        );
        assert_eq!(
            serde_json::from_str::<FilmFormat>("\"p27\"").unwrap(),
            FilmFormat::Format120P27
        );
        assert_eq!(
            serde_json::from_str::<FilmFormat>("\"120_22x56\"").unwrap(),
            FilmFormat::Format120P27
        );

        assert!(FilmFormat::Format120P27.is_120());
        assert!(!FilmFormat::Format120P27.is_xpan());
        assert!((FilmFormat::Format120P27.frame_aspect_ratio() - (22.0 / 56.0)).abs() < 1e-6);

        // Default 7x4 AUTO layout with 27 cuts (Start: 7+7+7+6)
        let start_layout = FilmFormat::Format120P27.default_layout();
        assert_eq!(start_layout.preset_id, "7x4");
        assert_eq!(start_layout.cols, 7);
        assert_eq!(start_layout.rows, 4);
        assert_eq!(start_layout.target_frame_count, None);
        assert_eq!(start_layout.cut_anchor, StripCutAnchor::Start);
        assert_eq!(start_layout.effective_slot_count(27), 27);
        assert_eq!(start_layout.total_rows_for(27), 4);
        assert_eq!(start_layout.row_range_for(0, 27), (0, 7));
        assert_eq!(start_layout.row_range_for(1, 27), (7, 7));
        assert_eq!(start_layout.row_range_for(2, 27), (14, 7));
        assert_eq!(start_layout.row_range_for(3, 27), (21, 6));
        for r in 0..4 {
            assert!(!start_layout.row_align_right_for(r, 27));
        }

        // End anchor with 27 cuts (End: 6+7+7+7, Row 0 right-aligned)
        let mut end_layout = start_layout;
        end_layout.cut_anchor = StripCutAnchor::End;
        assert_eq!(end_layout.total_rows_for(27), 4);
        assert_eq!(end_layout.row_range_for(0, 27), (0, 6));
        assert_eq!(end_layout.row_range_for(1, 27), (6, 7));
        assert_eq!(end_layout.row_range_for(2, 27), (13, 7));
        assert_eq!(end_layout.row_range_for(3, 27), (20, 7));
        assert!(end_layout.row_align_right_for(0, 27));
        assert!(!end_layout.row_align_right_for(1, 27));
        assert!(!end_layout.row_align_right_for(2, 27));
        assert!(!end_layout.row_align_right_for(3, 27));
    }

    #[test]
    fn format_120_p27_ccw_serde_aliases_vertical_flag_and_27_28_cut_layouts() {
        let json = serde_json::to_string(&FilmFormat::Format120P27Ccw).unwrap();
        assert_eq!(json, "\"120_p27_ccw\"");
        assert_eq!(
            serde_json::from_str::<FilmFormat>("\"120_p27_ccw\"").unwrap(),
            FilmFormat::Format120P27Ccw
        );
        assert_eq!(
            serde_json::from_str::<FilmFormat>("\"p27_ccw\"").unwrap(),
            FilmFormat::Format120P27Ccw
        );
        assert_eq!(
            serde_json::from_str::<FilmFormat>("\"120_56x22\"").unwrap(),
            FilmFormat::Format120P27Ccw
        );

        assert!(FilmFormat::Format120P27Ccw.is_120());
        assert!(FilmFormat::Format120P27Ccw.is_vertical_strip());
        assert!(!FilmFormat::Format120P27.is_vertical_strip());
        assert!(!FilmFormat::Format135.is_vertical_strip());
        assert!((FilmFormat::Format120P27Ccw.frame_aspect_ratio() - (56.0 / 22.0)).abs() < 1e-6);

        // 27 cuts Start (7+7+7+6) & End (6+7+7+7 with strip 0 top-aligned via align_right=true)
        let start_layout = FilmFormat::Format120P27Ccw.default_layout();
        assert_eq!(start_layout.preset_id, "7x4");
        assert_eq!(start_layout.cols, 7);
        assert_eq!(start_layout.rows, 4);
        assert_eq!(start_layout.total_rows_for(27), 4);
        assert_eq!(start_layout.row_range_for(0, 27), (0, 7));
        assert_eq!(start_layout.row_range_for(3, 27), (21, 6));
        assert!(!start_layout.row_align_right_for(3, 27));

        let mut end_layout = start_layout.clone();
        end_layout.cut_anchor = StripCutAnchor::End;
        assert_eq!(end_layout.total_rows_for(27), 4);
        assert_eq!(end_layout.row_range_for(0, 27), (0, 6));
        assert_eq!(end_layout.row_range_for(1, 27), (6, 7));
        assert_eq!(end_layout.row_range_for(3, 27), (20, 7));
        assert!(end_layout.row_align_right_for(0, 27));
        assert!(!end_layout.row_align_right_for(1, 27));

        // 28 cuts full roll (7+7+7+7 in both Start & End)
        assert_eq!(start_layout.total_rows_for(28), 4);
        assert_eq!(start_layout.row_range_for(3, 28), (21, 7));
        assert_eq!(end_layout.total_rows_for(28), 4);
        assert_eq!(end_layout.row_range_for(0, 28), (0, 7));
        assert!(!end_layout.row_align_right_for(0, 28));
    }
}
