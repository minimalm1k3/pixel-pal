//! Pure-CPU retro pixel-art PNG card renderers (Windows & macOS, zero Direct2D/OS deps):
//! 1. Pico-8 Style PNG Skin Trading Card (`360x460`) with embedded `"pixelpal-skin"` `tEXt` chunk.
//! 2. "Pixel Wrapped / Чек дня" Daily Summary Card (`420x520`) for clipboard sharing.

use crate::daily_stats::format_duration;
use crate::i18n::Lang;
use crate::skin_engine::{
    render_skin, CompiledSkin, CompanionMood, EquippedSlots, PixelStage, RenderState, Rgba,
};

pub const SKIN_CARD_W: usize = 360;
pub const SKIN_CARD_H: usize = 460;
pub const WRAPPED_CARD_W: usize = 420;
pub const WRAPPED_CARD_H: usize = 520;

#[derive(Clone, Debug)]
pub struct DailyWrappedInput {
    pub lang: Lang,
    pub date_label: String,
    pub skin_name: String,
    pub work_sec: u64,
    pub rest_sec: u64,
    pub breaks: u32,
    pub top_activity: String,
    pub peak_cpm: u32,
    pub avg_cpm: u32,
    pub night_work_sec: u64,
    pub smoke_enabled: bool,
    pub smoke_smoked: u32,
    pub smoke_limit: u32,
    pub smoke_skipped: u32,
}

// ============================================================================
// Crisp 5x7 Pixel Bitmap Font (ASCII + Full Russian Cyrillic А-Я, Ё)
// ============================================================================

fn glyph_5x7(ch: char) -> [u8; 7] {
    let u = match ch {
        'a'..='z' => ch.to_ascii_uppercase(),
        'а'..='я' => char::from_u32(ch as u32 - 0x20).unwrap_or(ch),
        'ё' => 'Ё',
        '—' | '–' => '-',
        '«' | '»' => '"',
        other => other,
    };
    match u {
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '"' => [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000],
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        '%' => [0b11001, 0b11010, 0b00100, 0b01000, 0b10110, 0b00110, 0b00000],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '\'' => [0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '*' | '★' => [0b00100, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0b00100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '•' => [0b00000, 0b00000, 0b01110, 0b01110, 0b01110, 0b00000, 0b00000],
        '/' => [0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b00000],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        ';' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b00100, 0b01000],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        '?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
        '@' => [0b01110, 0b10001, 0b10111, 0b10101, 0b10110, 0b10000, 0b01110],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        // Latin A-Z
        'A' | 'А' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' | 'В' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' | 'С' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' | 'Е' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' | 'Н' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' | 'К' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' | 'М' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' | 'О' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' | 'Р' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' | 'Т' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' | 'Х' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        // Distinct Russian Cyrillic glyphs (А, В, Е, К, М, Н, О, Р, С, Т, Х shared above)
        'Б' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Г' => [0b11111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000],
        'Д' => [0b00110, 0b01010, 0b01010, 0b01010, 0b01010, 0b11111, 0b10001],
        'Ё' => [0b01010, 0b00000, 0b11111, 0b10000, 0b11110, 0b10000, 0b11111],
        'Ж' => [0b10101, 0b10101, 0b01110, 0b00100, 0b01110, 0b10101, 0b10101],
        'З' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        'И' => [0b10001, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b10001],
        'Й' => [0b01110, 0b00000, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001],
        'Л' => [0b00111, 0b01001, 0b01001, 0b01001, 0b01001, 0b01001, 0b10001],
        'П' => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001],
        'У' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'Ф' => [0b00100, 0b01110, 0b10101, 0b10101, 0b01110, 0b00100, 0b00100],
        'Ц' => [0b10010, 0b10010, 0b10010, 0b10010, 0b10010, 0b11111, 0b00001],
        'Ч' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b00001],
        'Ш' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111],
        'Щ' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111, 0b00001],
        'Ъ' => [0b11000, 0b01000, 0b01000, 0b01110, 0b01001, 0b01001, 0b01110],
        'Ы' => [0b10001, 0b10001, 0b10001, 0b11101, 0b10101, 0b10101, 0b11101],
        'Ь' => [0b10000, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Э' => [0b01110, 0b10001, 0b00001, 0b00111, 0b00001, 0b10001, 0b01110],
        'Ю' => [0b10010, 0b10101, 0b10101, 0b11101, 0b10101, 0b10101, 0b10010],
        'Я' => [0b01111, 0b10001, 0b10001, 0b01111, 0b00101, 0b01001, 0b10001],
        _ => [0b01110, 0b10001, 0b00010, 0b00100, 0b00000, 0b00100, 0b00000],
    }
}

struct Canvas {
    w: usize,
    h: usize,
    /// Straight RGBA8 pixels.
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, fill: Rgba) -> Self {
        let mut rgba = vec![0u8; w * h * 4];
        for px in rgba.chunks_exact_mut(4) {
            px[0] = fill.0;
            px[1] = fill.1;
            px[2] = fill.2;
            px[3] = fill.3;
        }
        Self { w, h, rgba }
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, col: Rgba) {
        if col.3 == 0 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let idx = (y as usize * self.w + x as usize) * 4;
        if col.3 == 255 {
            self.rgba[idx] = col.0;
            self.rgba[idx + 1] = col.1;
            self.rgba[idx + 2] = col.2;
            self.rgba[idx + 3] = 255;
            return;
        }
        let sa = col.3 as u32;
        let inv = 255 - sa;
        self.rgba[idx] = ((col.0 as u32 * sa + self.rgba[idx] as u32 * inv + 127) / 255) as u8;
        self.rgba[idx + 1] =
            ((col.1 as u32 * sa + self.rgba[idx + 1] as u32 * inv + 127) / 255) as u8;
        self.rgba[idx + 2] =
            ((col.2 as u32 * sa + self.rgba[idx + 2] as u32 * inv + 127) / 255) as u8;
        self.rgba[idx + 3] = 255;
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: Rgba) {
        if w <= 0 || h <= 0 || col.3 == 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_px(px, py, col);
            }
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, thickness: i32, col: Rgba) {
        let t = thickness.max(1);
        self.fill_rect(x, y, w, t, col);
        self.fill_rect(x, y + h - t, w, t, col);
        self.fill_rect(x, y, t, h, col);
        self.fill_rect(x + w - t, y, t, h, col);
    }

    fn measure_text(text: &str, scale: i32) -> i32 {
        let count = text.chars().count() as i32;
        if count == 0 {
            0
        } else {
            count * 6 * scale - scale
        }
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        scale: i32,
        col: Rgba,
        shadow: Option<Rgba>,
    ) {
        let s = scale.max(1);
        let mut cx = x;
        for ch in text.chars() {
            let rows = glyph_5x7(ch);
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits & (1 << (4 - rx))) != 0 {
                        let px = cx + rx * s;
                        let py = y + ry as i32 * s;
                        if let Some(sh) = shadow {
                            self.fill_rect(px + s, py + s, s, s, sh);
                        }
                        self.fill_rect(px, py, s, s, col);
                    }
                }
            }
            cx += 6 * s;
        }
    }

    fn draw_text_centered(
        &mut self,
        text: &str,
        box_x: i32,
        box_w: i32,
        y: i32,
        scale: i32,
        col: Rgba,
        shadow: Option<Rgba>,
    ) {
        let tw = Self::measure_text(text, scale);
        let tx = box_x + (box_w - tw) / 2;
        self.draw_text(text, tx, y, scale, col, shadow);
    }

    fn draw_text_right(
        &mut self,
        text: &str,
        right_x: i32,
        y: i32,
        scale: i32,
        col: Rgba,
        shadow: Option<Rgba>,
    ) {
        let tw = Self::measure_text(text, scale);
        self.draw_text(text, right_x - tw, y, scale, col, shadow);
    }

    /// Blits the non-transparent bounding box of `stage` centered inside `(box_x, box_y, box_w, box_h)`
    /// using crisp integer nearest-neighbor scaling (up to `max_scale`, e.g. 3x).
    fn blit_stage_centered(
        &mut self,
        stage: &PixelStage,
        box_x: i32,
        box_y: i32,
        box_w: i32,
        box_h: i32,
        max_scale: i32,
    ) {
        let mut min_x = stage.width as i32;
        let mut max_x = -1i32;
        let mut min_y = stage.height as i32;
        let mut max_y = -1i32;
        for y in 0..stage.height as i32 {
            for x in 0..stage.width as i32 {
                if stage.pixels[y as usize * stage.width + x as usize].3 > 0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        if max_x < min_x || max_y < min_y {
            return;
        }
        let bw = (max_x - min_x + 1).max(1);
        let bh = (max_y - min_y + 1).max(1);
        let scale = (box_w / bw).min(box_h / bh).clamp(1, max_scale.max(1));
        let draw_w = bw * scale;
        let draw_h = bh * scale;
        let ox = box_x + (box_w - draw_w) / 2;
        let oy = box_y + (box_h - draw_h) / 2;

        for sy in min_y..=max_y {
            for sx in min_x..=max_x {
                let px = stage.pixels[sy as usize * stage.width + sx as usize];
                if px.3 == 0 {
                    continue;
                }
                self.fill_rect(
                    ox + (sx - min_x) * scale,
                    oy + (sy - min_y) * scale,
                    scale,
                    scale,
                    px,
                );
            }
        }
    }

    fn to_bgra(&self) -> Vec<u8> {
        let mut bgra = Vec::with_capacity(self.rgba.len());
        for px in self.rgba.chunks_exact(4) {
            bgra.push(px[2]);
            bgra.push(px[1]);
            bgra.push(px[0]);
            bgra.push(px[3]);
        }
        bgra
    }

    fn to_png(&self, text_chunk: Option<(&str, &str)>) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if let Some((kw, val)) = text_chunk {
                enc.add_text_chunk(kw.to_string(), val.to_string())
                    .map_err(|e| format!("PNG text chunk error: {e}"))?;
            }
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|e| e.to_string())?;
        }
        Ok(out)
    }
}

/// Escapes any non-ASCII codepoints into JSON `\uXXXX` sequences so the payload is pure
/// ASCII/Latin-1 and always encodes into a standard PNG `tEXt` chunk cleanly.
fn escape_json_to_ascii(raw_json: &str) -> String {
    let mut out = String::with_capacity(raw_json.len());
    for ch in raw_json.chars() {
        if ch.is_ascii() {
            out.push(ch);
        } else {
            let mut units = [0u16; 2];
            for u in ch.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{:04x}", u));
            }
        }
    }
    out
}

fn fit_chars(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        text.to_string()
    } else if max_chars > 1 {
        let mut s: String = chars[..max_chars - 1].iter().collect();
        s.push('.');
        s
    } else {
        chars[..max_chars].iter().collect()
    }
}

// ============================================================================
// 1. Pico-8 Style PNG Skin Trading Card (360x460 + "pixelpal-skin" tEXt chunk)
// ============================================================================

pub fn encode_skin_trading_card_png(
    raw_json: &str,
    compiled: &CompiledSkin,
) -> Result<Vec<u8>, String> {
    let accent = compiled
        .skin
        .accent
        .as_deref()
        .and_then(Rgba::from_hex)
        .unwrap_or(Rgba(0x38, 0xbd, 0xf8, 255));
    let bg = Rgba(0x0b, 0x10, 0x20, 255);
    let panel = Rgba(0x13, 0x1b, 0x30, 255);
    let stage_bg = Rgba(0x0f, 0x17, 0x2a, 255);
    let border_dim = Rgba(0x33, 0x41, 0x55, 255);
    let ink = Rgba(0x05, 0x08, 0x12, 255);
    let white = Rgba(0xf1, 0xf5, 0xf9, 255);
    let muted = Rgba(0x94, 0xa3, 0xb8, 255);

    let mut c = Canvas::new(SKIN_CARD_W, SKIN_CARD_H, bg);
    let cw = SKIN_CARD_W as i32;
    let ch = SKIN_CARD_H as i32;

    // Outer double pixel frame
    c.stroke_rect(4, 4, cw - 8, ch - 8, 3, accent);
    c.stroke_rect(9, 9, cw - 18, ch - 18, 2, border_dim);
    // Corner pixel studs
    for &(sx, sy) in &[(13, 13), (cw - 19, 13), (13, ch - 19), (cw - 19, ch - 19)] {
        c.fill_rect(sx, sy, 6, 6, accent);
    }

    // Header bar
    c.fill_rect(20, 18, cw - 40, 24, panel);
    c.stroke_rect(20, 18, cw - 40, 24, 2, border_dim);
    c.draw_text("PIXEL PAL", 30, 26, 1, accent, Some(ink));
    let id_tag = fit_chars(&format!("#{}", compiled.skin.id), 22);
    c.draw_text_right(&id_tag, cw - 30, 26, 1, muted, None);

    // Stage showcase window
    let sx0 = 20;
    let sy0 = 50;
    let sw = cw - 40;
    let sh = 248;
    c.fill_rect(sx0, sy0, sw, sh, stage_bg);
    // Subtle retro pixel grid inside stage
    let grid_col = Rgba(0x1e, 0x29, 0x3b, 110);
    for gx in (sx0 + 16..sx0 + sw).step_by(16) {
        c.fill_rect(gx, sy0 + 2, 1, sh - 4, grid_col);
    }
    for gy in (sy0 + 16..sy0 + sh).step_by(16) {
        c.fill_rect(sx0 + 2, gy, sw - 4, 1, grid_col);
    }
    // Twinkling backdrop stars
    for &(px, py) in &[
        (sx0 + 24, sy0 + 22),
        (sx0 + sw - 28, sy0 + 30),
        (sx0 + 36, sy0 + sh - 32),
        (sx0 + sw - 34, sy0 + sh - 26),
    ] {
        c.fill_rect(px, py, 2, 2, accent.with_alpha(0.65));
    }
    c.stroke_rect(sx0, sy0, sw, sh, 2, accent);

    // Render happy pet sprite onto virtual stage & blit crisp 3x nearest-neighbor
    let mut stage = PixelStage::new();
    let rs = RenderState {
        mood: CompanionMood::Happy,
        body_frame: "happy",
        show_shadow: true,
        ..Default::default()
    };
    render_skin(&mut stage, compiled, &rs);
    c.blit_stage_centered(&stage, sx0 + 8, sy0 + 8, sw - 16, sh - 16, 3);

    // Character Name + Author
    let title = fit_chars(&compiled.skin.name, 22);
    let title_scale = if Canvas::measure_text(&title, 2) <= cw - 44 { 2 } else { 1 };
    let title_y = if title_scale == 2 { 312 } else { 316 };
    c.draw_text_centered(&title, 16, cw - 32, title_y, title_scale, white, Some(ink));

    let author_str = compiled
        .skin
        .author
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|a| format!("BY {}", fit_chars(a.trim(), 28)))
        .unwrap_or_else(|| "PIXEL PAL CHARACTER".to_string());
    c.draw_text_centered(&author_str, 16, cw - 32, 336, 1, muted, None);

    // Color palette swatches (deterministic sorted order, up to 12 swatches)
    let mut color_entries: Vec<(&String, &String)> = compiled.skin.colors.iter().collect();
    color_entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut swatches: Vec<Rgba> = color_entries
        .into_iter()
        .filter_map(|(_, hex)| Rgba::from_hex(hex))
        .take(12)
        .collect();
    if swatches.is_empty() {
        swatches.push(accent);
    }
    let sw_gap = 4;
    let sw_bar_w = cw - 48;
    let n = swatches.len() as i32;
    let sw_w = ((sw_bar_w - sw_gap * (n - 1)) / n.max(1)).clamp(12, 34);
    let total_sw_w = sw_w * n + sw_gap * (n - 1);
    let sw_x0 = (cw - total_sw_w) / 2;
    let sw_y = 356;
    for (i, col) in swatches.into_iter().enumerate() {
        let bx = sw_x0 + i as i32 * (sw_w + sw_gap);
        c.fill_rect(bx - 1, sw_y - 1, sw_w + 2, 20, ink);
        c.fill_rect(bx, sw_y, sw_w, 18, col);
        c.fill_rect(bx + 1, sw_y + 1, (sw_w - 2).max(1), 2, Rgba(255, 255, 255, 70));
    }

    // Motion & Style pills
    let style_lbl = format!("STYLE:{}", fit_chars(&compiled.motion.style, 8));
    let trait_lbl = format!("TRAIT:{}", fit_chars(&compiled.motion.personality, 8));
    let parts_lbl = format!("PARTS:{}", compiled.motion.parts.len());
    let pills = [style_lbl, trait_lbl, parts_lbl];
    let pill_w = 102;
    let pill_gap = 7;
    let px0 = (cw - (pill_w * 3 + pill_gap * 2)) / 2;
    for (i, txt) in pills.iter().enumerate() {
        let bx = px0 + i as i32 * (pill_w + pill_gap);
        c.fill_rect(bx, 386, pill_w, 22, panel);
        c.stroke_rect(bx, 386, pill_w, 22, 2, border_dim);
        c.draw_text_centered(txt, bx, pill_w, 394, 1, Rgba(0xba, 0xe6, 0xfd, 255), None);
    }

    // Footer banner
    c.fill_rect(20, 418, cw - 40, 24, panel);
    c.stroke_rect(20, 418, cw - 40, 24, 2, accent);
    c.draw_text_centered(
        "PIXEL PAL SKIN CARD - DRAG ONTO PET",
        20,
        cw - 40,
        427,
        1,
        white,
        Some(ink),
    );

    let ascii_json = escape_json_to_ascii(raw_json);
    c.to_png(Some(("pixelpal-skin", &ascii_json)))
}

// ============================================================================
// 2. "Pixel Wrapped / Чек дня" Daily Receipt Card (420x520)
// ============================================================================

fn pick_archetype(input: &DailyWrappedInput) -> &'static str {
    match input.lang {
        Lang::Ru => {
            if input.night_work_sec >= 1800 {
                "НОЧНОЙ ВАЙБКОДЕР"
            } else if input.peak_cpm >= 320 {
                "ПУЛЕМЁТ КЛАВИАТУРЫ"
            } else if input.breaks >= 4 {
                "ДЗЕН-МАСТЕР"
            } else if input.work_sec >= 4 * 3600 {
                "МАСТЕР ФОКУСА"
            } else if matches!(input.top_activity.as_str(), "coding" | "vibecoding") {
                "ПИКСЕЛЬ-КОДЕР"
            } else {
                "ДРУГ ПИКСЕЛЯ"
            }
        }
        Lang::En => {
            if input.night_work_sec >= 1800 {
                "NIGHT VIBECODER"
            } else if input.peak_cpm >= 320 {
                "KEYBOARD MACHINEGUN"
            } else if input.breaks >= 4 {
                "ZEN MASTER"
            } else if input.work_sec >= 4 * 3600 {
                "FOCUS MASTER"
            } else if matches!(input.top_activity.as_str(), "coding" | "vibecoding") {
                "PIXEL CODER"
            } else {
                "PIXEL BUDDY"
            }
        }
    }
}

fn localized_activity_label(kind: &str, lang: Lang) -> &'static str {
    match (kind, lang) {
        ("vibecoding", Lang::Ru) => "ВАЙБКОДИНГ",
        ("vibecoding", Lang::En) => "VIBECODING",
        ("coding", Lang::Ru) => "КОДИНГ",
        ("coding", Lang::En) => "CODING",
        ("gaming", Lang::Ru) => "ИГРЫ",
        ("gaming", Lang::En) => "GAMING",
        ("watching", Lang::Ru) => "ВИДЕО",
        ("watching", Lang::En) => "VIDEO",
        ("music", Lang::Ru) => "МУЗЫКА",
        ("music", Lang::En) => "MUSIC",
        ("reading", Lang::Ru) => "ЧТЕНИЕ",
        ("reading", Lang::En) => "READING",
        ("chatting", Lang::Ru) => "ЧАТИК",
        ("chatting", Lang::En) => "CHATTING",
        ("typing", Lang::Ru) => "ПЕЧАТЬ",
        ("typing", Lang::En) => "TYPING",
        (_, Lang::Ru) => "РАБОТА",
        (_, Lang::En) => "DESKTOP",
    }
}

fn render_daily_wrapped_canvas(
    compiled: &CompiledSkin,
    equipped: &EquippedSlots,
    input: &DailyWrappedInput,
) -> Canvas {
    let accent = compiled
        .skin
        .accent
        .as_deref()
        .and_then(Rgba::from_hex)
        .unwrap_or(Rgba(0x38, 0xbd, 0xf8, 255));
    let bg = Rgba(0x0b, 0x11, 0x20, 255);
    let card = Rgba(0x11, 0x19, 0x2e, 255);
    let stage_bg = Rgba(0x0d, 0x14, 0x26, 255);
    let border = Rgba(0x38, 0xbd, 0xf8, 255);
    let dim = Rgba(0x33, 0x41, 0x55, 255);
    let ink = Rgba(0x05, 0x08, 0x12, 255);
    let white = Rgba(0xf1, 0xf5, 0xf9, 255);
    let muted = Rgba(0x94, 0xa3, 0xb8, 255);
    let gold = Rgba(0xfb, 0xbf, 0x24, 255);
    let gold_bg = Rgba(0x2b, 0x21, 0x0e, 255);
    let green = Rgba(0x4a, 0xde, 0x80, 255);

    let mut c = Canvas::new(WRAPPED_CARD_W, WRAPPED_CARD_H, bg);
    let cw = WRAPPED_CARD_W as i32;
    let ch = WRAPPED_CARD_H as i32;

    // Receipt card body with pixel-serrated top & bottom edge
    c.fill_rect(12, 16, cw - 24, ch - 32, card);
    c.stroke_rect(12, 16, cw - 24, ch - 32, 2, border);
    for x in (16..cw - 16).step_by(12) {
        c.fill_rect(x, 12, 6, 4, border);
        c.fill_rect(x, ch - 16, 6, 4, border);
    }

    // Header title + date
    let header = match input.lang {
        Lang::Ru => "ЧЕК ДНЯ",
        Lang::En => "PIXEL WRAPPED",
    };
    c.draw_text_centered(header, 20, cw - 40, 28, 2, border, Some(ink));
    let date_sub = format!(
        "{} • {}",
        fit_chars(&input.date_label, 16),
        fit_chars(&input.skin_name, 16)
    );
    c.draw_text_centered(&date_sub, 20, cw - 40, 50, 1, muted, None);

    // Equipped pet portrait showcase
    let sx0 = 26;
    let sy0 = 66;
    let sw = cw - 52;
    let sh = 200;
    c.fill_rect(sx0, sy0, sw, sh, stage_bg);
    c.stroke_rect(sx0, sy0, sw, sh, 2, dim);
    for gx in (sx0 + 18..sx0 + sw).step_by(18) {
        c.fill_rect(gx, sy0 + 2, 1, sh - 4, Rgba(0x1e, 0x29, 0x3b, 95));
    }
    for gy in (sy0 + 18..sy0 + sh).step_by(18) {
        c.fill_rect(sx0 + 2, gy, sw - 4, 1, Rgba(0x1e, 0x29, 0x3b, 95));
    }

    let mut stage = PixelStage::new();
    let rs = RenderState {
        mood: CompanionMood::Happy,
        body_frame: "happy",
        show_shadow: true,
        equipped: equipped.clone(),
        aura_frozen: true,
        ..Default::default()
    };
    render_skin(&mut stage, compiled, &rs);
    c.blit_stage_centered(&stage, sx0 + 8, sy0 + 8, sw - 16, sh - 16, 2);

    // Archetype badge pill
    let archetype = format!("★ {} ★", pick_archetype(input));
    c.fill_rect(26, 278, cw - 52, 28, gold_bg);
    c.stroke_rect(26, 278, cw - 52, 28, 2, gold);
    let arch_scale = if Canvas::measure_text(&archetype, 2) <= cw - 68 { 2 } else { 1 };
    let arch_y = if arch_scale == 2 { 285 } else { 289 };
    c.draw_text_centered(&archetype, 26, cw - 52, arch_y, arch_scale, gold, Some(ink));

    // Receipt dashed divider
    for dx in (28..cw - 28).step_by(10) {
        c.fill_rect(dx, 318, 6, 2, dim);
    }

    // Stat rows
    let work_str = format_duration(input.work_sec, input.lang.as_str());
    let act_str = localized_activity_label(&input.top_activity, input.lang).to_string();
    let cpm_str = if input.peak_cpm > 0 {
        match input.lang {
            Lang::Ru => format!("{} ЗН/М", input.peak_cpm),
            Lang::En => format!("{} CPM", input.peak_cpm),
        }
    } else {
        "-".to_string()
    };
    let breaks_str = input.breaks.to_string();

    let mut rows: Vec<(String, String, Rgba)> = match input.lang {
        Lang::Ru => vec![
            ("АКТИВНОСТЬ".to_string(), work_str, white),
            ("ТОП ЗАНЯТИЕ".to_string(), act_str, accent),
            ("ПИК ПЕЧАТИ".to_string(), cpm_str, gold),
            ("ПЕРЕРЫВЫ".to_string(), breaks_str, green),
        ],
        Lang::En => vec![
            ("ACTIVE TIME".to_string(), work_str, white),
            ("TOP ACTIVITY".to_string(), act_str, accent),
            ("PEAK TYPING".to_string(), cpm_str, gold),
            ("BREAKS TAKEN".to_string(), breaks_str, green),
        ],
    };

    if input.smoke_enabled {
        let (lbl, val) = match input.lang {
            Lang::Ru => (
                "ПЕРЕКУРЫ".to_string(),
                format!(
                    "{}/{} (ПРОПУЩЕНО: {})",
                    input.smoke_smoked, input.smoke_limit, input.smoke_skipped
                ),
            ),
            Lang::En => (
                "SMOKE BREAKS".to_string(),
                format!(
                    "{}/{} (SKIPPED: {})",
                    input.smoke_smoked, input.smoke_limit, input.smoke_skipped
                ),
            ),
        };
        let col = if input.smoke_smoked <= input.smoke_limit {
            green
        } else {
            Rgba(0xf8, 0x71, 0x71, 255)
        };
        rows.push((lbl, val, col));
    }

    let row_step = if rows.len() >= 5 { 28 } else { 32 };
    let mut ry = 332;
    for (lbl, val, vcol) in &rows {
        c.fill_rect(26, ry - 4, cw - 52, row_step - 4, Rgba(0x16, 0x22, 0x3b, 255));
        c.draw_text(lbl, 34, ry + 4, 1, muted, None);
        c.draw_text_right(val, cw - 34, ry + 4, 1, *vcol, Some(ink));
        ry += row_step;
    }

    // Bottom divider + brand footer
    let div_y = (ch - 44).max(ry + 2);
    for dx in (28..cw - 28).step_by(10) {
        c.fill_rect(dx, div_y, 6, 2, dim);
    }
    c.draw_text_centered("PIXEL PAL • PIXEL-PAL.WIN", 20, cw - 40, ch - 33, 1, muted, None);

    c
}

/// Renders the `420x520` Pixel Wrapped daily card as top-down BGRA32 bytes ready for clipboard copy.
pub fn render_daily_wrapped_bgra(
    compiled: &CompiledSkin,
    equipped: &EquippedSlots,
    input: &DailyWrappedInput,
) -> (Vec<u8>, i32, i32) {
    let canvas = render_daily_wrapped_canvas(compiled, equipped, input);
    (canvas.to_bgra(), WRAPPED_CARD_W as i32, WRAPPED_CARD_H as i32)
}

/// Encodes the `420x520` Pixel Wrapped daily card directly to PNG bytes.
pub fn encode_daily_wrapped_png(
    compiled: &CompiledSkin,
    equipped: &EquippedSlots,
    input: &DailyWrappedInput,
) -> Result<Vec<u8>, String> {
    let canvas = render_daily_wrapped_canvas(compiled, equipped, input);
    canvas.to_png(None)
}

/// Copies a BGRA card image to the OS clipboard (Windows CF_DIB + PNG, macOS NSPasteboard PNG).
pub fn copy_bgra_card_to_clipboard(bgra: &[u8], w: u32, h: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::screenshot::copy_bgra_to_clipboard(bgra, w, h, None)
    }
    #[cfg(target_os = "macos")]
    {
        let png = crate::screenshot::encode_bgra_to_png(bgra, w, h)?;
        extern "C" {
            fn pal_png(p: *const u8, n: usize) -> bool;
        }
        if unsafe { pal_png(png.as_ptr(), png.len()) } {
            Ok(())
        } else {
            Err("Failed to copy PNG to macOS pasteboard".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skins::{extract_skin_json_from_png, load_single_skin, validate_skin_json};

    #[test]
    fn skin_trading_card_png_round_trip_and_validation() {
        let clawd_src = include_str!("../skins/clawd.json");
        let compiled = CompiledSkin::compile(load_single_skin("clawd"));
        let png_bytes = encode_skin_trading_card_png(clawd_src, &compiled)
            .expect("encode skin trading card png");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let extracted = extract_skin_json_from_png(&png_bytes)
            .expect("extract pixelpal-skin tEXt chunk from PNG");
        let val = validate_skin_json(&extracted);
        assert!(val.valid, "extracted skin must validate: {:?}", val.errors);
        assert_eq!(val.skin.unwrap().id, "clawd");
    }

    #[test]
    fn extracts_ztxt_chunk_and_optional_external_photo_card() {
        // Synthetic PNG with zlib-compressed zTXt chunk "pixelpal-skin"
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;

        let clawd_src = include_str!("../skins/clawd.json");
        let compiled = CompiledSkin::compile(load_single_skin("clawd"));
        let base_png = encode_skin_trading_card_png("{}", &compiled).unwrap();
        // Rebuild a tiny valid PNG with ONLY IHDR + zTXt + IEND (grabbing first 8+25 bytes from base)
        let mut z_payload = Vec::new();
        z_payload.extend_from_slice(b"pixelpal-skin\0\0");
        {
            let mut enc = ZlibEncoder::new(&mut z_payload, Compression::default());
            enc.write_all(clawd_src.as_bytes()).unwrap();
            enc.finish().unwrap();
        }
        let mut synthetic = Vec::new();
        synthetic.extend_from_slice(&base_png[..8]); // PNG signature
        synthetic.extend_from_slice(&(z_payload.len() as u32).to_be_bytes());
        synthetic.extend_from_slice(b"zTXt");
        synthetic.extend_from_slice(&z_payload);
        synthetic.extend_from_slice(&0u32.to_be_bytes()); // CRC skipped by chunk scanner
        synthetic.extend_from_slice(&0u32.to_be_bytes());
        synthetic.extend_from_slice(b"IEND");
        synthetic.extend_from_slice(&0u32.to_be_bytes());

        let extracted = extract_skin_json_from_png(&synthetic).expect("zTXt extraction");
        let val = validate_skin_json(&extracted);
        assert!(val.valid, "{:?}", val.errors);

        // Also test real card from photo_to_skin.py if present on this machine
        let ext_card = std::path::Path::new(
            r"C:\Users\Mikel\.gemini\antigravity\brain\90e1ee0f-615e-484e-a90d-fc3eef16a227\scratch\photo_to_skin_tests\human_full.card.png",
        );
        if ext_card.is_file() {
            let bytes = std::fs::read(ext_card).unwrap();
            let raw = extract_skin_json_from_png(&bytes)
                .expect("human_full.card.png must contain pixelpal-skin chunk");
            let v = validate_skin_json(&raw);
            assert!(v.valid, "human_full.card.png skin must validate: {:?}", v.errors);
        }
    }

    #[test]
    fn daily_wrapped_renders_cyrillic_and_english_with_smoke_row() {
        let compiled = CompiledSkin::compile(load_single_skin("clawd"));
        let equipped = EquippedSlots::single_item("crown");

        let ru_in = DailyWrappedInput {
            lang: Lang::Ru,
            date_label: "ПТ, 24 ДЕК".into(),
            skin_name: "Клод".into(),
            work_sec: 5 * 3600 + 24 * 60,
            rest_sec: 45 * 60,
            breaks: 5,
            top_activity: "vibecoding".into(),
            peak_cpm: 412,
            avg_cpm: 310,
            night_work_sec: 2400,
            smoke_enabled: true,
            smoke_smoked: 6,
            smoke_limit: 10,
            smoke_skipped: 3,
        };
        let (bgra_ru, w, h) = render_daily_wrapped_bgra(&compiled, &equipped, &ru_in);
        assert_eq!((w as usize, h as usize), (WRAPPED_CARD_W, WRAPPED_CARD_H));
        assert_eq!(bgra_ru.len(), WRAPPED_CARD_W * WRAPPED_CARD_H * 4);
        let png_ru = encode_daily_wrapped_png(&compiled, &equipped, &ru_in).unwrap();
        assert!(png_ru.starts_with(b"\x89PNG\r\n\x1a\n"));

        let en_in = DailyWrappedInput {
            lang: Lang::En,
            date_label: "FRI, DEC 24".into(),
            skin_name: "Clawd".into(),
            work_sec: 3 * 3600,
            rest_sec: 20 * 60,
            breaks: 2,
            top_activity: "coding".into(),
            peak_cpm: 360,
            avg_cpm: 280,
            night_work_sec: 0,
            smoke_enabled: false,
            smoke_smoked: 0,
            smoke_limit: 10,
            smoke_skipped: 0,
        };
        let (bgra_en, w2, h2) = render_daily_wrapped_bgra(&compiled, &equipped, &en_in);
        assert_eq!((w2, h2), (WRAPPED_CARD_W as i32, WRAPPED_CARD_H as i32));
        assert_ne!(bgra_ru, bgra_en);
    }
}
