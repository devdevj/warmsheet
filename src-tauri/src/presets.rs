use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FilmCategory {
    ColorNegative,
    ColorPositive,
    BlackAndWhite,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PerfStyle {
    Ks,
    Bh1866,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BarcodeStyle {
    None,
    Dx135,
    KeykodeUss128,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RebateFontStyle {
    KodakGothic,
    FujiSlimSans,
    IlfordBoldSans,
    CinemaKeykode,
    CleanMono,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ColorPatchStyle {
    #[default]
    None,
    KodakRgbDots,
    FujiColorBlocks,
    CinemaControlBars,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FilmStockPreset {
    pub id: String,
    pub name: String,
    pub manufacturer: String,
    pub category: FilmCategory,
    pub rebate_label: String,
    pub secondary_code: String,
    pub fallback_label: Option<String>,
    pub blank_rebate: bool,
    pub base_color: String,
    pub base_clear_pet: bool,
    pub text_color: String,
    pub glow_color: String,
    pub glow_strength: f32,
    pub perf_style: PerfStyle,
    pub barcode_style: BarcodeStyle,
    pub keykode_prefix: Option<String>,
    pub has_zero_frame_dots: bool,
    pub has_half_frame_indices: bool,
    pub bold_frame_indices: bool,
    pub font_style: RebateFontStyle,
    #[serde(default)]
    pub color_patch_style: ColorPatchStyle,
    pub is_custom: bool,
}

struct PresetSeed<'a> {
    id: &'a str,
    name: &'a str,
    manufacturer: &'a str,
    category: FilmCategory,
    rebate_label: &'a str,
    secondary_code: &'a str,
    fallback_label: Option<&'a str>,
    blank_rebate: bool,
    base_color: &'a str,
    base_clear_pet: bool,
    text_color: &'a str,
    glow_color: &'a str,
    glow_strength: f32,
    perf_style: PerfStyle,
    barcode_style: BarcodeStyle,
    keykode_prefix: Option<&'a str>,
    has_zero_frame_dots: bool,
    has_half_frame_indices: bool,
    bold_frame_indices: bool,
    font_style: RebateFontStyle,
    color_patch_style: ColorPatchStyle,
}

impl<'a> PresetSeed<'a> {
    fn into_preset(self) -> FilmStockPreset {
        FilmStockPreset {
            id: self.id.to_string(),
            name: self.name.to_string(),
            manufacturer: self.manufacturer.to_string(),
            category: self.category,
            rebate_label: self.rebate_label.to_string(),
            secondary_code: self.secondary_code.to_string(),
            fallback_label: self.fallback_label.map(|s| s.to_string()),
            blank_rebate: self.blank_rebate,
            base_color: self.base_color.to_string(),
            base_clear_pet: self.base_clear_pet,
            text_color: self.text_color.to_string(),
            glow_color: self.glow_color.to_string(),
            glow_strength: self.glow_strength,
            perf_style: self.perf_style,
            barcode_style: self.barcode_style,
            keykode_prefix: self.keykode_prefix.map(|s| s.to_string()),
            has_zero_frame_dots: self.has_zero_frame_dots,
            has_half_frame_indices: self.has_half_frame_indices,
            bold_frame_indices: self.bold_frame_indices,
            font_style: self.font_style,
            color_patch_style: self.color_patch_style,
            is_custom: false,
        }
    }
}

static BUILTIN_PRESETS: OnceLock<Vec<FilmStockPreset>> = OnceLock::new();

fn init_builtin_presets() -> Vec<FilmStockPreset> {
    let seeds = vec![
        // ============================================================
        // COLOR NEGATIVE (26)
        // ============================================================
        PresetSeed {
            id: "kodak-portra-400",
            name: "Kodak Portra 400",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK PORTRA 400",
            secondary_code: "5056 · 6056",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#29180E",
            base_clear_pet: false,
            text_color: "#EBA84A",
            glow_color: "#FF9F2E",
            glow_strength: 0.55,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-portra-160",
            name: "Kodak Portra 160",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK PORTRA 160",
            secondary_code: "160-7",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#28170E",
            base_clear_pet: false,
            text_color: "#E8A44B",
            glow_color: "#FF9C2A",
            glow_strength: 0.52,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-portra-800",
            name: "Kodak Portra 800",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK PORTRA 800",
            secondary_code: "800-3",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2B190E",
            base_clear_pet: false,
            text_color: "#F0AB46",
            glow_color: "#FFA229",
            glow_strength: 0.58,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-gold-200",
            name: "Kodak Gold 200",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK 200",
            secondary_code: "GB 200-7",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2A180C",
            base_clear_pet: false,
            text_color: "#F2AC3F",
            glow_color: "#FFA424",
            glow_strength: 0.60,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-colorplus-200",
            name: "Kodak ColorPlus 200",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK 200-8",
            secondary_code: "200-8",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2A180D",
            base_clear_pet: false,
            text_color: "#E8A243",
            glow_color: "#F59A29",
            glow_strength: 0.55,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-ultramax-400",
            name: "Kodak UltraMax 400",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK 400-8",
            secondary_code: "GC 400",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2B190D",
            base_clear_pet: false,
            text_color: "#EDA844",
            glow_color: "#FF9E26",
            glow_strength: 0.56,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-ektar-100",
            name: "Kodak Ektar 100",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK EKTAR 100",
            secondary_code: "EKTAR 100",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#29160C",
            base_clear_pet: false,
            text_color: "#F3A339",
            glow_color: "#FF921F",
            glow_strength: 0.62,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-pro-image-100",
            name: "Kodak Pro Image 100",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK PRO IMAGE 100",
            secondary_code: "100-2",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2B1A0F",
            base_clear_pet: false,
            text_color: "#E5A148",
            glow_color: "#F79B2D",
            glow_strength: 0.52,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-kodacolor-100",
            name: "Kodak Kodacolor 100",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK 100-8",
            secondary_code: "VR 100",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#29180D",
            base_clear_pet: false,
            text_color: "#E7A142",
            glow_color: "#F59829",
            glow_strength: 0.54,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-kodacolor-200",
            name: "Kodak Kodacolor 200",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK 200-8",
            secondary_code: "VR 200",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2A180D",
            base_clear_pet: false,
            text_color: "#E9A445",
            glow_color: "#F89B2B",
            glow_strength: 0.55,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-ektacolor-pro-160",
            name: "Kodak Ektacolor Pro 160",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK EKTACOLOR PRO 160",
            secondary_code: "PRO 160",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#28170D",
            base_clear_pet: false,
            text_color: "#E39F46",
            glow_color: "#F3972A",
            glow_strength: 0.52,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-ektacolor-pro-400",
            name: "Kodak Ektacolor Pro 400",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK EKTACOLOR PRO 400",
            secondary_code: "PRO 400",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2A180E",
            base_clear_pet: false,
            text_color: "#E6A246",
            glow_color: "#F69A2B",
            glow_strength: 0.54,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-verita-200d",
            name: "Kodak Verita 200D",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "KODAK VERITA 200D",
            secondary_code: "VERITA 200D",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#2A190F",
            base_clear_pet: false,
            text_color: "#E9AA4E",
            glow_color: "#F8A236",
            glow_strength: 0.54,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-vision3-50d",
            name: "Kodak Vision3 50D",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "EASTMAN 5203",
            secondary_code: "5203",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#22150D",
            base_clear_pet: false,
            text_color: "#E69E45",
            glow_color: "#FF9624",
            glow_strength: 0.50,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KJ 03 8412"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        PresetSeed {
            id: "kodak-vision3-200t",
            name: "Kodak Vision3 200T",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "EASTMAN 5213",
            secondary_code: "5213",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#21150E",
            base_clear_pet: false,
            text_color: "#E49D47",
            glow_color: "#FF9426",
            glow_strength: 0.50,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KJ 13 4208"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        PresetSeed {
            id: "kodak-vision3-250d",
            name: "Kodak Vision3 250D",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "EASTMAN 5207",
            secondary_code: "5207",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#23150D",
            base_clear_pet: false,
            text_color: "#E8A248",
            glow_color: "#FF9A28",
            glow_strength: 0.52,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KJ 07 6190"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        PresetSeed {
            id: "kodak-vision3-500t",
            name: "Kodak Vision3 500T",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "EASTMAN 5219",
            secondary_code: "5219",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#20140E",
            base_clear_pet: false,
            text_color: "#E59B46",
            glow_color: "#FF9224",
            glow_strength: 0.52,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KJ 19 9041"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        PresetSeed {
            id: "kodak-vision3-250d-ahu",
            name: "Kodak Vision3 250D (AHU)",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "5207 AHU",
            secondary_code: "EASTMAN 5207 AHU",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#22160E",
            base_clear_pet: false,
            text_color: "#E9A54A",
            glow_color: "#FF9D2E",
            glow_strength: 0.52,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KJ 07 7214"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        PresetSeed {
            id: "kodak-vision3-500t-ahu",
            name: "Kodak Vision3 500T (AHU)",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "5219 AHU",
            secondary_code: "EASTMAN 5219 AHU",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#1F140E",
            base_clear_pet: false,
            text_color: "#E69D48",
            glow_color: "#FF9529",
            glow_strength: 0.52,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KJ 19 8832"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        PresetSeed {
            id: "kodak-aerocolor-iv-2460",
            name: "Kodak Aerocolor IV (2460)",
            manufacturer: "Kodak",
            category: FilmCategory::ColorNegative,
            rebate_label: "",
            secondary_code: "2460",
            fallback_label: Some("KODAK AEROCOLOR IV 2460"),
            blank_rebate: true,
            base_color: "#1B1C20",
            base_clear_pet: true,
            text_color: "#C9CED8",
            glow_color: "#A8B2C4",
            glow_strength: 0.25,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::None,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CleanMono,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "cinestill-50d",
            name: "CineStill 50D",
            manufacturer: "CineStill",
            category: FilmCategory::ColorNegative,
            rebate_label: "CINESTILL50D",
            secondary_code: "CS 50D",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#24140D",
            base_clear_pet: false,
            text_color: "#EC9A48",
            glow_color: "#FF7836",
            glow_strength: 0.65,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "cinestill-400d",
            name: "CineStill 400D",
            manufacturer: "CineStill",
            category: FilmCategory::ColorNegative,
            rebate_label: "CINESTILL 400D",
            secondary_code: "CS 400D",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#25150D",
            base_clear_pet: false,
            text_color: "#EF9E4B",
            glow_color: "#FF7B38",
            glow_strength: 0.65,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "fuji-100",
            name: "Fuji 100",
            manufacturer: "Fujifilm",
            category: FilmCategory::ColorNegative,
            rebate_label: "FUJI 100",
            secondary_code: "CN-16",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#24180F",
            base_clear_pet: false,
            text_color: "#D4EB52",
            glow_color: "#C2E835",
            glow_strength: 0.45,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::FujiColorBlocks,
        },
        PresetSeed {
            id: "fuji-200",
            name: "Fuji 200",
            manufacturer: "Fujifilm",
            category: FilmCategory::ColorNegative,
            rebate_label: "FUJIFILM 200",
            secondary_code: "CA 200",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#25190F",
            base_clear_pet: false,
            text_color: "#C4E85A",
            glow_color: "#AEDB3B",
            glow_strength: 0.45,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::FujiColorBlocks,
        },
        PresetSeed {
            id: "fuji-400",
            name: "Fuji 400",
            manufacturer: "Fujifilm",
            category: FilmCategory::ColorNegative,
            rebate_label: "FUJIFILM 400",
            secondary_code: "CH 400",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#251910",
            base_clear_pet: false,
            text_color: "#BFE65C",
            glow_color: "#A8D93B",
            glow_strength: 0.45,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::FujiColorBlocks,
        },
        PresetSeed {
            id: "fuji-superia-400",
            name: "Fuji Superia 400",
            manufacturer: "Fujifilm",
            category: FilmCategory::ColorNegative,
            rebate_label: "FUJI S-400",
            secondary_code: "CH-7",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#231910",
            base_clear_pet: false,
            text_color: "#DCF54C",
            glow_color: "#CCEE2A",
            glow_strength: 0.50,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::FujiColorBlocks,
        },
        // ============================================================
        // COLOR POSITIVE / E-6 SLIDE (4)
        // ============================================================
        PresetSeed {
            id: "fuji-velvia-50",
            name: "Fuji Velvia 50",
            manufacturer: "Fujifilm",
            category: FilmCategory::ColorPositive,
            rebate_label: "FUJI RVP50",
            secondary_code: "RVP50",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#08080A",
            base_clear_pet: false,
            text_color: "#D4E86A",
            glow_color: "#B8D844",
            glow_strength: 0.30,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::FujiColorBlocks,
        },
        PresetSeed {
            id: "fuji-provia-100f",
            name: "Fuji Provia 100F",
            manufacturer: "Fujifilm",
            category: FilmCategory::ColorPositive,
            rebate_label: "FUJI RDPIII",
            secondary_code: "RDPIII",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#08080A",
            base_clear_pet: false,
            text_color: "#D8E49E",
            glow_color: "#C4D678",
            glow_strength: 0.28,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::FujiColorBlocks,
        },
        PresetSeed {
            id: "kodak-e100",
            name: "Kodak E100",
            manufacturer: "Kodak",
            category: FilmCategory::ColorPositive,
            rebate_label: "KODAK EKTACHROME E100",
            secondary_code: "E100",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#09090B",
            base_clear_pet: false,
            text_color: "#E8C268",
            glow_color: "#E5B445",
            glow_strength: 0.32,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::KodakRgbDots,
        },
        PresetSeed {
            id: "kodak-e100d",
            name: "Kodak E100D",
            manufacturer: "Kodak",
            category: FilmCategory::ColorPositive,
            rebate_label: "KODAK 5294 E100D",
            secondary_code: "5294",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#09090B",
            base_clear_pet: false,
            text_color: "#E5BE64",
            glow_color: "#E0AE42",
            glow_strength: 0.32,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("KE 94 5102"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::CinemaControlBars,
        },
        // ============================================================
        // B&W NEGATIVE (13)
        // ============================================================
        PresetSeed {
            id: "ilford-hp5-plus-400",
            name: "Ilford HP5 Plus 400",
            manufacturer: "Ilford",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ILFORD HP5 PLUS",
            secondary_code: "400",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#1F2024",
            base_clear_pet: false,
            text_color: "#D9DCE3",
            glow_color: "#FFFFFF",
            glow_strength: 0.28,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: true,
            font_style: RebateFontStyle::IlfordBoldSans,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "ilford-fp4-plus-125",
            name: "Ilford FP4 Plus 125",
            manufacturer: "Ilford",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ILFORD FP4 PLUS",
            secondary_code: "125",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#222326",
            base_clear_pet: false,
            text_color: "#DADDE2",
            glow_color: "#FFFFFF",
            glow_strength: 0.28,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: true,
            font_style: RebateFontStyle::IlfordBoldSans,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "ilford-pan-f-plus-50",
            name: "Ilford Pan F Plus 50",
            manufacturer: "Ilford",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ILFORD PAN F PLUS",
            secondary_code: "50",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#212226",
            base_clear_pet: false,
            text_color: "#E4E6EB",
            glow_color: "#FFFFFF",
            glow_strength: 0.30,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: true,
            font_style: RebateFontStyle::IlfordBoldSans,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "ilford-delta-100",
            name: "Ilford Delta 100",
            manufacturer: "Ilford",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ILFORD DELTA 100",
            secondary_code: "DELTA 100",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#202125",
            base_clear_pet: false,
            text_color: "#DCDFE5",
            glow_color: "#FFFFFF",
            glow_strength: 0.28,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: true,
            font_style: RebateFontStyle::IlfordBoldSans,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "ilford-delta-400",
            name: "Ilford Delta 400",
            manufacturer: "Ilford",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ILFORD DELTA 400",
            secondary_code: "DELTA 400",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#1E2024",
            base_clear_pet: false,
            text_color: "#D9DCE2",
            glow_color: "#FFFFFF",
            glow_strength: 0.28,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: true,
            font_style: RebateFontStyle::IlfordBoldSans,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "kodak-trix-400",
            name: "Kodak Tri-X 400",
            manufacturer: "Kodak",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "KODAK 400TX",
            secondary_code: "5063",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#212123",
            base_clear_pet: false,
            text_color: "#D8D5CE",
            glow_color: "#EFECE4",
            glow_strength: 0.35,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "kodak-tmax-100",
            name: "Kodak T-MAX 100",
            manufacturer: "Kodak",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "KODAK 100TMX",
            secondary_code: "5052",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#221E26",
            base_clear_pet: false,
            text_color: "#DCD8E4",
            glow_color: "#ECE6F6",
            glow_strength: 0.34,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "kodak-tmax-400",
            name: "Kodak T-MAX 400",
            manufacturer: "Kodak",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "KODAK 400TMY",
            secondary_code: "5053",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#211D25",
            base_clear_pet: false,
            text_color: "#DAD6E2",
            glow_color: "#EAE4F4",
            glow_strength: 0.34,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::KodakGothic,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "kodak-double-x-5222",
            name: "Kodak Double-X (5222)",
            manufacturer: "Kodak",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "EASTMAN 5222",
            secondary_code: "5222",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#1B1C1E",
            base_clear_pet: false,
            text_color: "#D7D9DE",
            glow_color: "#FFFFFF",
            glow_strength: 0.30,
            perf_style: PerfStyle::Bh1866,
            barcode_style: BarcodeStyle::KeykodeUss128,
            keykode_prefix: Some("EW 22 3309"),
            has_zero_frame_dots: true,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CinemaKeykode,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "adox-hr-50",
            name: "ADOX HR-50",
            manufacturer: "ADOX",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ADOX HR-50",
            secondary_code: "HR-50",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#17191C",
            base_clear_pet: true,
            text_color: "#DDE2EA",
            glow_color: "#DCE6F4",
            glow_strength: 0.22,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::None,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CleanMono,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "fuji-acros-100-ii",
            name: "Fuji ACROS 100 II",
            manufacturer: "Fujifilm",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "FUJI ACROS 100 II",
            secondary_code: "ACROS II",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#1A1C1E",
            base_clear_pet: true,
            text_color: "#DEE2E6",
            glow_color: "#EEF2F6",
            glow_strength: 0.24,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::Dx135,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: true,
            bold_frame_indices: false,
            font_style: RebateFontStyle::FujiSlimSans,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "agfa-aviphot-pan-200",
            name: "Agfa Aviphot Pan 200",
            manufacturer: "Agfa",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "",
            secondary_code: "AVIPHOT 200",
            fallback_label: Some("AGFA AVIPHOT PAN 200"),
            blank_rebate: true,
            base_color: "#16181B",
            base_clear_pet: true,
            text_color: "#CFD5DE",
            glow_color: "#B4C0D2",
            glow_strength: 0.20,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::None,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CleanMono,
            color_patch_style: ColorPatchStyle::None,
        },
        PresetSeed {
            id: "rollei-infrared-400",
            name: "Rollei Infrared 400 (EI 200)",
            manufacturer: "Rollei",
            category: FilmCategory::BlackAndWhite,
            rebate_label: "ROLLEI INFRARED",
            secondary_code: "IR 400",
            fallback_label: None,
            blank_rebate: false,
            base_color: "#16181B",
            base_clear_pet: true,
            text_color: "#D8DDE6",
            glow_color: "#C4CFE0",
            glow_strength: 0.22,
            perf_style: PerfStyle::Ks,
            barcode_style: BarcodeStyle::None,
            keykode_prefix: None,
            has_zero_frame_dots: false,
            has_half_frame_indices: false,
            bold_frame_indices: false,
            font_style: RebateFontStyle::CleanMono,
            color_patch_style: ColorPatchStyle::None,
        },
    ];

    seeds.into_iter().map(PresetSeed::into_preset).collect()
}

/// Returns all 43 built-in analog film stock rebate presets.
pub fn builtin_presets() -> Vec<FilmStockPreset> {
    BUILTIN_PRESETS.get_or_init(init_builtin_presets).clone()
}

pub fn find_preset(presets: &[FilmStockPreset], id: &str) -> FilmStockPreset {
    presets
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .unwrap_or_else(|| {
            BUILTIN_PRESETS
                .get_or_init(init_builtin_presets)
                .first()
                .expect("built-in presets must not be empty")
                .clone()
        })
}

pub fn custom_presets_path(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join("custom_film_presets.json")
}

pub fn load_custom_presets(app_config_dir: &Path) -> Vec<FilmStockPreset> {
    let path = custom_presets_path(app_config_dir);
    if !path.exists() {
        return Vec::new();
    }
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<Vec<FilmStockPreset>>(&raw)
            .unwrap_or_default()
            .into_iter()
            .map(|mut p| {
                p.is_custom = true;
                p
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub fn save_custom_presets(
    app_config_dir: &Path,
    custom: &[FilmStockPreset],
) -> Result<(), String> {
    fs::create_dir_all(app_config_dir).map_err(|e| format!("Failed creating config dir: {e}"))?;
    let path = custom_presets_path(app_config_dir);
    let normalized: Vec<FilmStockPreset> = custom
        .iter()
        .cloned()
        .map(|mut p| {
            p.is_custom = true;
            p
        })
        .collect();
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| format!("Failed serializing custom presets: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed writing custom presets: {e}"))
}

pub fn all_presets(app_config_dir: Option<&Path>) -> Vec<FilmStockPreset> {
    let mut all = builtin_presets();
    if let Some(dir) = app_config_dir {
        let custom = load_custom_presets(dir);
        for c in custom {
            if let Some(existing) = all.iter_mut().find(|p| p.id == c.id) {
                *existing = c;
            } else {
                all.push(c);
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn builtin_catalog_has_exact_43_unique_presets_and_category_counts() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 43, "Must contain exactly 43 built-in film stock presets");

        let ids: HashSet<&str> = presets.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), 43, "All built-in preset IDs must be unique");

        let cn_count = presets
            .iter()
            .filter(|p| p.category == FilmCategory::ColorNegative)
            .count();
        let cp_count = presets
            .iter()
            .filter(|p| p.category == FilmCategory::ColorPositive)
            .count();
        let bw_count = presets
            .iter()
            .filter(|p| p.category == FilmCategory::BlackAndWhite)
            .count();

        assert_eq!(cn_count, 26, "Color Negative presets should be 26");
        assert_eq!(cp_count, 4, "Color Positive / E-6 Slide presets should be 4");
        assert_eq!(bw_count, 13, "B&W Negative presets should be 13");

        let aerocolor = presets
            .iter()
            .find(|p| p.id == "kodak-aerocolor-iv-2460")
            .expect("Kodak Aerocolor IV missing");
        assert!(aerocolor.blank_rebate);
        assert_eq!(
            aerocolor.fallback_label.as_deref(),
            Some("KODAK AEROCOLOR IV 2460")
        );

        let aviphot = presets
            .iter()
            .find(|p| p.id == "agfa-aviphot-pan-200")
            .expect("Agfa Aviphot Pan 200 missing");
        assert!(aviphot.blank_rebate);
        assert_eq!(
            aviphot.fallback_label.as_deref(),
            Some("AGFA AVIPHOT PAN 200")
        );

        let double_x = presets
            .iter()
            .find(|p| p.id == "kodak-double-x-5222")
            .expect("Kodak Double-X 5222 missing");
        assert_eq!(double_x.perf_style, PerfStyle::Bh1866);
        assert_eq!(double_x.barcode_style, BarcodeStyle::KeykodeUss128);
        assert!(double_x.has_zero_frame_dots);

        let cinestill_50d = presets
            .iter()
            .find(|p| p.id == "cinestill-50d")
            .expect("CineStill 50D missing");
        assert_eq!(cinestill_50d.perf_style, PerfStyle::Ks);
        assert_eq!(cinestill_50d.color_patch_style, ColorPatchStyle::KodakRgbDots);

        // Verify color_patch_style counts across all 43 built-in presets:
        // 13 Kodak CN + 1 Kodak E100 + 2 CineStill = 16 KodakRgbDots
        // 4 Fuji CN + 2 Fuji Slide = 6 FujiColorBlocks
        // 6 Kodak Vision3 + 1 Kodak E100D = 7 CinemaControlBars
        // 1 Double-X + 5 Ilford + 3 Kodak B&W + 1 Fuji ACROS + 4 Aerial/Special = 14 None
        let kodak_dots = presets
            .iter()
            .filter(|p| p.color_patch_style == ColorPatchStyle::KodakRgbDots)
            .count();
        let fuji_blocks = presets
            .iter()
            .filter(|p| p.color_patch_style == ColorPatchStyle::FujiColorBlocks)
            .count();
        let cinema_bars = presets
            .iter()
            .filter(|p| p.color_patch_style == ColorPatchStyle::CinemaControlBars)
            .count();
        let no_patches = presets
            .iter()
            .filter(|p| p.color_patch_style == ColorPatchStyle::None)
            .count();
        assert_eq!(kodak_dots, 16, "Expected 16 KodakRgbDots presets");
        assert_eq!(fuji_blocks, 6, "Expected 6 FujiColorBlocks presets");
        assert_eq!(cinema_bars, 7, "Expected 7 CinemaControlBars presets");
        assert_eq!(no_patches, 14, "Expected 14 ColorPatchStyle::None presets");

        assert_eq!(double_x.color_patch_style, ColorPatchStyle::None);
        assert_eq!(aerocolor.color_patch_style, ColorPatchStyle::None);
        assert_eq!(aviphot.color_patch_style, ColorPatchStyle::None);

        let portra_400 = presets.iter().find(|p| p.id == "kodak-portra-400").unwrap();
        assert_eq!(portra_400.color_patch_style, ColorPatchStyle::KodakRgbDots);
        let velvia = presets.iter().find(|p| p.id == "fuji-velvia-50").unwrap();
        assert_eq!(velvia.color_patch_style, ColorPatchStyle::FujiColorBlocks);
        let vision3_500t = presets.iter().find(|p| p.id == "kodak-vision3-500t").unwrap();
        assert_eq!(
            vision3_500t.color_patch_style,
            ColorPatchStyle::CinemaControlBars
        );
        let e100d = presets.iter().find(|p| p.id == "kodak-e100d").unwrap();
        assert_eq!(e100d.color_patch_style, ColorPatchStyle::CinemaControlBars);
        let hp5 = presets.iter().find(|p| p.id == "ilford-hp5-plus-400").unwrap();
        assert_eq!(hp5.color_patch_style, ColorPatchStyle::None);
        assert!(hp5.bold_frame_indices);
        assert_eq!(hp5.font_style, RebateFontStyle::IlfordBoldSans);
        let acros = presets.iter().find(|p| p.id == "fuji-acros-100-ii").unwrap();
        assert_eq!(acros.color_patch_style, ColorPatchStyle::None);
        assert_eq!(acros.font_style, RebateFontStyle::FujiSlimSans);
    }

    #[test]
    fn legacy_custom_preset_without_color_patch_style_defaults_to_none() {
        let legacy_json = r##"{
            "id": "custom-legacy-200",
            "name": "Legacy Custom 200",
            "manufacturer": "Custom",
            "category": "color_negative",
            "rebate_label": "LEGACY 200",
            "secondary_code": "L200",
            "fallback_label": null,
            "blank_rebate": false,
            "base_color": "#28170E",
            "base_clear_pet": false,
            "text_color": "#E8A44B",
            "glow_color": "#FF9C2A",
            "glow_strength": 0.45,
            "perf_style": "ks",
            "barcode_style": "dx135",
            "keykode_prefix": null,
            "has_zero_frame_dots": false,
            "has_half_frame_indices": true,
            "bold_frame_indices": false,
            "font_style": "kodak_gothic",
            "is_custom": true
        }"##;

        let parsed: FilmStockPreset =
            serde_json::from_str(legacy_json).expect("Legacy JSON should deserialize cleanly");
        assert_eq!(parsed.id, "custom-legacy-200");
        assert_eq!(parsed.color_patch_style, ColorPatchStyle::None);
    }

    #[test]
    fn custom_presets_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut custom = builtin_presets().remove(0);
        custom.id = "custom-test-stock".into();
        custom.name = "Custom Test Stock 200".into();
        custom.is_custom = true;

        save_custom_presets(dir.path(), &[custom.clone()]).unwrap();
        let loaded = load_custom_presets(dir.path());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "custom-test-stock");
        assert!(loaded[0].is_custom);

        let combined = all_presets(Some(dir.path()));
        assert_eq!(combined.len(), 44);
    }
}

