//! Pure-Rust Any-Image / Transparent-PNG to Pixel Pal Skin Compiler.
//!
//! Converts any transparent-background PNG (or opaque PNG/WebP/JPEG/BMP) directly
//! into a validated `companion-skin/1` JSON with:
//! - Exact 2D Euclidean Distance Transform (`O(W*H)`) cranium/neck anatomy analysis
//!   (100% immune to tall asymmetric ears, horns, hats, and side tails)
//! - Crisp 2x2 doubled pixel-art resampling matching Pixel Pal's built-in skins
//! - Tilt-tolerant bilateral eye & mouth detection strictly inside the cranium disk
//! - Foreground-masked socket inpainting and silhouette-clipped proportional face rigs
//! - Head-rigid 8 body poses, skull-crown headphones, and complete `motion` profile

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;

use image::imageops::FilterType;
use image::RgbaImage;
use serde_json::json;

use crate::skins::validate_skin_json;

/// Controls how facial features and body proportions are generated from an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceMode {
    /// Default for transparent PNGs: keeps original painted face/artwork intact in neutral/open states
    /// while animating blinks, sleep, hearts/stars/angry overlays, talk mouths, headphones, and 8 body poses.
    PreserveOriginal,
    /// Full white-sclera Pixel Pal eyes + cursor-tracking S/M/L pupils + 15 visible mouths.
    PixelPalEyes,
    /// Re-proportions true tall full-body humans at the EDT neck + Pixel Pal animated eyes.
    ChibiFullBody,
}

#[derive(Clone, Debug)]
pub struct ImageSkinOptions {
    pub id_hint: String,
    pub name_hint: String,
    pub face_mode: FaceMode,
}

/// 55 unambiguous ASCII keys (excluding '.' and whitespace).
const KEY_POOL: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

const MAX_DECODE_SIDE: u32 = 1024;
const PRESCALE_SIDE: u32 = 512;
const MAX_INNER_W: usize = 112;
const MAX_INNER_H: usize = 92;
const MAX_LOGICAL_W: usize = 54;
const MAX_LOGICAL_H: usize = 44;
const CANVAS_PAD: usize = 3;
const LOGICAL_PAD: usize = 2;

// ============================================================================
// 1. Clean Display Name & Collision-Free ID Generation
// ============================================================================

/// Derives a safe ASCII skin `id` hint and human-readable display `name` from a file path and content.
pub fn hints_from_path(path: &Path, bytes: &[u8]) -> (String, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("png-skin");
    hints_from_stem(stem, bytes)
}

/// Derives `(id_hint, name_hint)` from a file stem (supports Cyrillic/Unicode & AI timestamps cleanly).
pub fn hints_from_stem(stem: &str, bytes: &[u8]) -> (String, String) {
    let name = format_display_name(stem);
    let id = sanitize_id_hint(stem, bytes);
    (id, name)
}

fn is_timestamp_token(raw: &str) -> bool {
    let lower = raw.trim_matches(|c: char| matches!(c, '.' | ',' | '(' | ')' | '[' | ']')).to_lowercase();
    if lower.is_empty() {
        return false;
    }
    if matches!(
        lower.as_str(),
        "г" | "в"
            | "at"
            | "am"
            | "pm"
            | "янв"
            | "фев"
            | "мар"
            | "апр"
            | "мая"
            | "май"
            | "июн"
            | "июл"
            | "авг"
            | "сен"
            | "сент"
            | "окт"
            | "ноя"
            | "дек"
            | "jan"
            | "feb"
            | "mar"
            | "apr"
            | "may"
            | "jun"
            | "jul"
            | "aug"
            | "sep"
            | "sept"
            | "oct"
            | "nov"
            | "dec"
    ) {
        return true;
    }
    if lower.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // Date/time patterns like 2026-12-24, 22:53:57, 24.12.2026
    let has_digit = lower.chars().any(|c| c.is_ascii_digit());
    let has_sep = lower.chars().any(|c| matches!(c, '-' | ':' | '.'));
    has_digit
        && has_sep
        && lower
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | '.'))
}

fn is_strong_timestamp_token(raw: &str) -> bool {
    let t = raw.trim_matches(|c: char| matches!(c, '.' | ',' | '(' | ')' | '[' | ']'));
    if t.len() >= 4 && t.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let has_digit = t.chars().any(|c| c.is_ascii_digit());
    let has_sep = t.chars().any(|c| matches!(c, '-' | ':' | '.'));
    has_digit
        && has_sep
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | '.'))
}

fn strip_timestamp_tail(raw: &str) -> (Vec<String>, bool) {
    let normalized: String = raw
        .chars()
        .map(|c| if matches!(c, '_' | ',') { ' ' } else { c })
        .collect();
    let mut tokens: Vec<String> = normalized
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();

    let mut tail_count = 0usize;
    let mut has_strong = false;
    for tok in tokens.iter().rev() {
        if is_timestamp_token(tok) {
            tail_count += 1;
            if is_strong_timestamp_token(tok) {
                has_strong = true;
            }
        } else {
            break;
        }
    }

    let stripped = if tail_count >= 2 || has_strong {
        let keep = tokens.len().saturating_sub(tail_count);
        tokens.truncate(keep);
        true
    } else {
        false
    };

    // Split hyphenated normal names only after preserving date patterns above.
    let mut out = Vec::new();
    for tok in tokens {
        for part in tok.split('-') {
            let clean = part.trim_matches(|c: char| matches!(c, '.' | ','));
            if !clean.is_empty() {
                out.push(clean.to_string());
            }
        }
    }
    (out, stripped)
}

fn truncate_word_boundary(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out = String::new();
    for word in s.split_whitespace() {
        let wlen = word.chars().count();
        let cur_len = out.chars().count();
        let needed = if cur_len == 0 { wlen } else { cur_len + 1 + wlen };
        if needed <= max_chars {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        } else {
            break;
        }
    }
    if out.is_empty() {
        s.chars().take(max_chars).collect()
    } else {
        out
    }
}

fn format_display_name(raw: &str) -> String {
    let (mut tokens, stripped_ts) = strip_timestamp_tail(raw);

    // Collapse known AI/screenshot boilerplate phrases cleanly.
    let joined_lower = tokens
        .iter()
        .map(|t| t.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    if matches!(
        joined_lower.as_str(),
        "изображение chatgpt" | "chatgpt image" | "chatgpt" | "dall e" | "dalle"
    ) {
        return "ChatGPT Pet".to_string();
    }
    if matches!(
        joined_lower.as_str(),
        "" | "image"
            | "img"
            | "photo"
            | "screenshot"
            | "снимок экрана"
            | "скриншот"
            | "изображение"
            | "фото"
            | "untitled"
            | "whatsapp image"
            | "telegram"
            | "picture"
            | "pic"
    ) {
        return "PNG Pet".to_string();
    }

    // Strip leading generic prefix like "Изображение кот" -> "Кот"
    if tokens.len() >= 2 {
        let first_low = tokens[0].to_lowercase();
        if matches!(
            first_low.as_str(),
            "изображение" | "фото" | "скриншот" | "screenshot" | "image" | "img"
        ) {
            tokens.remove(0);
        }
    }

    let mut words = Vec::with_capacity(tokens.len());
    for w in tokens {
        if w.chars().all(|c| !c.is_uppercase()) {
            let mut chars = w.chars();
            if let Some(first) = chars.next() {
                let mut cap = String::new();
                for u in first.to_uppercase() {
                    cap.push(u);
                }
                cap.push_str(chars.as_str());
                words.push(cap);
            }
        } else {
            words.push(w);
        }
    }

    let out = words.join(" ");
    let trimmed = out.trim();
    if trimmed.is_empty() {
        "PNG Pet".to_string()
    } else {
        let limit = if stripped_ts { 24 } else { 28 };
        truncate_word_boundary(trimmed, limit)
    }
}

fn fnv1a_32_sampled(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    let step = (data.len() / 8192).max(1);
    let mut i = 0usize;
    while i < data.len() {
        h ^= data[i] as u32;
        h = h.wrapping_mul(0x0100_0193);
        i += step;
    }
    // Always mix length and tail bytes so images with identical headers hash distinctly.
    let tail_start = data.len().saturating_sub(256);
    for &b in &data[tail_start..] {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^= (data.len() as u32).wrapping_mul(2654435761);
    h = h.wrapping_mul(0x0100_0193);
    h
}

fn has_hex4_suffix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 5
        && b[b.len() - 5] == b'-'
        && b[b.len() - 4..]
            .iter()
            .all(|&c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn is_generic_id_slug(slug: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "chatgpt",
        "image",
        "img",
        "photo",
        "screenshot",
        "untitled",
        "whatsapp",
        "telegram",
        "png-skin",
        "png-pet",
        "picture",
        "pic",
        "download",
        "capture",
    ];
    PREFIXES.iter().any(|&p| {
        if slug == p {
            return true;
        }
        if let Some(rest) = slug.strip_prefix(p) {
            return rest.starts_with('-')
                || rest.chars().all(|c| c.is_ascii_digit() || c == '-');
        }
        false
    })
}

fn sanitize_id_hint(raw: &str, bytes: &[u8]) -> String {
    // Strip trailing timestamps first so generic AI names reduce to a clean prefix.
    let (cleaned_tokens, _) = strip_timestamp_tail(raw);
    let cleaned_str = cleaned_tokens.join("-");

    let mut out = String::new();
    let mut prev_dash = false;
    for ch in cleaned_str.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');

    let hash16 = {
        let mut h = fnv1a_32_sampled(raw.as_bytes());
        h ^= fnv1a_32_sampled(bytes).rotate_left(7);
        ((h ^ (h >> 16)) & 0xffff) as u16
    };

    let candidate = if trimmed.is_empty() {
        format!("png-skin-{hash16:04x}")
    } else if has_hex4_suffix(trimmed) {
        trimmed
            .chars()
            .take(40)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string()
    } else if is_generic_id_slug(trimmed) {
        let base = trimmed
            .chars()
            .take(32)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string();
        format!("{base}-{hash16:04x}")
    } else {
        trimmed
            .chars()
            .take(40)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string()
    };

    let safe = crate::storage::custom_skin_id(&candidate);
    if safe.is_empty() {
        format!("png-skin-{hash16:04x}")
    } else {
        safe
    }
}

// ============================================================================
// Public Entry Point
// ============================================================================

/// Converts raw image bytes (PNG, WebP, JPEG, BMP) into a validated Pixel Pal skin JSON string.
pub fn generate_skin_from_image_bytes(
    bytes: &[u8],
    opts: &ImageSkinOptions,
) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("Empty image buffer".to_string());
    }

    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed to read image format: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|e| format!("Failed to decode image: {e}"))?
        .to_rgba8();

    let (orig_w, orig_h) = decoded.dimensions();
    if orig_w < 4 || orig_h < 4 {
        return Err(format!(
            "Image is too small ({orig_w}x{orig_h}); minimum supported size is 4x4"
        ));
    }

    // 1. Pre-scale huge images so conversion stays < 30 ms and < 4 MB RAM.
    let img: RgbaImage = if orig_w > MAX_DECODE_SIDE || orig_h > MAX_DECODE_SIDE {
        let scale = (PRESCALE_SIDE as f32 / orig_w.max(orig_h) as f32).min(1.0);
        let nw = ((orig_w as f32 * scale).round() as u32).max(4);
        let nh = ((orig_h as f32 * scale).round() as u32).max(4);
        image::imageops::resize(&decoded, nw, nh, FilterType::Triangle)
    } else {
        decoded
    };

    let w = img.width() as usize;
    let h = img.height() as usize;

    // 2. Foreground mask extraction (transparent PNG primary path, opaque fallback).
    let (mut fg, clean_rgb) = extract_foreground_mask(&img, w, h);

    // Tight crop bounding box.
    let (x0, y0, x1, y1) = match find_mask_bbox(&fg, w, h) {
        Some(b) => b,
        None => {
            fg = make_rounded_full_mask(w, h);
            (0, 0, w - 1, h - 1)
        }
    };
    let src_w = x1 - x0 + 1;
    let src_h = y1 - y0 + 1;

    // 3. EDT anatomy analysis on cropped source bbox (for safe ChibiFullBody detection!).
    let mut crop_fg = vec![false; src_w * src_h];
    for sy in 0..src_h {
        let src_row = (y0 + sy) * w + x0;
        let dst_row = sy * src_w;
        crop_fg[dst_row..dst_row + src_w].copy_from_slice(&fg[src_row..src_row + src_w]);
    }
    let src_anat = analyze_anatomy(&crop_fg, src_w, src_h);

    let do_chibi = opts.face_mode == FaceMode::ChibiFullBody
        && src_h >= 24
        && src_h * 100 > src_w * 140
        && (2.0 * src_anat.cranium_r) / (src_h as f32) < 0.36
        && (src_anat.cranium_bot_y.saturating_sub(src_anat.top_y)) * 100 < src_h * 42;

    let unique_colors = count_unique_fg_colors(&fg, &clean_rgb, w, x0, y0, src_w, src_h, 40);
    let seed = (orig_w as u64)
        .wrapping_mul(1_000_003)
        .wrapping_add((orig_h as u64).wrapping_mul(9176))
        .wrapping_add(fnv1a_32_sampled(bytes) as u64);

    // 4. Crisp 2x2 pixel-art or exact native pixel-art compilation onto virtual canvas.
    let compiled_canvas = if do_chibi {
        let (lw, lh, lfg, lrgb) =
            resample_chibi_logical(&fg, &clean_rgb, &img, w, x0, y0, src_w, src_h, &src_anat);
        compile_logical_to_2x2_canvas(lw, lh, &lfg, &lrgb, seed)
    } else if src_w <= 58 && src_h <= 48 {
        let (dw, dh, dfg, drgb) = resample_pixel_art_exact(&fg, &clean_rgb, w, x0, y0, src_w, src_h);
        compile_direct_canvas(dw, dh, &dfg, &drgb, 24, seed)
    } else if src_w <= MAX_INNER_W && src_h <= MAX_INNER_H && unique_colors <= 32 {
        let (dw, dh, dfg, drgb) = copy_bbox_exact(&fg, &clean_rgb, w, x0, y0, src_w, src_h);
        compile_direct_canvas(dw, dh, &dfg, &drgb, 32, seed)
    } else {
        let (lw, lh, lfg, lrgb) =
            resample_masked_to_logical(&fg, &clean_rgb, &img, w, x0, y0, src_w, src_h);
        compile_logical_to_2x2_canvas(lw, lh, &lfg, &lrgb, seed)
    };

    let cw = compiled_canvas.cw;
    let ch = compiled_canvas.ch;
    let mut grid = compiled_canvas.grid;
    let virtual_rgb = compiled_canvas.virtual_rgb;
    let face_keys = compiled_canvas.face_keys;
    let mut colors_map = compiled_canvas.colors_map;
    let ink_byte = compiled_canvas.ink_byte;
    let body_rgb = compiled_canvas.body_rgb;
    let accent_rgb = compiled_canvas.accent_rgb;
    let palette = compiled_canvas.palette;

    // 5. EDT anatomy & bilateral eye/mouth detection on the final virtual canvas.
    let virtual_fg: Vec<bool> = grid.iter().map(|&b| b != b'.').collect();
    let anat = analyze_anatomy(&virtual_fg, cw, ch);
    let mut face = detect_face_features(&virtual_fg, &virtual_rgb, &anat, cw, ch, body_rgb);

    // Choose proportional 2x2 face rig tier based on cranium width and eye spacing.
    let tier = choose_eye_tier(anat.cranium_w, face.eye_dx);
    let eye_w = tier.eye_w();
    if opts.face_mode != FaceMode::PreserveOriginal {
        // Ensure both eyes sit cleanly inside [cranium_left..cranium_right] with >= 4px nose bridge.
        let min_dx = (eye_w / 2) + 2;
        let max_left = (face.face_cx as i32 - anat.cranium_left as i32 - eye_w / 2).max(min_dx);
        let max_right = (anat.cranium_right as i32 - face.face_cx as i32 - eye_w / 2).max(min_dx);
        let max_dx = max_left.min(max_right).max(min_dx);
        face.eye_dx = face.eye_dx.clamp(min_dx, max_dx);
    }

    // Populate detected semantic face colors (`faceTone` = true surrounding fur/skin, NO L>0.28 filter!).
    colors_map.insert("faceTone".to_string(), rgb_to_hex(face.local_eyelid_rgb));
    let iris_rgb = face.detected_iris_rgb.unwrap_or_else(|| {
        let a_lab = srgb_to_oklab(accent_rgb);
        oklab_to_srgb(Oklab {
            l: a_lab.l.clamp(0.32, 0.56),
            a: a_lab.a,
            b: a_lab.b,
        })
    });
    colors_map.insert("iris".to_string(), rgb_to_hex(iris_rgb));
    colors_map.insert("white".to_string(), "#ffffff".to_string());

    // 6. Clean foreground-masked socket inpainting (ONLY in PixelPalEyes / ChibiFullBody).
    if opts.face_mode != FaceMode::PreserveOriginal && face.detected_eyes {
        inpaint_detected_eye_sockets(
            &mut grid,
            &virtual_fg,
            &anat.dt,
            &face.eye_mask,
            cw,
            ch,
            ink_byte,
            &palette,
            face.local_eyelid_rgb,
        );
    }

    // Stage-safe anchors & attachments.
    let anchor_x = face.face_cx.clamp(1, cw.saturating_sub(2).max(1)) as i32;
    let mid_face_y = (face.eye_y + face.mouth_y) / 2;
    let min_anchor_y = anat.foot_y.saturating_sub(63).max(1);
    let max_anchor_y = (anat.top_y + 77).min(ch.saturating_sub(2).max(1));
    let anchor_y = if min_anchor_y <= max_anchor_y {
        mid_face_y.clamp(min_anchor_y, max_anchor_y)
    } else {
        mid_face_y.clamp(1, ch.saturating_sub(2).max(1))
    } as i32;

    let eye_dy = face.eye_y as i32 - anchor_y;
    let mouth_dy = face.mouth_y as i32 - anchor_y;

    let attach_head_x = (anat.cranium_cx as i32 - anchor_x).clamp(-90, 90);
    let attach_head_y = (anat.cranium_top_y as i32 - anchor_y).clamp(-90, -2);

    // Measure actual rightmost foreground edge at lower-torso height for `attach.hand`.
    let hand_y_abs = (anchor_y + ((anat.foot_y as i32 - anchor_y) * 35 / 100))
        .clamp(0, ch as i32 - 1) as usize;
    let rightmost_fg_x = measure_rightmost_fg_band(&virtual_fg, cw, ch, hand_y_abs)
        .unwrap_or(anat.cranium_right);
    let attach_hand_x = (rightmost_fg_x as i32 - anchor_x + 2).clamp(14, 78);
    let attach_hand_y = (hand_y_abs as i32 - anchor_y).clamp(-20, 60);

    // 7. Build head-rigid 8 body poses, skull-crown 2x2 headphones, and proportional face rig.
    let face_frames = build_eight_body_poses(&grid, cw, ch, &anat, face.mouth_y);
    let headphones_sprite =
        build_headphones_sprite(&anat, anchor_x, anchor_y, face.eye_y as i32);

    let (eye_l, front_l, front_r, pupil, eyes_config, mouth) = match opts.face_mode {
        FaceMode::PreserveOriginal => build_preserve_original_face_rig(tier, anat.cranium_w),
        FaceMode::PixelPalEyes | FaceMode::ChibiFullBody => {
            build_pixel_pal_face_rig(tier, anat.cranium_w)
        }
    };

    // Ensure `body` color is always valid even on edge cases.
    colors_map
        .entry("body".to_string())
        .or_insert_with(|| rgb_to_hex(body_rgb));

    let motion = build_motion_profile();

    // 8. Assemble and self-validate companion-skin/1 JSON.
    let skin_id = sanitize_id_hint(&opts.id_hint, bytes);
    let skin_name = format_display_name(&opts.name_hint);
    let accent_hex = rgb_to_hex(accent_rgb);

    let mut sprites = serde_json::Map::new();
    sprites.insert(
        "faceBase".to_string(),
        json!({
            "keys": face_keys,
            "anchor": [anchor_x, anchor_y],
            "frames": face_frames,
        }),
    );
    sprites.insert("eyeL".to_string(), eye_l);
    sprites.insert("eyeR".to_string(), json!({ "mirror": "eyeL" }));
    sprites.insert("frontL".to_string(), front_l);
    sprites.insert("frontR".to_string(), front_r);
    sprites.insert("pupil".to_string(), pupil);
    sprites.insert("mouth".to_string(), mouth);
    sprites.insert("headphones".to_string(), headphones_sprite);

    let root = json!({
        "format": "companion-skin/1",
        "id": skin_id,
        "name": skin_name,
        "author": "Pixel Pal PNG Import",
        "accent": accent_hex,
        "colors": colors_map,
        "layout": {
            "eyeOffset": [face.eye_dx, eye_dy],
            "mouthOffset": [0, mouth_dy]
        },
        "attach": {
            "head": [attach_head_x, attach_head_y],
            "hand": [attach_hand_x, attach_hand_y],
            "back": [0, 4]
        },
        "faceBase": "faceBase",
        "mouth": "mouth",
        "headphones": "headphones",
        "sprites": sprites,
        "eyes": eyes_config,
        "motion": motion
    });

    let raw_json = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("Failed to serialize skin JSON: {e}"))?;

    let validation = validate_skin_json(&raw_json);
    if !validation.valid {
        return Err(format!(
            "Generated skin failed validation: {}",
            validation.errors.join("; ")
        ));
    }
    Ok(validation.cleaned_json)
}

// ============================================================================
// OKLab Color Math
// ============================================================================

#[derive(Clone, Copy, Debug, Default)]
struct Oklab {
    l: f32,
    a: f32,
    b: f32,
}

impl Oklab {
    #[inline]
    fn dist_sq(self, other: Self) -> f32 {
        let dl = self.l - other.l;
        let da = self.a - other.a;
        let db = self.b - other.b;
        dl * dl + da * da + db * db
    }

    #[inline]
    fn dist(self, other: Self) -> f32 {
        self.dist_sq(other).sqrt()
    }

    #[inline]
    fn chroma(self) -> f32 {
        (self.a * self.a + self.b * self.b).sqrt()
    }
}

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    let x = v as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_u8(x: f32) -> u8 {
    let c = x.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

fn srgb_to_oklab(rgb: [u8; 3]) -> Oklab {
    let r = srgb_u8_to_linear(rgb[0]);
    let g = srgb_u8_to_linear(rgb[1]);
    let b = srgb_u8_to_linear(rgb[2]);

    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();

    Oklab {
        l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    }
}

fn oklab_to_srgb(c: Oklab) -> [u8; 3] {
    let l_ = c.l + 0.3963377774 * c.a + 0.2158037573 * c.b;
    let m_ = c.l - 0.1055613458 * c.a - 0.0638541728 * c.b;
    let s_ = c.l - 0.0894841775 * c.a - 1.2914855480 * c.b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;

    [
        linear_to_srgb_u8(r),
        linear_to_srgb_u8(g),
        linear_to_srgb_u8(b),
    ]
}

fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn medoid_rgb(samples: &[[u8; 3]]) -> [u8; 3] {
    if samples.is_empty() {
        return [128, 128, 128];
    }
    // Count exact quantized colors first so the most representative real color wins fast in O(K^2).
    let mut freq: Vec<([u8; 3], usize)> = Vec::new();
    for &c in samples {
        if let Some(e) = freq.iter_mut().find(|(k, _)| *k == c) {
            e.1 += 1;
        } else {
            freq.push((c, 1));
        }
    }
    if freq.len() == 1 {
        return freq[0].0;
    }
    // If a single color has >= 35% plurality in the tight ring, return it directly
    // (prevents picking an in-between transition color when a mask sits next to lighter fur).
    if let Some(&(best_c, best_n)) = freq.iter().max_by_key(|&&(_, n)| n) {
        if best_n * 100 >= samples.len() * 35 {
            return best_c;
        }
    }
    let labs: Vec<(Oklab, usize)> = freq
        .iter()
        .map(|&(c, n)| (srgb_to_oklab(c), n))
        .collect();
    let mut best_idx = 0usize;
    let mut best_cost = f32::INFINITY;
    for (i, &(li, _)) in labs.iter().enumerate() {
        let mut cost = 0.0f32;
        for &(lj, nj) in &labs {
            cost += li.dist(lj) * (nj as f32);
        }
        if cost < best_cost {
            best_cost = cost;
            best_idx = i;
        }
    }
    freq[best_idx].0
}

// ============================================================================
// 2. Foreground Segmentation & Component Filtering
// ============================================================================

fn extract_foreground_mask(img: &RgbaImage, w: usize, h: usize) -> (Vec<bool>, Vec<[u8; 3]>) {
    let total = w * h;
    let raw = img.as_raw();

    let mut clean_rgb = Vec::with_capacity(total);
    let mut transparent_all = 0usize;
    let mut alpha_ge_64 = 0usize;
    let mut border_total = 0usize;
    let mut border_transparent = 0usize;

    for y in 0..h {
        let on_y_border = y < 2 || y + 2 >= h;
        for x in 0..w {
            let idx = (y * w + x) * 4;
            let r = raw[idx];
            let g = raw[idx + 1];
            let b = raw[idx + 2];
            let a = raw[idx + 3];
            clean_rgb.push([r, g, b]);
            if a < 200 {
                transparent_all += 1;
            }
            if a >= 64 {
                alpha_ge_64 += 1;
            }
            if on_y_border || x < 2 || x + 2 >= w {
                border_total += 1;
                if a < 200 {
                    border_transparent += 1;
                }
            }
        }
    }

    let border_ratio = border_transparent as f32 / border_total.max(1) as f32;
    let overall_ratio = transparent_all as f32 / total.max(1) as f32;

    if (border_ratio >= 0.08 || overall_ratio >= 0.05) && alpha_ge_64 >= 16 {
        // Transparent PNG path (primary).
        let count_88 = (0..total).filter(|&i| raw[i * 4 + 3] >= 88).count();
        let thresh: u8 = if count_88 >= 16 { 88 } else { 24 };
        let mut fg = vec![false; total];
        for i in 0..total {
            fg[i] = raw[i * 4 + 3] >= thresh;
        }

        // Keep main component + significant or nearby floating props; discard stray corner specks.
        filter_transparent_components(&mut fg, w, h);

        // Un-halo semi-transparent edge pixels from 8-neighbor opaque interior RGB.
        let orig_rgb = clean_rgb.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !fg[i] {
                    continue;
                }
                let a = raw[i * 4 + 3];
                if a >= 245 {
                    continue;
                }
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let mut cnt = 0u32;
                for dy in -1i32..=1 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        let ni = (ny as usize) * w + (nx as usize);
                        if raw[ni * 4 + 3] >= 245 {
                            sr += orig_rgb[ni][0] as u32;
                            sg += orig_rgb[ni][1] as u32;
                            sb += orig_rgb[ni][2] as u32;
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    let nr = (sr / cnt) as f32;
                    let ng = (sg / cnt) as f32;
                    let nb = (sb / cnt) as f32;
                    let w_borrow = ((245.0 - a as f32) / (245.0 - thresh as f32).max(1.0))
                        .clamp(0.25, 0.92);
                    let own = orig_rgb[i];
                    clean_rgb[i] = [
                        (own[0] as f32 * (1.0 - w_borrow) + nr * w_borrow).round() as u8,
                        (own[1] as f32 * (1.0 - w_borrow) + ng * w_borrow).round() as u8,
                        (own[2] as f32 * (1.0 - w_borrow) + nb * w_borrow).round() as u8,
                    ];
                }
            }
        }
        return (fg, clean_rgb);
    }

    // Opaque image fallback: spatially-weighted OKLab border clustering + gradient-guarded flood fill.
    let fg = extract_opaque_foreground(&clean_rgb, w, h);
    (fg, clean_rgb)
}

fn bbox_chebyshev_dist(a: (usize, usize, usize, usize), b: (usize, usize, usize, usize)) -> usize {
    let dx = if a.2 < b.0 {
        b.0 - a.2
    } else if b.2 < a.0 {
        a.0 - b.2
    } else {
        0
    };
    let dy = if a.3 < b.1 {
        b.1 - a.3
    } else if b.3 < a.1 {
        a.1 - b.3
    } else {
        0
    };
    dx.max(dy)
}

fn filter_transparent_components(fg: &mut [bool], w: usize, h: usize) {
    let total = w * h;
    let mut comp_id = vec![0u32; total];
    let mut comp_sizes: Vec<usize> = vec![0];
    let mut comp_bboxes: Vec<(usize, usize, usize, usize)> = vec![(0, 0, 0, 0)];
    let mut queue = VecDeque::new();
    let mut next_id = 1u32;

    for start in 0..total {
        if !fg[start] || comp_id[start] != 0 {
            continue;
        }
        let id = next_id;
        next_id += 1;
        let mut size = 0usize;
        let sx = start % w;
        let sy = start / w;
        let mut min_x = sx;
        let mut max_x = sx;
        let mut min_y = sy;
        let mut max_y = sy;
        comp_id[start] = id;
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            size += 1;
            let cx = cur % w;
            let cy = cur / w;
            min_x = min_x.min(cx);
            max_x = max_x.max(cx);
            min_y = min_y.min(cy);
            max_y = max_y.max(cy);
            for dy in -1i32..=1 {
                let ny = cy as i32 + dy;
                if ny < 0 || ny >= h as i32 {
                    continue;
                }
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = cx as i32 + dx;
                    if nx < 0 || nx >= w as i32 {
                        continue;
                    }
                    let ni = (ny as usize) * w + (nx as usize);
                    if fg[ni] && comp_id[ni] == 0 {
                        comp_id[ni] = id;
                        queue.push_back(ni);
                    }
                }
            }
        }
        comp_sizes.push(size);
        comp_bboxes.push((min_x, min_y, max_x, max_y));
    }

    if comp_sizes.len() <= 2 {
        return;
    }

    let (main_id, &main_size) = comp_sizes
        .iter()
        .enumerate()
        .skip(1)
        .max_by_key(|&(_, &sz)| sz)
        .unwrap_or((1, &0));
    let main_bbox = comp_bboxes[main_id];
    let min_significant = 12.max(main_size * 15 / 1000);
    let max_near_dist = 8.max(w.min(h) * 12 / 100);

    let mut keep = vec![false; comp_sizes.len()];
    keep[main_id] = true;
    for cid in 1..comp_sizes.len() {
        if cid == main_id {
            continue;
        }
        let sz = comp_sizes[cid];
        if sz >= min_significant
            || (sz >= 4 && bbox_chebyshev_dist(comp_bboxes[cid], main_bbox) <= max_near_dist)
        {
            keep[cid] = true;
        }
    }

    for i in 0..total {
        let cid = comp_id[i] as usize;
        if cid != 0 && !keep[cid] {
            fg[i] = false;
        }
    }
}

#[derive(Clone, Copy)]
struct LabY {
    l: f32,
    a: f32,
    b: f32,
    wy: f32,
}

impl LabY {
    #[inline]
    fn dist_sq(self, o: Self) -> f32 {
        let dl = self.l - o.l;
        let da = self.a - o.a;
        let db = self.b - o.b;
        let dy = self.wy - o.wy;
        dl * dl + da * da + db * db + dy * dy
    }
}

fn extract_opaque_foreground(rgb: &[[u8; 3]], w: usize, h: usize) -> Vec<bool> {
    let total = w * h;
    let labs: Vec<Oklab> = rgb.iter().map(|&c| srgb_to_oklab(c)).collect();
    let inv_h = 0.22 / (h.max(1) as f32);

    // Sample outer border strip (up to 3px thick) with vertical spatial weight 0.22 * y/h.
    let mut border_samples = Vec::new();
    let step = ((w + h) / 180).max(1);
    for y in 0..h {
        let on_y = y < 3 || y + 3 >= h;
        let wy = y as f32 * inv_h;
        for x in 0..w {
            if (on_y || x < 3 || x + 3 >= w) && (x + y) % step == 0 {
                let c = labs[y * w + x];
                border_samples.push(LabY {
                    l: c.l,
                    a: c.a,
                    b: c.b,
                    wy,
                });
            }
        }
    }
    if border_samples.is_empty() {
        return make_rounded_full_mask(w, h);
    }

    let mut centroids = vec![border_samples[0]];
    while centroids.len() < 4 && centroids.len() < border_samples.len() {
        let mut best_idx = 0usize;
        let mut best_d = -1.0f32;
        for (i, &s) in border_samples.iter().enumerate() {
            let d = centroids
                .iter()
                .map(|&c| s.dist_sq(c))
                .fold(f32::INFINITY, f32::min);
            if d > best_d {
                best_d = d;
                best_idx = i;
            }
        }
        if best_d < 1e-5 {
            break;
        }
        centroids.push(border_samples[best_idx]);
    }
    for _ in 0..10 {
        let mut sums = vec![(0.0f32, 0.0f32, 0.0f32, 0.0f32, 0usize); centroids.len()];
        for &s in &border_samples {
            let mut bi = 0usize;
            let mut bd = f32::INFINITY;
            for (ci, &c) in centroids.iter().enumerate() {
                let d = s.dist_sq(c);
                if d < bd {
                    bd = d;
                    bi = ci;
                }
            }
            sums[bi].0 += s.l;
            sums[bi].1 += s.a;
            sums[bi].2 += s.b;
            sums[bi].3 += s.wy;
            sums[bi].4 += 1;
        }
        for (ci, &(sl, sa, sb, sy, cnt)) in sums.iter().enumerate() {
            if cnt > 0 {
                let inv = 1.0 / cnt as f32;
                centroids[ci] = LabY {
                    l: sl * inv,
                    a: sa * inv,
                    b: sb * inv,
                    wy: sy * inv,
                };
            }
        }
    }

    let mut bg_dist = vec![0.0f32; total];
    for y in 0..h {
        let wy = y as f32 * inv_h;
        for x in 0..w {
            let i = y * w + x;
            let p = LabY {
                l: labs[i].l,
                a: labs[i].a,
                b: labs[i].b,
                wy,
            };
            let d2 = centroids
                .iter()
                .map(|&c| p.dist_sq(c))
                .fold(f32::INFINITY, f32::min);
            bg_dist[i] = d2.sqrt();
        }
    }

    let mut b_dists: Vec<f32> = border_samples
        .iter()
        .map(|&s| {
            centroids
                .iter()
                .map(|&c| s.dist_sq(c))
                .fold(f32::INFINITY, f32::min)
                .sqrt()
        })
        .collect();
    b_dists.sort_by(|a, b| a.total_cmp(b));
    let p85 = b_dists[(b_dists.len() * 85) / 100];
    let bg_thresh = (p85 * 2.2 + 0.055).clamp(0.068, 0.145);
    let edge_barrier = 0.075f32;

    let mut is_bg = vec![false; total];
    let mut queue = VecDeque::new();
    for x in 0..w {
        for &y in &[0usize, h - 1] {
            let i = y * w + x;
            if !is_bg[i] && bg_dist[i] <= bg_thresh {
                is_bg[i] = true;
                queue.push_back(i);
            }
        }
    }
    for y in 0..h {
        for &x in &[0usize, w - 1] {
            let i = y * w + x;
            if !is_bg[i] && bg_dist[i] <= bg_thresh {
                is_bg[i] = true;
                queue.push_back(i);
            }
        }
    }

    while let Some(cur) = queue.pop_front() {
        let cx = cur % w;
        let cy = cur / w;
        let clab = labs[cur];
        for n_opt in [
            (cx > 0).then(|| cur - 1),
            (cx + 1 < w).then(|| cur + 1),
            (cy > 0).then(|| cur - w),
            (cy + 1 < h).then(|| cur + w),
        ] {
            if let Some(ni) = n_opt {
                if !is_bg[ni]
                    && bg_dist[ni] <= bg_thresh
                    && clab.dist(labs[ni]) <= edge_barrier
                {
                    is_bg[ni] = true;
                    queue.push_back(ni);
                }
            }
        }
    }

    let mut fg: Vec<bool> = is_bg.iter().map(|&b| !b).collect();

    // Only fill small enclosed interior holes (< 3% of foreground area); never fill leg/ear gaps!
    let mut ext_bg = vec![false; total];
    for x in 0..w {
        for &y in &[0usize, h - 1] {
            let i = y * w + x;
            if !fg[i] && !ext_bg[i] {
                ext_bg[i] = true;
                queue.push_back(i);
            }
        }
    }
    for y in 0..h {
        for &x in &[0usize, w - 1] {
            let i = y * w + x;
            if !fg[i] && !ext_bg[i] {
                ext_bg[i] = true;
                queue.push_back(i);
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        let cx = cur % w;
        let cy = cur / w;
        for n_opt in [
            (cx > 0).then(|| cur - 1),
            (cx + 1 < w).then(|| cur + 1),
            (cy > 0).then(|| cur - w),
            (cy + 1 < h).then(|| cur + w),
        ] {
            if let Some(ni) = n_opt {
                if !fg[ni] && !ext_bg[ni] {
                    ext_bg[ni] = true;
                    queue.push_back(ni);
                }
            }
        }
    }

    let fg_area = fg.iter().filter(|&&b| b).count();
    let max_hole_area = (fg_area * 3) / 100;
    if max_hole_area > 0 {
        let mut visited_hole = vec![false; total];
        let mut hole_pixels = Vec::new();
        for start in 0..total {
            if fg[start] || ext_bg[start] || visited_hole[start] {
                continue;
            }
            hole_pixels.clear();
            visited_hole[start] = true;
            queue.push_back(start);
            while let Some(cur) = queue.pop_front() {
                hole_pixels.push(cur);
                let cx = cur % w;
                let cy = cur / w;
                for n_opt in [
                    (cx > 0).then(|| cur - 1),
                    (cx + 1 < w).then(|| cur + 1),
                    (cy > 0).then(|| cur - w),
                    (cy + 1 < h).then(|| cur + w),
                ] {
                    if let Some(ni) = n_opt {
                        if !fg[ni] && !ext_bg[ni] && !visited_hole[ni] {
                            visited_hole[ni] = true;
                            queue.push_back(ni);
                        }
                    }
                }
            }
            if hole_pixels.len() < max_hole_area {
                for &idx in &hole_pixels {
                    fg[idx] = true;
                }
            }
        }
    }

    keep_main_subject_components(&mut fg, w, h);

    let fg_count = fg.iter().filter(|&&b| b).count();
    let ratio = fg_count as f32 / total.max(1) as f32;
    if !(0.04..=0.96).contains(&ratio) {
        return make_rounded_full_mask(w, h);
    }
    fg
}

fn keep_main_subject_components(fg: &mut [bool], w: usize, h: usize) {
    let total = w * h;
    let mut comp = vec![0u32; total];
    let mut sizes = vec![0usize];
    let mut queue = VecDeque::new();
    let mut next_id = 1u32;

    for start in 0..total {
        if !fg[start] || comp[start] != 0 {
            continue;
        }
        let id = next_id;
        next_id += 1;
        let mut sz = 0usize;
        comp[start] = id;
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            sz += 1;
            let cx = cur % w;
            let cy = cur / w;
            for n_opt in [
                (cx > 0).then(|| cur - 1),
                (cx + 1 < w).then(|| cur + 1),
                (cy > 0).then(|| cur - w),
                (cy + 1 < h).then(|| cur + w),
            ] {
                if let Some(ni) = n_opt {
                    if fg[ni] && comp[ni] == 0 {
                        comp[ni] = id;
                        queue.push_back(ni);
                    }
                }
            }
        }
        sizes.push(sz);
    }

    let max_sz = sizes.iter().copied().max().unwrap_or(0);
    if max_sz == 0 {
        return;
    }
    let min_keep = (max_sz / 25).max(16);
    for i in 0..total {
        let cid = comp[i] as usize;
        if cid != 0 && sizes[cid] < min_keep {
            fg[i] = false;
        }
    }
}

fn make_rounded_full_mask(w: usize, h: usize) -> Vec<bool> {
    let mut fg = vec![true; w * h];
    let r = (w.min(h) / 7) as f32;
    if r < 2.0 {
        return fg;
    }
    let r2 = r * r;
    for y in 0..h {
        for x in 0..w {
            let dx = if (x as f32) < r {
                r - x as f32
            } else if (x as f32) > (w as f32 - 1.0 - r) {
                x as f32 - (w as f32 - 1.0 - r)
            } else {
                0.0
            };
            let dy = if (y as f32) < r {
                r - y as f32
            } else if (y as f32) > (h as f32 - 1.0 - r) {
                y as f32 - (h as f32 - 1.0 - r)
            } else {
                0.0
            };
            if dx > 0.0 && dy > 0.0 && dx * dx + dy * dy > r2 {
                fg[y * w + x] = false;
            }
        }
    }
    fg
}

fn find_mask_bbox(fg: &[bool], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let mut x0 = w;
    let mut y0 = h;
    let mut x1 = 0usize;
    let mut y1 = 0usize;
    let mut any = false;
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if fg[row + x] {
                any = true;
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    any.then_some((x0, y0, x1, y1))
}

fn count_unique_fg_colors(
    fg: &[bool],
    rgb: &[[u8; 3]],
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
    cap: usize,
) -> usize {
    let mut seen: Vec<[u8; 3]> = Vec::with_capacity(cap);
    for sy in 0..src_h {
        let row = (y0 + sy) * full_w + x0;
        for sx in 0..src_w {
            let i = row + sx;
            if fg[i] {
                let c = rgb[i];
                if !seen.contains(&c) {
                    seen.push(c);
                    if seen.len() >= cap {
                        return cap;
                    }
                }
            }
        }
    }
    seen.len()
}

// ============================================================================
// 3. Exact O(W*H) 2D Euclidean Distance Transform & Cranium Anatomy Analysis
// ============================================================================

const EDT_INF: f32 = 1e20;

fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    let mut k: usize = 0;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        let fq = f[q];
        if fq >= 1e18 {
            continue;
        }
        let mut s = ((fq + (q * q) as f32) - (f[v[k]] + (v[k] * v[k]) as f32))
            / (2.0 * (q as f32 - v[k] as f32));
        while s <= z[k] {
            if k == 0 {
                break;
            }
            k -= 1;
            s = ((fq + (q * q) as f32) - (f[v[k]] + (v[k] * v[k]) as f32))
                / (2.0 * (q as f32 - v[k] as f32));
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for q in 0..n {
        let qf = q as f32;
        while z[k + 1] < qf {
            k += 1;
        }
        let diff = qf - v[k] as f32;
        d[q] = diff * diff + f[v[k]];
    }
}

/// Exact 2-pass Felzenszwalb-Huttenlocher 2D Euclidean distance transform.
/// Returns `dt[y * w + x]` in pixels (0.0 for background; out-of-bounds treated as background).
fn compute_edt_2d(fg: &[bool], w: usize, h: usize) -> Vec<f32> {
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let pw = w + 2;
    let ph = h + 2;
    let max_dim = pw.max(ph);

    // Pass 1: column-wise squared EDT on padded grid (border rows/cols are 0.0 background).
    let mut col_out = vec![0.0f32; pw * ph];
    let mut f_buf = vec![0.0f32; max_dim];
    let mut d_buf = vec![0.0f32; max_dim];
    let mut v_buf = vec![0usize; max_dim];
    let mut z_buf = vec![0.0f32; max_dim + 1];

    for x in 0..w {
        f_buf[0] = 0.0;
        f_buf[ph - 1] = 0.0;
        for y in 0..h {
            f_buf[y + 1] = if fg[y * w + x] { EDT_INF } else { 0.0 };
        }
        edt_1d(&f_buf[..ph], &mut d_buf[..ph], &mut v_buf[..ph], &mut z_buf[..=ph]);
        for y in 0..h {
            col_out[(y + 1) * pw + (x + 1)] = d_buf[y + 1];
        }
    }

    // Pass 2: row-wise squared EDT -> sqrt into output buffer.
    let mut dt = vec![0.0f32; w * h];
    for y in 0..h {
        let row_slice = &col_out[(y + 1) * pw..(y + 2) * pw];
        edt_1d(row_slice, &mut d_buf[..pw], &mut v_buf[..pw], &mut z_buf[..=pw]);
        for x in 0..w {
            dt[y * w + x] = d_buf[x + 1].max(0.0).sqrt();
        }
    }
    dt
}

struct Anatomy {
    top_y: usize,
    foot_y: usize,
    cranium_cx: usize,
    cranium_cy: usize,
    cranium_r: f32,
    cranium_left: usize,
    cranium_right: usize,
    cranium_w: usize,
    cranium_top_y: usize,
    cranium_bot_y: usize,
    neck_y: Option<usize>,
    dt: Vec<f32>,
}

fn analyze_anatomy(fg: &[bool], w: usize, h: usize) -> Anatomy {
    let dt = compute_edt_2d(fg, w, h);

    let mut top_y = h;
    let mut foot_y = 0usize;
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if fg[row + x] {
                top_y = top_y.min(y);
                foot_y = foot_y.max(y);
            }
        }
    }
    if top_y > foot_y {
        return Anatomy {
            top_y: 0,
            foot_y: h.saturating_sub(1),
            cranium_cx: w / 2,
            cranium_cy: h / 2,
            cranium_r: (w.min(h) as f32 * 0.25).max(1.0),
            cranium_left: 0,
            cranium_right: w.saturating_sub(1),
            cranium_w: w.max(1),
            cranium_top_y: 0,
            cranium_bot_y: h.saturating_sub(1),
            neck_y: None,
            dt,
        };
    }

    let body_h = (foot_y - top_y + 1).max(1);
    let mut raw_max_r = vec![0.0f32; h];
    let mut row_best_x = vec![w / 2; h];
    let mut global_max_r = 0.0f32;
    let mid_x = w / 2;

    for y in top_y..=foot_y {
        let row = y * w;
        let mut best_r = -1.0f32;
        let mut best_x = mid_x;
        for x in 0..w {
            let r = dt[row + x];
            if r > best_r + 1e-4
                || ((r - best_r).abs() <= 1e-4 && x.abs_diff(mid_x) < best_x.abs_diff(mid_x))
            {
                best_r = r;
                best_x = x;
            }
        }
        raw_max_r[y] = best_r.max(0.0);
        row_best_x[y] = best_x;
        global_max_r = global_max_r.max(raw_max_r[y]);
    }

    // 3-row [0.25, 0.5, 0.25] smoothing kernel on row_max_r.
    let mut row_max_r = raw_max_r.clone();
    for y in top_y..=foot_y {
        let prev = raw_max_r[y.saturating_sub(1)];
        let cur = raw_max_r[y];
        let next = raw_max_r[(y + 1).min(h - 1)];
        row_max_r[y] = 0.25 * prev + 0.5 * cur + 0.25 * next;
    }

    // Attempt two-lobe (head + neck pinch + body) detection first.
    // Always pick the TOP-MOST valid upper lobe (so head+neck+torso beats torso+waist+legs!).
    let head_search_end = (top_y + (body_h * 72) / 100).min(foot_y);
    let min_head_r = 3.0_f32.max(0.36 * global_max_r);
    let min_body_r = 3.0_f32.max(0.30 * global_max_r);

    let mut best_two_lobe: Option<(usize, usize, f32)> = None; // (y_head, y_neck, pinch_score)
    for yh in top_y..=head_search_end {
        if let Some((best_yh, _, _)) = best_two_lobe {
            if yh > best_yh + 4 {
                break;
            }
        }
        let rh = row_max_r[yh];
        if rh < min_head_r {
            continue;
        }
        // Require yh to be a local maximum (or plateau center) of row_max_r.
        let r_prev = row_max_r[yh.saturating_sub(1)];
        let r_next = row_max_r[(yh + 1).min(foot_y)];
        if rh + 1e-4 < r_prev || rh + 1e-4 < r_next {
            continue;
        }
        let min_sep = 3.max((0.8 * rh).round() as usize);
        let yb_start = yh + min_sep;
        if yb_start > foot_y {
            continue;
        }
        let xh = row_best_x[yh] as f32;

        let mut min_between = rh;
        let mut min_between_y = yh + 1;
        for y in (yh + 1)..yb_start.min(foot_y + 1) {
            if row_max_r[y] < min_between {
                min_between = row_max_r[y];
                min_between_y = y;
            }
        }
        for yb in yb_start..=foot_y {
            let rb = row_max_r[yb];
            if rb < min_between {
                min_between = rb;
                min_between_y = yb;
            }
            if rb < min_body_r {
                continue;
            }
            let xb = row_best_x[yb] as f32;
            if (xh - xb).abs() > (rh + rb) * 1.4 {
                continue;
            }
            let min_lobe = rh.min(rb);
            if min_between <= 0.88 * min_lobe {
                let pinch_depth = 1.0 - (min_between / min_lobe.max(1e-4));
                let score = rh * (1.0 + pinch_depth);
                if best_two_lobe.map_or(true, |(_, _, s)| score > s) {
                    best_two_lobe = Some((yh, min_between_y, score));
                }
            }
        }
    }

    let (cranium_cx, cranium_cy, cranium_r, neck_y) = if let Some((yh, y_neck, _)) = best_two_lobe {
        let cx = row_best_x[yh];
        let r = dt[yh * w + cx].max(raw_max_r[yh]).max(1.0);
        (cx, yh, r, Some(y_neck))
    } else {
        // Single-lobe fallback (slime, cube, portrait, faceless mascot):
        let single_end = (top_y + (body_h * 68) / 100).min(foot_y);
        let mut best_x = mid_x;
        let mut best_y = top_y + body_h / 3;
        let mut best_score = -1.0f32;
        for y in top_y..=single_end {
            let bias = 1.0 - 0.16 * ((y - top_y) as f32 / body_h as f32);
            let row = y * w;
            for x in 0..w {
                let d = dt[row + x];
                if d <= 0.0 {
                    continue;
                }
                let sc = d * bias;
                if sc > best_score {
                    best_score = sc;
                    best_x = x;
                    best_y = y;
                }
            }
        }
        let r = dt[best_y * w + best_x].max(1.0);
        (best_x, best_y, r, None)
    };

    // Contiguous horizontal foreground run at y = cranium_cy containing cranium_cx.
    let mut cranium_left = cranium_cx;
    while cranium_left > 0 && fg[cranium_cy * w + cranium_left - 1] {
        cranium_left -= 1;
    }
    let mut cranium_right = cranium_cx;
    while cranium_right + 1 < w && fg[cranium_cy * w + cranium_right + 1] {
        cranium_right += 1;
    }
    let cranium_w = (cranium_right - cranium_left + 1).max(1);

    // Walk UP from cranium_cy to find true skull crown (stopping where tall ears split with center gap).
    let band_half = (cranium_r * 0.35).round() as usize;
    let band_l = cranium_cx.saturating_sub(band_half);
    let band_r = (cranium_cx + band_half).min(w - 1);
    let min_crown_w = 4.max((cranium_w * 38) / 100).min(cranium_w);
    let mut cranium_top_y = cranium_cy;

    for y in (top_y..cranium_cy).rev() {
        let row = y * w;
        // Require a contiguous run overlapping the center crown band without a center valley gap!
        let seed_x = if fg[row + cranium_cx] {
            Some(cranium_cx)
        } else {
            (band_l..=band_r).find(|&x| fg[row + x])
        };
        let Some(sx) = seed_x else {
            break;
        };
        let mut rl = sx;
        while rl > 0 && fg[row + rl - 1] {
            rl -= 1;
        }
        let mut rr = sx;
        while rr + 1 < w && fg[row + rr + 1] {
            rr += 1;
        }
        let run_w = rr - rl + 1;
        let overlap_l = rl.max(band_l);
        let overlap_r = rr.min(band_r);
        let overlap = if overlap_r >= overlap_l {
            overlap_r - overlap_l + 1
        } else {
            0
        };
        let band_len = (band_r - band_l + 1).max(1);
        if run_w >= min_crown_w && overlap * 2 >= band_len {
            cranium_top_y = y;
        } else {
            break;
        }
    }

    let cranium_bot_y = neck_y
        .unwrap_or_else(|| (cranium_cy + (cranium_r * 0.95).round() as usize).min(foot_y))
        .clamp(cranium_cy, foot_y);

    Anatomy {
        top_y,
        foot_y,
        cranium_cx,
        cranium_cy,
        cranium_r,
        cranium_left,
        cranium_right,
        cranium_w,
        cranium_top_y,
        cranium_bot_y,
        neck_y,
        dt,
    }
}

// ============================================================================
// 4. Resampling (2x2 Logical Pixel Art / Native Exact / EDT-Neck Chibi)
// ============================================================================

fn copy_bbox_exact(
    fg: &[bool],
    rgb: &[[u8; 3]],
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
) -> (usize, usize, Vec<bool>, Vec<[u8; 3]>) {
    let mut out_fg = vec![false; src_w * src_h];
    let mut out_rgb = vec![[0u8; 3]; src_w * src_h];
    for sy in 0..src_h {
        let srow = (y0 + sy) * full_w + x0;
        let drow = sy * src_w;
        out_fg[drow..drow + src_w].copy_from_slice(&fg[srow..srow + src_w]);
        out_rgb[drow..drow + src_w].copy_from_slice(&rgb[srow..srow + src_w]);
    }
    (src_w, src_h, out_fg, out_rgb)
}

fn resample_pixel_art_exact(
    fg: &[bool],
    rgb: &[[u8; 3]],
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
) -> (usize, usize, Vec<bool>, Vec<[u8; 3]>) {
    let k = (MAX_INNER_H / src_h.max(1))
        .min(MAX_INNER_W / src_w.max(1))
        .clamp(1, 4);
    let dst_w = src_w * k;
    let dst_h = src_h * k;
    let mut out_fg = vec![false; dst_w * dst_h];
    let mut out_rgb = vec![[0u8; 3]; dst_w * dst_h];
    for sy in 0..src_h {
        for sx in 0..src_w {
            let si = (y0 + sy) * full_w + (x0 + sx);
            if !fg[si] {
                continue;
            }
            let c = rgb[si];
            for oy in 0..k {
                let dy = sy * k + oy;
                for ox in 0..k {
                    let dx = sx * k + ox;
                    let di = dy * dst_w + dx;
                    out_fg[di] = true;
                    out_rgb[di] = c;
                }
            }
        }
    }
    (dst_w, dst_h, out_fg, out_rgb)
}

#[allow(clippy::too_many_arguments)]
fn resample_region_masked(
    fg: &[bool],
    rgb: &[[u8; 3]],
    img: &RgbaImage,
    full_w: usize,
    rx0: usize,
    ry0: usize,
    rw: usize,
    rh: usize,
    dst_w: usize,
    dst_h: usize,
) -> (Vec<bool>, Vec<[u8; 3]>) {
    let raw = img.as_raw();
    let mut out_fg = vec![false; dst_w * dst_h];
    let mut out_rgb = vec![[0u8; 3]; dst_w * dst_h];

    let sx_scale = rw as f32 / dst_w.max(1) as f32;
    let sy_scale = rh as f32 / dst_h.max(1) as f32;

    for dy in 0..dst_h {
        let fy0 = dy as f32 * sy_scale;
        let fy1 = (dy + 1) as f32 * sy_scale;
        let iy0 = (fy0.floor() as usize).min(rh.saturating_sub(1));
        let iy1 = (fy1.ceil() as usize).clamp(iy0 + 1, rh);

        for dx in 0..dst_w {
            let fx0 = dx as f32 * sx_scale;
            let fx1 = (dx + 1) as f32 * sx_scale;
            let ix0 = (fx0.floor() as usize).min(rw.saturating_sub(1));
            let ix1 = (fx1.ceil() as usize).clamp(ix0 + 1, rw);

            let mut total_area = 0.0f32;
            let mut fg_area = 0.0f32;
            let mut color_w = 0.0f32;
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;

            for sy in iy0..iy1 {
                let wy = ((sy as f32 + 1.0).min(fy1) - (sy as f32).max(fy0)).max(0.01);
                let gy = ry0 + sy;
                for sx in ix0..ix1 {
                    let wx = ((sx as f32 + 1.0).min(fx1) - (sx as f32).max(fx0)).max(0.01);
                    let area = wx * wy;
                    total_area += area;
                    let si = gy * full_w + (rx0 + sx);
                    if fg[si] {
                        let a_norm = (raw[si * 4 + 3] as f32 / 255.0).max(0.35);
                        let w_px = area * a_norm;
                        fg_area += area;
                        color_w += w_px;
                        sr += rgb[si][0] as f32 * w_px;
                        sg += rgb[si][1] as f32 * w_px;
                        sb += rgb[si][2] as f32 * w_px;
                    }
                }
            }

            if fg_area > 0.0 && fg_area >= total_area * 0.42 {
                let inv = 1.0 / color_w.max(1e-5);
                let di = dy * dst_w + dx;
                out_fg[di] = true;
                out_rgb[di] = [
                    (sr * inv).round().clamp(0.0, 255.0) as u8,
                    (sg * inv).round().clamp(0.0, 255.0) as u8,
                    (sb * inv).round().clamp(0.0, 255.0) as u8,
                ];
            }
        }
    }
    (out_fg, out_rgb)
}

fn resample_masked_to_logical(
    fg: &[bool],
    rgb: &[[u8; 3]],
    img: &RgbaImage,
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
) -> (usize, usize, Vec<bool>, Vec<[u8; 3]>) {
    let scale = (MAX_LOGICAL_W as f32 / src_w as f32).min(MAX_LOGICAL_H as f32 / src_h as f32);
    let min_w = src_w.min(12).max(1);
    let min_h = src_h.min(12).max(1);
    let lw = ((src_w as f32 * scale).round() as usize).clamp(min_w, MAX_LOGICAL_W);
    let lh = ((src_h as f32 * scale).round() as usize).clamp(min_h, MAX_LOGICAL_H);
    let (lfg, lrgb) = resample_region_masked(fg, rgb, img, full_w, x0, y0, src_w, src_h, lw, lh);
    (lw, lh, lfg, lrgb)
}

fn band_seam_centroid_x(fg: &[bool], bw: usize, bh: usize, top: bool) -> f32 {
    let rows = if top {
        0..bh.min(2)
    } else {
        bh.saturating_sub(2)..bh
    };
    let mut sum_x = 0.0f32;
    let mut cnt = 0.0f32;
    for y in rows {
        for x in 0..bw {
            if fg[y * bw + x] {
                sum_x += x as f32;
                cnt += 1.0;
            }
        }
    }
    if cnt > 0.0 {
        sum_x / cnt
    } else {
        bw as f32 * 0.5
    }
}

#[allow(clippy::too_many_arguments)]
fn resample_chibi_logical(
    fg: &[bool],
    rgb: &[[u8; 3]],
    img: &RgbaImage,
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
    src_anat: &Anatomy,
) -> (usize, usize, Vec<bool>, Vec<[u8; 3]>) {
    // Head band runs from top down to the actual EDT neck!
    let sh_head = src_anat.cranium_bot_y.clamp(4, src_h.saturating_sub(8));
    let rem_h = src_h - sh_head;

    // Locate waist / leg split inside remaining body [15%..62%].
    let w_y0 = sh_head + (rem_h * 15) / 100;
    let w_y1 = (sh_head + (rem_h * 62) / 100).min(src_h.saturating_sub(3));
    let mut split_y = None;
    let mut min_w_row = (usize::MAX, sh_head + (rem_h * 48) / 100);
    for sy in w_y0..=w_y1 {
        let gy = y0 + sy;
        let mut runs = 0usize;
        let mut in_run = false;
        let mut gap_len = 0usize;
        let mut max_inner_gap = 0usize;
        let mut fg_cnt = 0usize;
        for sx in 0..src_w {
            if fg[gy * full_w + (x0 + sx)] {
                fg_cnt += 1;
                if !in_run {
                    if runs > 0 {
                        max_inner_gap = max_inner_gap.max(gap_len);
                    }
                    runs += 1;
                    in_run = true;
                }
                gap_len = 0;
            } else {
                in_run = false;
                if runs > 0 {
                    gap_len += 1;
                }
            }
        }
        if runs >= 2 && max_inner_gap >= 2 && split_y.is_none() {
            split_y = Some(sy);
        }
        if fg_cnt > 0 && fg_cnt < min_w_row.0 {
            min_w_row = (fg_cnt, sy);
        }
    }
    let waist_y = split_y
        .unwrap_or(min_w_row.1)
        .clamp(sh_head + 2, src_h.saturating_sub(2));
    let sh_torso = (waist_y - sh_head).max(2);
    let sh_legs = (src_h - sh_head - sh_torso).max(2);
    debug_assert!(sh_head + sh_torso + sh_legs <= src_h);

    let dh_head = 21usize;
    let dh_torso = 14usize;
    let dh_legs = 10usize;
    let dh_total = dh_head + dh_torso + dh_legs; // 45 logical px -> 90 virtual px!

    // Measure each band's own tight horizontal foreground span so empty side space never squishes the head.
    let band_x_span = |by0: usize, bh: usize| -> (usize, usize) {
        let mut bx0 = src_w;
        let mut bx1 = 0usize;
        for sy in by0..(by0 + bh) {
            let gy = y0 + sy;
            for sx in 0..src_w {
                if fg[gy * full_w + (x0 + sx)] {
                    bx0 = bx0.min(sx);
                    bx1 = bx1.max(sx);
                }
            }
        }
        if bx0 <= bx1 {
            (bx0, bx1 - bx0 + 1)
        } else {
            (0, src_w)
        }
    };

    let (hx_off, hw_src) = band_x_span(0, sh_head);
    let (tx_off, tw_src) = band_x_span(sh_head, sh_torso);
    let (lx_off, lw_src) = band_x_span(sh_head + sh_torso, sh_legs);

    let head_scale = dh_head as f32 / sh_head as f32;
    let body_scale = dh_torso as f32 / sh_torso as f32;
    let leg_scale = dh_legs as f32 / sh_legs as f32;

    // Preserve natural round head aspect ratio at head_scale!
    let dw_head = ((hw_src as f32 * head_scale).round() as usize).clamp(14, 48);
    let dw_torso = ((tw_src as f32 * (body_scale * 1.45)).round() as usize).clamp(12, 44);
    let dw_legs = ((lw_src as f32 * (leg_scale * 1.45)).round() as usize).clamp(10, 42);

    let (h_fg, h_rgb) = resample_region_masked(
        fg,
        rgb,
        img,
        full_w,
        x0 + hx_off,
        y0,
        hw_src,
        sh_head,
        dw_head,
        dh_head,
    );
    let (t_fg, t_rgb) = resample_region_masked(
        fg,
        rgb,
        img,
        full_w,
        x0 + tx_off,
        y0 + sh_head,
        tw_src,
        sh_torso,
        dw_torso,
        dh_torso,
    );
    let (l_fg, l_rgb) = resample_region_masked(
        fg,
        rgb,
        img,
        full_w,
        x0 + lx_off,
        y0 + sh_head + sh_torso,
        lw_src,
        sh_legs,
        dw_legs,
        dh_legs,
    );

    // Align head, torso, and legs horizontally by their seam foreground X-centroids.
    let head_bot_cx = band_seam_centroid_x(&h_fg, dw_head, dh_head, false);
    let torso_top_cx = band_seam_centroid_x(&t_fg, dw_torso, dh_torso, true);
    let torso_bot_cx = band_seam_centroid_x(&t_fg, dw_torso, dh_torso, false);
    let legs_top_cx = band_seam_centroid_x(&l_fg, dw_legs, dh_legs, true);

    let off_h = 0i32;
    let off_t = (head_bot_cx - torso_top_cx).round() as i32;
    let off_l = off_t + (torso_bot_cx - legs_top_cx).round() as i32;

    let min_x = off_h.min(off_t).min(off_l);
    let max_x = (off_h + dw_head as i32)
        .max(off_t + dw_torso as i32)
        .max(off_l + dw_legs as i32);
    let dst_w = ((max_x - min_x) as usize).clamp(16, MAX_LOGICAL_W);

    let mut out_fg = vec![false; dst_w * dh_total];
    let mut out_rgb = vec![[0u8; 3]; dst_w * dh_total];

    let mut blit = |bfg: &[bool], brgb: &[[u8; 3]], bw: usize, bh: usize, ox: i32, oy: usize| {
        let base_x = ox - min_x;
        for y in 0..bh {
            for x in 0..bw {
                let si = y * bw + x;
                if bfg[si] {
                    let dx = base_x + x as i32;
                    if dx >= 0 && (dx as usize) < dst_w {
                        let di = (oy + y) * dst_w + (dx as usize);
                        out_fg[di] = true;
                        out_rgb[di] = brgb[si];
                    }
                }
            }
        }
    };

    blit(&h_fg, &h_rgb, dw_head, dh_head, off_h, 0);
    blit(&t_fg, &t_rgb, dw_torso, dh_torso, off_t, dh_head);
    blit(&l_fg, &l_rgb, dw_legs, dh_legs, off_l, dh_head + dh_torso);

    (dst_w, dh_total, out_fg, out_rgb)
}

// ============================================================================
// OKLab Quantization, Despeckle, Per-Edge Smart Outline & 2x2 Compilation
// ============================================================================

struct QuantizedCanvas {
    palette: Vec<[u8; 3]>,
    indices: Vec<usize>,
    dominant_idx: usize,
    accent_idx: usize,
}

struct CompiledCanvas {
    cw: usize,
    ch: usize,
    grid: Vec<u8>,
    virtual_rgb: Vec<[u8; 3]>,
    face_keys: BTreeMap<String, String>,
    colors_map: BTreeMap<String, String>,
    ink_byte: u8,
    body_rgb: [u8; 3],
    accent_rgb: [u8; 3],
    palette: Vec<[u8; 3]>,
}

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn quantize_oklab(
    fg: &[bool],
    rgb: &[[u8; 3]],
    max_main: usize,
    max_accents: usize,
    seed: u64,
) -> QuantizedCanvas {
    let total = fg.len();
    let max_total = max_main + max_accents;

    let mut buckets: HashMap<u16, (u64, u64, u64, u32)> = HashMap::new();
    for i in 0..total {
        if !fg[i] {
            continue;
        }
        let c = rgb[i];
        let key = (((c[0] as u16) >> 3) << 10) | (((c[1] as u16) >> 3) << 5) | ((c[2] as u16) >> 3);
        let e = buckets.entry(key).or_insert((0, 0, 0, 0));
        e.0 += c[0] as u64;
        e.1 += c[1] as u64;
        e.2 += c[2] as u64;
        e.3 += 1;
    }

    if buckets.is_empty() {
        return QuantizedCanvas {
            palette: vec![[125, 211, 252]],
            indices: vec![0; total],
            dominant_idx: 0,
            accent_idx: 0,
        };
    }

    struct Sample {
        rgb: [u8; 3],
        lab: Oklab,
        weight: f32,
        chroma: f32,
    }

    let mut samples: Vec<Sample> = buckets
        .into_iter()
        .map(|(_, (sr, sg, sb, cnt))| {
            let avg = [
                (sr / cnt as u64) as u8,
                (sg / cnt as u64) as u8,
                (sb / cnt as u64) as u8,
            ];
            let lab = srgb_to_oklab(avg);
            Sample {
                rgb: avg,
                lab,
                weight: cnt as f32,
                chroma: lab.chroma(),
            }
        })
        .collect();
    samples.sort_by(|a, b| {
        b.weight
            .total_cmp(&a.weight)
            .then_with(|| a.rgb.cmp(&b.rgb))
    });

    let mut rng = XorShift64::new(seed);
    let mut centroids: Vec<Oklab> = Vec::with_capacity(max_total);

    if samples.len() <= max_total {
        for s in &samples {
            centroids.push(s.lab);
        }
    } else {
        let k_main = samples.len().min(max_main);
        centroids.push(samples[0].lab);
        let mut min_d2 = vec![f32::INFINITY; samples.len()];
        while centroids.len() < k_main {
            let last = *centroids.last().unwrap();
            let mut sum_wd2 = 0.0f64;
            for (i, s) in samples.iter().enumerate() {
                let d2 = s.lab.dist_sq(last);
                if d2 < min_d2[i] {
                    min_d2[i] = d2;
                }
                sum_wd2 += (s.weight as f64) * (min_d2[i] as f64);
            }
            if sum_wd2 <= 1e-12 {
                break;
            }
            let target = (rng.next_f32() as f64) * sum_wd2;
            let mut acc = 0.0f64;
            let mut chosen = samples.len() - 1;
            for (i, s) in samples.iter().enumerate() {
                acc += (s.weight as f64) * (min_d2[i] as f64);
                if acc >= target {
                    chosen = i;
                    break;
                }
            }
            centroids.push(samples[chosen].lab);
        }

        for _ in 0..10 {
            let mut accum = vec![(0.0f64, 0.0f64, 0.0f64, 0.0f64); centroids.len()];
            for s in &samples {
                let mut bi = 0usize;
                let mut bd = f32::INFINITY;
                for (ci, &c) in centroids.iter().enumerate() {
                    let d = s.lab.dist_sq(c);
                    if d < bd {
                        bd = d;
                        bi = ci;
                    }
                }
                let w = s.weight as f64;
                accum[bi].0 += s.lab.l as f64 * w;
                accum[bi].1 += s.lab.a as f64 * w;
                accum[bi].2 += s.lab.b as f64 * w;
                accum[bi].3 += w;
            }
            for (ci, &(sl, sa, sb, sw)) in accum.iter().enumerate() {
                if sw > 0.0 {
                    centroids[ci] = Oklab {
                        l: (sl / sw) as f32,
                        a: (sa / sw) as f32,
                        b: (sb / sw) as f32,
                    };
                }
            }
        }

        // Reserve high-chroma minority accents (eyes, gems, sneakers, blush, logos).
        let mut added = 0usize;
        while added < max_accents && centroids.len() < max_total {
            let mut best_idx = None;
            let mut best_score = 0.0f32;
            for (i, s) in samples.iter().enumerate() {
                if s.chroma <= 0.085 {
                    continue;
                }
                let d = centroids
                    .iter()
                    .map(|&c| s.lab.dist_sq(c))
                    .fold(f32::INFINITY, f32::min)
                    .sqrt();
                if d <= 0.072 {
                    continue;
                }
                let score = d * s.chroma * s.weight.powf(0.35);
                if score > best_score {
                    best_score = score;
                    best_idx = Some(i);
                }
            }
            match best_idx {
                Some(idx) => {
                    centroids.push(samples[idx].lab);
                    added += 1;
                }
                None => break,
            }
        }
    }

    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut palette_lab: Vec<Oklab> = Vec::new();
    for c in centroids {
        let rgb_c = oklab_to_srgb(c);
        if !palette.contains(&rgb_c) {
            palette.push(rgb_c);
            palette_lab.push(srgb_to_oklab(rgb_c));
        }
    }
    if palette.is_empty() {
        palette.push([125, 211, 252]);
        palette_lab.push(srgb_to_oklab([125, 211, 252]));
    }

    let mut indices = vec![0usize; total];
    let mut counts = vec![0u32; palette.len()];
    for i in 0..total {
        if !fg[i] {
            continue;
        }
        let lab = srgb_to_oklab(rgb[i]);
        let mut bi = 0usize;
        let mut bd = f32::INFINITY;
        for (pi, &pl) in palette_lab.iter().enumerate() {
            let d = lab.dist_sq(pl);
            if d < bd {
                bd = d;
                bi = pi;
            }
        }
        indices[i] = bi;
        counts[bi] += 1;
    }

    let mut remap = vec![0usize; palette.len()];
    let mut compact_pal = Vec::new();
    let mut compact_lab = Vec::new();
    let mut compact_cnt = Vec::new();
    for (old_i, &cnt) in counts.iter().enumerate() {
        if cnt > 0 {
            remap[old_i] = compact_pal.len();
            compact_pal.push(palette[old_i]);
            compact_lab.push(palette_lab[old_i]);
            compact_cnt.push(cnt);
        }
    }
    for i in 0..total {
        if fg[i] {
            indices[i] = remap[indices[i]];
        }
    }

    let dominant_idx = compact_cnt
        .iter()
        .enumerate()
        .max_by_key(|&(_, &c)| c)
        .map(|(i, _)| i)
        .unwrap_or(0);

    let accent_idx = compact_lab
        .iter()
        .enumerate()
        .max_by(|&(ia, la), &(ib, lb)| {
            let sa = la.chroma() * (compact_cnt[ia] as f32).powf(0.25);
            let sb = lb.chroma() * (compact_cnt[ib] as f32).powf(0.25);
            sa.total_cmp(&sb)
        })
        .map(|(i, _)| i)
        .unwrap_or(dominant_idx);

    QuantizedCanvas {
        palette: compact_pal,
        indices,
        dominant_idx,
        accent_idx,
    }
}

/// Conservative 1-pass 3x3 isolated-speckle cleanup on the logical quantized grid.
/// Only replaces a foreground pixel if 0 of its 8 neighbors share a similar color (`dist < 0.08`)
/// AND at least 5 of its 8 neighbors agree on one majority palette index.
fn despeckle_logical_grid(fg: &[bool], indices: &mut [usize], palette: &[[u8; 3]], w: usize, h: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let labs: Vec<Oklab> = palette.iter().map(|&c| srgb_to_oklab(c)).collect();
    let orig = indices.to_vec();

    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let i = y * w + x;
            if !fg[i] {
                continue;
            }
            let my_idx = orig[i];
            let my_lab = labs[my_idx];
            let mut has_similar = false;
            let mut neigh = [0usize; 8];
            let mut n_cnt = 0usize;

            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let ni = ((y as i32 + dy) as usize) * w + ((x as i32 + dx) as usize);
                    if !fg[ni] {
                        continue;
                    }
                    let nidx = orig[ni];
                    if my_lab.dist(labs[nidx]) < 0.08 {
                        has_similar = true;
                        break;
                    }
                    neigh[n_cnt] = nidx;
                    n_cnt += 1;
                }
                if has_similar {
                    break;
                }
            }
            if has_similar || n_cnt < 5 {
                continue;
            }
            // Check if any single neighbor palette index occurs >= 5 times.
            for a in 0..n_cnt {
                let cand = neigh[a];
                let count = neigh[..n_cnt].iter().filter(|&&v| v == cand).count();
                if count >= 5 {
                    indices[i] = cand;
                    break;
                }
            }
        }
    }
}

fn build_semantic_colors(quant: &QuantizedCanvas) -> (BTreeMap<String, String>, BTreeMap<String, String>, u8, [u8; 3], [u8; 3], [u8; 3]) {
    let mut face_keys: BTreeMap<String, String> = BTreeMap::new();
    let mut colors_map: BTreeMap<String, String> = BTreeMap::new();

    for (ci, &rgb) in quant.palette.iter().enumerate() {
        let ch_key = KEY_POOL[ci] as char;
        let cname = format!("c{ci}");
        face_keys.insert(ch_key.to_string(), cname.clone());
        colors_map.insert(cname, rgb_to_hex(rgb));
    }
    let ink_byte = KEY_POOL[quant.palette.len()];
    face_keys.insert((ink_byte as char).to_string(), "ink".to_string());

    let body_rgb = quant.palette[quant.dominant_idx];
    let body_lab = srgb_to_oklab(body_rgb);
    let hi_rgb = oklab_to_srgb(Oklab {
        l: (body_lab.l + 0.18).min(0.96),
        a: body_lab.a * 0.85,
        b: body_lab.b * 0.85,
    });
    let shade_rgb = oklab_to_srgb(Oklab {
        l: (body_lab.l - 0.18).max(0.14),
        a: body_lab.a * 0.95,
        b: body_lab.b * 0.95,
    });
    let ink_rgb = oklab_to_srgb(Oklab {
        l: 0.16,
        a: body_lab.a * 0.35,
        b: body_lab.b * 0.35,
    });
    let accent_rgb = quant.palette[quant.accent_idx];

    colors_map.insert("body".to_string(), rgb_to_hex(body_rgb));
    colors_map.insert("hi".to_string(), rgb_to_hex(hi_rgb));
    colors_map.insert("shade".to_string(), rgb_to_hex(shade_rgb));
    colors_map.insert("ink".to_string(), rgb_to_hex(ink_rgb));
    colors_map.insert("eyeBg".to_string(), "#ffffff".to_string());
    colors_map.insert("mouthIn".to_string(), "#3a1c28".to_string());
    colors_map.insert("pink".to_string(), "#ff7aa2".to_string());
    colors_map.insert("gold".to_string(), "#ffd166".to_string());
    colors_map.insert("cyan".to_string(), "#22d3ee".to_string());
    colors_map.insert("accent".to_string(), rgb_to_hex(accent_rgb));

    (face_keys, colors_map, ink_byte, body_rgb, ink_rgb, accent_rgb)
}

/// Paints a 1-pixel `ink` outline ONLY on `!fg` pixels 4-adjacent to a light foreground pixel (`L >= 0.34`),
/// so dark-outlined regions are never double-outlined while light edges get crisp definition.
fn apply_per_edge_smart_outline(
    grid: &mut [u8],
    fg: &[bool],
    rgb: &[[u8; 3]],
    w: usize,
    h: usize,
    ink_byte: u8,
) {
    if w < 3 || h < 3 {
        return;
    }
    let is_light_fg = |idx: usize| -> bool { fg[idx] && srgb_to_oklab(rgb[idx]).l >= 0.34 };
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let i = y * w + x;
            if fg[i] {
                continue;
            }
            if is_light_fg(i - 1)
                || is_light_fg(i + 1)
                || is_light_fg(i - w)
                || is_light_fg(i + w)
            {
                grid[i] = ink_byte;
            }
        }
    }
}

fn compile_logical_to_2x2_canvas(
    lw: usize,
    lh: usize,
    lfg: &[bool],
    lrgb: &[[u8; 3]],
    seed: u64,
) -> CompiledCanvas {
    let plw = lw + LOGICAL_PAD * 2;
    let plh = lh + LOGICAL_PAD * 2;
    let mut pfg = vec![false; plw * plh];
    let mut prgb = vec![[0u8; 3]; plw * plh];
    for y in 0..lh {
        for x in 0..lw {
            let si = y * lw + x;
            if lfg[si] {
                let di = (y + LOGICAL_PAD) * plw + (x + LOGICAL_PAD);
                pfg[di] = true;
                prgb[di] = lrgb[si];
            }
        }
    }

    // Cel-shaded quantization: up to 18 main clusters + up to 4 high-chroma minority accents (<= 22 colors).
    let mut quant = quantize_oklab(&pfg, &prgb, 18, 4, seed);
    despeckle_logical_grid(&pfg, &mut quant.indices, &quant.palette, plw, plh);

    let (face_keys, colors_map, ink_byte, body_rgb, ink_rgb, accent_rgb) =
        build_semantic_colors(&quant);

    let mut lgrid = vec![b'.'; plw * plh];
    let mut lquant_rgb = vec![[0u8; 3]; plw * plh];
    for i in 0..(plw * plh) {
        if pfg[i] {
            let ci = quant.indices[i];
            lgrid[i] = KEY_POOL[ci];
            lquant_rgb[i] = quant.palette[ci];
        }
    }
    apply_per_edge_smart_outline(&mut lgrid, &pfg, &lquant_rgb, plw, plh, ink_byte);
    for i in 0..(plw * plh) {
        if !pfg[i] && lgrid[i] == ink_byte {
            lquant_rgb[i] = ink_rgb;
        }
    }

    // Expand exact 2x2 pixel blocks onto virtual canvas!
    let cw = plw * 2;
    let ch = plh * 2;
    let mut grid = vec![b'.'; cw * ch];
    let mut virtual_rgb = vec![[0u8; 3]; cw * ch];
    for ly in 0..plh {
        for lx in 0..plw {
            let li = ly * plw + lx;
            let b = lgrid[li];
            let c = lquant_rgb[li];
            if b == b'.' {
                continue;
            }
            for oy in 0..2 {
                let vy = ly * 2 + oy;
                for ox in 0..2 {
                    let vx = lx * 2 + ox;
                    let vi = vy * cw + vx;
                    grid[vi] = b;
                    virtual_rgb[vi] = c;
                }
            }
        }
    }

    CompiledCanvas {
        cw,
        ch,
        grid,
        virtual_rgb,
        face_keys,
        colors_map,
        ink_byte,
        body_rgb,
        accent_rgb,
        palette: quant.palette,
    }
}

fn compile_direct_canvas(
    dw: usize,
    dh: usize,
    dfg: &[bool],
    drgb: &[[u8; 3]],
    max_colors: usize,
    seed: u64,
) -> CompiledCanvas {
    let cw = dw + CANVAS_PAD * 2;
    let ch = dh + CANVAS_PAD * 2;
    let mut pfg = vec![false; cw * ch];
    let mut prgb = vec![[0u8; 3]; cw * ch];
    for y in 0..dh {
        for x in 0..dw {
            let si = y * dw + x;
            if dfg[si] {
                let di = (y + CANVAS_PAD) * cw + (x + CANVAS_PAD);
                pfg[di] = true;
                prgb[di] = drgb[si];
            }
        }
    }

    let max_main = max_colors.saturating_sub(4).max(4);
    let quant = quantize_oklab(&pfg, &prgb, max_main, 4, seed);
    let (face_keys, colors_map, ink_byte, body_rgb, ink_rgb, accent_rgb) =
        build_semantic_colors(&quant);

    let mut grid = vec![b'.'; cw * ch];
    let mut virtual_rgb = vec![[0u8; 3]; cw * ch];
    for i in 0..(cw * ch) {
        if pfg[i] {
            let ci = quant.indices[i];
            grid[i] = KEY_POOL[ci];
            virtual_rgb[i] = quant.palette[ci];
        }
    }
    apply_per_edge_smart_outline(&mut grid, &pfg, &virtual_rgb, cw, ch, ink_byte);
    for i in 0..(cw * ch) {
        if !pfg[i] && grid[i] == ink_byte {
            virtual_rgb[i] = ink_rgb;
        }
    }

    CompiledCanvas {
        cw,
        ch,
        grid,
        virtual_rgb,
        face_keys,
        colors_map,
        ink_byte,
        body_rgb,
        accent_rgb,
        palette: quant.palette,
    }
}

// ============================================================================
// 5. Bilateral Eye & Mouth Detection Inside Cranium Disk
// ============================================================================

struct FaceFeatures {
    face_cx: usize,
    eye_y: usize,
    eye_dx: i32,
    mouth_y: usize,
    detected_eyes: bool,
    eye_mask: Vec<bool>,
    local_eyelid_rgb: [u8; 3],
    detected_iris_rgb: Option<[u8; 3]>,
}

fn detect_face_features(
    fg: &[bool],
    rgb: &[[u8; 3]],
    anat: &Anatomy,
    cw: usize,
    ch: usize,
    body_rgb: [u8; 3],
) -> FaceFeatures {
    let labs: Vec<Oklab> = rgb.iter().map(|&c| srgb_to_oklab(c)).collect();
    let body_lab = srgb_to_oklab(body_rgb);
    let cr_r = anat.cranium_r;

    #[derive(Clone, Copy)]
    struct Cand {
        fx: usize,
        ey: usize,
        dx: usize,
        er: usize,
        tilt: i32,
        score: f32,
    }

    let eval_cand = |fx: usize, ey: usize, dx: usize, er: usize, tilt: i32| -> Option<f32> {
        if dx < er + 2 || fx < dx + er + 1 || fx + dx + er + 1 >= cw {
            return None;
        }
        let eyl_i = ey as i32 - tilt;
        let eyr_i = ey as i32 + tilt;
        let er_i = er as i32;
        if eyl_i - er_i < 1
            || eyl_i + er_i >= ch as i32 - 1
            || eyr_i - er_i < 1
            || eyr_i + er_i >= ch as i32 - 1
        {
            return None;
        }
        let lx = fx - dx;
        let rx = fx + dx;
        let ly = eyl_i as usize;
        let ry = eyr_i as usize;

        // Hard foreground containment invariant: EVERY pixel in both eye boxes must have fg && dt >= 2.0!
        let mut min_dt = f32::INFINITY;
        for dy in -er_i..=er_i {
            let yl = (eyl_i + dy) as usize;
            let yr = (eyr_i + dy) as usize;
            for dpx in -er_i..=er_i {
                let xl = (lx as i32 + dpx) as usize;
                let xr = (rx as i32 + dpx) as usize;
                let il = yl * cw + xl;
                let ir = yr * cw + xr;
                let dtl = anat.dt[il];
                let dtr = anat.dt[ir];
                if !fg[il] || dtl < 2.0 || !fg[ir] || dtr < 2.0 {
                    return None;
                }
                min_dt = min_dt.min(dtl).min(dtr);
            }
        }

        // Compute 4-side surround strips (top, bottom, left, right, 2-3px outside er)
        // so real isolated eyes (uniform surround on 3-4 sides) beat color boundaries (split surround)!
        let surround_stats = |cx: usize, cy: usize| -> Option<(Oklab, f32)> {
            let outer = er_i + 2;
            let mut sides = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 4]; // top, bot, left, right
            let mut total = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for dy in -outer..=outer {
                let py = cy as i32 + dy;
                if py < 0 || py >= ch as i32 {
                    continue;
                }
                for dpx in -outer..=outer {
                    if dy.abs() <= er_i && dpx.abs() <= er_i {
                        continue;
                    }
                    let px = cx as i32 + dpx;
                    if px < 0 || px >= cw as i32 {
                        continue;
                    }
                    let i = (py as usize) * cw + (px as usize);
                    if !fg[i] || anat.dt[i] < 1.5 {
                        continue;
                    }
                    let c = labs[i];
                    total.0 += c.l;
                    total.1 += c.a;
                    total.2 += c.b;
                    total.3 += 1.0;
                    // Assign to cardinal strip if aligned with the box face
                    if dy < -er_i && dpx.abs() <= er_i {
                        sides[0].0 += c.l;
                        sides[0].1 += c.a;
                        sides[0].2 += c.b;
                        sides[0].3 += 1.0;
                    } else if dy > er_i && dpx.abs() <= er_i {
                        sides[1].0 += c.l;
                        sides[1].1 += c.a;
                        sides[1].2 += c.b;
                        sides[1].3 += 1.0;
                    } else if dpx < -er_i && dy.abs() <= er_i {
                        sides[2].0 += c.l;
                        sides[2].1 += c.a;
                        sides[2].2 += c.b;
                        sides[2].3 += 1.0;
                    } else if dpx > er_i && dy.abs() <= er_i {
                        sides[3].0 += c.l;
                        sides[3].1 += c.a;
                        sides[3].2 += c.b;
                        sides[3].3 += 1.0;
                    }
                }
            }
            if total.3 < 4.0 {
                return None;
            }
            let mean = Oklab {
                l: total.0 / total.3,
                a: total.1 / total.3,
                b: total.2 / total.3,
            };
            let mut valid_sides = [Oklab::default(); 4];
            let mut vs_cnt = 0usize;
            for s in sides {
                if s.3 >= 1.0 {
                    valid_sides[vs_cnt] = Oklab {
                        l: s.0 / s.3,
                        a: s.1 / s.3,
                        b: s.2 / s.3,
                    };
                    vs_cnt += 1;
                }
            }
            let mut spread = 0.0f32;
            let mut pairs = 0.0f32;
            for a in 0..vs_cnt {
                for b in (a + 1)..vs_cnt {
                    spread += valid_sides[a].dist(valid_sides[b]);
                    pairs += 1.0;
                }
            }
            let ring_spread = if pairs > 0.0 { spread / pairs } else { 0.0 };
            Some((mean, ring_spread))
        };

        let (ring_l, spread_l) = surround_stats(lx, ly)?;
        let (ring_r, spread_r) = surround_stats(rx, ry)?;
        let surround_coherence = 1.0 / (1.0 + 2.5 * spread_l.max(spread_r));

        let mut c_ring_l = 0.0f32;
        let mut c_ring_r = 0.0f32;
        let mut contrast_cnt_l = 0.0f32;
        let mut contrast_cnt_r = 0.0f32;
        let mut sym_mir_dist = 0.0f32;
        let mut sym_dir_dist = 0.0f32;
        let mut core_l_sum = Oklab::default();
        let mut core_r_sum = Oklab::default();
        let mut dark_l = false;
        let mut dark_r = false;
        let mut pure_white_l = false;
        let mut pure_white_r = false;
        let mut min_ll = 1.0f32;
        let mut max_ll = 0.0f32;
        let mut min_lr = 1.0f32;
        let mut max_lr = 0.0f32;
        let mut vivid_iris_l = 0usize;
        let mut vivid_iris_r = 0usize;
        let mut n_px = 0.0f32;

        for dy in -er_i..=er_i {
            let yl = (eyl_i + dy) as usize;
            let yr = (eyr_i + dy) as usize;
            for dpx in -er_i..=er_i {
                let xl = (lx as i32 + dpx) as usize;
                let xr_mir = (rx as i32 - dpx) as usize; // mirror_x(patch_R)
                let xr_dir = (rx as i32 + dpx) as usize; // direct translation (handles directional catchlights!)
                let ll = labs[yl * cw + xl];
                let lr_m = labs[yr * cw + xr_mir];
                let lr_d = labs[yr * cw + xr_dir];

                let dl = ll.dist(ring_l);
                let dr = lr_m.dist(ring_r);
                c_ring_l += dl;
                c_ring_r += dr;
                if dl > 0.14 {
                    contrast_cnt_l += 1.0;
                }
                if dr > 0.14 {
                    contrast_cnt_r += 1.0;
                }
                sym_mir_dist += ll.dist(lr_m);
                sym_dir_dist += ll.dist(lr_d);
                core_l_sum.l += ll.l;
                core_l_sum.a += ll.a;
                core_l_sum.b += ll.b;
                core_r_sum.l += lr_m.l;
                core_r_sum.a += lr_m.a;
                core_r_sum.b += lr_m.b;

                min_ll = min_ll.min(ll.l);
                max_ll = max_ll.max(ll.l);
                min_lr = min_lr.min(lr_m.l);
                max_lr = max_lr.max(lr_m.l);
                if ll.l < 0.30 {
                    dark_l = true;
                }
                if lr_m.l < 0.30 {
                    dark_r = true;
                }
                // Pure white sclera / specular catchlight (excludes warm cream/tan fur!).
                if ll.l > 0.88 && ll.chroma() < 0.04 {
                    pure_white_l = true;
                }
                if lr_m.l > 0.88 && lr_m.chroma() < 0.04 {
                    pure_white_r = true;
                }
                // Vivid non-dark iris distinct from body fur and surround (excludes dark brown #421a0b!).
                if (0.30..=0.84).contains(&ll.l)
                    && ll.chroma() > 0.055
                    && ll.dist(body_lab) > 0.16
                    && dl > 0.14
                {
                    vivid_iris_l += 1;
                }
                if (0.30..=0.84).contains(&lr_m.l)
                    && lr_m.chroma() > 0.055
                    && lr_m.dist(body_lab) > 0.16
                    && dr > 0.14
                {
                    vivid_iris_r += 1;
                }
                n_px += 1.0;
            }
        }

        c_ring_l /= n_px;
        c_ring_r /= n_px;
        if c_ring_l < 0.11
            || c_ring_r < 0.11
            || (contrast_cnt_l / n_px) < 0.30
            || (contrast_cnt_r / n_px) < 0.30
        {
            return None;
        }
        let s_sym = (1.0 - (sym_mir_dist / n_px) / 0.42)
            .max(1.0 - (sym_dir_dist / n_px) / 0.42);
        if s_sym < 0.62 {
            return None;
        }

        let core_l = Oklab {
            l: core_l_sum.l / n_px,
            a: core_l_sum.a / n_px,
            b: core_l_sum.b / n_px,
        };
        let core_r = Oklab {
            l: core_r_sum.l / n_px,
            a: core_r_sum.a / n_px,
            b: core_r_sum.b / n_px,
        };
        // Row-wise nose-bridge check: compare bridge [fx-1..=fx+1] against eye patches row-by-row
        // over the EXACT same vertical span [-er..=+er]. Rejects horizontal bands (hairlines, visors,
        // forehead-to-mask seams) where bridge_row[dy] matches patch_row[dy] at every dy!
        // Also measure how closely the nose bridge matches the eye surround (real eyes share face skin/fur!).
        let mut br_diff_sum = 0.0f32;
        let mut br_rows = 0.0f32;
        let mut br_tot = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for dy in -er_i..=er_i {
            let py = ey as i32 + dy;
            if py < 0 || py >= ch as i32 {
                continue;
            }
            let mut bl = 0.0f32;
            let mut ba = 0.0f32;
            let mut bb = 0.0f32;
            let mut bcnt = 0.0f32;
            for dpx in -1i32..=1 {
                let px = fx as i32 + dpx;
                if px < 0 || px >= cw as i32 {
                    continue;
                }
                let i = (py as usize) * cw + (px as usize);
                if fg[i] && anat.dt[i] >= 1.5 {
                    bl += labs[i].l;
                    ba += labs[i].a;
                    bb += labs[i].b;
                    bcnt += 1.0;
                    br_tot.0 += labs[i].l;
                    br_tot.1 += labs[i].a;
                    br_tot.2 += labs[i].b;
                    br_tot.3 += 1.0;
                }
            }
            if bcnt < 1.0 {
                continue;
            }
            let br_row = Oklab {
                l: bl / bcnt,
                a: ba / bcnt,
                b: bb / bcnt,
            };
            let yl = (eyl_i + dy) as usize;
            let yr = (eyr_i + dy) as usize;
            let mut pl = 0.0f32;
            let mut pa = 0.0f32;
            let mut pb = 0.0f32;
            let mut pcnt = 0.0f32;
            for dpx in -er_i..=er_i {
                let ll = labs[yl * cw + (lx as i32 + dpx) as usize];
                let lr = labs[yr * cw + (rx as i32 + dpx) as usize];
                pl += ll.l + lr.l;
                pa += ll.a + lr.a;
                pb += ll.b + lr.b;
                pcnt += 2.0;
            }
            let eye_row = Oklab {
                l: pl / pcnt,
                a: pa / pcnt,
                b: pb / pcnt,
            };
            br_diff_sum += br_row.dist(eye_row);
            br_rows += 1.0;
        }
        if br_rows < 2.0 || (br_diff_sum / br_rows) <= 0.10 {
            return None;
        }
        let br_mean = Oklab {
            l: br_tot.0 / br_tot.3.max(1.0),
            a: br_tot.1 / br_tot.3.max(1.0),
            b: br_tot.2 / br_tot.3.max(1.0),
        };
        let ring_avg = Oklab {
            l: 0.5 * (ring_l.l + ring_r.l),
            a: 0.5 * (ring_l.a + ring_r.a),
            b: 0.5 * (ring_l.b + ring_r.b),
        };
        let bridge_ring_match = 1.0 / (1.0 + 3.5 * br_mean.dist(ring_avg));

        let has_luma_contrast =
            (ring_l.l - core_l.l).abs() > 0.20 && (ring_r.l - core_r.l).abs() > 0.20;
        let internal_span = (max_ll - min_ll).min(max_lr - min_lr);
        let vivid_ratio = (vivid_iris_l.min(vivid_iris_r) as f32) / n_px.max(1.0);
        let mut b_struct = 1.0f32;
        if dark_l && dark_r {
            b_struct += 0.30;
        }
        if pure_white_l && pure_white_r {
            b_struct += 0.65;
        }
        if vivid_iris_l >= 2 && vivid_iris_r >= 2 {
            // Proportional to actual iris area inside the box so the box centers squarely on the iris!
            b_struct += (vivid_ratio * 3.0).min(1.35);
        }
        if has_luma_contrast {
            b_struct += 0.15;
        }
        if internal_span >= 0.32 {
            b_struct += 0.30;
        }

        // Penalize patches whose average color matches main body/fur (e.g. cream temples on a cream cat).
        let core_avg = Oklab {
            l: 0.5 * (core_l.l + core_r.l),
            a: 0.5 * (core_l.a + core_r.a),
            b: 0.5 * (core_l.b + core_r.b),
        };
        let body_factor = if core_avg.dist(body_lab) < 0.14 {
            0.45
        } else {
            1.0
        };
        // Gentle vertical midline prior + interior EDT depth factor (favors eyes deep inside face over ear bases on skull rim).
        let dy_norm = ((ey as f32 - anat.cranium_cy as f32) / cr_r.max(4.0)).abs();
        let center_prior = (1.0 - 0.24 * dy_norm * dy_norm).max(0.70);
        let depth_factor = 0.65 + 0.90 * (min_dt / cr_r.max(4.0)).min(0.55);

        let c_ring = c_ring_l.min(c_ring_r);
        let size_bonus = 1.0 + 0.10 * (er as f32 / cr_r.max(1.0));
        Some(
            c_ring
                * s_sym
                * b_struct
                * size_bonus
                * body_factor
                * center_prior
                * depth_factor
                * surround_coherence
                * bridge_ring_match,
        )
    };

    let mut best: Option<Cand> = None;

    if cr_r >= 6.0 && anat.cranium_w >= 14 {
        let fx_min = anat.cranium_cx.saturating_sub(6);
        let fx_max = (anat.cranium_cx + 6).min(cw.saturating_sub(1));
        let ey_min = ((anat.cranium_cy as f32 - 0.42 * cr_r).round().max(anat.cranium_top_y as f32 + 2.0))
            .max(1.0) as usize;
        let ey_max = ((anat.cranium_cy as f32 + 0.58 * cr_r)
            .round()
            .min(anat.cranium_bot_y.saturating_sub(3) as f32))
            .max(ey_min as f32) as usize;
        let dx_min = (0.24 * cr_r).round().max(4.0) as usize;
        let dx_max = ((0.72 * cr_r).min((anat.cranium_w as f32 * 0.5) - 3.0))
            .floor()
            .max(dx_min as f32) as usize;
        let er_min = (0.14 * cr_r).round().max(2.0) as usize;
        let er_max = (0.26 * cr_r).floor().max(er_min as f32) as usize;

        // Coarse pass (step 1 on narrow craniums, step 2 on wide craniums)
        let pos_step = if anat.cranium_w <= 48 { 1 } else { 2 };
        let mut fx = fx_min;
        while fx <= fx_max {
            let mut ey = ey_min;
            while ey <= ey_max {
                let mut dx = dx_min;
                while dx <= dx_max {
                    let mut er = er_min;
                    while er <= er_max.min(dx.saturating_sub(2).max(er_min)) {
                        for tilt in [-2i32, 0, 2] {
                            if let Some(sc) = eval_cand(fx, ey, dx, er, tilt) {
                                if best.map_or(true, |b| sc > b.score) {
                                    best = Some(Cand {
                                        fx,
                                        ey,
                                        dx,
                                        er,
                                        tilt,
                                        score: sc,
                                    });
                                }
                            }
                        }
                        er += 1;
                    }
                    dx += 1;
                }
                ey += pos_step;
            }
            fx += pos_step;
        }

        // Fine refinement around best candidate over full tilt [-3..=3] and ±1 offsets.
        if let Some(b0) = best {
            for dfx in -1i32..=1 {
                let fx = (b0.fx as i32 + dfx).clamp(fx_min as i32, fx_max as i32) as usize;
                for dey in -1i32..=1 {
                    let ey = (b0.ey as i32 + dey).clamp(ey_min as i32, ey_max as i32) as usize;
                    for ddx in -1i32..=1 {
                        let dx = (b0.dx as i32 + ddx).clamp(dx_min as i32, dx_max as i32) as usize;
                        for tilt in -3i32..=3 {
                            if let Some(sc) = eval_cand(fx, ey, dx, b0.er, tilt) {
                                if best.map_or(true, |b| sc > b.score) {
                                    best = Some(Cand {
                                        fx,
                                        ey,
                                        dx,
                                        er: b0.er,
                                        tilt,
                                        score: sc,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut eye_mask = vec![false; cw * ch];
    let (face_cx, eye_y, eye_dx, detected_eyes, er_used, local_eyelid_rgb, detected_iris_rgb) =
        if let Some(win) = best.filter(|b| b.score >= 0.14) {
            let lx = win.fx - win.dx;
            let rx = win.fx + win.dx;
            let ly = (win.ey as i32 - win.tilt).clamp(1, ch as i32 - 2) as usize;
            let ry = (win.ey as i32 + win.tilt).clamp(1, ch as i32 - 2) as usize;
            let er_i = win.er as i32;
            let seg_r = er_i + 2;

            // Compute tight surround medoid color right outside win.er (er+1 .. er+2) so we stay inside face masks!
            let surround_medoid = |cx: usize, cy: usize| -> [u8; 3] {
                let mut s = Vec::new();
                let outer = er_i + 2;
                for dy in -outer..=outer {
                    let py = cy as i32 + dy;
                    if py < 0 || py >= ch as i32 {
                        continue;
                    }
                    for dpx in -outer..=outer {
                        if dy.abs() <= er_i && dpx.abs() <= er_i {
                            continue;
                        }
                        let px = cx as i32 + dpx;
                        if px < 0 || px >= cw as i32 {
                            continue;
                        }
                        let i = (py as usize) * cw + (px as usize);
                        if fg[i] && anat.dt[i] >= 1.5 {
                            s.push(rgb[i]);
                        }
                    }
                }
                medoid_rgb(&s)
            };

            let sur_l_rgb = surround_medoid(lx, ly);
            let sur_r_rgb = surround_medoid(rx, ry);
            let sur_l = srgb_to_oklab(sur_l_rgb);
            let sur_r = srgb_to_oklab(sur_r_rgb);

            let mut seg_eye = |cx: usize, cy: usize, sur: Oklab| -> (usize, usize) {
                // Connected flood-fill inside `seg_r` seeded ONLY from the inner eye core
                // so disconnected forehead/cheek corners outside the eye surround moat never leak in!
                let core_r = (er_i - 1).max(1);
                let mut q = VecDeque::new();
                let mut local_mask = vec![false; cw * ch];
                for dy in -core_r..=core_r {
                    let py = cy as i32 + dy;
                    if py < 0 || py >= ch as i32 {
                        continue;
                    }
                    for dpx in -core_r..=core_r {
                        let px = cx as i32 + dpx;
                        if px < 0 || px >= cw as i32 {
                            continue;
                        }
                        let i = (py as usize) * cw + (px as usize);
                        if fg[i] && anat.dt[i] >= 1.5 && labs[i].dist(sur) > 0.095 && !local_mask[i] {
                            local_mask[i] = true;
                            q.push_back((px, py));
                        }
                    }
                }
                while let Some((px, py)) = q.pop_front() {
                    for dy in -1i32..=1 {
                        let ny = py + dy;
                        if ny < 0 || ny >= ch as i32 || (ny - cy as i32).abs() > seg_r {
                            continue;
                        }
                        for dx in -1i32..=1 {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            let nx = px + dx;
                            if nx < 0 || nx >= cw as i32 || (nx - cx as i32).abs() > seg_r {
                                continue;
                            }
                            let ni = (ny as usize) * cw + (nx as usize);
                            if !local_mask[ni]
                                && fg[ni]
                                && anat.dt[ni] >= 1.5
                                && labs[ni].dist(sur) > 0.095
                            {
                                local_mask[ni] = true;
                                q.push_back((nx, ny));
                            }
                        }
                    }
                }
                // Include dark pupils enclosed inside the eye core even when surround is also dark!
                let mut enclosed = Vec::new();
                for dy in -er_i..=er_i {
                    let py = cy as i32 + dy;
                    if py <= 0 || py >= ch as i32 - 1 {
                        continue;
                    }
                    for dpx in -er_i..=er_i {
                        let px = cx as i32 + dpx;
                        if px <= 0 || px >= cw as i32 - 1 {
                            continue;
                        }
                        let i = (py as usize) * cw + (px as usize);
                        if !local_mask[i] && fg[i] && anat.dt[i] >= 1.5 {
                            let mut adj = 0usize;
                            for ny in (py - 1)..=(py + 1) {
                                for nx in (px - 1)..=(px + 1) {
                                    if local_mask[(ny as usize) * cw + (nx as usize)] {
                                        adj += 1;
                                    }
                                }
                            }
                            if adj >= 4 {
                                enclosed.push(i);
                            }
                        }
                    }
                }
                for i in enclosed {
                    local_mask[i] = true;
                }

                let mut sx = 0usize;
                let mut sy = 0usize;
                let mut cnt = 0usize;
                for dy in -seg_r..=seg_r {
                    let py = cy as i32 + dy;
                    if py < 0 || py >= ch as i32 {
                        continue;
                    }
                    for dpx in -seg_r..=seg_r {
                        let px = cx as i32 + dpx;
                        if px < 0 || px >= cw as i32 {
                            continue;
                        }
                        let i = (py as usize) * cw + (px as usize);
                        if local_mask[i] {
                            eye_mask[i] = true;
                            sx += px as usize;
                            sy += py as usize;
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    (sx / cnt, sy / cnt)
                } else {
                    (cx, cy)
                }
            };

            let (cx_l, cy_l) = seg_eye(lx, ly, sur_l);
            let (cx_r, cy_r) = seg_eye(rx, ry, sur_r);

            let fcx = ((cx_l + cx_r) / 2).clamp(
                anat.cranium_left + 2.min(anat.cranium_w / 2),
                anat.cranium_right
                    .saturating_sub(2.min(anat.cranium_w / 2))
                    .max(anat.cranium_left),
            );
            let ey = (cy_l + cy_r) / 2;
            let edx = ((cx_r as i32 - cx_l as i32) / 2)
                .clamp(5, ((anat.cranium_w as i32) / 2 - 3).max(5));

            // Local eyelid color = OKLab medoid/mode of 1..=2px foreground ring immediately around eye_mask
            // (NO L > 0.28 filter! Keeps exact Siamese dark brown mask fur without bleeding into cream cheeks 3px out).
            let mut ring_1_2 = Vec::new();
            let mut ring_3 = Vec::new();
            let mut iris_samples = Vec::new();
            for y in 0..ch {
                for x in 0..cw {
                    let i = y * cw + x;
                    if eye_mask[i] {
                        let lab = labs[i];
                        if (0.28..=0.85).contains(&lab.l) && lab.chroma() >= 0.045 {
                            iris_samples.push(rgb[i]);
                        }
                        continue;
                    }
                    if !fg[i] || anat.dt[i] < 1.5 {
                        continue;
                    }
                    let mut near_min = 99usize;
                    let y0 = y.saturating_sub(3);
                    let y1 = (y + 3).min(ch - 1);
                    let x0 = x.saturating_sub(3);
                    let x1 = (x + 3).min(cw - 1);
                    for ny in y0..=y1 {
                        for nx in x0..=x1 {
                            if eye_mask[ny * cw + nx] {
                                let d = ny.abs_diff(y).max(nx.abs_diff(x));
                                if d < near_min {
                                    near_min = d;
                                }
                            }
                        }
                    }
                    if near_min == 1 || near_min == 2 {
                        ring_1_2.push(rgb[i]);
                    } else if near_min == 3 {
                        ring_3.push(rgb[i]);
                    }
                }
            }

            let eyelid_rgb = if ring_1_2.len() >= 6 {
                medoid_rgb(&ring_1_2)
            } else if !ring_1_2.is_empty() || !ring_3.is_empty() {
                ring_1_2.extend(ring_3);
                medoid_rgb(&ring_1_2)
            } else {
                sur_l_rgb
            };
            let eyelid_lab = srgb_to_oklab(eyelid_rgb);
            // Pick the most chromatic non-surround iris color inside eye_mask!
            let mut iris_counts: Vec<([u8; 3], usize)> = Vec::new();
            for &c in &iris_samples {
                let lab = srgb_to_oklab(c);
                if lab.dist(eyelid_lab) <= 0.12 {
                    continue;
                }
                if let Some(e) = iris_counts.iter_mut().find(|(k, _)| *k == c) {
                    e.1 += 1;
                } else {
                    iris_counts.push((c, 1));
                }
            }
            let total_iris_px: usize = iris_counts.iter().map(|&(_, n)| n).sum();
            let iris_opt = (total_iris_px >= 4).then(|| {
                iris_counts
                    .iter()
                    .max_by(|&&(ca, na), &&(cb, nb)| {
                        let sa = srgb_to_oklab(ca).chroma() * (na as f32).powf(0.35);
                        let sb = srgb_to_oklab(cb).chroma() * (nb as f32).powf(0.35);
                        sa.total_cmp(&sb)
                    })
                    .map(|&(c, _)| c)
                    .unwrap_or(eyelid_rgb)
            });

            (fcx, ey, edx, true, win.er, eyelid_rgb, iris_opt)
        } else {
            // Faceless / blank character fallback inside cranium disk.
            let fcx = anat.cranium_cx;
            let ey_lo = (anat.cranium_top_y + 4).min(anat.cranium_bot_y);
            let ey_hi = anat.cranium_bot_y.saturating_sub(4).max(ey_lo);
            let ey = (anat.cranium_cy as i32 - (cr_r * 0.08).round() as i32)
                .clamp(ey_lo as i32, ey_hi as i32) as usize;
            let mut edx = ((cr_r * 0.45).round() as i32)
                .clamp(5, ((anat.cranium_w as i32) / 2 - 5).max(5));
            while edx > 5 {
                let lx = fcx.saturating_sub(edx as usize);
                let rx = (fcx + edx as usize).min(cw - 1);
                if anat.dt[ey * cw + lx] >= 3.0 && anat.dt[ey * cw + rx] >= 3.0 {
                    break;
                }
                edx -= 1;
            }
            // Medoid foreground RGB around (fcx ± edx, ey) (no L > 0.28 filter!).
            let mut sur_rgb = Vec::new();
            for &ex in &[fcx.saturating_sub(edx as usize), (fcx + edx as usize).min(cw - 1)] {
                for dy in -3i32..=3 {
                    let py = ey as i32 + dy;
                    if py < 0 || py >= ch as i32 {
                        continue;
                    }
                    for dpx in -3i32..=3 {
                        let px = ex as i32 + dpx;
                        if px < 0 || px >= cw as i32 {
                            continue;
                        }
                        let i = (py as usize) * cw + (px as usize);
                        if fg[i] && anat.dt[i] >= 1.5 {
                            sur_rgb.push(rgb[i]);
                        }
                    }
                }
            }
            let eyelid_rgb = if !sur_rgb.is_empty() {
                medoid_rgb(&sur_rgb)
            } else {
                rgb[ey * cw + fcx]
            };
            (fcx, ey, edx, false, 3usize, eyelid_rgb, None)
        };

    // Mouth placement inside lower cranium below eyes.
    let m_y0 = (eye_y + (er_used + 2).max(4)).min(anat.cranium_bot_y);
    let m_y1 = anat.cranium_bot_y.saturating_sub(3).max(m_y0);
    let mut best_mouth: Option<(usize, f32)> = None;

    if m_y0 < m_y1 {
        let mut cheek_samples = Vec::new();
        for &cx in &[
            face_cx.saturating_sub(6),
            (face_cx + 6).min(cw - 1),
        ] {
            for y in m_y0..=m_y1 {
                let i = y * cw + cx;
                if fg[i] && anat.dt[i] >= 1.5 {
                    cheek_samples.push(rgb[i]);
                }
            }
        }
        let cheek_lab = if !cheek_samples.is_empty() {
            srgb_to_oklab(medoid_rgb(&cheek_samples))
        } else {
            srgb_to_oklab(local_eyelid_rgb)
        };

        for y in m_y0..=m_y1 {
            let mut row_c = 0.0f32;
            let mut cnt = 0.0f32;
            for dpx in -3i32..=3 {
                let px = (face_cx as i32 + dpx).clamp(0, cw as i32 - 1) as usize;
                let i = y * cw + px;
                if fg[i] && anat.dt[i] >= 2.0 {
                    row_c += labs[i].dist(cheek_lab);
                    cnt += 1.0;
                }
            }
            if cnt >= 2.0 {
                let avg_c = row_c / cnt;
                if avg_c > 0.10 && best_mouth.map_or(true, |(_, s)| avg_c > s) {
                    best_mouth = Some((y, avg_c));
                }
            }
        }
    }

    let mut mouth_y = if let Some((fy, _)) = best_mouth {
        // Sit right at or 2px below a small animal nose so the nose stays visible above the mouth.
        (fy + 2).min(m_y1)
    } else {
        (eye_y + (cr_r * 0.48).round().max(6.0) as usize).min(m_y1)
    }
    .clamp(eye_y.min(ch - 1), ch.saturating_sub(2).max(1));

    // Guarantee mouth_y lands on a foreground pixel.
    while mouth_y > eye_y && !fg[mouth_y * cw + face_cx] {
        mouth_y -= 1;
    }

    FaceFeatures {
        face_cx,
        eye_y,
        eye_dx,
        mouth_y,
        detected_eyes,
        eye_mask,
        local_eyelid_rgb,
        detected_iris_rgb,
    }
}

fn measure_rightmost_fg_band(fg: &[bool], cw: usize, ch: usize, cy: usize) -> Option<usize> {
    let y0 = cy.saturating_sub(2);
    let y1 = (cy + 2).min(ch.saturating_sub(1));
    let mut sum_r = 0usize;
    let mut cnt = 0usize;
    for y in y0..=y1 {
        if let Some(rx) = (0..cw).rev().find(|&x| fg[y * cw + x]) {
            sum_r += rx;
            cnt += 1;
        }
    }
    (cnt > 0).then(|| sum_r / cnt)
}

// ============================================================================
// 6. Clean Foreground-Masked Socket Inpainting (Zero Transparent Bleeding)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn inpaint_detected_eye_sockets(
    grid: &mut [u8],
    fg: &[bool],
    dt: &[f32],
    eye_mask: &[bool],
    cw: usize,
    ch: usize,
    ink_byte: u8,
    palette: &[[u8; 3]],
    local_eyelid_rgb: [u8; 3],
) {
    let total = cw * ch;
    // Dilate eye_mask by 2 virtual px (1 logical block) and INTERSECT strictly with fg && dt >= 1.5!
    let mut to_fill = vec![false; total];
    for y in 0..ch {
        for x in 0..cw {
            let i = y * cw + x;
            if !fg[i] || dt[i] < 1.5 {
                continue;
            }
            let y0 = y.saturating_sub(2);
            let y1 = (y + 2).min(ch - 1);
            let x0 = x.saturating_sub(2);
            let x1 = (x + 2).min(cw - 1);
            'dil: for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if eye_mask[ny * cw + nx] {
                        to_fill[i] = true;
                        break 'dil;
                    }
                }
            }
        }
    }

    // Nearest palette key to local_eyelid_rgb as deterministic fallback.
    let target_lab = srgb_to_oklab(local_eyelid_rgb);
    let fallback_key = palette
        .iter()
        .enumerate()
        .min_by(|&(_, a), &(_, b)| {
            srgb_to_oklab(*a)
                .dist_sq(target_lab)
                .total_cmp(&srgb_to_oklab(*b).dist_sq(target_lab))
        })
        .map(|(idx, _)| KEY_POOL[idx])
        .unwrap_or(KEY_POOL[0]);

    let mut filled = vec![false; total];
    for i in 0..total {
        filled[i] = fg[i] && !to_fill[i] && dt[i] >= 1.5 && grid[i] != ink_byte;
    }

    // Iterative 8-neighbor boundary diffusion (16 passes).
    let mut next_vals: Vec<(usize, u8)> = Vec::new();
    for _ in 0..16 {
        next_vals.clear();
        for y in 1..(ch - 1) {
            for x in 1..(cw - 1) {
                let i = y * cw + x;
                if !to_fill[i] || filled[i] {
                    continue;
                }
                let mut neigh = [0u8; 8];
                let mut n_cnt = 0usize;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let ni = ((y as i32 + dy) as usize) * cw + ((x as i32 + dx) as usize);
                        if filled[ni] && grid[ni] != b'.' {
                            neigh[n_cnt] = grid[ni];
                            n_cnt += 1;
                        }
                    }
                }
                if n_cnt > 0 {
                    // Majority vote among filled interior neighbors.
                    let mut best_k = neigh[0];
                    let mut best_c = 0usize;
                    for a in 0..n_cnt {
                        let k = neigh[a];
                        let c = neigh[..n_cnt].iter().filter(|&&v| v == k).count();
                        if c > best_c {
                            best_c = c;
                            best_k = k;
                        }
                    }
                    next_vals.push((i, best_k));
                }
            }
        }
        if next_vals.is_empty() {
            break;
        }
        for &(i, k) in &next_vals {
            grid[i] = k;
            filled[i] = true;
        }
    }

    // Fill any deep interior eye pixels remaining with local_eyelid_rgb palette match.
    for i in 0..total {
        if to_fill[i] && !filled[i] {
            grid[i] = fallback_key;
        }
    }
}

// ============================================================================
// 7. Head-Rigid 8 Body Poses & Skull-Crown 2x2 Headphones
// ============================================================================

fn grid_to_rows(grid: &[u8], cw: usize, ch: usize) -> Vec<String> {
    let mut rows = Vec::with_capacity(ch);
    for y in 0..ch {
        let slice = &grid[y * cw..(y + 1) * cw];
        rows.push(String::from_utf8_lossy(slice).into_owned());
    }
    rows
}

fn build_eight_body_poses(
    base: &[u8],
    cw: usize,
    ch: usize,
    anat: &Anatomy,
    mouth_y: usize,
) -> serde_json::Value {
    let foot_y = anat.foot_y;
    let floor_lock_y = foot_y.saturating_sub(1);
    let rigid_bot_y = if anat.cranium_bot_y + 6 < foot_y {
        anat.cranium_bot_y
    } else {
        (mouth_y + 6).min(floor_lock_y)
    };
    let has_tall_ears = anat.top_y + 4 < anat.cranium_top_y;
    let ear_zone_y = anat.cranium_top_y.saturating_sub(2);
    let flex_h = floor_lock_y.saturating_sub(rigid_bot_y);
    let mid_x = anat.cranium_cx as i32;

    let sample = |x: i32, y: i32| -> u8 {
        if x < 0 || y < 0 || x >= cw as i32 || y >= ch as i32 {
            b'.'
        } else {
            base[(y as usize) * cw + (x as usize)]
        }
    };

    let f_base = grid_to_rows(base, cw, ch);

    // Helper: copy rigid head + locked feet verbatim, and deform ONLY flexible torso/tail & optional ear tips!
    let make_pose = |torso_fn: &dyn Fn(usize, usize) -> u8,
                     ear_fn: Option<&dyn Fn(usize, usize) -> u8>|
     -> Vec<String> {
        let mut out = base.to_vec();
        if flex_h >= 2 {
            for y in (rigid_bot_y + 1)..floor_lock_y {
                for x in 0..cw {
                    out[y * cw + x] = torso_fn(x, y);
                }
            }
        }
        if has_tall_ears {
            if let Some(ef) = ear_fn {
                for y in 0..ear_zone_y {
                    for x in 0..cw {
                        out[y * cw + x] = ef(x, y);
                    }
                }
            }
        }
        grid_to_rows(&out, cw, ch)
    };

    // 2. idle2: subtle 2px belly breath on middle of flexible torso (head & feet 100% locked!).
    let mid_t0 = rigid_bot_y + 1 + flex_h / 4;
    let mid_t1 = rigid_bot_y + 1 + (flex_h * 3) / 4;
    let f_idle2 = make_pose(
        &|x, y| {
            if y >= mid_t0 && y <= mid_t1 {
                let rel = x as i32 - mid_x;
                let sx = if rel < -4 {
                    x as i32 + 2
                } else if rel > 4 {
                    x as i32 - 2
                } else {
                    x as i32
                };
                let p = sample(sx, y as i32);
                if p != b'.' { p } else { sample(x as i32, y as i32) }
            } else {
                sample(x as i32, y as i32)
            }
        },
        None,
    );

    // 3. bounce: gentle 2px torso squash + 2px mid-belly widen.
    let f_bounce = make_pose(
        &|x, y| {
            let rel_y = y - rigid_bot_y;
            let sy = if rel_y >= 2 {
                (y as i32 - 2).max(rigid_bot_y as i32 + 1)
            } else {
                y as i32
            };
            let rel = x as i32 - mid_x;
            let sx = if rel < -3 {
                x as i32 + 2
            } else if rel > 3 {
                x as i32 - 2
            } else {
                x as i32
            };
            let p = sample(sx, sy);
            if p != b'.' { p } else { sample(x as i32, y as i32) }
        },
        None,
    );

    // 4. happy: lively 2px torso lift + optional 2px ear-tip perk!
    let f_happy = make_pose(
        &|x, y| {
            let sy = (y as i32 + 2).min(floor_lock_y as i32);
            let p = sample(x as i32, sy);
            if p != b'.' { p } else { sample(x as i32, y as i32) }
        },
        Some(&|x, y| sample(x as i32, (y as i32 + 2).min(ear_zone_y as i32))),
    );

    // 5. sleep: relaxed 2px settle in lower torso toward feet.
    let f_sleep = make_pose(
        &|x, y| {
            let sy = (y as i32 - 2).max(rigid_bot_y as i32 + 1);
            let p = sample(x as i32, sy);
            if p != b'.' { p } else { sample(x as i32, y as i32) }
        },
        None,
    );

    // 6. angry: tense 2px upper-torso puff widen.
    let f_angry = make_pose(
        &|x, y| {
            let rel = x as i32 - mid_x;
            let sx = if rel < -3 {
                x as i32 + 2
            } else if rel > 3 {
                x as i32 - 2
            } else {
                x as i32
            };
            let p = sample(sx, y as i32);
            if p != b'.' { p } else { sample(x as i32, y as i32) }
        },
        None,
    );

    // 7 & 8. poseWaveA / poseWaveB: smooth 2px torso/tail sway + subtle 2px ear-tip twitch!
    let f_wave_a = make_pose(
        &|x, y| {
            let t = (y - rigid_bot_y) as f32 / flex_h.max(1) as f32;
            let dx = if t > 0.25 && t < 0.90 { 2 } else { 0 };
            sample(x as i32 + dx, y as i32)
        },
        Some(&|x, y| sample(x as i32 + 2, y as i32)),
    );
    let f_wave_b = make_pose(
        &|x, y| {
            let t = (y - rigid_bot_y) as f32 / flex_h.max(1) as f32;
            let dx = if t > 0.25 && t < 0.90 { -2 } else { 0 };
            sample(x as i32 + dx, y as i32)
        },
        Some(&|x, y| sample(x as i32 - 2, y as i32)),
    );

    json!({
        "base": f_base,
        "idle2": f_idle2,
        "bounce": f_bounce,
        "happy": f_happy,
        "sleep": f_sleep,
        "angry": f_angry,
        "poseWaveA": f_wave_a,
        "poseWaveB": f_wave_b
    })
}

fn upscale_2x2_rows(logical: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(logical.len() * 2);
    for &row in logical {
        let mut doubled = String::with_capacity(row.len() * 2);
        for ch in row.chars() {
            doubled.push(ch);
            doubled.push(ch);
        }
        out.push(doubled.clone());
        out.push(doubled);
    }
    out
}

fn build_headphones_sprite(
    anat: &Anatomy,
    anchor_x: i32,
    anchor_y: i32,
    eye_y_abs: i32,
) -> serde_json::Value {
    // Draw on a crisp 2x2 logical grid hugging [cranium_left - 2 .. cranium_right + 2]
    // and arching cleanly over cranium_top_y - 3 (the skull crown between tall ears!).
    let cup_l_rel = (anat.cranium_left as i32 - 2 - anchor_x).clamp(-56, -8);
    let cup_r_rel = (anat.cranium_right as i32 + 2 - anchor_x).clamp(8, 56);
    let crown_rel = (anat.cranium_top_y as i32 - 3 - anchor_y).clamp(-64, -6);
    let eye_rel = (eye_y_abs - anchor_y).clamp(crown_rel + 8, 40);

    // Logical coordinates (each logical pixel = 2x2 virtual pixels).
    let lx0 = (cup_l_rel / 2) - 3;
    let lx1 = (cup_r_rel / 2) + 3;
    let ly0 = (crown_rel / 2) - 2;
    let ly1 = (eye_rel / 2) + 5;

    let lw = (lx1 - lx0 + 1).max(12) as usize;
    let lh = (ly1 - ly0 + 1).max(10) as usize;
    let ax_l = -lx0;
    let ay_l = -ly0;

    let mut g = vec![b'.'; lw * lh];
    let mut put = |rx: i32, ry: i32, ch: u8| {
        let px = ax_l + rx;
        let py = ay_l + ry;
        if px >= 0 && py >= 0 && (px as usize) < lw && (py as usize) < lh {
            g[(py as usize) * lw + (px as usize)] = ch;
        }
    };

    let l_cup_x = cup_l_rel / 2;
    let r_cup_x = cup_r_rel / 2;
    let arch_y0 = crown_rel / 2;
    let cup_y = eye_rel / 2;
    let mid_x = (l_cup_x + r_cup_x) as f32 * 0.5;
    let half_s = ((r_cup_x - l_cup_x) as f32 * 0.5).max(3.0);

    for rx in l_cup_x..=r_cup_x {
        let t = (rx as f32 - mid_x) / half_s;
        let ay = (arch_y0 as f32 + t * t * ((cup_y - 2 - arch_y0).max(2) as f32)).round() as i32;
        put(rx, ay - 1, b'k');
        put(rx, ay, b'h');
        put(rx, ay + 1, b'b');
        put(rx, ay + 2, b'k');
    }

    for &(sx, side) in &[(l_cup_x, -1i32), (r_cup_x, 1i32)] {
        for dy in -3..=3 {
            let ry = cup_y + dy;
            let edge = dy.abs() == 3;
            for dx in -1..=2 {
                let rx = sx + side * dx;
                let ch = if edge || dx == -1 || dx == 2 {
                    b'k'
                } else if dx == 0 && dy.abs() <= 1 {
                    b'h'
                } else {
                    b'b'
                };
                put(rx, ry, ch);
            }
        }
    }

    // Expand 2x2 onto virtual sprite.
    let vw = lw * 2;
    let vh = lh * 2;
    let mut vg = vec![b'.'; vw * vh];
    for ly in 0..lh {
        for lx in 0..lw {
            let ch = g[ly * lw + lx];
            if ch != b'.' {
                for oy in 0..2 {
                    for ox in 0..2 {
                        vg[(ly * 2 + oy) * vw + (lx * 2 + ox)] = ch;
                    }
                }
            }
        }
    }

    json!({
        "keys": { "k": "ink", "b": "body", "h": "hi", "s": "shade" },
        "anchor": [(ax_l * 2).clamp(0, vw as i32 - 1), (ay_l * 2).clamp(0, vh as i32 - 1)],
        "frames": {
            "on": grid_to_rows(&vg, vw, vh)
        }
    })
}

// ============================================================================
// Proportional 2x2 Eye & Mouth Rigs (XS / S / M / L) with Silhouette-Clipped Lids
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EyeTier {
    XS, // 10x12 (5x6 blocks)
    S,  // 12x14 (6x7 blocks)
    M,  // 16x18 (8x9 blocks)
    L,  // 20x24 (10x12 blocks)
}

impl EyeTier {
    fn eye_w(self) -> i32 {
        match self {
            Self::XS => 10,
            Self::S => 12,
            Self::M => 16,
            Self::L => 20,
        }
    }

    fn dims(self) -> (usize, usize) {
        match self {
            Self::XS => (10, 12),
            Self::S => (12, 14),
            Self::M => (16, 18),
            Self::L => (20, 24),
        }
    }
}

fn choose_eye_tier(cranium_w: usize, eye_dx: i32) -> EyeTier {
    if cranium_w < 38 || eye_dx < 8 {
        EyeTier::XS
    } else if cranium_w < 48 || eye_dx < 11 {
        EyeTier::S
    } else if cranium_w < 68 || eye_dx < 14 {
        EyeTier::M
    } else {
        EyeTier::L
    }
}

fn empty_rows(w: usize, h: usize) -> Vec<String> {
    vec![".".repeat(w); h]
}

fn stamp_2x2_centered(vw: usize, vh: usize, logical_pat: &[&str]) -> Vec<String> {
    let doubled = upscale_2x2_rows(logical_pat);
    let mut g = vec![b'.'; vw * vh];
    let ph = doubled.len();
    let pw = doubled.first().map(|r| r.len()).unwrap_or(0);
    let ox = vw.saturating_sub(pw) / 2;
    let oy = vh.saturating_sub(ph) / 2;
    for (r, row) in doubled.iter().enumerate() {
        for (c, b) in row.bytes().enumerate() {
            if b != b'.' && oy + r < vh && ox + c < vw {
                g[(oy + r) * vw + (ox + c)] = b;
            }
        }
    }
    grid_to_rows(&g, vw, vh)
}

fn stamp_raw_centered(vw: usize, vh: usize, pat: &[&str]) -> Vec<String> {
    let mut g = vec![b'.'; vw * vh];
    let ph = pat.len();
    let pw = pat.first().map(|r| r.len()).unwrap_or(0);
    let ox = vw.saturating_sub(pw) / 2;
    let oy = vh.saturating_sub(ph) / 2;
    for (r, row) in pat.iter().enumerate() {
        for (c, b) in row.bytes().enumerate() {
            if b != b'.' && oy + r < vh && ox + c < vw {
                g[(oy + r) * vw + (ox + c)] = b;
            }
        }
    }
    grid_to_rows(&g, vw, vh)
}

fn mirror_rows_horizontal(rows: &[String]) -> Vec<String> {
    rows.iter().map(|r| r.chars().rev().collect()).collect()
}

/// Builds a rounded 2x2 eye sclera silhouette on `(vw, vh)` with 2px ink border (`k`) and white interior (`w`).
fn build_sclera_rows(tier: EyeTier, wide: bool) -> Vec<String> {
    match (tier, wide) {
        (EyeTier::XS, false) => upscale_2x2_rows(&[
            ".kkk.",
            "kwwwk",
            "kwwwk",
            "kwwwk",
            "kwwwk",
            ".kkk.",
        ]),
        (EyeTier::XS, true) => upscale_2x2_rows(&[
            "kkkkk",
            "kwwwk",
            "kwwwk",
            "kwwwk",
            "kwwwk",
            "kkkkk",
        ]),
        (EyeTier::S, false) => upscale_2x2_rows(&[
            ".kkkk.",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            ".kkkk.",
        ]),
        (EyeTier::S, true) => upscale_2x2_rows(&[
            "kkkkkk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kwwwwk",
            "kkkkkk",
        ]),
        (EyeTier::M, false) => upscale_2x2_rows(&[
            "..kkkk..",
            ".kwwwwk.",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            ".kwwwwk.",
            "..kkkk..",
        ]),
        (EyeTier::M, true) => upscale_2x2_rows(&[
            ".kkkkkk.",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            "kwwwwwwk",
            ".kkkkkk.",
        ]),
        (EyeTier::L, false) => upscale_2x2_rows(&[
            "..kkkkkk..",
            ".kwwwwwwk.",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            ".kwwwwwwk.",
            "..kkkkkk..",
        ]),
        (EyeTier::L, true) => upscale_2x2_rows(&[
            ".kkkkkkkk.",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            "kwwwwwwwwk",
            ".kkkkkkkk.",
        ]),
    }
}

/// Silhouette-clipped eyelid builder: NEVER paints outside `sclera` non-transparent pixels!
fn make_clipped_lid(
    sclera: &[String],
    w: usize,
    h: usize,
    top_fn: &dyn Fn(usize) -> i32,
    bot_fn: &dyn Fn(usize) -> i32,
) -> Vec<String> {
    let mut g = vec![b'.'; w * h];
    for y in 0..h {
        let srow = sclera[y].as_bytes();
        let yi = y as i32;
        for x in 0..w {
            if srow[x] == b'.' {
                continue;
            }
            let t = top_fn(x);
            let b = bot_fn(x);
            if t >= 0 && yi <= t {
                g[y * w + x] = if yi >= t - 1 { b'k' } else { b'f' };
            } else if b < h as i32 && yi >= b {
                g[y * w + x] = if yi <= b + 1 { b'k' } else { b'f' };
            }
        }
    }
    grid_to_rows(&g, w, h)
}

fn build_emotion_eye_overlays(tier: EyeTier) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let (w, h) = tier.dims();
    let shut = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &["k...k", ".kkk."],
            EyeTier::S => &["k....k", ".kkkk."],
            _ => &["k.....k", ".kfffk.", "..kkk.."],
        },
    );
    let sleepy = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &["k...k", ".kfk.", "..k.."],
            EyeTier::S => &["k....k", ".kffk.", "..kk.."],
            _ => &["k.....k", ".kfffk.", "..kkk.."],
        },
    );
    let happy = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &[".kkk.", "k...k"],
            EyeTier::S => &[".kkkk.", "k....k"],
            _ => &["..kkk..", ".khhhk.", "k.....k"],
        },
    );
    let heart = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &[".k.k.", "kpppk", "kpppk", ".kpk.", "..k.."],
            EyeTier::S => &[".k..k.", "kppppk", "kppppk", ".kppk.", "..kk.."],
            _ => &[".kk.kk.", "kpwpppk", "kpppppk", ".kpppk.", "..kpk..", "...k..."],
        },
    );
    let star = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &["..k..", "kgggk", ".kgk.", "k...k"],
            EyeTier::S => &["..kk..", "kggggk", ".kggk.", "k....k"],
            _ => &["...k...", "..kgk..", "kggwggk", ".kgggk.", ".kg.gk.", "k.....k"],
        },
    );
    let spiral = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &[".kkk.", "kwkwk", "kwkkw", "kwwwk", ".kkk."],
            EyeTier::S => &[".kkkk.", "kwwwwk", "kwkkwk", "kwkwwk", ".kkkk."],
            _ => &[".kkkkk.", "kwwwwwk", "kwkkkwk", "kwkwkwk", "kwkwwwk", ".kkkkk."],
        },
    );
    let glitch = stamp_2x2_centered(
        w,
        h,
        match tier {
            EyeTier::XS => &["kccck", "kpppk", "kwwwk"],
            EyeTier::S => &["kcccck", ".kpppk", "kwwwwk"],
            _ => &["kccccck", ".kppppk", "kwwwwwk", ".kccppk"],
        },
    );
    (shut, sleepy, happy, heart, star, spiral, glitch)
}

fn build_preserve_original_face_rig(
    tier: EyeTier,
    cranium_w: usize,
) -> (
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
) {
    let (w, h) = tier.dims();
    let ax = (w / 2) as i32;
    let ay = (h / 2) as i32;
    let blank = empty_rows(w, h);
    let sclera_mask = build_sclera_rows(tier, false);

    // Eyelids in PreserveOriginal use `faceTone` (`f`) + 2px `ink` (`k`) lash curve,
    // clipped strictly to the rounded eye silhouette so blinking closes naturally over real eyes!
    let lid_30 = make_clipped_lid(&sclera_mask, w, h, &|_| (h as i32 * 35) / 100, &|_| 99);
    let lid_half = make_clipped_lid(&sclera_mask, w, h, &|_| (h as i32 * 52) / 100, &|_| 99);
    let lid_shut = make_clipped_lid(&sclera_mask, w, h, &|_| h as i32 - 3, &|_| 99);
    let lid_angry = make_clipped_lid(
        &sclera_mask,
        w,
        h,
        &|x| ((h as i32 * 22) / 100) + (x as i32 * ((h as i32 * 38) / 100)) / (w as i32 - 1).max(1),
        &|_| 99,
    );
    let (_shut, _sleepy, happy, heart, star, spiral, glitch) = build_emotion_eye_overlays(tier);

    // Build happy/closed with faceTone cover underneath so the painted eye doesn't peek through!
    let cover_with_overlay = |overlay: &[String]| -> Vec<String> {
        let mut out = vec![b'.'; w * h];
        for y in 0..h {
            let srow = sclera_mask[y].as_bytes();
            let orow = overlay[y].as_bytes();
            for x in 0..w {
                if orow[x] != b'.' {
                    out[y * w + x] = orow[x];
                } else if srow[x] != b'.' {
                    out[y * w + x] = b'f';
                }
            }
        }
        grid_to_rows(&out, w, h)
    };

    let happy_cov = cover_with_overlay(&happy);
    let eye_l = json!({
        "keys": {
            "k": "ink",
            "f": "faceTone",
            "b": "body",
            "h": "hi",
            "w": "eyeBg",
            "p": "pink",
            "g": "gold",
            "c": "cyan"
        },
        "anchor": [ax, ay],
        "frames": {
            "open": blank,
            "wide": blank,
            "focus": blank,
            "think": blank,
            "bored": blank,
            "suspicious": blank,
            "sad": blank,
            "half": lid_half,
            "lid30": lid_30,
            "shut": lid_shut,
            "sleepy": lid_shut,
            "happy": happy_cov,
            "heart": heart,
            "star": star,
            "spiral": spiral,
            "glitch": glitch,
            "angry": lid_angry
        }
    });

    let mut front_frames = serde_json::Map::new();
    for name in [
        "open",
        "wide",
        "half",
        "angry",
        "sad",
        "shut",
        "happy",
        "bored",
        "think",
        "focus",
        "suspicious",
        "lid30",
        "sleepy",
        "spiral",
        "heart",
        "star",
        "glitch",
    ] {
        front_frames.insert(name.to_string(), json!(blank));
    }
    let front_l = json!({
        "keys": { "k": "ink" },
        "anchor": [ax, ay],
        "frames": front_frames
    });
    let front_r = json!({ "mirror": "frontL" });

    let pupil_blank = empty_rows(4, 4);
    let pupil = json!({
        "keys": { "k": "ink" },
        "anchor": [2, 2],
        "frames": {
            "S": pupil_blank,
            "M": pupil_blank,
            "L": pupil_blank
        }
    });

    let bx0 = 3.min(w as i32 - 2);
    let bx1 = (w as i32 - 4).max(bx0);
    let by0 = 3.min(h as i32 - 2);
    let by1 = (h as i32 - 4).max(by0);
    let auto_box = json!({ "pupil": "auto", "box": [bx0, by0, bx1, by1] });

    let eyes_cfg = json!({
        "sprites": {
            "eyeL": "eyeL",
            "eyeR": "eyeR",
            "pupilL": "pupil",
            "pupilR": "pupil",
            "frontL": "frontL",
            "frontR": "frontR"
        },
        "converge": 1.0,
        "pupils": ["S", "M", "L"],
        "pupilDefault": "M",
        "frames": {
            "open": auto_box,
            "wide": auto_box,
            "half": auto_box,
            "angry": auto_box,
            "sad": auto_box,
            "bored": auto_box,
            "think": auto_box,
            "focus": auto_box,
            "suspicious": auto_box,
            "lid30": auto_box,
            "shut": { "pupil": null },
            "happy": { "pupil": null },
            "sleepy": { "pupil": null },
            "spiral": { "pupil": null },
            "heart": { "pupil": null },
            "star": { "pupil": null },
            "glitch": { "pupil": null }
        }
    });

    let mouth = build_mouth_sprite(cranium_w, true);
    (eye_l, front_l, front_r, pupil, eyes_cfg, mouth)
}

fn build_pixel_pal_face_rig(
    tier: EyeTier,
    cranium_w: usize,
) -> (
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
) {
    let (w, h) = tier.dims();
    let ax = (w / 2) as i32;
    let ay = (h / 2) as i32;

    let sclera_open = build_sclera_rows(tier, false);
    let sclera_wide = build_sclera_rows(tier, true);
    let (shut, sleepy, happy, heart, star, spiral, glitch) = build_emotion_eye_overlays(tier);

    let eye_l = json!({
        "keys": {
            "k": "ink",
            "f": "faceTone",
            "b": "body",
            "h": "hi",
            "s": "shade",
            "w": "eyeBg",
            "p": "pink",
            "g": "gold",
            "c": "cyan"
        },
        "anchor": [ax, ay],
        "frames": {
            "open": sclera_open,
            "half": sclera_open,
            "angry": sclera_open,
            "sad": sclera_open,
            "bored": sclera_open,
            "think": sclera_open,
            "focus": sclera_open,
            "suspicious": sclera_open,
            "lid30": sclera_open,
            "wide": sclera_wide,
            "shut": shut,
            "sleepy": sleepy,
            "happy": happy,
            "heart": heart,
            "star": star,
            "spiral": spiral,
            "glitch": glitch
        }
    });

    // Silhouette-clipped eyelids (zero unclipped rectangular corners!).
    let blank = empty_rows(w, h);
    let hi = h as i32;
    let wi = (w as i32 - 1).max(1);
    let lid_30 = make_clipped_lid(&sclera_open, w, h, &|_| (hi * 30) / 100, &|_| 99);
    let lid_half = make_clipped_lid(&sclera_open, w, h, &|_| (hi * 44) / 100, &|_| 99);
    let lid_bored = make_clipped_lid(&sclera_open, w, h, &|_| (hi * 48) / 100, &|_| 99);
    let lid_angry = make_clipped_lid(
        &sclera_open,
        w,
        h,
        &|x| ((hi * 18) / 100) + (x as i32 * ((hi * 32) / 100)) / wi,
        &|_| 99,
    );
    let lid_sad = make_clipped_lid(
        &sclera_open,
        w,
        h,
        &|x| ((hi * 50) / 100) - (x as i32 * ((hi * 32) / 100)) / wi,
        &|_| 99,
    );
    let lid_focus = make_clipped_lid(
        &sclera_open,
        w,
        h,
        &|x| ((hi * 24) / 100) + (x as i32 * ((hi * 12) / 100)) / wi,
        &|_| (hi * 76) / 100,
    );
    let lid_susp = make_clipped_lid(&sclera_open, w, h, &|_| (hi * 35) / 100, &|_| (hi * 70) / 100);
    let lid_think = lid_half.clone();

    let front_l = json!({
        "keys": { "k": "ink", "f": "faceTone" },
        "anchor": [ax, ay],
        "frames": {
            "open": blank,
            "wide": blank,
            "shut": blank,
            "happy": blank,
            "star": blank,
            "heart": blank,
            "sleepy": blank,
            "spiral": blank,
            "glitch": blank,
            "half": lid_half,
            "lid30": lid_30,
            "bored": lid_bored,
            "angry": lid_angry,
            "sad": lid_sad,
            "focus": lid_focus,
            "suspicious": lid_susp,
            "think": lid_think
        }
    });

    // Explicit frontR so "think" has one raised brow!
    let front_r = json!({
        "keys": { "k": "ink", "f": "faceTone" },
        "anchor": [w as i32 - 1 - ax, ay],
        "frames": {
            "open": blank,
            "wide": blank,
            "shut": blank,
            "happy": blank,
            "star": blank,
            "heart": blank,
            "sleepy": blank,
            "spiral": blank,
            "glitch": blank,
            "half": mirror_rows_horizontal(&lid_half),
            "lid30": mirror_rows_horizontal(&lid_30),
            "bored": mirror_rows_horizontal(&lid_bored),
            "angry": mirror_rows_horizontal(&lid_angry),
            "sad": mirror_rows_horizontal(&lid_sad),
            "focus": mirror_rows_horizontal(&lid_focus),
            "suspicious": mirror_rows_horizontal(&lid_susp),
            "think": blank
        }
    });

    // Proportional iris-colored pupils with crisp white specular catchlight!
    let (pupil, p_half) = match tier {
        EyeTier::XS => {
            let p_s = stamp_raw_centered(4, 4, &[".ii.", ".ik."]);
            let p_m = stamp_raw_centered(4, 4, &["wiik", "ikkk", "ikkk", "iiik"]);
            let p_l = stamp_raw_centered(4, 4, &["wikk", "ikkk", "ikkk", "ikik"]);
            (
                json!({
                    "keys": { "k": "ink", "i": "iris", "w": "white" },
                    "anchor": [2, 2],
                    "frames": { "S": p_s, "M": p_m, "L": p_l }
                }),
                2i32,
            )
        }
        EyeTier::S => {
            let p_s = stamp_raw_centered(6, 6, &[".wiik.", ".ikkk.", ".ikkk.", ".iiik."]);
            let p_m = stamp_raw_centered(
                6,
                6,
                &[
                    ".iiii.",
                    "iwwkki",
                    "iwwkki",
                    "ikkkki",
                    "iikkii",
                    ".iiii.",
                ],
            );
            let p_l = stamp_raw_centered(
                6,
                6,
                &[
                    ".iiii.",
                    "iwwkki",
                    "iwkkki",
                    "ikkkki",
                    "ikkkki",
                    ".iiii.",
                ],
            );
            (
                json!({
                    "keys": { "k": "ink", "i": "iris", "w": "white" },
                    "anchor": [3, 3],
                    "frames": { "S": p_s, "M": p_m, "L": p_l }
                }),
                3i32,
            )
        }
        EyeTier::M => {
            let p_s = stamp_raw_centered(
                8,
                8,
                &[
                    ".iiii.",
                    "iwwkki",
                    "iwwkki",
                    "ikkkki",
                    "iikkii",
                    ".iiii.",
                ],
            );
            let p_m = stamp_raw_centered(
                8,
                8,
                &[
                    "..iiii..",
                    ".iwwkki.",
                    "iiwwkkii",
                    "iikkkkii",
                    "iikkkkii",
                    "iiikkiii",
                    ".iiiiii.",
                    "..iiii..",
                ],
            );
            let p_l = stamp_raw_centered(
                8,
                8,
                &[
                    ".iiiiii.",
                    "iiwwkkii",
                    "iiwwkkii",
                    "ikkkkkki",
                    "ikkkkkki",
                    "iikkkkii",
                    "iiikkiii",
                    ".iiiiii.",
                ],
            );
            (
                json!({
                    "keys": { "k": "ink", "i": "iris", "w": "white" },
                    "anchor": [4, 4],
                    "frames": { "S": p_s, "M": p_m, "L": p_l }
                }),
                4i32,
            )
        }
        EyeTier::L => {
            let p_s = stamp_raw_centered(
                10,
                10,
                &[
                    ".iiii.",
                    "iwwkki",
                    "iwwkki",
                    "ikkkki",
                    "iikkii",
                    ".iiii.",
                ],
            );
            let p_m = stamp_raw_centered(
                10,
                10,
                &[
                    "..iiii..",
                    ".iwwkki.",
                    "iiwwkkii",
                    "iikkkkii",
                    "iikkkkii",
                    "iiikkiii",
                    ".iiiiii.",
                    "..iiii..",
                ],
            );
            let p_l = stamp_raw_centered(
                10,
                10,
                &[
                    "..iiiiii..",
                    ".iiwwkkii.",
                    "iiiwwkkiii",
                    "iikkkkkkii",
                    "iikkkkkkii",
                    "iikkkkkkii",
                    "iiikkkkiii",
                    "iiiikkiiii",
                    ".iiiiiiii.",
                    "..iiiiii..",
                ],
            );
            (
                json!({
                    "keys": { "k": "ink", "i": "iris", "w": "white" },
                    "anchor": [5, 5],
                    "frames": { "S": p_s, "M": p_m, "L": p_l }
                }),
                5i32,
            )
        }
    };

    // Compute exact pupil movement box strictly inside white sclera (border = 2px) so L pupil never clips!
    let bx0 = (2 + p_half).min(w as i32 - 3 - p_half).max(2);
    let bx1 = (w as i32 - 2 - p_half).max(bx0);
    let by0 = (2 + p_half).min(h as i32 - 3 - p_half).max(2);
    let by1 = (h as i32 - 2 - p_half).max(by0);
    let mid_y = (by0 + by1) / 2;
    let low_y0 = (by0 + (by1 - by0) / 2).clamp(by0, by1);

    let box_open = json!({ "pupil": "auto", "box": [bx0, by0, bx1, by1] });
    let box_wide = json!({ "pupil": "auto", "box": [(bx0 - 1).max(2), (by0 - 1).max(2), (bx1 + 1).min(w as i32 - 2), (by1 + 1).min(h as i32 - 2)] });
    let box_low = json!({ "pupil": "auto", "box": [bx0, low_y0, bx1, by1] });
    let box_mid = json!({ "pupil": "auto", "box": [bx0, mid_y, bx1, by1] });

    let eyes_cfg = json!({
        "sprites": {
            "eyeL": "eyeL",
            "eyeR": "eyeR",
            "pupilL": "pupil",
            "pupilR": "pupil",
            "frontL": "frontL",
            "frontR": "frontR"
        },
        "converge": 1.0,
        "pupils": ["S", "M", "L"],
        "pupilDefault": "M",
        "frames": {
            "open": box_open,
            "wide": box_wide,
            "half": box_low,
            "angry": box_low,
            "sad": box_low,
            "bored": box_low,
            "think": box_low,
            "focus": box_mid,
            "suspicious": box_mid,
            "lid30": box_mid,
            "shut": { "pupil": null },
            "happy": { "pupil": null },
            "sleepy": { "pupil": null },
            "spiral": { "pupil": null },
            "heart": { "pupil": null },
            "star": { "pupil": null },
            "glitch": { "pupil": null }
        }
    });

    let mouth = build_mouth_sprite(cranium_w, false);
    (eye_l, front_l, front_r, pupil, eyes_cfg, mouth)
}

fn build_mouth_sprite(cranium_w: usize, preserve_idle: bool) -> serde_json::Value {
    let (w, h) = if cranium_w < 48 {
        (12usize, 8usize)
    } else if cranium_w < 68 {
        (18usize, 10usize)
    } else {
        (24usize, 12usize)
    };
    let ax = (w / 2) as i32;
    let blank = empty_rows(w, h);

    let neutral = if preserve_idle {
        blank.clone()
    } else {
        stamp_2x2_centered(w, h, &[".kkkk."])
    };
    let flat = if preserve_idle {
        blank.clone()
    } else {
        stamp_2x2_centered(w, h, &["kkkkkk"])
    };
    let hmm = if preserve_idle {
        blank.clone()
    } else {
        stamp_2x2_centered(w, h, &["...kkk", ".kkk.."])
    };
    let small = if preserve_idle {
        blank.clone()
    } else {
        stamp_2x2_centered(w, h, &[".kkk.", ".kmk."])
    };
    let asleep = if preserve_idle {
        blank.clone()
    } else {
        stamp_2x2_centered(w, h, &[".kk.", ".km."])
    };

    let happy = stamp_2x2_centered(w, h, &["k....k", ".kkkk."]);
    let grin = stamp_2x2_centered(w, h, &["kkkkkk", "kwwwwk", ".kppk.", "..kk.."]);
    let o_mouth = stamp_2x2_centered(w, h, &[".kkk.", "kmmmk", "kmpkk", ".kkk."]);
    let frown = stamp_2x2_centered(w, h, &[".kkkk.", "k....k"]);
    let sad = stamp_2x2_centered(w, h, &[".kkkk.", "k.kk.k"]);
    let whistle = stamp_2x2_centered(w, h, &["..kk.", "..km.", "..kk."]);
    let dizzy = stamp_2x2_centered(w, h, &["k.kk.k", ".k..k.", "..kp.."]);
    let yawn = stamp_2x2_centered(w, h, &[".kkkk.", "kmmmmk", "kmppmk", ".kkkk."]);
    let talk_a = stamp_2x2_centered(w, h, &[".kkkk.", "kmppmk", ".kkkk."]);
    let talk_b = stamp_2x2_centered(w, h, &[".kkkk.", "kwwwwk", "kmppmk", ".kkkk."]);

    json!({
        "keys": {
            "k": "ink",
            "m": "mouthIn",
            "w": "eyeBg",
            "p": "pink"
        },
        "anchor": [ax, 0],
        "frames": {
            "neutral": neutral,
            "happy": happy,
            "grin": grin,
            "o": o_mouth,
            "frown": frown,
            "sad": sad,
            "flat": flat,
            "hmm": hmm,
            "whistle": whistle,
            "dizzy": dizzy,
            "yawn": yawn,
            "asleep": asleep,
            "talkA": talk_a,
            "talkB": talk_b,
            "small": small
        }
    })
}

fn build_motion_profile() -> serde_json::Value {
    const REACTIONS: &[(&str, &[&str])] = &[
        ("typing", &["step", "nod"]),
        ("music", &["dance", "bounce", "happySway"]),
        ("petting", &["hug", "heart", "happySway"]),
        ("drag", &["stretch", "wobble"]),
        ("throw", &["stretch", "trail"]),
        ("landing", &["squash", "spring"]),
        ("cpu", &["sweat", "shake"]),
        ("video", &["listen", "sway"]),
        ("call", &["listen", "nod"]),
        ("inactive", &["yawn", "sink"]),
        ("return", &["spring", "wave", "happySway"]),
        ("achievement", &["dance", "spark", "happySway"]),
        ("reminder", &["bounce", "wave"]),
        ("gaming", &["step", "pulse"]),
        ("reading", &["lean", "nod"]),
        ("coding", &["lean", "nod"]),
        ("switch", &["peek", "step"]),
        ("notification", &["spring", "peek"]),
        ("files", &["reach", "nod"]),
        ("clean", &["step", "spark"]),
        ("edge", &["peek", "lean"]),
        ("joy", &["dance", "bounce", "happySway"]),
        ("surprise", &["spring", "stretch", "shake"]),
        ("sleep", &["yawn", "sink"]),
        ("wake", &["stretch", "spring"]),
        ("walk", &["step", "bounce"]),
        ("coffee", &["sway", "nod"]),
        ("butterfly", &["bounce", "reach"]),
        ("juggle", &["bounce", "happySway"]),
        ("hello", &["wave", "happySway"]),
        ("nap", &["yawn", "curl"]),
        ("fish", &["lean", "sway"]),
        ("draw", &["lean", "nod"]),
        ("plane", &["reach", "wave"]),
        ("celebrate", &["dance", "spark", "happySway"]),
        ("rare", &["spin", "happySway"]),
    ];
    let mut reactions = serde_json::Map::with_capacity(REACTIONS.len());
    for &(ev, moves) in REACTIONS {
        reactions.insert(ev.to_string(), json!(moves));
    }
    json!({
        "style": "bouncy",
        "personality": "playful",
        "energy": 0.65,
        "elasticity": 0.72,
        "gravity": 0.58,
        "breathing": 0.55,
        "parts": [],
        "idleGestures": ["bounce", "sway", "peek", "stretch", "nod", "wave", "happySway"],
        "sequences": {
            "happySway": {
                "frames": ["poseWaveA", "base", "poseWaveB", "base"],
                "frameMs": 180,
                "repeats": 2,
                "transitionMs": 140
            }
        },
        "reactions": reactions
    })
}

// ============================================================================
// Unit & Regression Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_engine::{render_skin, CompiledSkin, CompanionMood, PixelStage, RenderState};
    use image::{ImageFormat, Rgba};
    use std::io::Cursor;
    use std::sync::Arc;

    fn encode_png(img: &RgbaImage) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    fn hex_to_rgb(hex: &str) -> [u8; 3] {
        let h = hex.strip_prefix('#').unwrap();
        [
            u8::from_str_radix(&h[0..2], 16).unwrap(),
            u8::from_str_radix(&h[2..4], 16).unwrap(),
            u8::from_str_radix(&h[4..6], 16).unwrap(),
        ]
    }

    fn make_mascot_cutout_png() -> Vec<u8> {
        let mut img = RgbaImage::from_pixel(180, 220, Rgba([0, 0, 0, 0]));
        for y in 48..195 {
            for x in 32..148 {
                let dx = (x as f32 - 90.0) / 52.0;
                let dy = (y as f32 - 120.0) / 68.0;
                if dx * dx + dy * dy <= 1.0 {
                    let col = if y > 168 {
                        Rgba([230, 48, 56, 255])
                    } else if (124..142).contains(&y) {
                        Rgba([42, 118, 240, 255])
                    } else {
                        Rgba([118, 214, 198, 255])
                    };
                    img.put_pixel(x, y, col);
                }
            }
        }
        // Floating golden crown/halo detached above the head
        for y in 16..30 {
            for x in 68..112 {
                if y >= 22 || (x < 76 || x > 104 || (86..94).contains(&x)) {
                    img.put_pixel(x, y, Rgba([255, 208, 44, 255]));
                }
            }
        }
        // Single isolated 1px noise speck far in corner
        img.put_pixel(2, 2, Rgba([255, 0, 255, 255]));
        encode_png(&img)
    }

    fn make_siamese_cat_png() -> Vec<u8> {
        // Realistic 320x480 transparent PNG of a sitting Siamese cat:
        // tall asymmetric ears (right ear to y=20, left ear to y=115) with deep transparent valley,
        // cream forehead, dark brown Siamese mask (#421a0b), tilted sky-blue cartoon eyes (#6fb3d2),
        // dark nose, narrower sitting body, and right-curving tail.
        let mut img = RgbaImage::from_pixel(320, 480, Rgba([0, 0, 0, 0]));
        let dark_brown = Rgba([0x42, 0x1a, 0x0b, 255]);
        let cream = Rgba([0xf5, 0xcb, 0x92, 255]);
        let sky_blue = Rgba([0x6f, 0xb3, 0xd2, 255]);
        let pupil_dark = Rgba([0x14, 0x0d, 0x08, 255]);
        let white = Rgba([0xff, 0xff, 0xff, 255]);

        // Tall right ear: triangle from tip (220, 20) down to base (195..238, 195)
        for y in 20..198 {
            let t = (y - 20) as f32 / 178.0;
            let x0 = (220.0 - 25.0 * t).round() as u32;
            let x1 = (224.0 + 18.0 * t).round() as u32;
            for x in x0..=x1 {
                img.put_pixel(x, y, dark_brown);
            }
        }
        // Tilted left ear: triangle from tip (84, 115) down to base (96..134, 205)
        for y in 115..206 {
            let t = (y - 115) as f32 / 91.0;
            let x0 = (84.0 + 8.0 * t).round() as u32;
            let x1 = (94.0 + 38.0 * t).round() as u32;
            for x in x0..=x1 {
                img.put_pixel(x, y, dark_brown);
            }
        }
        // Round head centered at (160, 235), radius 68
        for y in 165..305 {
            for x in 90..230 {
                let dx = x as f32 - 160.0;
                let dy = y as f32 - 235.0;
                if dx * dx + dy * dy <= 68.0 * 68.0 {
                    // Cream forehead above y=200, dark brown Siamese face mask on y=200..280
                    let in_mask = (200..=280).contains(&y)
                        && ((dx / 56.0).powi(2) + ((y as f32 - 238.0) / 40.0).powi(2) <= 1.0);
                    img.put_pixel(x, y, if in_mask { dark_brown } else { cream });
                }
            }
        }
        // Two tilted vivid sky-blue cartoon eyes at (132, 238) and (188, 230), radius ~17
        for &(ex, ey) in &[(132i32, 238i32), (188i32, 230i32)] {
            for dy in -18..=18 {
                for dx in -17..=17 {
                    let r2 = (dx * dx + dy * dy) as f32;
                    let px = (ex + dx) as u32;
                    let py = (ey + dy) as u32;
                    if r2 <= 17.0 * 17.0 {
                        let col = if r2 <= 7.5 * 7.5 {
                            pupil_dark
                        } else {
                            sky_blue
                        };
                        img.put_pixel(px, py, col);
                    }
                }
            }
            // Bright white catchlight
            for dy in -8..=-3 {
                for dx in -7..=-2 {
                    img.put_pixel((ex + dx) as u32, (ey + dy) as u32, white);
                }
            }
        }
        // Small dark nose at (160, 260)
        for y in 256..265 {
            for x in 155..166 {
                img.put_pixel(x, y, pupil_dark);
            }
        }
        // Narrower sitting body (x=125..195, y=300..445)
        for y in 300..446 {
            let t = (y - 300) as f32 / 145.0;
            let half_w = 26.0 + 11.0 * (t * std::f32::consts::PI).sin();
            let x0 = (160.0 - half_w).round() as u32;
            let x1 = (160.0 + half_w).round() as u32;
            for x in x0..=x1 {
                img.put_pixel(x, y, if y > 420 { dark_brown } else { cream });
            }
        }
        // Curved tail extending to x=245
        for step in 0..80 {
            let t = step as f32 / 80.0;
            let tx = (190.0 + 55.0 * t).round() as i32;
            let ty = (430.0 - 65.0 * t * t).round() as i32;
            for dy in -8..=8 {
                for dx in -8..=8 {
                    if dx * dx + dy * dy <= 64 {
                        img.put_pixel((tx + dx) as u32, (ty + dy) as u32, dark_brown);
                    }
                }
            }
        }
        encode_png(&img)
    }

    #[test]
    fn tall_asymmetric_eared_siamese_cat_decomposes_cleanly_in_all_modes() {
        let png = make_siamese_cat_png();

        let mut base_eye_y_ratio = None;
        for mode in [
            FaceMode::PreserveOriginal,
            FaceMode::PixelPalEyes,
            FaceMode::ChibiFullBody,
        ] {
            let json = generate_skin_from_image_bytes(
                &png,
                &ImageSkinOptions {
                    id_hint: "siamese_cat".to_string(),
                    name_hint: "Siamese Cat".to_string(),
                    face_mode: mode,
                },
            )
            .unwrap_or_else(|e| panic!("mode {mode:?} failed: {e}"));

            let val = validate_skin_json(&json);
            assert!(val.valid, "mode {mode:?} invalid: {:?}", val.errors);
            assert!(val.errors.is_empty(), "mode {mode:?} errors: {:?}", val.errors);
            assert!(
                val.warnings.is_empty(),
                "mode {mode:?} warnings: {:?}",
                val.warnings
            );

            let skin = val.skin.unwrap();
            let fb = &skin.sprites["faceBase"];
            let base_rows = &fb.frames.as_ref().unwrap()["base"];
            let ch = base_rows.len();
            let cw = base_rows[0].len();
            let anchor = fb.anchor.unwrap();
            let layout = skin.layout.as_ref().unwrap();
            let eye_off = layout.eye_offset.unwrap();
            let eye_y = anchor[1] + eye_off[1];
            let eye_dx = eye_off[0];

            let top_fg_y = base_rows
                .iter()
                .position(|r| r.bytes().any(|b| b != b'.'))
                .unwrap();
            let bot_fg_y = base_rows
                .iter()
                .rposition(|r| r.bytes().any(|b| b != b'.'))
                .unwrap();
            let fg_h = (bot_fg_y - top_fg_y + 1) as f32;
            let eye_rel = (eye_y as f32 - top_fg_y as f32) / fg_h;

            // Real cat eyes are ~50% down from right ear tip (y=234 out of 20..445 -> 0.50).
            assert!(
                (0.36..=0.66).contains(&eye_rel),
                "mode {mode:?}: eye_y={eye_y} (rel={eye_rel:.2}) landed outside real face! top_fg={top_fg_y} bot_fg={bot_fg_y}"
            );
            if mode == FaceMode::PreserveOriginal {
                base_eye_y_ratio = Some(eye_rel);
            } else if mode == FaceMode::ChibiFullBody {
                // ChibiFullBody must NOT stretch the cat's ears!
                let diff = (eye_rel - base_eye_y_ratio.unwrap()).abs();
                assert!(
                    diff < 0.08,
                    "ChibiFullBody stretched cat ears! eye_rel={eye_rel:.2} vs base={:.2}",
                    base_eye_y_ratio.unwrap()
                );
            }

            // Transparent valley between the ears at x=anchor[0], y=top_fg_y+6 must stay '.' (no orange tumor!).
            let valley_y = (top_fg_y + 6).min(ch - 1);
            let valley_x = (anchor[0] as usize).min(cw - 1);
            assert_eq!(
                base_rows[valley_y].as_bytes()[valley_x],
                b'.',
                "mode {mode:?}: painted opaque pixel into empty ear valley at ({valley_x}, {valley_y})!"
            );

            // attach.head[1] must rest on skull crown between ears (>= 6px lower on screen than ear tip!).
            let attach_head_y = skin.attach.as_ref().unwrap().head.unwrap()[1];
            let ear_tip_rel = top_fg_y as i32 - anchor[1];
            assert!(
                attach_head_y >= ear_tip_rel + 6,
                "mode {mode:?}: attach.head[1]={attach_head_y} too close to ear tip {ear_tip_rel}"
            );

            if mode != FaceMode::PreserveOriginal {
                // faceTone must match the dark-brown Siamese mask (L < 0.35), NOT cream!
                let face_tone = hex_to_rgb(&skin.colors["faceTone"]);
                let ft_lab = srgb_to_oklab(face_tone);
                assert!(
                    ft_lab.l < 0.35,
                    "mode {mode:?}: faceTone {:?} (L={:.2}) should be dark brown mask! eye_y={eye_y} eye_dx={eye_dx} anchor={anchor:?} iris={:?}",
                    face_tone,
                    ft_lab.l,
                    skin.colors.get("iris"),
                );

                // iris must capture the Siamese cat's sky-blue eyes (b > r + 25)!
                let iris = hex_to_rgb(&skin.colors["iris"]);
                assert!(
                    iris[2] as i32 > iris[0] as i32 + 25,
                    "mode {mode:?}: iris {:?} should preserve blue cat eye color! anchor={anchor:?} eye_off={eye_off:?} eye_y={eye_y} top_fg={top_fg_y} bot_fg={bot_fg_y}",
                    iris,
                );

                // Both eyes must fit non-overlapping with >= 4px bridge and stay inside cranium width.
                let eye_w = skin.sprites["eyeL"].frames.as_ref().unwrap()["open"][0].len() as i32;
                assert!(
                    2 * eye_dx >= eye_w + 4,
                    "mode {mode:?}: eyes overlap/too close! 2*eye_dx={} < eye_w+4={}",
                    2 * eye_dx,
                    eye_w + 4
                );

                // Verify painted blue eye pixels on faceBase were cleanly inpainted (no 4 eyes!).
                let keys = fb.keys.as_ref().unwrap();
                let mut remaining_blue = 0usize;
                for y in (eye_y - 4).max(0) as usize..=(eye_y + 4).min(ch as i32 - 1) as usize {
                    for x in (anchor[0] - eye_dx - 3).max(0) as usize
                        ..=(anchor[0] + eye_dx + 3).min(cw as i32 - 1) as usize
                    {
                        let ch_b = base_rows[y].as_bytes()[x];
                        if ch_b != b'.' {
                            let cname = &keys[&(ch_b as char).to_string()];
                            let c = hex_to_rgb(&skin.colors[cname]);
                            if c[2] as i32 > c[0] as i32 + 30 {
                                remaining_blue += 1;
                            }
                        }
                    }
                }
                assert_eq!(
                    remaining_blue, 0,
                    "mode {mode:?}: {remaining_blue} original blue eye pixels remained on faceBase (4-eye artifact!)"
                );
            }

            // Render across moods to confirm clean compilation.
            let compiled = CompiledSkin::compile(Arc::new(skin));
            let mut stage = PixelStage::new();
            for mood in [CompanionMood::Neutral, CompanionMood::Happy, CompanionMood::Sleepy] {
                let mut st = RenderState::default();
                st.mood = mood;
                st.show_headphones = true;
                render_skin(&mut stage, &compiled, &st);
                assert!(stage.pixels.iter().filter(|p| p.3 > 0).count() > 400);
            }
        }
    }

    #[test]
    fn tall_full_body_human_still_chibifies_at_edt_neck() {
        // 240x600 transparent PNG: 1:6.5 small-headed standing human with clear neck pinch,
        // blue jacket, dark pants, and vivid red sneakers.
        let mut img = RgbaImage::from_pixel(240, 600, Rgba([0, 0, 0, 0]));
        let skin_col = Rgba([242, 198, 162, 255]);
        let hair = Rgba([58, 40, 32, 255]);
        let jacket = Rgba([44, 108, 210, 255]);
        let pants = Rgba([38, 46, 72, 255]);
        let sneaker = Rgba([232, 36, 48, 255]);

        // Head centered at (120, 64), radius 34
        for y in 26..102 {
            for x in 84..156 {
                let dx = x as f32 - 120.0;
                let dy = y as f32 - 64.0;
                if dx * dx + dy * dy <= 34.0 * 34.0 {
                    img.put_pixel(x, y, if y < 48 { hair } else { skin_col });
                }
            }
        }
        // Clear neck pinch (y = 98..120, x = 109..131)
        for y in 98..122 {
            for x in 109..131 {
                img.put_pixel(x, y, skin_col);
            }
        }
        // Torso (blue jacket, y = 122..325, x = 68..172)
        for y in 122..326 {
            for x in 68..172 {
                img.put_pixel(x, y, jacket);
            }
        }
        // Legs separated by clear leg gap (y = 326..535)
        for y in 326..536 {
            for x in 76..112 {
                img.put_pixel(x, y, pants);
            }
            for x in 128..164 {
                img.put_pixel(x, y, pants);
            }
        }
        // Vivid red sneakers (y = 536..576)
        for y in 536..576 {
            for x in 72..114 {
                img.put_pixel(x, y, sneaker);
            }
            for x in 126..168 {
                img.put_pixel(x, y, sneaker);
            }
        }
        let png = encode_png(&img);

        let orig_json = generate_skin_from_image_bytes(
            &png,
            &ImageSkinOptions {
                id_hint: "standing_human".to_string(),
                name_hint: "Standing Human".to_string(),
                face_mode: FaceMode::PreserveOriginal,
            },
        )
        .unwrap();
        let chibi_json = generate_skin_from_image_bytes(
            &png,
            &ImageSkinOptions {
                id_hint: "standing_human_chibi".to_string(),
                name_hint: "Standing Human".to_string(),
                face_mode: FaceMode::ChibiFullBody,
            },
        )
        .unwrap();

        let orig_val = validate_skin_json(&orig_json);
        let chibi_val = validate_skin_json(&chibi_json);
        assert!(orig_val.valid && orig_val.errors.is_empty() && orig_val.warnings.is_empty());
        assert!(chibi_val.valid && chibi_val.errors.is_empty() && chibi_val.warnings.is_empty());

        let orig_skin = orig_val.skin.unwrap();
        let chibi_skin = chibi_val.skin.unwrap();

        // Measure eye position relative to top of silhouette: ChibiFullBody should enlarge the head
        // so eyes sit noticeably further down from the top than in PreserveOriginal!
        let eye_rel = |sk: &crate::skins::SkinJson| -> f32 {
            let fb = &sk.sprites["faceBase"];
            let rows = &fb.frames.as_ref().unwrap()["base"];
            let top = rows.iter().position(|r| r.bytes().any(|b| b != b'.')).unwrap();
            let bot = rows.iter().rposition(|r| r.bytes().any(|b| b != b'.')).unwrap();
            let ey = fb.anchor.unwrap()[1] + sk.layout.as_ref().unwrap().eye_offset.unwrap()[1];
            (ey as f32 - top as f32) / (bot - top + 1) as f32
        };

        let orig_er = eye_rel(&orig_skin);
        let chibi_er = eye_rel(&chibi_skin);
        assert!(
            chibi_er > orig_er + 0.06,
            "ChibiFullBody should enlarge head proportion (chibi_er={chibi_er:.2} vs orig_er={orig_er:.2})"
        );

        // Verify vivid red sneaker accent was preserved in palette!
        let has_red = chibi_skin.colors.values().any(|hex| {
            let c = hex_to_rgb(hex);
            c[0] > 180 && c[1] < 90 && c[2] < 90
        });
        assert!(has_red, "Expected vivid red sneaker accent to be preserved in ChibiFullBody palette");
    }

    #[test]
    fn filename_display_name_strips_chatgpt_timestamps_and_hashes_generic_ids() {
        let stem = "Изображение ChatGPT 24 дек. 2026 г., 22_53_57";
        let (id1, name1) = hints_from_stem(stem, b"payload_one_siamese_cat_png");
        let (id2, name2) = hints_from_stem(stem, b"payload_two_different_cat_png");

        assert!(
            name1.chars().count() <= 24,
            "display name {name1:?} exceeds 24 chars"
        );
        assert_eq!(name1, "ChatGPT Pet");
        assert_eq!(name2, "ChatGPT Pet");
        assert_ne!(id1, id2, "two distinct ChatGPT images must not collide in ID");
        assert!(id1.starts_with("chatgpt-"), "unexpected id1: {id1}");
        assert!(id2.starts_with("chatgpt-"), "unexpected id2: {id2}");
        // Idempotency check: passing derived id back into sanitize_id_hint keeps it identical.
        assert_eq!(sanitize_id_hint(&id1, b"payload_one_siamese_cat_png"), id1);
    }

    #[test]
    fn transparent_png_cutout_compiles_and_renders_all_face_modes() {
        let png_bytes = make_mascot_cutout_png();

        for mode in [
            FaceMode::PreserveOriginal,
            FaceMode::PixelPalEyes,
            FaceMode::ChibiFullBody,
        ] {
            let opts = ImageSkinOptions {
                id_hint: "teal_mascot".to_string(),
                name_hint: "Teal Mascot".to_string(),
                face_mode: mode,
            };
            let json = generate_skin_from_image_bytes(&png_bytes, &opts)
                .unwrap_or_else(|e| panic!("mode {mode:?} failed: {e}"));
            let res = validate_skin_json(&json);
            assert!(res.valid, "mode {mode:?} invalid: {:?}", res.errors);
            assert!(res.errors.is_empty(), "mode {mode:?} errors: {:?}", res.errors);
            assert!(
                res.warnings.is_empty(),
                "mode {mode:?} warnings: {:?}",
                res.warnings
            );

            let skin = res.skin.expect("validated skin must parse");
            let compiled = CompiledSkin::compile(Arc::new(skin));
            let mut stage = PixelStage::new();

            for (mood, blink) in [
                (CompanionMood::Neutral, 0u8),
                (CompanionMood::Happy, 0),
                (CompanionMood::Sleepy, 0),
                (CompanionMood::Angry, 0),
                (CompanionMood::Neutral, 2),
            ] {
                let mut st = RenderState::default();
                st.mood = mood;
                st.blink_stage = blink;
                st.show_headphones = true;
                render_skin(&mut stage, &compiled, &st);
                let visible = stage.pixels.iter().filter(|p| p.3 > 0).count();
                assert!(
                    visible > 400,
                    "mode {mode:?} mood {mood:?} blink {blink} rendered only {visible} visible pixels"
                );
            }
        }
    }

    #[test]
    fn small_pixel_art_png_and_cyrillic_stem_produce_clean_skin() {
        let mut img = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
        for y in 4..28 {
            for x in 6..26 {
                let col = if y == 4 || y == 27 || x == 6 || x == 25 {
                    Rgba([20, 20, 30, 255])
                } else if y < 14 {
                    Rgba([255, 190, 120, 255])
                } else {
                    Rgba([90, 140, 255, 255])
                };
                img.put_pixel(x, y, col);
            }
        }
        let png_bytes = encode_png(&img);
        let (id_hint, name_hint) = hints_from_stem("мой_персонаж", &png_bytes);
        assert!(
            !id_hint.is_empty()
                && id_hint
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "expected ASCII id, got {id_hint:?}"
        );
        assert_eq!(name_hint, "Мой Персонаж");

        let json = generate_skin_from_image_bytes(
            &png_bytes,
            &ImageSkinOptions {
                id_hint: id_hint.clone(),
                name_hint: name_hint.clone(),
                face_mode: FaceMode::PreserveOriginal,
            },
        )
        .unwrap();

        let res = validate_skin_json(&json);
        assert!(res.valid, "{:?}", res.errors);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert!(res.warnings.is_empty(), "{:?}", res.warnings);
        let skin = res.skin.unwrap();
        assert_eq!(skin.id, id_hint);
        assert_eq!(skin.name, "Мой Персонаж");
        let base_rows = skin.sprites["faceBase"].frames.as_ref().unwrap()["base"].len();
        assert!(base_rows >= 50 && base_rows <= 98, "unexpected height {base_rows}");
    }

    #[test]
    fn opaque_full_body_image_fallback_removes_background_and_compiles() {
        let mut img = RgbaImage::new(200, 320);
        for y in 0..320 {
            let bg_b = (232 + (y * 18 / 320)) as u8;
            for x in 0..200 {
                img.put_pixel(x, y, Rgba([220, 234, bg_b, 255]));
            }
        }
        for y in 36..104 {
            for x in 68..132 {
                let dx = (x as f32 - 100.0) / 30.0;
                let dy = (y as f32 - 70.0) / 32.0;
                if dx * dx + dy * dy <= 1.0 {
                    img.put_pixel(x, y, Rgba([244, 194, 156, 255]));
                }
            }
        }
        for y in 104..210 {
            for x in 62..138 {
                img.put_pixel(x, y, Rgba([180, 42, 58, 255]));
            }
        }
        for y in 210..292 {
            for x in 70..96 {
                img.put_pixel(x, y, Rgba([44, 58, 96, 255]));
            }
            for x in 104..130 {
                img.put_pixel(x, y, Rgba([44, 58, 96, 255]));
            }
        }
        let mut jpeg_buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .into_rgb8()
            .write_to(&mut jpeg_buf, ImageFormat::Jpeg)
            .unwrap();
        let jpeg_bytes = jpeg_buf.into_inner();

        let json = generate_skin_from_image_bytes(
            &jpeg_bytes,
            &ImageSkinOptions {
                id_hint: "hero_photo".to_string(),
                name_hint: "Hero Photo".to_string(),
                face_mode: FaceMode::ChibiFullBody,
            },
        )
        .unwrap();

        let res = validate_skin_json(&json);
        assert!(res.valid, "{:?}", res.errors);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert!(res.warnings.is_empty(), "{:?}", res.warnings);

        let compiled = CompiledSkin::compile(Arc::new(res.skin.unwrap()));
        let mut stage = PixelStage::new();
        render_skin(&mut stage, &compiled, &RenderState::default());
        let visible = stage.pixels.iter().filter(|p| p.3 > 0).count();
        assert!(visible > 600, "expected visible character pixels, got {visible}");
    }

    #[test]
    fn edge_cases_huge_png_faint_alpha_solid_avatar_and_builtin_id_guard() {
        let mut huge = RgbaImage::from_pixel(1400, 1200, Rgba([0, 0, 0, 0]));
        for y in 200..1000 {
            for x in 350..1050 {
                huge.put_pixel(x, y, Rgba([250, 250, 255, 255]));
            }
        }
        let huge_bytes = encode_png(&huge);
        let huge_json = generate_skin_from_image_bytes(
            &huge_bytes,
            &ImageSkinOptions {
                id_hint: "clawd".to_string(),
                name_hint: "White Ghost".to_string(),
                face_mode: FaceMode::PreserveOriginal,
            },
        )
        .unwrap();
        let huge_val = validate_skin_json(&huge_json);
        assert!(huge_val.valid && huge_val.errors.is_empty() && huge_val.warnings.is_empty());
        assert_eq!(huge_val.skin.unwrap().id, "clawd-custom");

        let mut faint = RgbaImage::from_pixel(40, 40, Rgba([0, 0, 0, 0]));
        for y in 8..32 {
            for x in 8..32 {
                faint.put_pixel(x, y, Rgba([120, 220, 255, 40]));
            }
        }
        let faint_bytes = encode_png(&faint);
        let faint_json = generate_skin_from_image_bytes(
            &faint_bytes,
            &ImageSkinOptions {
                id_hint: "faint".to_string(),
                name_hint: "Faint".to_string(),
                face_mode: FaceMode::PreserveOriginal,
            },
        )
        .unwrap();
        let faint_val = validate_skin_json(&faint_json);
        assert!(faint_val.valid && faint_val.errors.is_empty() && faint_val.warnings.is_empty());

        let solid = RgbaImage::from_pixel(64, 64, Rgba([80, 160, 240, 255]));
        let solid_bytes = encode_png(&solid);
        let solid_json = generate_skin_from_image_bytes(
            &solid_bytes,
            &ImageSkinOptions {
                id_hint: "solid_avatar".to_string(),
                name_hint: "Solid Avatar".to_string(),
                face_mode: FaceMode::PixelPalEyes,
            },
        )
        .unwrap();
        let solid_val = validate_skin_json(&solid_json);
        assert!(solid_val.valid && solid_val.errors.is_empty() && solid_val.warnings.is_empty());
    }

    #[test]
    fn tiny_chibi_vertical_bbox_and_wide_horizontal_sliver_do_not_panic() {
        let mut tiny = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 0]));
        for y in 0..4 {
            for x in 1..3 {
                tiny.put_pixel(x, y, Rgba([220, 80, 120, 255]));
            }
        }
        let tiny_bytes = encode_png(&tiny);
        let tiny_json = generate_skin_from_image_bytes(
            &tiny_bytes,
            &ImageSkinOptions {
                id_hint: "tiny_chibi".to_string(),
                name_hint: "Tiny Chibi".to_string(),
                face_mode: FaceMode::ChibiFullBody,
            },
        )
        .unwrap();
        let tiny_val = validate_skin_json(&tiny_json);
        assert!(
            tiny_val.valid && tiny_val.errors.is_empty() && tiny_val.warnings.is_empty(),
            "tiny chibi errors={:?} warnings={:?}",
            tiny_val.errors,
            tiny_val.warnings
        );

        let mut sliver = RgbaImage::from_pixel(60, 4, Rgba([0, 0, 0, 0]));
        for x in 0..60 {
            sliver.put_pixel(x, 2, Rgba([60, 190, 255, 255]));
        }
        let sliver_bytes = encode_png(&sliver);
        let sliver_json = generate_skin_from_image_bytes(
            &sliver_bytes,
            &ImageSkinOptions {
                id_hint: "wide_sliver".to_string(),
                name_hint: "Wide Sliver".to_string(),
                face_mode: FaceMode::PreserveOriginal,
            },
        )
        .unwrap();
        let sliver_val = validate_skin_json(&sliver_json);
        assert!(
            sliver_val.valid && sliver_val.errors.is_empty() && sliver_val.warnings.is_empty(),
            "sliver errors={:?} warnings={:?}",
            sliver_val.errors,
            sliver_val.warnings
        );
        let sliver_skin = sliver_val.skin.unwrap();
        let fb = &sliver_skin.sprites["faceBase"];
        let h = fb.frames.as_ref().unwrap()["base"].len() as i32;
        let anchor = fb.anchor.unwrap();
        assert!(
            anchor[1] >= 1 && anchor[1] <= (h - 2).max(1),
            "anchor_y {} out of range for height {}",
            anchor[1],
            h
        );
        let compiled = CompiledSkin::compile(Arc::new(sliver_skin));
        let mut stage = PixelStage::new();
        render_skin(&mut stage, &compiled, &RenderState::default());
        assert!(stage.pixels.iter().any(|p| p.3 > 0));
    }
}
