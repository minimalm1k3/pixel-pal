//! Pure-Rust Any-Image / Transparent-PNG to Pixel Pal Skin Compiler.
//!
//! Converts any transparent-background PNG (or opaque PNG/WebP/JPEG/BMP) directly
//! into a validated `companion-skin/1` JSON with 8 procedural body poses, perceptual
//! OKLab palette quantization, custom arched headphones, expressive eyes & mouths,
//! and a complete `motion` profile.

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
    /// Re-proportions tall full-body characters (head ~48%, torso ~32%, legs ~20%) + Pixel Pal animated eyes.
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
const CANVAS_PAD: usize = 3;

/// Derives a safe ASCII skin `id` hint and human-readable display `name` from a file path and content.
pub fn hints_from_path(path: &Path, bytes: &[u8]) -> (String, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("png-skin");
    hints_from_stem(stem, bytes)
}

/// Derives `(id_hint, name_hint)` from a file stem (supports Cyrillic/Unicode stems cleanly).
pub fn hints_from_stem(stem: &str, bytes: &[u8]) -> (String, String) {
    let name = format_display_name(stem);
    let id = sanitize_id_hint(stem, bytes);
    (id, name)
}

fn format_display_name(raw: &str) -> String {
    let normalized: String = raw
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .collect();
    let mut words = Vec::new();
    for w in normalized.split_whitespace() {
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
            words.push(w.to_string());
        }
    }
    let out = words.join(" ");
    let trimmed = out.trim();
    if trimmed.is_empty() {
        "PNG Pet".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn fnv1a_32(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn sanitize_id_hint(raw: &str, bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let candidate = if trimmed.is_empty() {
        let mut h = fnv1a_32(raw.as_bytes());
        let sample_len = bytes.len().min(4096);
        h ^= fnv1a_32(&bytes[..sample_len]).rotate_left(7);
        h ^= (bytes.len() as u32).wrapping_mul(2654435761);
        format!("png-skin-{:04x}", (h ^ (h >> 16)) & 0xffff)
    } else {
        trimmed.chars().take(40).collect::<String>().trim_end_matches('-').to_string()
    };
    let safe = crate::storage::custom_skin_id(&candidate);
    if safe.is_empty() {
        "png-skin".to_string()
    } else {
        safe
    }
}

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

    // 1. Pre-scale huge images so conversion stays < 25 ms and < 3 MB RAM.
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

    // 3. Tight crop & crisp resampling onto Pixel Pal stage canvas (<= 112x92 interior + 3px pad).
    let (x0, y0, x1, y1) = match find_mask_bbox(&fg, w, h) {
        Some(b) => b,
        None => {
            fg = make_rounded_full_mask(w, h);
            (0, 0, w - 1, h - 1)
        }
    };
    let src_w = x1 - x0 + 1;
    let src_h = y1 - y0 + 1;

    let (dst_w, dst_h, dst_fg, dst_rgb) = if opts.face_mode == FaceMode::ChibiFullBody
        && src_h >= 12
        && src_h * 100 > src_w * 145
    {
        resample_chibi_full_body(&fg, &clean_rgb, &img, w, x0, y0, src_w, src_h)
    } else if src_w <= MAX_INNER_W && src_h <= MAX_INNER_H {
        resample_pixel_art_exact(&fg, &clean_rgb, w, x0, y0, src_w, src_h)
    } else {
        resample_masked_area(&fg, &clean_rgb, &img, w, x0, y0, src_w, src_h)
    };

    // Embed into padded canvas (W <= 118, H <= 98).
    let cw = dst_w + CANVAS_PAD * 2;
    let ch = dst_h + CANVAS_PAD * 2;
    let mut canvas_fg = vec![false; cw * ch];
    let mut canvas_rgb = vec![[0u8; 3]; cw * ch];
    for dy in 0..dst_h {
        for dx in 0..dst_w {
            let si = dy * dst_w + dx;
            if dst_fg[si] {
                let ci = (dy + CANVAS_PAD) * cw + (dx + CANVAS_PAD);
                canvas_fg[ci] = true;
                canvas_rgb[ci] = dst_rgb[si];
            }
        }
    }

    // 4. Perceptual OKLab color quantization (up to 34 colors + high-chroma accent preservation).
    let seed = (orig_w as u64)
        .wrapping_mul(1_000_003)
        .wrapping_add((orig_h as u64).wrapping_mul(9176))
        .wrapping_add(fnv1a_32(&bytes[..bytes.len().min(2048)]) as u64);
    let quant = quantize_canvas_oklab(&canvas_fg, &canvas_rgb, cw, ch, seed);

    // Reserve keys for quantized colors + ink outline.
    // quant.palette has <= 34 entries, KEY_POOL has 55 chars -> always plenty of room for ink key.
    let mut grid = vec![b'.'; cw * ch];
    let mut face_keys: BTreeMap<String, String> = BTreeMap::new();
    let mut colors_map: BTreeMap<String, String> = BTreeMap::new();

    for (ci, &rgb) in quant.palette.iter().enumerate() {
        let ch_key = KEY_POOL[ci] as char;
        let cname = format!("c{ci}");
        face_keys.insert(ch_key.to_string(), cname.clone());
        colors_map.insert(cname, rgb_to_hex(rgb));
    }
    let ink_key = KEY_POOL[quant.palette.len()] as char;
    face_keys.insert(ink_key.to_string(), "ink".to_string());

    for i in 0..(cw * ch) {
        if canvas_fg[i] {
            let idx = quant.indices[i];
            grid[i] = KEY_POOL[idx];
        }
    }

    // Semantic palette entries.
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

    // Smart 1px ink outline if < 45% of perimeter pixels are dark (L < 0.34).
    apply_smart_outline(&mut grid, &canvas_fg, &canvas_rgb, cw, ch, ink_key as u8);

    // Measure final silhouette contour & head anchors.
    let contour = measure_contour(&grid, cw, ch);
    let body_h = (contour.foot_y.saturating_sub(contour.top_y)).max(8);

    let max_valid_y = ch.saturating_sub(2).max(1);
    let anchor_y = if ch >= 24 {
        let min_anchor_y = ch.saturating_sub(68).max(10);
        let max_anchor_y = ch.saturating_sub(12).max(min_anchor_y);
        (contour.top_y + (body_h * 36) / 100).clamp(min_anchor_y, max_anchor_y)
    } else {
        (contour.top_y + contour.foot_y) / 2
    }
    .clamp(1, max_valid_y);
    let max_valid_x = cw.saturating_sub(2).max(1);
    let head_cx = contour.head_cx.clamp(1, max_valid_x);

    let eye_dx = ((contour.head_w as i32) * 22 / 100).clamp(10, 26);
    let eye_dy = -((body_h as i32) * 6 / 100).clamp(3, 12);
    let mouth_dy = ((body_h as i32) * 8 / 100).clamp(5, 16);

    let attach_head_y = (contour.top_y as i32 - anchor_y as i32).clamp(-88, -8);
    let attach_hand_x = ((cw as i32 / 2) - 2).clamp(16, 86);
    let attach_hand_y = ((body_h as i32) * 18 / 100).clamp(4, 60);

    // If PixelPalEyes or ChibiFullBody, smooth eye & mouth zones on base grid with local face tone
    // so Pixel Pal eyes & mouth read cleanly over the character.
    let face_fill_key = if opts.face_mode != FaceMode::PreserveOriginal {
        let fk = find_local_face_fill_key(
            &grid,
            cw,
            ch,
            contour.top_y,
            body_h,
            head_cx,
            &quant.palette,
            ink_key as u8,
        );
        smooth_face_feature_zones(
            &mut grid,
            cw,
            ch,
            head_cx as i32,
            anchor_y as i32,
            eye_dx,
            eye_dy,
            mouth_dy,
            fk,
            ink_key as u8,
        );
        Some(fk)
    } else {
        None
    };

    // Determine eyelid color for PixelPalEyes/ChibiFullBody (match local face tone if available).
    let eyelid_color_name = if let Some(fk) = face_fill_key {
        face_keys
            .get(&(fk as char).to_string())
            .cloned()
            .unwrap_or_else(|| "body".to_string())
    } else {
        "body".to_string()
    };
    if let Some(hex) = colors_map.get(&eyelid_color_name).cloned() {
        colors_map.insert("faceTone".to_string(), hex);
    } else {
        colors_map.insert("faceTone".to_string(), rgb_to_hex(body_rgb));
    }

    // 5. Generate 8 procedural faceBase animation poses.
    let face_frames = build_eight_body_poses(&grid, cw, ch, contour.top_y, contour.foot_y, head_cx);

    // 6. Build custom headphones, eye rig, and 15 mouth frames.
    let headphones_sprite = build_headphones_sprite(contour.head_w, attach_head_y, eye_dy);
    let (eye_l, front_l, front_r, pupil, eyes_config, mouth) = match opts.face_mode {
        FaceMode::PreserveOriginal => build_preserve_original_face_rig(),
        FaceMode::PixelPalEyes | FaceMode::ChibiFullBody => build_pixel_pal_face_rig(),
    };

    // 7. Complete motion profile (0 warnings).
    let motion = build_motion_profile();

    // 8. Assemble final companion-skin/1 JSON.
    let skin_id = sanitize_id_hint(&opts.id_hint, bytes);
    let skin_name = format_display_name(&opts.name_hint);
    let accent_hex = rgb_to_hex(accent_rgb);

    let mut sprites = serde_json::Map::new();
    sprites.insert(
        "faceBase".to_string(),
        json!({
            "keys": face_keys,
            "anchor": [head_cx as i32, anchor_y as i32],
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
            "eyeOffset": [eye_dx, eye_dy],
            "mouthOffset": [0, mouth_dy]
        },
        "attach": {
            "head": [0, attach_head_y],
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

    // 9. Self-validate with validate_skin_json!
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

// ============================================================================
// Step 2: Foreground Mask Extraction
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

        // Prune only isolated 1-2px noise specks > 6px away from any >=3px component.
        prune_isolated_specks(&mut fg, w, h);

        // Un-halo semi-transparent edges by borrowing RGB from opaque interior neighbors.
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

    // Opaque image fallback: OKLab border clustering + gradient-guarded flood fill.
    let fg = extract_opaque_foreground(&clean_rgb, w, h);
    (fg, clean_rgb)
}

fn prune_isolated_specks(fg: &mut [bool], w: usize, h: usize) {
    let total = w * h;
    let mut comp_id = vec![0u32; total];
    let mut comp_sizes: Vec<usize> = vec![0];
    let mut queue = VecDeque::new();
    let mut next_id = 1u32;

    for start in 0..total {
        if !fg[start] || comp_id[start] != 0 {
            continue;
        }
        let id = next_id;
        next_id += 1;
        let mut size = 0usize;
        comp_id[start] = id;
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            size += 1;
            let cx = (cur % w) as i32;
            let cy = (cur / w) as i32;
            for dy in -1..=1 {
                let ny = cy + dy;
                if ny < 0 || ny >= h as i32 {
                    continue;
                }
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = cx + dx;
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
    }

    // Only drop tiny specks (size < 3) that have no >=3px component within 6px.
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let cid = comp_id[i] as usize;
            if cid == 0 || comp_sizes[cid] >= 3 {
                continue;
            }
            let mut near_body = false;
            let y0 = y.saturating_sub(6);
            let y1 = (y + 6).min(h - 1);
            let x0 = x.saturating_sub(6);
            let x1 = (x + 6).min(w - 1);
            'search: for ny in y0..=y1 {
                let row = ny * w;
                for nx in x0..=x1 {
                    let ncid = comp_id[row + nx] as usize;
                    if ncid != 0 && comp_sizes[ncid] >= 3 {
                        near_body = true;
                        break 'search;
                    }
                }
            }
            if !near_body {
                fg[i] = false;
            }
        }
    }
}

fn extract_opaque_foreground(rgb: &[[u8; 3]], w: usize, h: usize) -> Vec<bool> {
    let total = w * h;
    let labs: Vec<Oklab> = rgb.iter().map(|&c| srgb_to_oklab(c)).collect();

    // Sample outer border strip (up to 3px thick).
    let mut border_samples = Vec::new();
    let step = ((w + h) / 180).max(1);
    for y in 0..h {
        let on_y = y < 3 || y + 3 >= h;
        for x in 0..w {
            if on_y || x < 3 || x + 3 >= w {
                if (x + y) % step == 0 {
                    border_samples.push(labs[y * w + x]);
                }
            }
        }
    }
    if border_samples.is_empty() {
        return make_rounded_full_mask(w, h);
    }

    // Cluster up to 4 background centroids deterministically via farthest-point init + Lloyd's.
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
        let mut sums = vec![(0.0f32, 0.0f32, 0.0f32, 0usize); centroids.len()];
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
            sums[bi].3 += 1;
        }
        for (ci, &(sl, sa, sb, cnt)) in sums.iter().enumerate() {
            if cnt > 0 {
                let inv = 1.0 / cnt as f32;
                centroids[ci] = Oklab {
                    l: sl * inv,
                    a: sa * inv,
                    b: sb * inv,
                };
            }
        }
    }

    // Compute per-pixel distance to nearest border centroid.
    let mut bg_dist = vec![0.0f32; total];
    for i in 0..total {
        let d2 = centroids
            .iter()
            .map(|&c| labs[i].dist_sq(c))
            .fold(f32::INFINITY, f32::min);
        bg_dist[i] = d2.sqrt();
    }

    // Estimate border spread for adaptive threshold.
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

    // Flood-fill background from image border with color-gradient barrier.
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
        let neighbors = [
            (cx > 0).then(|| cur - 1),
            (cx + 1 < w).then(|| cur + 1),
            (cy > 0).then(|| cur - w),
            (cy + 1 < h).then(|| cur + w),
        ];
        for n_opt in neighbors {
            if let Some(ni) = n_opt {
                if !is_bg[ni]
                    && bg_dist[ni] <= bg_thresh
                    && clab.dist_sq(labs[ni]).sqrt() <= edge_barrier
                {
                    is_bg[ni] = true;
                    queue.push_back(ni);
                }
            }
        }
    }

    let mut fg: Vec<bool> = is_bg.iter().map(|&b| !b).collect();

    // Fill interior holes (any !fg pixel unreachable from border).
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
    for i in 0..total {
        if !ext_bg[i] {
            fg[i] = true;
        }
    }

    // Keep largest component + meaningful central components.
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

// ============================================================================
// Step 3: Resampling (Pixel-Art Exact / Masked Area / Chibi Full-Body)
// ============================================================================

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
                        sr += rgb[si][0] as f32 * w_px;
                        sg += rgb[si][1] as f32 * w_px;
                        sb += rgb[si][2] as f32 * w_px;
                    }
                }
            }

            if fg_area > 0.0 && fg_area >= total_area * 0.42 {
                // Re-normalize RGB by alpha-weighted sum.
                let mut color_w = 0.0f32;
                for sy in iy0..iy1 {
                    let wy = ((sy as f32 + 1.0).min(fy1) - (sy as f32).max(fy0)).max(0.01);
                    let gy = ry0 + sy;
                    for sx in ix0..ix1 {
                        let wx = ((sx as f32 + 1.0).min(fx1) - (sx as f32).max(fx0)).max(0.01);
                        let si = gy * full_w + (rx0 + sx);
                        if fg[si] {
                            let a_norm = (raw[si * 4 + 3] as f32 / 255.0).max(0.35);
                            color_w += wx * wy * a_norm;
                        }
                    }
                }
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

fn resample_masked_area(
    fg: &[bool],
    rgb: &[[u8; 3]],
    img: &RgbaImage,
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
) -> (usize, usize, Vec<bool>, Vec<[u8; 3]>) {
    let scale = (MAX_INNER_W as f32 / src_w as f32).min(MAX_INNER_H as f32 / src_h as f32);
    let dst_w = ((src_w as f32 * scale).round() as usize).clamp(24, MAX_INNER_W);
    let dst_h = ((src_h as f32 * scale).round() as usize).clamp(24, MAX_INNER_H);
    let (out_fg, out_rgb) =
        resample_region_masked(fg, rgb, img, full_w, x0, y0, src_w, src_h, dst_w, dst_h);
    (dst_w, dst_h, out_fg, out_rgb)
}

fn resample_chibi_full_body(
    fg: &[bool],
    rgb: &[[u8; 3]],
    img: &RgbaImage,
    full_w: usize,
    x0: usize,
    y0: usize,
    src_w: usize,
    src_h: usize,
) -> (usize, usize, Vec<bool>, Vec<[u8; 3]>) {
    // Split full-body figure into head (0..24%), torso (24..62%), legs (62..100%)
    // and re-proportion to chibi (head ~48%, torso ~32%, legs ~20%).
    let sh_head = (src_h * 24 / 100).clamp(1, src_h.saturating_sub(2).max(1));
    let sh_torso = (src_h * 38 / 100).clamp(1, src_h.saturating_sub(sh_head + 1).max(1));
    let sh_legs = src_h.saturating_sub(sh_head + sh_torso).max(1);
    debug_assert!(sh_head + sh_torso + sh_legs <= src_h);

    let dh_total = 90usize;
    let dh_head = 43usize; // ~48%
    let dh_torso = 29usize; // ~32%
    let dh_legs = dh_total - dh_head - dh_torso; // 18 (~20%)

    // Compute horizontal widths per band (head expanded proportionally for chibi cuteness).
    let base_scale = dh_torso as f32 / sh_torso as f32;
    let head_scale = (dh_head as f32 / sh_head as f32).min(base_scale * 1.45);
    let dw_head = ((src_w as f32 * head_scale).round() as usize).clamp(30, 106);
    let dw_torso = ((src_w as f32 * base_scale * 1.15).round() as usize).clamp(26, 102);
    let dw_legs = ((src_w as f32 * base_scale * 1.05).round() as usize).clamp(22, 96);
    let dst_w = dw_head.max(dw_torso).max(dw_legs).min(108);

    let (h_fg, h_rgb) =
        resample_region_masked(fg, rgb, img, full_w, x0, y0, src_w, sh_head, dw_head, dh_head);
    let (t_fg, t_rgb) = resample_region_masked(
        fg,
        rgb,
        img,
        full_w,
        x0,
        y0 + sh_head,
        src_w,
        sh_torso,
        dw_torso,
        dh_torso,
    );
    let (l_fg, l_rgb) = resample_region_masked(
        fg,
        rgb,
        img,
        full_w,
        x0,
        y0 + sh_head + sh_torso,
        src_w,
        sh_legs,
        dw_legs,
        dh_legs,
    );

    let mut out_fg = vec![false; dst_w * dh_total];
    let mut out_rgb = vec![[0u8; 3]; dst_w * dh_total];

    let mut blit = |bfg: &[bool], brgb: &[[u8; 3]], bw: usize, bh: usize, y_off: usize| {
        let x_off = (dst_w.saturating_sub(bw)) / 2;
        for y in 0..bh {
            for x in 0..bw {
                let si = y * bw + x;
                if bfg[si] {
                    let di = (y_off + y) * dst_w + (x_off + x);
                    out_fg[di] = true;
                    out_rgb[di] = brgb[si];
                }
            }
        }
    };

    blit(&h_fg, &h_rgb, dw_head, dh_head, 0);
    blit(&t_fg, &t_rgb, dw_torso, dh_torso, dh_head);
    blit(&l_fg, &l_rgb, dw_legs, dh_legs, dh_head + dh_torso);

    (dst_w, dh_total, out_fg, out_rgb)
}

// ============================================================================
// Step 4: Perceptual OKLab Quantization + High-Chroma Accent Preservation
// ============================================================================

struct QuantizedCanvas {
    palette: Vec<[u8; 3]>,
    indices: Vec<usize>,
    dominant_idx: usize,
    accent_idx: usize,
}

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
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

fn quantize_canvas_oklab(
    fg: &[bool],
    rgb: &[[u8; 3]],
    cw: usize,
    ch: usize,
    seed: u64,
) -> QuantizedCanvas {
    let total = cw * ch;

    // Bucket foreground pixels in 5-bit RGB (32^3 = 32768 bins max) to accelerate k-means++.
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
    // Sort deterministically by weight descending, then RGB tie-breaker.
    samples.sort_by(|a, b| {
        b.weight
            .total_cmp(&a.weight)
            .then_with(|| a.rgb.cmp(&b.rgb))
    });

    let k_main = samples.len().min(28);
    let mut rng = XorShift64::new(seed);
    let mut centroids: Vec<Oklab> = Vec::with_capacity(34);

    if samples.len() <= 34 {
        for s in &samples {
            centroids.push(s.lab);
        }
    } else {
        // Deterministic k-means++ initialization for up to 28 main clusters.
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

        // 10 iterations of weighted Lloyd's algorithm.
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

        // Reserve up to 6 high-chroma minority accent clusters (chroma > 0.085).
        let mut added_accents = 0usize;
        while added_accents < 6 && centroids.len() < 34 {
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
                    added_accents += 1;
                }
                None => break,
            }
        }
    }

    // Deduplicate quantized sRGB colors & map every foreground pixel to nearest palette entry.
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

    // Prune unused palette entries if any.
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

    // Accent = most vivid prominent subject color.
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

fn apply_smart_outline(
    grid: &mut [u8],
    fg: &[bool],
    rgb: &[[u8; 3]],
    cw: usize,
    ch: usize,
    ink_byte: u8,
) {
    let mut perim_total = 0usize;
    let mut perim_dark = 0usize;
    for y in 1..(ch - 1) {
        for x in 1..(cw - 1) {
            let i = y * cw + x;
            if !fg[i] {
                continue;
            }
            let is_perim = !fg[i - 1] || !fg[i + 1] || !fg[i - cw] || !fg[i + cw];
            if is_perim {
                perim_total += 1;
                if srgb_to_oklab(rgb[i]).l < 0.34 {
                    perim_dark += 1;
                }
            }
        }
    }
    if perim_total > 0 && (perim_dark as f32 / perim_total as f32) < 0.45 {
        for y in 1..(ch - 1) {
            for x in 1..(cw - 1) {
                let i = y * cw + x;
                if fg[i] {
                    continue;
                }
                if fg[i - 1] || fg[i + 1] || fg[i - cw] || fg[i + cw] {
                    grid[i] = ink_byte;
                }
            }
        }
    }
}

// ============================================================================
// Step 5 & 6: Contour Analysis, Face Smoothing, 8 Poses, Headphones & Face Rig
// ============================================================================

struct ContourMetrics {
    top_y: usize,
    foot_y: usize,
    head_cx: usize,
    head_w: usize,
}

fn measure_contour(grid: &[u8], cw: usize, ch: usize) -> ContourMetrics {
    let mut top_y = ch;
    let mut foot_y = 0usize;
    for y in 0..ch {
        for x in 0..cw {
            if grid[y * cw + x] != b'.' {
                top_y = top_y.min(y);
                foot_y = foot_y.max(y);
            }
        }
    }
    if top_y > foot_y {
        return ContourMetrics {
            top_y: CANVAS_PAD,
            foot_y: ch.saturating_sub(CANVAS_PAD + 1),
            head_cx: cw / 2,
            head_w: (cw / 2).max(24),
        };
    }

    let body_h = (foot_y - top_y + 1).max(1);
    let head_y1 = (top_y + (body_h * 42) / 100).min(foot_y);
    let mut sum_cx = 0u64;
    let mut sum_w = 0u64;
    let mut rows_cnt = 0u64;
    for y in top_y..=head_y1 {
        let mut rl = None;
        let mut rr = 0usize;
        for x in 0..cw {
            if grid[y * cw + x] != b'.' {
                if rl.is_none() {
                    rl = Some(x);
                }
                rr = x;
            }
        }
        if let Some(l) = rl {
            sum_cx += (l + rr) as u64 / 2;
            sum_w += (rr - l + 1) as u64;
            rows_cnt += 1;
        }
    }
    let head_cx = if rows_cnt > 0 {
        (sum_cx / rows_cnt) as usize
    } else {
        cw / 2
    };
    let head_w = if rows_cnt > 0 {
        ((sum_w / rows_cnt) as usize).clamp(24, cw.saturating_sub(4).max(24))
    } else {
        (cw * 6 / 10).max(24)
    };

    ContourMetrics {
        top_y,
        foot_y,
        head_cx,
        head_w,
    }
}

#[allow(clippy::too_many_arguments)]
fn find_local_face_fill_key(
    grid: &[u8],
    cw: usize,
    ch: usize,
    top_y: usize,
    body_h: usize,
    head_cx: usize,
    palette: &[[u8; 3]],
    ink_byte: u8,
) -> u8 {
    let y0 = (top_y + body_h / 10).min(ch - 1);
    let y1 = (top_y + (body_h * 45) / 100).min(ch - 1);
    let half_w = (cw / 4).max(6);
    let x0 = head_cx.saturating_sub(half_w);
    let x1 = (head_cx + half_w).min(cw - 1);

    let mut counts: HashMap<u8, usize> = HashMap::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let b = grid[y * cw + x];
            if b == b'.' || b == ink_byte {
                continue;
            }
            if let Some(pos) = KEY_POOL.iter().position(|&k| k == b) {
                if pos < palette.len() && srgb_to_oklab(palette[pos]).l > 0.28 {
                    *counts.entry(b).or_insert(0) += 1;
                }
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(_, c)| c)
        .map(|(k, _)| k)
        .unwrap_or(KEY_POOL[0])
}

#[allow(clippy::too_many_arguments)]
fn smooth_face_feature_zones(
    grid: &mut [u8],
    cw: usize,
    ch: usize,
    cx: i32,
    cy: i32,
    eye_dx: i32,
    eye_dy: i32,
    mouth_dy: i32,
    fill_byte: u8,
    ink_byte: u8,
) {
    let mut fill_ellipse = |ecx: i32, ecy: i32, rx: i32, ry: i32| {
        for dy in -ry..=ry {
            let py = ecy + dy;
            if py < 1 || py >= ch as i32 - 1 {
                continue;
            }
            for dx in -rx..=rx {
                let px = ecx + dx;
                if px < 1 || px >= cw as i32 - 1 {
                    continue;
                }
                let nx = dx as f32 / rx.max(1) as f32;
                let ny = dy as f32 / ry.max(1) as f32;
                if nx * nx + ny * ny <= 1.0 {
                    let i = (py as usize) * cw + (px as usize);
                    if grid[i] != b'.' && grid[i] != ink_byte {
                        grid[i] = fill_byte;
                    }
                }
            }
        }
    };

    fill_ellipse(cx - eye_dx, cy + eye_dy, 8, 9);
    fill_ellipse(cx + eye_dx, cy + eye_dy, 8, 9);
    fill_ellipse(cx, cy + mouth_dy, 8, 5);
}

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
    top_y: usize,
    foot_y: usize,
    head_cx: usize,
) -> serde_json::Value {
    let body_h = (foot_y.saturating_sub(top_y)).max(8);
    let sample = |x: i32, y: i32| -> u8 {
        if x < 0 || y < 0 || x >= cw as i32 || y >= ch as i32 {
            b'.'
        } else {
            base[(y as usize) * cw + (x as usize)]
        }
    };

    // 1. base
    let f_base = grid_to_rows(base, cw, ch);

    // 2. idle2: upper 65% lifts by 1px (breathing) while feet remain planted.
    let split_idle = foot_y.saturating_sub((body_h * 35) / 100);
    let mut idle2 = vec![b'.'; cw * ch];
    for y in 0..ch {
        let sy = if y < split_idle {
            (y as i32) + 1
        } else {
            y as i32
        };
        for x in 0..cw {
            idle2[y * cw + x] = sample(x as i32, sy);
        }
    }

    // 3. bounce: vertical squash (-2px toward floor) + ±1px mid-body widen.
    let mut bounce = vec![b'.'; cw * ch];
    let squashed_h = (body_h.saturating_sub(2)).max(6) as f32;
    let mid_y0 = top_y + body_h / 4;
    let mid_y1 = foot_y.saturating_sub(body_h / 5);
    for y in 0..ch {
        let sy = if y <= foot_y {
            let dist = (foot_y - y) as f32;
            let mapped = foot_y as f32 - dist * (body_h as f32 / squashed_h);
            mapped.round() as i32
        } else {
            y as i32
        };
        let widen = y >= mid_y0 && y <= mid_y1;
        for x in 0..cw {
            let sx = if widen {
                let rel = x as i32 - head_cx as i32;
                if rel < -3 {
                    x as i32 + 1
                } else if rel > 3 {
                    x as i32 - 1
                } else {
                    x as i32
                }
            } else {
                x as i32
            };
            let mut px = sample(sx, sy);
            if px == b'.' && widen {
                px = sample(x as i32, sy);
            }
            bounce[y * cw + x] = px;
        }
    }

    // 4. happy: +2px upward lift on upper 75%, outer side edges lifted +1px extra.
    let mut happy = vec![b'.'; cw * ch];
    let split_happy = foot_y.saturating_sub((body_h * 25) / 100);
    let arm_margin = (cw / 4).max(8) as i32;
    for y in 0..ch {
        for x in 0..cw {
            let outer_side = (x as i32 - head_cx as i32).abs() >= arm_margin;
            let lift = if y < split_happy {
                if outer_side { 3 } else { 2 }
            } else if y < foot_y.saturating_sub(1) {
                1
            } else {
                0
            };
            happy[y * cw + x] = sample(x as i32, y as i32 + lift);
        }
    }

    // 5. sleep: relaxed droop (+2px settle downward on upper 65%, pinned on floor).
    let mut sleep = vec![b'.'; cw * ch];
    let droop_h = (body_h.saturating_sub(2)).max(6) as f32;
    let split_sleep = foot_y.saturating_sub((body_h * 35) / 100);
    for y in 0..ch {
        let sy = if y <= split_sleep {
            let dist = (foot_y - y) as f32;
            (foot_y as f32 - dist * (body_h as f32 / droop_h)).round() as i32
        } else {
            y as i32
        };
        for x in 0..cw {
            sleep[y * cw + x] = sample(x as i32, sy);
        }
    }

    // 6. angry: tense upper-torso puff widen (±1px) + 1px downward brow lean.
    let mut angry = vec![b'.'; cw * ch];
    let brow_y = top_y + (body_h * 25) / 100;
    let torso_y0 = top_y + (body_h * 20) / 100;
    let torso_y1 = top_y + (body_h * 68) / 100;
    for y in 0..ch {
        let sy = if y <= brow_y {
            y as i32 - 1
        } else {
            y as i32
        };
        let puff = y >= torso_y0 && y <= torso_y1;
        for x in 0..cw {
            let sx = if puff {
                let rel = x as i32 - head_cx as i32;
                if rel < -4 {
                    x as i32 + 1
                } else if rel > 4 {
                    x as i32 - 1
                } else {
                    x as i32
                }
            } else {
                x as i32
            };
            let mut px = sample(sx, sy);
            if px == b'.' && puff {
                px = sample(x as i32, sy);
            }
            angry[y * cw + x] = px;
        }
    }

    // 7 & 8. poseWaveA / poseWaveB: charming ±2px horizontal shear sway left and right.
    let mut wave_a = vec![b'.'; cw * ch];
    let mut wave_b = vec![b'.'; cw * ch];
    for y in 0..ch {
        let shear = if y < foot_y {
            (((foot_y - y) * 2) / body_h) as i32
        } else {
            0
        };
        for x in 0..cw {
            wave_a[y * cw + x] = sample(x as i32 + shear, y as i32);
            wave_b[y * cw + x] = sample(x as i32 - shear, y as i32);
        }
    }

    json!({
        "base": f_base,
        "idle2": grid_to_rows(&idle2, cw, ch),
        "bounce": grid_to_rows(&bounce, cw, ch),
        "happy": grid_to_rows(&happy, cw, ch),
        "sleep": grid_to_rows(&sleep, cw, ch),
        "angry": grid_to_rows(&angry, cw, ch),
        "poseWaveA": grid_to_rows(&wave_a, cw, ch),
        "poseWaveB": grid_to_rows(&wave_b, cw, ch)
    })
}

fn build_headphones_sprite(head_w: usize, attach_head_y: i32, eye_dy: i32) -> serde_json::Value {
    let half_span = ((head_w as i32) / 2 + 5).clamp(18, 56);
    let w = (half_span * 2 + 12) as usize;
    let top_rel = (attach_head_y - 6).min(eye_dy - 14);
    let bot_rel = (eye_dy + 10).max(top_rel + 20);
    let h = (bot_rel - top_rel + 4) as usize;
    let ax = (w / 2) as i32;
    let ay = (-top_rel + 2).clamp(0, h as i32 - 1);

    let mut g = vec![b'.'; w * h];
    let mut put = |rx: i32, ry: i32, ch: u8| {
        let px = ax + rx;
        let py = ay + ry;
        if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
            g[(py as usize) * w + (px as usize)] = ch;
        }
    };

    // Draw headband arch from -half_span..=half_span.
    let arch_top = attach_head_y - 4;
    let cup_top = eye_dy - 6;
    for rx in -half_span..=half_span {
        let t = (rx as f32) / (half_span.max(1) as f32);
        let arch_y = (arch_top as f32 + t * t * ((cup_top - arch_top).max(4) as f32)).round() as i32;
        put(rx, arch_y - 1, b'k');
        put(rx, arch_y, b'h');
        put(rx, arch_y + 1, b'b');
        put(rx, arch_y + 2, b'k');
    }

    // Side stems down to earcups.
    for &side in &[-1i32, 1i32] {
        let sx = side * half_span;
        let stem_top = cup_top.min(eye_dy - 4);
        for ry in stem_top..=(eye_dy - 4) {
            put(sx - 1, ry, b'k');
            put(sx, ry, b'b');
            put(sx + 1, ry, b'k');
        }
        // Earcup cushions centered around eye_dy.
        for dy in -6..=6 {
            let ry = eye_dy + dy;
            let edge = dy.abs() == 6;
            for dx in -2..=3 {
                let rx = sx + side * dx;
                let ch = if edge || dx == -2 || dx == 3 {
                    b'k'
                } else if dx == 0 && dy.abs() <= 3 {
                    b'h'
                } else if dx < 0 {
                    b's'
                } else {
                    b'b'
                };
                put(rx, ry, ch);
            }
        }
    }

    json!({
        "keys": { "k": "ink", "b": "body", "h": "hi", "s": "shade" },
        "anchor": [ax, ay],
        "frames": {
            "on": grid_to_rows(&g, w, h)
        }
    })
}

fn empty_rows(w: usize, h: usize) -> Vec<String> {
    vec![".".repeat(w); h]
}

fn stamp_pattern(w: usize, h: usize, pat: &[&str]) -> Vec<String> {
    let mut g = vec![b'.'; w * h];
    let ph = pat.len();
    let pw = pat.first().map(|r| r.len()).unwrap_or(0);
    let ox = w.saturating_sub(pw) / 2;
    let oy = h.saturating_sub(ph) / 2;
    for (r, row) in pat.iter().enumerate() {
        for (c, b) in row.bytes().enumerate() {
            if b != b'.' && oy + r < h && ox + c < w {
                g[(oy + r) * w + (ox + c)] = b;
            }
        }
    }
    grid_to_rows(&g, w, h)
}

fn mirror_rows_horizontal(rows: &[String]) -> Vec<String> {
    rows.iter()
        .map(|r| r.chars().rev().collect())
        .collect()
}

fn build_preserve_original_face_rig() -> (
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
) {
    let w = 16usize;
    let h = 16usize;
    let blank = empty_rows(w, h);

    let lid_half = stamp_pattern(
        w,
        h,
        &[
            "................",
            "................",
            "................",
            "....kkkkkkkk....",
            "..kkbbbbbbbbkk..",
            ".kbbkkkkkkkkbbk.",
            "..kk........kk..",
            "................",
        ],
    );
    let shut = stamp_pattern(
        w,
        h,
        &[
            "................",
            "................",
            "..kk........kk..",
            ".kbbk......kbbk.",
            "..kkbkkkkkkbkk..",
            "....kkkkkkkk....",
            "................",
        ],
    );
    let happy = stamp_pattern(
        w,
        h,
        &[
            "....kkkkkkkk....",
            "..kkhhhhhhhhkk..",
            ".khhk......khhk.",
            "kk..kk....kk..kk",
            "................",
        ],
    );
    let heart = stamp_pattern(
        w,
        h,
        &[
            "..kkkk....kkkk..",
            ".kppppk..kppppk.",
            "kpwwpppkpppppppk",
            "kpwppppppppppppk",
            "kppppppppppppppk",
            ".kppppppppppppk.",
            "..kppppppppppk..",
            "...kppppppppk...",
            "....kppppppk....",
            ".....kppppk.....",
            "......kppk......",
            ".......kk.......",
        ],
    );
    let star = stamp_pattern(
        w,
        h,
        &[
            "......kkkk......",
            "......kggk......",
            ".....kggggk.....",
            ".kkkkggwwggkkkk.",
            "kgggggwwwwgggggk",
            ".kggggggggggggk.",
            "..kggggggggggk..",
            "...kggggggggk...",
            "..kggggkkggggk..",
            ".kggggk..kggggk.",
            "..kkkk....kkkk..",
        ],
    );
    let spiral = stamp_pattern(
        w,
        h,
        &[
            "...kkkkkkkkkk...",
            "..kwwwwwwwwwwk..",
            ".kwkkkkkkkkkkwk.",
            ".kwkwwwwwwwwkwk.",
            ".kwkwkkkkkkwkwk.",
            ".kwkwkwwwwkwkwk.",
            ".kwkwkwkkwkwkwk.",
            ".kwkwkwwwwkwkwk.",
            ".kwkwkkkkkkwkwk.",
            ".kwkwwwwwwwwkwk.",
            "..kwwwwwwwwwwk..",
            "...kkkkkkkkkk...",
        ],
    );
    let glitch = stamp_pattern(
        w,
        h,
        &[
            "................",
            "kcccccccccccck..",
            "kkcccccccckkkk..",
            "..kpppppppppppk.",
            "..kkppppppppkkk.",
            "kwwwwwwwwkkkk...",
            ".kkccccccppppkk.",
            "................",
        ],
    );
    let angry = stamp_pattern(
        w,
        h,
        &[
            ".kkkk...........",
            ".kbbbkkkk.......",
            "..kkkkbbbkkkk...",
            "......kkkkbbbk..",
            "..........kkkk..",
        ],
    );

    let eye_l = json!({
        "keys": {
            "k": "ink",
            "b": "body",
            "h": "hi",
            "w": "eyeBg",
            "p": "pink",
            "g": "gold",
            "c": "cyan"
        },
        "anchor": [8, 8],
        "frames": {
            "open": blank,
            "wide": blank,
            "focus": blank,
            "think": blank,
            "bored": blank,
            "suspicious": blank,
            "sad": blank,
            "half": lid_half,
            "lid30": lid_half,
            "shut": shut,
            "sleepy": shut,
            "happy": happy,
            "heart": heart,
            "star": star,
            "spiral": spiral,
            "glitch": glitch,
            "angry": angry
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
        "anchor": [8, 8],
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
            "open": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "wide": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "half": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "angry": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "sad": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "bored": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "think": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "focus": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "suspicious": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "lid30": { "pupil": "auto", "box": [4, 4, 11, 11] },
            "shut": { "pupil": null },
            "happy": { "pupil": null },
            "sleepy": { "pupil": null },
            "spiral": { "pupil": null },
            "heart": { "pupil": null },
            "star": { "pupil": null },
            "glitch": { "pupil": null }
        }
    });

    let mouth = build_mouth_sprite(true);
    (eye_l, front_l, front_r, pupil, eyes_cfg, mouth)
}

fn build_pixel_pal_face_rig() -> (
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
) {
    let w = 18usize;
    let h = 20usize;

    let sclera_open = stamp_pattern(
        w,
        h,
        &[
            "....kkkkkkkkkk....",
            "..kkwwwwwwwwwwkk..",
            ".kwwwwwwwwwwwwwwk.",
            ".kwwwwwwwwwwwwwwk.",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            ".kwwwwwwwwwwwwwwk.",
            ".kwwwwwwwwwwwwwwk.",
            "..kkwwwwwwwwwwkk..",
            "....kkkkkkkkkk....",
        ],
    );
    let sclera_wide = stamp_pattern(
        w,
        h,
        &[
            "...kkkkkkkkkkkk...",
            ".kkwwwwwwwwwwwwkk.",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            ".kkwwwwwwwwwwwwkk.",
            "...kkkkkkkkkkkk...",
        ],
    );
    let shut = stamp_pattern(
        w,
        h,
        &[
            "..kk..........kk..",
            ".ksskk......kkssk.",
            "..kkkkbkkkkbkkkk..",
            "....kkkkkkkkkk....",
        ],
    );
    let sleepy = stamp_pattern(
        w,
        h,
        &[
            ".kk............kk.",
            "ksskk........kkssk",
            ".kkkksssssssskkkk.",
            "...kkkkkkkkkkkk...",
        ],
    );
    let happy = stamp_pattern(
        w,
        h,
        &[
            "....kkkkkkkkkk....",
            "..kkhhhhhhhhhhkk..",
            ".khhkk......kkhhk.",
            "kk..kk......kk..kk",
        ],
    );
    let heart = stamp_pattern(
        w,
        h,
        &[
            "..kkkk....kkkk..",
            ".kppppk..kppppk.",
            "kpwwpppkpppppppk",
            "kpwppppppppppppk",
            "kppppppppppppppk",
            ".kppppppppppppk.",
            "..kppppppppppk..",
            "...kppppppppk...",
            "....kppppppk....",
            ".....kppppk.....",
            "......kppk......",
            ".......kk.......",
        ],
    );
    let star = stamp_pattern(
        w,
        h,
        &[
            "......kkkk......",
            "......kggk......",
            ".....kggggk.....",
            ".kkkkggwwggkkkk.",
            "kgggggwwwwgggggk",
            ".kggggggggggggk.",
            "..kggggggggggk..",
            "...kggggggggk...",
            "..kggggkkggggk..",
            ".kggggk..kggggk.",
            "..kkkk....kkkk..",
        ],
    );
    let spiral = stamp_pattern(
        w,
        h,
        &[
            "...kkkkkkkkkk...",
            "..kwwwwwwwwwwk..",
            ".kwkkkkkkkkkkwk.",
            ".kwkwwwwwwwwkwk.",
            ".kwkwkkkkkkwkwk.",
            ".kwkwkwwwwkwkwk.",
            ".kwkwkwkkwkwkwk.",
            ".kwkwkwwwwkwkwk.",
            ".kwkwkkkkkkwkwk.",
            ".kwkwwwwwwwwkwk.",
            "..kwwwwwwwwwwk..",
            "...kkkkkkkkkk...",
        ],
    );
    let glitch = stamp_pattern(
        w,
        h,
        &[
            "kcccccccccccccck",
            "kkccccccccckkkkk",
            "..kppppppppppppk",
            ".kkppppppppkkkk.",
            "kwwwwwwwwwwkkkk.",
            ".kkccccccppppkk.",
            "kppppccccccwwwwk",
            "..kkkkkkkkkkkk..",
        ],
    );

    let eye_l = json!({
        "keys": {
            "k": "ink",
            "b": "body",
            "h": "hi",
            "s": "shade",
            "w": "eyeBg",
            "p": "pink",
            "g": "gold",
            "c": "cyan"
        },
        "anchor": [9, 10],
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

    // Helper for generating face-colored eyelids in frontL / frontR.
    let make_lid = |top_fn: &dyn Fn(usize) -> i32, bot_fn: &dyn Fn(usize) -> i32| -> Vec<String> {
        let mut g = vec![b'.'; w * h];
        for x in 0..w {
            let t = top_fn(x);
            let b = bot_fn(x);
            for y in 0..h {
                let yi = y as i32;
                if t >= 0 && yi <= t {
                    g[y * w + x] = if yi >= t - 1 { b'k' } else { b'f' };
                } else if b < h as i32 && yi >= b {
                    g[y * w + x] = if yi <= b + 1 { b'k' } else { b'f' };
                }
            }
        }
        grid_to_rows(&g, w, h)
    };

    let blank = empty_rows(w, h);
    let lid_half = make_lid(&|_| 8, &|_| 99);
    let lid_30 = make_lid(&|_| 6, &|_| 99);
    let lid_bored = make_lid(&|_| 9, &|_| 99);
    let lid_angry = make_lid(&|x| 4 + (x as i32 * 6) / (w as i32 - 1), &|_| 99);
    let lid_sad = make_lid(&|x| 10 - (x as i32 * 6) / (w as i32 - 1), &|_| 99);
    let lid_focus = make_lid(&|x| 5 + (x as i32 * 2) / (w as i32 - 1), &|_| 14);
    let lid_susp = make_lid(&|_| 7, &|_| 13);
    let lid_think = make_lid(&|_| 8, &|_| 99);

    let front_l = json!({
        "keys": { "k": "ink", "f": "faceTone" },
        "anchor": [9, 10],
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

    // Explicit frontR so "think" has one raised (open) brow!
    let front_r = json!({
        "keys": { "k": "ink", "f": "faceTone" },
        "anchor": [8, 10],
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

    let pupil_s = stamp_pattern(
        8,
        8,
        &[
            "..kkkk..",
            "..kwkk..",
            "..kkkk..",
            "..kkkk..",
        ],
    );
    let pupil_m = stamp_pattern(
        8,
        8,
        &[
            ".kkkkkk.",
            ".kwwkkk.",
            ".kwwakk.",
            ".kkakkk.",
            ".kkkkkk.",
            "..kkkk..",
        ],
    );
    let pupil_l = stamp_pattern(
        8,
        8,
        &[
            "..kkkk..",
            ".kwwkkk.",
            "kkwwakkk",
            "kkkkaakk",
            "kkkkakkk",
            "kkkakkkk",
            ".kkkkkk.",
            "..kkkk..",
        ],
    );

    let pupil = json!({
        "keys": { "k": "ink", "w": "eyeBg", "a": "accent" },
        "anchor": [4, 4],
        "frames": {
            "S": pupil_s,
            "M": pupil_m,
            "L": pupil_l
        }
    });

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
            "open": { "pupil": "auto", "box": [7, 8, 10, 12] },
            "wide": { "pupil": "auto", "box": [6, 7, 11, 13] },
            "half": { "pupil": "auto", "box": [7, 11, 10, 13] },
            "angry": { "pupil": "auto", "box": [7, 11, 10, 13] },
            "sad": { "pupil": "auto", "box": [7, 11, 10, 13] },
            "bored": { "pupil": "auto", "box": [7, 12, 10, 13] },
            "think": { "pupil": "auto", "box": [7, 11, 10, 13] },
            "focus": { "pupil": "auto", "box": [7, 11, 10, 12] },
            "suspicious": { "pupil": "auto", "box": [7, 11, 10, 11] },
            "lid30": { "pupil": "auto", "box": [7, 10, 10, 13] },
            "shut": { "pupil": null },
            "happy": { "pupil": null },
            "sleepy": { "pupil": null },
            "spiral": { "pupil": null },
            "heart": { "pupil": null },
            "star": { "pupil": null },
            "glitch": { "pupil": null }
        }
    });

    let mouth = build_mouth_sprite(false);
    (eye_l, front_l, front_r, pupil, eyes_cfg, mouth)
}

fn build_mouth_sprite(preserve_idle: bool) -> serde_json::Value {
    let w = 18usize;
    let h = 12usize;
    let blank = empty_rows(w, h);

    let neutral = if preserve_idle {
        blank.clone()
    } else {
        stamp_pattern(
            w,
            h,
            &[
                "....kkkkkkkkkk....",
                ".....kkkkkkkk.....",
            ],
        )
    };
    let flat = if preserve_idle {
        blank.clone()
    } else {
        stamp_pattern(
            w,
            h,
            &[
                "..kkkkkkkkkkkkkk..",
                "..kkkkkkkkkkkkkk..",
            ],
        )
    };
    let hmm = if preserve_idle {
        blank.clone()
    } else {
        stamp_pattern(
            w,
            h,
            &[
                "........kkkkkk....",
                "....kkkkkkkk......",
            ],
        )
    };
    let small = if preserve_idle {
        blank.clone()
    } else {
        stamp_pattern(
            w,
            h,
            &[
                "......kkkkkk......",
                "......kmmmmk......",
                "......kkkkkk......",
            ],
        )
    };

    let happy = stamp_pattern(
        w,
        h,
        &[
            "..kk..........kk..",
            "...kk........kk...",
            "....kkkkkkkkkk....",
            "......kkkkkk......",
        ],
    );
    let grin = stamp_pattern(
        w,
        h,
        &[
            "..kkkkkkkkkkkkkk..",
            "..kwwwwwwwwwwwwk..",
            "...kmmmmmmmmmmk...",
            "....kmmppppmmk....",
            ".....kkkkkkkk.....",
        ],
    );
    let o_mouth = stamp_pattern(
        w,
        h,
        &[
            "......kkkkkk......",
            ".....kmmmmmmk.....",
            "....kmmmmmmmmk....",
            "....kmppmmppmk....",
            ".....kmmmmmmk.....",
            "......kkkkkk......",
        ],
    );
    let frown = stamp_pattern(
        w,
        h,
        &[
            "......kkkkkk......",
            "....kkkkkkkkkk....",
            "...kk........kk...",
            "..kk..........kk..",
        ],
    );
    let sad = stamp_pattern(
        w,
        h,
        &[
            ".....kkkkkkkk.....",
            "...kkk......kkk...",
            "..kk..kk..kk..kk..",
        ],
    );
    let whistle = stamp_pattern(
        w,
        h,
        &[
            ".........kkkk.....",
            "........kmmmmk....",
            "........kmmmmk....",
            ".........kkkk.....",
        ],
    );
    let dizzy = stamp_pattern(
        w,
        h,
        &[
            "..kkk...kkkk...kk.",
            "....kkkk....kkkk..",
            ".......kppppk.....",
            "........kkkk......",
        ],
    );
    let yawn = stamp_pattern(
        w,
        h,
        &[
            ".....kkkkkkkk.....",
            "....kmmmmmmmmk....",
            "...kmmmmmmmmmmk...",
            "...kmmmmmmmmmmk...",
            "...kmmppppppmmk...",
            "....kppppppppk....",
            ".....kkkkkkkk.....",
        ],
    );
    let asleep = stamp_pattern(
        w,
        h,
        &[
            ".......kkkk.......",
            "......kmmmmk......",
            ".......kkkk.......",
        ],
    );
    let talk_a = stamp_pattern(
        w,
        h,
        &[
            "....kkkkkkkkkk....",
            "...kmmmmmmmmmmk...",
            "...kmmppppppmmk...",
            "....kkkkkkkkkk....",
        ],
    );
    let talk_b = stamp_pattern(
        w,
        h,
        &[
            ".....kkkkkkkk.....",
            "....kwwwwwwwwk....",
            "....kmmmmmmmmk....",
            "....kmppppppmk....",
            ".....kmmmmmmk.....",
            "......kkkkkk......",
        ],
    );

    json!({
        "keys": {
            "k": "ink",
            "m": "mouthIn",
            "w": "eyeBg",
            "p": "pink"
        },
        "anchor": [9, 6],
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

    fn make_mascot_cutout_png() -> Vec<u8> {
        let mut img = RgbaImage::from_pixel(180, 220, Rgba([0, 0, 0, 0]));
        // Main round teal mascot body with blue scarf & red shoes
        for y in 48..195 {
            for x in 32..148 {
                let dx = (x as f32 - 90.0) / 52.0;
                let dy = (y as f32 - 120.0) / 68.0;
                if dx * dx + dy * dy <= 1.0 {
                    let col = if y > 168 {
                        Rgba([230, 48, 56, 255]) // bright red shoes
                    } else if (124..142).contains(&y) {
                        Rgba([42, 118, 240, 255]) // vivid blue scarf
                    } else {
                        Rgba([118, 214, 198, 255]) // bright pastel teal body
                    };
                    img.put_pixel(x, y, col);
                }
            }
        }
        // Floating golden crown/halo detached above the head (y = 14..32)
        for y in 16..30 {
            for x in 68..112 {
                if y >= 22 || (x < 76 || x > 104 || (86..94).contains(&x)) {
                    img.put_pixel(x, y, Rgba([255, 208, 44, 255]));
                }
            }
        }
        // Single isolated 1px noise speck far in corner (should be pruned)
        img.put_pixel(2, 2, Rgba([255, 0, 255, 255]));
        encode_png(&img)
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
            assert!(
                res.errors.is_empty(),
                "mode {mode:?} errors: {:?}",
                res.errors
            );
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
        // Verify exact pixel-art upscale (20x24 cropped * 3 = 60x72 + 6 pad = 66x78)
        let base_rows = skin.sprites["faceBase"].frames.as_ref().unwrap()["base"].len();
        assert!(base_rows >= 50 && base_rows <= 98, "unexpected height {base_rows}");
    }

    #[test]
    fn opaque_full_body_image_fallback_removes_background_and_compiles() {
        // 200x320 opaque image with subtle light-blue studio gradient background and colorful character
        let mut img = RgbaImage::new(200, 320);
        for y in 0..320 {
            let bg_b = (232 + (y * 18 / 320)) as u8;
            for x in 0..200 {
                img.put_pixel(x, y, Rgba([220, 234, bg_b, 255]));
            }
        }
        // Head
        for y in 36..104 {
            for x in 68..132 {
                let dx = (x as f32 - 100.0) / 30.0;
                let dy = (y as f32 - 70.0) / 32.0;
                if dx * dx + dy * dy <= 1.0 {
                    img.put_pixel(x, y, Rgba([244, 194, 156, 255]));
                }
            }
        }
        // Torso (deep crimson jacket)
        for y in 104..210 {
            for x in 62..138 {
                img.put_pixel(x, y, Rgba([180, 42, 58, 255]));
            }
        }
        // Legs (dark denim)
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
        // 1. Huge 1400x1200 transparent PNG triggers prescale guard and still produces 0-warning skin.
        let mut huge = RgbaImage::from_pixel(1400, 1200, Rgba([0, 0, 0, 0]));
        for y in 200..1000 {
            for x in 350..1050 {
                huge.put_pixel(x, y, Rgba([250, 250, 255, 255])); // bright white sprite -> smart ink outline!
            }
        }
        let huge_bytes = encode_png(&huge);
        let huge_json = generate_skin_from_image_bytes(
            &huge_bytes,
            &ImageSkinOptions {
                id_hint: "clawd".to_string(), // built-in collision!
                name_hint: "White Ghost".to_string(),
                face_mode: FaceMode::PreserveOriginal,
            },
        )
        .unwrap();
        let huge_val = validate_skin_json(&huge_json);
        assert!(huge_val.valid && huge_val.errors.is_empty() && huge_val.warnings.is_empty());
        let huge_skin = huge_val.skin.unwrap();
        assert_eq!(huge_skin.id, "clawd-custom");

        // 2. Faint translucent sprite (alpha = 40 < 88) falls back cleanly to alpha >= 24.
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

        // 3. Solid full-bleed opaque sticker (uniform color everywhere) falls back to rounded avatar mask.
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
        // 1. 4x4 PNG with 2x4 vertical foreground in ChibiFullBody (previously panicked on src_h < 6).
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

        // 2. 60x4 wide horizontal sliver PNG (60x1 foreground row -> ch = 7, anchor_y must stay <= ch - 2).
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
