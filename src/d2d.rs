//! Pure-Rust Single-Buffered Direct2D Software DC Renderer + DirectWrite + UpdateLayeredWindow blitter.
//! Zero GPU / VRAM usage in idle, zero IWICBitmap double-buffering, cached brushes & text formats,
//! native Windows typography + color emoji, crisp nearest-neighbor pixel art.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use windows::core::{Interface, PCWSTR, w};
use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_CUSTOM, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiAlphaBlend, GdiFlush,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

include!("draw_types.rs");

const TEXT_FORMAT_CACHE_CAP: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TextFormatKey {
    family: String,
    size_bits: u32,
    weight: u8,
    align: u8,
    v_center: bool,
    wrap: bool,
}

pub struct D2dContext {
    d2d: Rc<RefCell<Option<ID2D1Factory>>>,
    dwrite: RefCell<Option<IDWriteFactory>>,
    text_formats: RefCell<HashMap<TextFormatKey, IDWriteTextFormat>>,
    round_stroke: RefCell<Option<ID2D1StrokeStyle>>,
}

impl D2dContext {
    /// Creates a lazy Direct2D / DirectWrite context.
    /// Neither `d2d1.dll`/`D3D10Warp.dll` nor `DWrite.dll` factories are created until
    /// an actual vector or text draw occurs, keeping pure-CPU pet startup & idle zero-D2D!
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            d2d: Rc::new(RefCell::new(None)),
            dwrite: RefCell::new(None),
            text_formats: RefCell::new(HashMap::new()),
            round_stroke: RefCell::new(None),
        })
    }

    fn ensure_d2d_factory(cell: &RefCell<Option<ID2D1Factory>>) -> Result<ID2D1Factory, String> {
        if let Some(ref f) = *cell.borrow() {
            return Ok(f.clone());
        }
        let d2d: ID2D1Factory = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?
        };
        *cell.borrow_mut() = Some(d2d.clone());
        Ok(d2d)
    }

    fn d2d_factory(&self) -> Result<ID2D1Factory, String> {
        Self::ensure_d2d_factory(&self.d2d)
    }

    fn dwrite_factory(&self) -> Result<IDWriteFactory, String> {
        if let Some(ref dw) = *self.dwrite.borrow() {
            return Ok(dw.clone());
        }
        let dwrite: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?
        };
        *self.dwrite.borrow_mut() = Some(dwrite.clone());
        Ok(dwrite)
    }

    fn round_stroke(&self) -> Option<ID2D1StrokeStyle> {
        if let Some(ref s) = *self.round_stroke.borrow() {
            return Some(s.clone());
        }
        let d2d = self.d2d_factory().ok()?;
        let round_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        let style = unsafe { d2d.CreateStrokeStyle(&round_props, None).ok()? };
        *self.round_stroke.borrow_mut() = Some(style.clone());
        Some(style)
    }

    pub fn make_text_format(
        &self,
        family: &str,
        size: f32,
        bold: bool,
        semibold: bool,
        align: TextAlign,
        v_center: bool,
        wrap: bool,
    ) -> Result<IDWriteTextFormat, String> {
        let clamped_size = size.max(6.0);
        let weight_key = if bold {
            2u8
        } else if semibold {
            1u8
        } else {
            0u8
        };
        let align_key = match align {
            TextAlign::Left => 0u8,
            TextAlign::Center => 1u8,
            TextAlign::Right => 2u8,
        };
        let key = TextFormatKey {
            family: family.to_string(),
            size_bits: clamped_size.to_bits(),
            weight: weight_key,
            align: align_key,
            v_center,
            wrap,
        };
        if let Some(cached) = self.text_formats.borrow().get(&key) {
            return Ok(cached.clone());
        }

        let dwrite = self.dwrite_factory()?;
        let wfam: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else if semibold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let fmt = dwrite
                .CreateTextFormat(
                    PCWSTR(wfam.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    clamped_size,
                    w!("en-us"),
                )
                .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
            let _ = fmt.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = fmt.SetParagraphAlignment(if v_center {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            });
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            let mut cache = self.text_formats.borrow_mut();
            if cache.len() >= TEXT_FORMAT_CACHE_CAP {
                cache.clear();
            }
            cache.insert(key, fmt.clone());
            Ok(fmt)
        }
    }

    pub fn measure_text(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> (f32, f32) {
        let Ok(dwrite) = self.dwrite_factory() else {
            return (0.0, 0.0);
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout): Result<IDWriteTextLayout, _> =
                dwrite.CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
            else {
                return (0.0, 0.0);
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                (metrics.widthIncludingTrailingWhitespace, metrics.height)
            } else {
                (0.0, 0.0)
            }
        }
    }
}

struct GdiDib {
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    dib_bits: *mut u8,
    dib_byte_len: usize,
}

impl GdiDib {
    fn new(w: i32, h: i32) -> Result<Self, String> {
        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return Err("CreateCompatibleDC failed".into());
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down PBGRA32
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits_ptr: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
                .map_err(|e| {
                    let _ = DeleteDC(mem_dc);
                    format!("CreateDIBSection failed: {e}")
                })?;
            let old_obj = SelectObject(mem_dc, dib);
            Ok(Self {
                mem_dc,
                dib,
                old_obj,
                dib_bits: bits_ptr as *mut u8,
                dib_byte_len: (w as usize) * (h as usize) * 4,
            })
        }
    }
}

impl Drop for GdiDib {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                let _ = SelectObject(self.mem_dc, self.old_obj);
                let _ = DeleteObject(self.dib);
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

struct D2dTarget {
    /// Cached single solid brush mutated via `SetColor` — zero COM brush allocs per frame.
    brush: Option<ID2D1SolidColorBrush>,
    rt: ID2D1RenderTarget,
    dc_rt: ID2D1DCRenderTarget,
}

pub struct LayeredSurface {
    pub width: i32,
    pub height: i32,
    d2d_factory: Rc<RefCell<Option<ID2D1Factory>>>,
    /// Lazily created on first `begin_draw()` / `begin_draw_no_clear()`.
    /// Declared BEFORE `gdi` so `dc_rt` and all D2D resources drop BEFORE `DeleteDC`/`DeleteObject`!
    target: RefCell<Option<D2dTarget>>,
    d2d_active: Cell<bool>,
    gdi: GdiDib,
}

#[inline(always)]
fn blend_pbgra_px(dst: &mut [u8], mut sb: u32, mut sg: u32, mut sr: u32, mut sa: u32, op: u32) {
    if sa == 0 {
        return;
    }
    if op < 255 {
        sb = (sb * op + 127) / 255;
        sg = (sg * op + 127) / 255;
        sr = (sr * op + 127) / 255;
        sa = (sa * op + 127) / 255;
        if sa == 0 {
            return;
        }
    }
    if sa == 255 || dst[3] == 0 {
        dst[0] = sb.min(255) as u8;
        dst[1] = sg.min(255) as u8;
        dst[2] = sr.min(255) as u8;
        dst[3] = sa.min(255) as u8;
        return;
    }
    let inv = 255 - sa;
    dst[0] = (sb + (dst[0] as u32 * inv + 127) / 255).min(255) as u8;
    dst[1] = (sg + (dst[1] as u32 * inv + 127) / 255).min(255) as u8;
    dst[2] = (sr + (dst[2] as u32 * inv + 127) / 255).min(255) as u8;
    dst[3] = (sa + (dst[3] as u32 * inv + 127) / 255).min(255) as u8;
}

impl LayeredSurface {
    /// Allocates only the 32-bpp top-down GDI DIBSection; Direct2D/WARP is created lazily
    /// on first vector/text `begin_draw*()` call (0 D2D/WARP cost for pure-CPU pet frames!).
    pub fn new(ctx: &D2dContext, width: i32, height: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let gdi = GdiDib::new(w, h)?;
        Ok(Self {
            width: w,
            height: h,
            d2d_factory: Rc::clone(&ctx.d2d),
            target: RefCell::new(None),
            d2d_active: Cell::new(false),
            gdi,
        })
    }

    fn ensure_d2d_target(&self) -> Result<(), String> {
        if self.target.borrow().is_some() {
            return Ok(());
        }
        let d2d = D2dContext::ensure_d2d_factory(&self.d2d_factory)?;
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let dc_rt: ID2D1DCRenderTarget = d2d
                .CreateDCRenderTarget(&props)
                .map_err(|e| format!("CreateDCRenderTarget failed: {e}"))?;
            let subrect = RECT {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.height,
            };
            dc_rt
                .BindDC(self.gdi.mem_dc, &subrect)
                .map_err(|e| format!("DCRenderTarget BindDC failed: {e}"))?;
            let rt: ID2D1RenderTarget = dc_rt
                .cast()
                .map_err(|e| format!("cast ID2D1RenderTarget failed: {e}"))?;
            *self.target.borrow_mut() = Some(D2dTarget {
                brush: None,
                rt,
                dc_rt,
            });
            Ok(())
        }
    }

    #[inline]
    fn with_brush(&self, col: ColorF, f: impl FnOnce(&ID2D1RenderTarget, &ID2D1SolidColorBrush)) {
        let mut guard = self.target.borrow_mut();
        let Some(ref mut t) = *guard else {
            return;
        };
        let d2d_col = col.to_d2d();
        if let Some(ref b) = t.brush {
            unsafe {
                b.SetColor(&d2d_col);
            }
            f(&t.rt, b);
            return;
        }
        if let Ok(b) = unsafe { t.rt.CreateSolidColorBrush(&d2d_col, None) } {
            f(&t.rt, &b);
            t.brush = Some(b);
        }
    }

    pub fn resize_if_needed(&mut self, _ctx: &D2dContext, width: i32, height: i32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        let new_gdi = GdiDib::new(w, h)?;
        let subrect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let mut drop_target = false;
        if let Some(ref t) = *self.target.borrow() {
            if unsafe { t.dc_rt.BindDC(new_gdi.mem_dc, &subrect) }.is_err() {
                drop_target = true;
            }
        }
        if drop_target {
            // Drop old D2D target before replacing GdiDib; next begin_draw will lazily recreate it.
            *self.target.borrow_mut() = None;
            self.d2d_active.set(false);
        }
        self.gdi = new_gdi;
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// Zeroes the entire bound 32-bpp DIBSection to transparent black without touching Direct2D.
    pub fn clear_dib(&self) {
        if self.target.borrow().is_some() {
            unsafe {
                let _ = GdiFlush();
            }
        }
        unsafe {
            std::ptr::write_bytes(self.gdi.dib_bits, 0, self.gdi.dib_byte_len);
        }
    }

    pub fn begin_draw(&self) {
        if self.ensure_d2d_target().is_err() {
            return;
        }
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                t.rt.BeginDraw();
                t.rt.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
            }
            self.d2d_active.set(true);
        }
    }

    pub fn begin_draw_no_clear(&self) {
        if self.ensure_d2d_target().is_err() {
            return;
        }
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                t.rt.BeginDraw();
            }
            self.d2d_active.set(true);
        }
    }

    /// Pure-CPU nearest-neighbor PBGRA32 blitter directly into `GdiDib` (`dib_bits`).
    /// Zero `ID2D1Bitmap` / `CopyFromMemory` / `D3D10Warp` staging texture allocations!
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_nearest(
        &self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
    ) {
        if src_w == 0
            || src_h == 0
            || dst_w <= 0.0
            || dst_h <= 0.0
            || opacity <= 0.0
            || pbgra.len() < (src_w as usize) * (src_h as usize) * 4
        {
            return;
        }
        let op = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        if op == 0 {
            return;
        }
        let ix0 = ((dst_x - 0.5).ceil() as i32).clamp(0, self.width);
        let iy0 = ((dst_y - 0.5).ceil() as i32).clamp(0, self.height);
        let ix1 = ((dst_x + dst_w - 0.5).ceil() as i32).clamp(ix0, self.width);
        let iy1 = ((dst_y + dst_h - 0.5).ceil() as i32).clamp(iy0, self.height);
        if ix1 <= ix0 || iy1 <= iy0 {
            return;
        }
        if self.target.borrow().is_some() {
            unsafe {
                let _ = GdiFlush();
            }
        }

        let sw = src_w as i32;
        let sh = src_h as i32;
        let sw_f = src_w as f32;
        let sh_f = src_h as f32;
        let inv_dw = sw_f / dst_w;
        let inv_dh = sh_f / dst_h;
        let src_stride = (src_w as usize) * 4;
        let dst_stride = (self.width as usize) * 4;

        let span_w = (ix1 - ix0) as usize;
        let mut sx_lut = Vec::with_capacity(span_w);
        for x in ix0..ix1 {
            let sx = (((x as f32 + 0.5 - dst_x) * inv_dw).floor() as i32).clamp(0, sw - 1);
            sx_lut.push((sx as usize) * 4);
        }

        let dst_buf =
            unsafe { std::slice::from_raw_parts_mut(self.gdi.dib_bits, self.gdi.dib_byte_len) };
        for y in iy0..iy1 {
            let sy = (((y as f32 + 0.5 - dst_y) * inv_dh).floor() as i32).clamp(0, sh - 1);
            let src_row = &pbgra[(sy as usize) * src_stride..(sy as usize + 1) * src_stride];
            let dst_row_off = (y as usize) * dst_stride;
            for (k, &s_off) in sx_lut.iter().enumerate() {
                let sa = src_row[s_off + 3] as u32;
                if sa == 0 {
                    continue;
                }
                let d_off = dst_row_off + ((ix0 as usize) + k) * 4;
                blend_pbgra_px(
                    &mut dst_buf[d_off..d_off + 4],
                    src_row[s_off] as u32,
                    src_row[s_off + 1] as u32,
                    src_row[s_off + 2] as u32,
                    sa,
                    op,
                );
            }
        }
    }

    /// Pure-CPU bilinear-filtered PBGRA32 blitter directly into `GdiDib` (`dib_bits`),
    /// with optional `[x0, y0, x1, y1]` destination clip rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_linear_clipped(
        &self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
        clip: Option<[f32; 4]>,
    ) {
        if src_w == 0
            || src_h == 0
            || dst_w <= 0.0
            || dst_h <= 0.0
            || opacity <= 0.0
            || pbgra.len() < (src_w as usize) * (src_h as usize) * 4
        {
            return;
        }
        let op = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        if op == 0 {
            return;
        }
        let mut ix0 = ((dst_x - 0.5).ceil() as i32).clamp(0, self.width);
        let mut iy0 = ((dst_y - 0.5).ceil() as i32).clamp(0, self.height);
        let mut ix1 = ((dst_x + dst_w - 0.5).ceil() as i32).clamp(ix0, self.width);
        let mut iy1 = ((dst_y + dst_h - 0.5).ceil() as i32).clamp(iy0, self.height);
        if let Some([cx0, cy0, cx1, cy1]) = clip {
            ix0 = ix0.max((cx0.ceil() as i32).clamp(0, self.width));
            iy0 = iy0.max((cy0.ceil() as i32).clamp(0, self.height));
            ix1 = ix1.min((cx1.floor() as i32).clamp(0, self.width));
            iy1 = iy1.min((cy1.floor() as i32).clamp(0, self.height));
        }
        if ix1 <= ix0 || iy1 <= iy0 {
            return;
        }
        if self.target.borrow().is_some() {
            unsafe {
                let _ = GdiFlush();
            }
        }

        let sw = src_w as i32;
        let sh = src_h as i32;
        let inv_dw = (src_w as f32) / dst_w;
        let inv_dh = (src_h as f32) / dst_h;
        let src_stride = (src_w as usize) * 4;
        let dst_stride = (self.width as usize) * 4;

        let span_w = (ix1 - ix0) as usize;
        let mut x_samples = Vec::with_capacity(span_w);
        for x in ix0..ix1 {
            let fx = (x as f32 + 0.5 - dst_x) * inv_dw - 0.5;
            let (x0, x1, wx1) = if fx <= 0.0 {
                (0usize, 0usize, 0u32)
            } else if fx >= (sw - 1) as f32 {
                let last = (sw - 1) as usize * 4;
                (last, last, 0u32)
            } else {
                let xi = fx.floor() as i32;
                let frac = ((fx - xi as f32) * 256.0).round() as u32;
                ((xi as usize) * 4, ((xi + 1) as usize) * 4, frac.min(256))
            };
            x_samples.push((x0, x1, wx1));
        }

        let dst_buf =
            unsafe { std::slice::from_raw_parts_mut(self.gdi.dib_bits, self.gdi.dib_byte_len) };
        for y in iy0..iy1 {
            let fy = (y as f32 + 0.5 - dst_y) * inv_dh - 0.5;
            let (y0, y1, wy1) = if fy <= 0.0 {
                (0usize, 0usize, 0u32)
            } else if fy >= (sh - 1) as f32 {
                let last = (sh - 1) as usize;
                (last, last, 0u32)
            } else {
                let yi = fy.floor() as i32;
                let frac = ((fy - yi as f32) * 256.0).round() as u32;
                (yi as usize, (yi + 1) as usize, frac.min(256))
            };
            let wy0 = 256 - wy1;
            let row0 = &pbgra[y0 * src_stride..(y0 + 1) * src_stride];
            let row1 = &pbgra[y1 * src_stride..(y1 + 1) * src_stride];
            let dst_row_off = (y as usize) * dst_stride;

            for (k, &(x0, x1, wx1)) in x_samples.iter().enumerate() {
                let wx0 = 256 - wx1;
                let w00 = wx0 * wy0;
                let w10 = wx1 * wy0;
                let w01 = wx0 * wy1;
                let w11 = wx1 * wy1;

                let sa = (row0[x0 + 3] as u32 * w00
                    + row0[x1 + 3] as u32 * w10
                    + row1[x0 + 3] as u32 * w01
                    + row1[x1 + 3] as u32 * w11
                    + 32768)
                    >> 16;
                if sa == 0 {
                    continue;
                }
                let sb = (row0[x0] as u32 * w00
                    + row0[x1] as u32 * w10
                    + row1[x0] as u32 * w01
                    + row1[x1] as u32 * w11
                    + 32768)
                    >> 16;
                let sg = (row0[x0 + 1] as u32 * w00
                    + row0[x1 + 1] as u32 * w10
                    + row1[x0 + 1] as u32 * w01
                    + row1[x1 + 1] as u32 * w11
                    + 32768)
                    >> 16;
                let sr = (row0[x0 + 2] as u32 * w00
                    + row0[x1 + 2] as u32 * w10
                    + row1[x0 + 2] as u32 * w01
                    + row1[x1 + 2] as u32 * w11
                    + 32768)
                    >> 16;

                let d_off = dst_row_off + ((ix0 as usize) + k) * 4;
                blend_pbgra_px(&mut dst_buf[d_off..d_off + 4], sb, sg, sr, sa, op);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_linear(
        &self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
    ) {
        self.blit_pbgra_linear_clipped(src_w, src_h, pbgra, dst_x, dst_y, dst_w, dst_h, opacity, None);
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.FillRectangle(&rect, brush);
        });
    }

    pub fn stroke_rect(&self, x: f32, y: f32, w: f32, h: f32, stroke: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        let half = stroke * 0.5;
        let rect = D2D_RECT_F {
            left: x + half,
            top: y + half,
            right: x + w - half,
            bottom: y + h - half,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.DrawRectangle(&rect, brush, stroke, None);
        });
    }

    pub fn fill_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.FillRoundedRectangle(&rr, brush);
        });
    }

    pub fn stroke_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, stroke: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        let half = stroke * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x + half,
                top: y + half,
                right: x + w - half,
                bottom: y + h - half,
            },
            radiusX: r,
            radiusY: r,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.DrawRoundedRectangle(&rr, brush, stroke, None);
        });
    }

    pub fn draw_line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: ColorF) {
        self.with_brush(col, |rt, brush| unsafe {
            rt.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                brush,
                width,
                None,
            );
        });
    }

    pub fn draw_line_round(&self, ctx: &D2dContext, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: ColorF) {
        let stroke = ctx.round_stroke();
        self.with_brush(col, |rt, brush| unsafe {
            rt.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                brush,
                width,
                stroke.as_ref(),
            );
        });
    }

    pub fn draw_dashed_rect(&self, ctx: &D2dContext, x: f32, y: f32, w: f32, h: f32, stroke: f32, dash: f32, gap: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let Ok(d2d) = ctx.d2d_factory() else { return; };
        unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                ..Default::default()
            };
            let dashes = [dash / stroke.max(1.0), gap / stroke.max(1.0)];
            let style = d2d.CreateStrokeStyle(&props, Some(&dashes)).ok();
            let half = stroke * 0.5;
            let rect = D2D_RECT_F {
                left: x + half,
                top: y + half,
                right: x + w - half,
                bottom: y + h - half,
            };
            self.with_brush(col, |rt, brush| {
                rt.DrawRectangle(&rect, brush, stroke, style.as_ref());
            });
        }
    }

    pub fn fill_triangle(&self, ctx: &D2dContext, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), col: ColorF) {
        let Ok(d2d) = ctx.d2d_factory() else { return; };
        unsafe {
            let Ok(geo) = d2d.CreatePathGeometry() else { return; };
            let Ok(sink) = geo.Open() else { return; };
            sink.BeginFigure(D2D_POINT_2F { x: p0.0, y: p0.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: p1.0, y: p1.1 });
            sink.AddLine(D2D_POINT_2F { x: p2.0, y: p2.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.with_brush(col, |rt, brush| {
                rt.FillGeometry(&geo, brush, None);
            });
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, col: ColorF) {
        if r <= 0.0 || col.a <= 0.0 {
            return;
        }
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.FillEllipse(&ell, brush);
        });
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, stroke: f32, col: ColorF) {
        if r <= 0.0 || stroke <= 0.0 || col.a <= 0.0 {
            return;
        }
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.DrawEllipse(&ell, brush, stroke, None);
        });
    }

    pub fn draw_polyline_round(&self, ctx: &D2dContext, pts: &[(f32, f32)], ox: f32, oy: f32, width: f32, col: ColorF) {
        if pts.is_empty() {
            return;
        }
        if pts.len() == 1 {
            self.fill_circle(pts[0].0 - ox, pts[0].1 - oy, width * 0.5, col);
            return;
        }
        let Ok(d2d) = ctx.d2d_factory() else { return; };
        let stroke = ctx.round_stroke();
        unsafe {
            let Ok(geo) = d2d.CreatePathGeometry() else { return; };
            let Ok(sink) = geo.Open() else { return; };
            sink.BeginFigure(
                D2D_POINT_2F { x: pts[0].0 - ox, y: pts[0].1 - oy },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            for &(px, py) in &pts[1..] {
                sink.AddLine(D2D_POINT_2F { x: px - ox, y: py - oy });
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            self.with_brush(col, |rt, brush| {
                rt.DrawGeometry(&geo, brush, width, stroke.as_ref());
            });
        }
    }

    pub fn draw_text(&self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, h: f32, col: ColorF) {
        if text.is_empty() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        self.with_brush(col, |rt, brush| unsafe {
            rt.DrawText(
                &wide,
                fmt,
                &rect,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        });
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                let rect = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w.max(0.0),
                    bottom: y + h.max(0.0),
                };
                t.rt.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
            }
        }
    }

    pub fn pop_clip(&self) {
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                t.rt.PopAxisAlignedClip();
            }
        }
    }

    fn begin_diamond(&self, cx: f32, cy: f32) {
        let c45 = std::f32::consts::FRAC_1_SQRT_2;
        let s45 = std::f32::consts::FRAC_1_SQRT_2;
        let rot = Matrix3x2 {
            M11: c45,
            M12: s45,
            M21: -s45,
            M22: c45,
            M31: cx,
            M32: cy,
        };
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                t.rt.SetTransform(&rot);
            }
        }
    }

    fn end_diamond(&self) {
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                t.rt.SetTransform(&Matrix3x2::identity());
            }
        }
    }

    /// Blits a PBGRA32 buffer with crisp nearest-neighbor scaling directly on CPU (no `ID2D1Bitmap::CopyFromMemory`).
    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw_pbgra_nearest(
        &mut self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
    ) {
        let was_active = self.d2d_active.get();
        if was_active {
            let _ = self.end_draw_to_dib();
        }
        self.blit_pbgra_nearest(src_w, src_h, pbgra, dst_x, dst_y, dst_w, dst_h, opacity);
        if was_active {
            self.begin_draw_no_clear();
        }
    }

    /// Blits a PBGRA32 buffer with smooth bilinear filtering directly on CPU (no `ID2D1Bitmap::CopyFromMemory`).
    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw_pbgra_linear(
        &self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
    ) {
        let was_active = self.d2d_active.get();
        if was_active {
            let _ = self.end_draw_to_dib();
        }
        self.blit_pbgra_linear(src_w, src_h, pbgra, dst_x, dst_y, dst_w, dst_h, opacity);
        if was_active {
            self.begin_draw_no_clear();
        }
    }

    /// Finishes drawing into the bound GDI DIBSection (idempotent no-op for pure-CPU frames).
    pub fn end_draw_to_dib(&self) -> Result<(), String> {
        if !self.d2d_active.replace(false) {
            return Ok(());
        }
        if let Some(ref t) = *self.target.borrow() {
            unsafe {
                t.rt.EndDraw(None, None)
                    .map_err(|e| format!("D2D EndDraw failed: {e}"))?;
            }
        }
        Ok(())
    }

    /// Presents the finished surface to a WS_EX_LAYERED window with per-pixel alpha!
    /// Windows automatically makes every pixel with alpha == 0 completely click-through!
    pub fn present_layered(&self, hwnd: HWND, win_x: i32, win_y: i32, global_alpha: u8) -> Result<(), String> {
        self.end_draw_to_dib()?;
        unsafe {
            let pt_dst = POINT { x: win_x, y: win_y };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: global_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                Some(&pt_dst),
                Some(&size),
                self.gdi.mem_dc,
                Some(&pt_src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .map_err(|e| format!("UpdateLayeredWindow failed: {e}"))
        }
    }

    /// Finishes drawing directly into the bound GDI DIBSection (zero WIC copy).
    pub fn end_draw_to_dib_rect(&self, _rx: i32, _ry: i32, _rw: i32, _rh: i32) -> Result<(), String> {
        self.end_draw_to_dib()
    }

    /// Copies the DIB to a normal window DC (used for Screenshot Editor WM_PAINT).
    pub fn blit_to_dc(&self, hdc: HDC) {
        unsafe {
            let _ = BitBlt(hdc, 0, 0, self.width, self.height, self.gdi.mem_dc, 0, 0, SRCCOPY);
        }
    }

    /// Copies only the invalidated sub-rectangle of the DIB to a normal window DC.
    pub fn blit_rect_to_dc(&self, hdc: HDC, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let _ = BitBlt(hdc, x, y, w, h, self.gdi.mem_dc, x, y, SRCCOPY);
        }
    }

    /// Alpha-blends this premultiplied BGRA surface onto a target DC at `(dst_x, dst_y)` (for cached toolbars/popups).
    pub fn alpha_blend_to_dc(&self, hdc: HDC, dst_x: i32, dst_y: i32) {
        unsafe {
            let bf = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = GdiAlphaBlend(
                hdc,
                dst_x,
                dst_y,
                self.width,
                self.height,
                self.gdi.mem_dc,
                0,
                0,
                self.width,
                self.height,
                bf,
            );
        }
    }

    /// Returns the underlying GDI memory DC and mutable top-down PBGRA32 pixel slice.
    /// Must only be called outside `begin_draw`..`end_draw_to_dib` (e.g. to `BitBlt` a base image
    /// directly into the DIB before `begin_draw_no_clear`).
    pub fn dib_hdc_and_slice_mut(&mut self) -> (HDC, &mut [u8]) {
        let slice = unsafe { std::slice::from_raw_parts_mut(self.gdi.dib_bits, self.gdi.dib_byte_len) };
        (self.gdi.mem_dc, slice)
    }

    /// Returns a fresh top-down BGRA32 byte copy of the DIB pixels.
    pub fn copy_bgra_bytes(&self) -> Vec<u8> {
        unsafe { std::slice::from_raw_parts(self.gdi.dib_bits, self.gdi.dib_byte_len).to_vec() }
    }
}

include!("pixel_widgets.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_buffered_dc_render_target_draws_pixels_and_text_into_dib() {
        let ctx = D2dContext::new().expect("D2dContext::new");
        let surf = LayeredSurface::new(&ctx, 128, 64).expect("LayeredSurface::new");
        let fmt1 = ctx
            .make_text_format("Segoe UI", 16.0, true, false, TextAlign::Left, true, false)
            .expect("make_text_format 1");
        let fmt2 = ctx
            .make_text_format("Segoe UI", 16.0, true, false, TextAlign::Left, true, false)
            .expect("make_text_format cached");
        assert_eq!(ctx.text_formats.borrow().len(), 1, "expected cached text format hit");

        surf.begin_draw();
        surf.fill_rect(4.0, 4.0, 32.0, 20.0, ColorF::rgb(255, 80, 40));
        surf.draw_text("Hi", &fmt1, 44.0, 4.0, 76.0, 40.0, ColorF::rgb(255, 255, 255));
        surf.end_draw_to_dib().expect("end_draw_to_dib");

        let bytes = surf.copy_bgra_bytes();
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 128 + x) * 4;
            [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
        };
        assert_eq!(px(10, 10), [40, 80, 255, 255], "solid rect should render premultiplied BGRA directly to DIB");
        assert_eq!(px(0, 0), [0, 0, 0, 0], "cleared background must be transparent");

        let mut text_lit = 0usize;
        for y in 4..44 {
            for x in 44..120 {
                if px(x, y)[3] > 0 {
                    text_lit += 1;
                }
            }
        }
        assert!(text_lit > 10, "expected rendered text pixels in DIB, got {text_lit}");

        // Second frame verifies cached brush color mutation + clear works across frames
        surf.begin_draw();
        surf.fill_rect(4.0, 4.0, 32.0, 20.0, ColorF::rgb(10, 200, 30));
        surf.draw_text("OK", &fmt2, 44.0, 4.0, 76.0, 40.0, ColorF::rgb(255, 255, 255));
        surf.end_draw_to_dib().expect("end_draw_to_dib frame 2");
        let bytes2 = surf.copy_bgra_bytes();
        let i = (10 * 128 + 10) * 4;
        assert_eq!(&bytes2[i..i + 4], &[30, 200, 10, 255]);
    }

    #[test]
    fn resize_if_needed_reuses_dc_render_target_and_draws_cleanly() {
        let ctx = D2dContext::new().expect("D2dContext::new");
        let mut surf = LayeredSurface::new(&ctx, 128, 64).expect("LayeredSurface::new");
        assert!(surf.target.borrow().is_none(), "D2D target must stay lazy until first begin_draw");
        assert!(ctx.d2d.borrow().is_none(), "D2D factory must stay lazy until first begin_draw");

        // Pure-CPU blit must NOT initialize Direct2D/WARP!
        let sprite = [40u8, 80, 255, 255].repeat(4 * 4);
        surf.clear_dib();
        surf.blit_pbgra_nearest(4, 4, &sprite, 8.0, 8.0, 16.0, 16.0, 1.0);
        assert!(surf.target.borrow().is_none(), "pure-CPU blit must not create D2D target");
        assert!(ctx.d2d.borrow().is_none(), "pure-CPU blit must not create D2D factory");
        surf.end_draw_to_dib().expect("pure-CPU end_draw_to_dib no-op");
        let cpu_bytes = surf.copy_bgra_bytes();
        let cpu_off = (12 * 128 + 12) * 4;
        assert_eq!(&cpu_bytes[cpu_off..cpu_off + 4], &[40, 80, 255, 255]);
        assert_eq!(&cpu_bytes[0..4], &[0, 0, 0, 0]);

        // First begin_draw lazily initializes D2D target, and subsequent resizes reuse it.
        let fmt = ctx
            .make_text_format("Segoe UI", 14.0, true, false, TextAlign::Left, true, false)
            .expect("make_text_format");
        surf.begin_draw();
        surf.end_draw_to_dib().expect("init end_draw");
        let rt_ptr_0 = surf.target.borrow().as_ref().unwrap().dc_rt.as_raw();

        for (w, h, col, label) in [
            (128, 64, ColorF::rgb(255, 60, 40), "A1"),
            (320, 180, ColorF::rgb(40, 210, 90), "ResizeUp"),
            (96, 48, ColorF::rgb(50, 130, 255), "Down"),
        ] {
            surf.resize_if_needed(&ctx, w, h).expect("resize_if_needed");
            assert_eq!(surf.width, w);
            assert_eq!(surf.height, h);
            assert_eq!(
                surf.target.borrow().as_ref().unwrap().dc_rt.as_raw(),
                rt_ptr_0,
                "ID2D1DCRenderTarget must be reused across resize to {w}x{h}"
            );

            surf.begin_draw();
            surf.fill_rect(4.0, 4.0, 24.0, 16.0, col);
            surf.draw_text(label, &fmt, 32.0, 4.0, (w - 36) as f32, 32.0, ColorF::rgb(255, 255, 255));
            surf.end_draw_to_dib().expect("end_draw_to_dib");

            let bytes = surf.copy_bgra_bytes();
            assert_eq!(bytes.len(), (w as usize) * (h as usize) * 4);
            let i = (10 * (w as usize) + 10) * 4;
            let exp_b = (col.b * 255.0).round() as u8;
            let exp_g = (col.g * 255.0).round() as u8;
            let exp_r = (col.r * 255.0).round() as u8;
            assert_eq!(&bytes[i..i + 4], &[exp_b, exp_g, exp_r, 255]);
            assert_eq!(&bytes[0..4], &[0, 0, 0, 0]);

            let mut text_lit = 0usize;
            for y in 4..36.min(h as usize) {
                for x in 32..(w as usize).saturating_sub(4) {
                    if bytes[(y * (w as usize) + x) * 4 + 3] > 0 {
                        text_lit += 1;
                    }
                }
            }
            assert!(text_lit > 6, "expected text pixels after resize to {w}x{h}, got {text_lit}");
        }
    }
}
