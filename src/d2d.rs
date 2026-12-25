//! Pure-Rust Single-Buffered Direct2D Software DC Renderer + DirectWrite + UpdateLayeredWindow blitter.
//! Zero GPU / VRAM usage in idle, zero IWICBitmap double-buffering, cached brushes & text formats,
//! native Windows typography + color emoji, crisp nearest-neighbor pixel art.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{Interface, PCWSTR, w};
use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_CUSTOM,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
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
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiAlphaBlend,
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
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    text_formats: RefCell<HashMap<TextFormatKey, IDWriteTextFormat>>,
    round_stroke: Option<ID2D1StrokeStyle>,
}

impl D2dContext {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;
            let round_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let round_stroke = d2d.CreateStrokeStyle(&round_props, None).ok();
            Ok(Self {
                d2d,
                dwrite,
                text_formats: RefCell::new(HashMap::with_capacity(16)),
                round_stroke,
            })
        }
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

        let wfam: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else if semibold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let fmt = self
                .dwrite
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
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout): Result<IDWriteTextLayout, _> = self
                .dwrite
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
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

pub struct LayeredSurface {
    pub width: i32,
    pub height: i32,
    /// Cached single solid brush mutated via `SetColor` — zero COM brush allocs per frame.
    brush: RefCell<Option<ID2D1SolidColorBrush>>,
    /// Optional cached D2D bitmap for nearest-neighbor blitting of a dynamic sprite buffer.
    sprite_bmp: Option<(u32, u32, ID2D1Bitmap)>,
    /// Optional cached D2D bitmap for linear-filtered overlays (e.g. drop-shadow glow).
    linear_bmp: RefCell<Option<(u32, u32, ID2D1Bitmap)>>,
    /// Optional immutable background bitmap (uploaded once, e.g. frozen desktop in screenshot editor).
    static_bg: Option<(u32, u32, ID2D1Bitmap)>,
    pub rt: ID2D1RenderTarget,
    dc_rt: ID2D1DCRenderTarget,
    /// Declared LAST so `dc_rt` and all D2D resources drop BEFORE `DeleteDC`/`DeleteObject`!
    gdi: GdiDib,
}

impl LayeredSurface {
    pub fn new(ctx: &D2dContext, width: i32, height: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let gdi = GdiDib::new(w, h)?;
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
            let dc_rt: ID2D1DCRenderTarget = ctx
                .d2d
                .CreateDCRenderTarget(&props)
                .map_err(|e| format!("CreateDCRenderTarget failed: {e}"))?;
            let subrect = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            dc_rt
                .BindDC(gdi.mem_dc, &subrect)
                .map_err(|e| format!("DCRenderTarget BindDC failed: {e}"))?;
            let rt: ID2D1RenderTarget = dc_rt
                .cast()
                .map_err(|e| format!("cast ID2D1RenderTarget failed: {e}"))?;

            Ok(Self {
                width: w,
                height: h,
                brush: RefCell::new(None),
                sprite_bmp: None,
                linear_bmp: RefCell::new(None),
                static_bg: None,
                rt,
                dc_rt,
                gdi,
            })
        }
    }

    #[inline]
    fn with_brush(&self, col: ColorF, f: impl FnOnce(&ID2D1SolidColorBrush)) {
        let d2d_col = col.to_d2d();
        let mut slot = self.brush.borrow_mut();
        if let Some(ref b) = *slot {
            unsafe {
                b.SetColor(&d2d_col);
            }
            f(b);
            return;
        }
        if let Ok(b) = unsafe { self.rt.CreateSolidColorBrush(&d2d_col, None) } {
            f(&b);
            *slot = Some(b);
        }
    }

    pub fn resize_if_needed(&mut self, ctx: &D2dContext, width: i32, height: i32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        // Drop cached bitmaps first so transient memory drops before allocating the new DIB.
        self.static_bg = None;
        self.sprite_bmp = None;
        *self.linear_bmp.borrow_mut() = None;

        let new_gdi = GdiDib::new(w, h)?;
        let subrect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        if unsafe { self.dc_rt.BindDC(new_gdi.mem_dc, &subrect) }.is_ok() {
            // Reuses existing ID2D1DCRenderTarget & cached solid brush; immediately drops old DIB!
            self.gdi = new_gdi;
            self.width = w;
            self.height = h;
            Ok(())
        } else {
            drop(new_gdi);
            *self = Self::new(ctx, w, h)?;
            Ok(())
        }
    }

    pub fn begin_draw(&self) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn begin_draw_no_clear(&self) {
        unsafe {
            self.rt.BeginDraw();
        }
    }

    /// Uploads an immutable PBGRA32 image once into a cached D2D bitmap (0 copy per frame thereafter).
    pub fn upload_static_bg(&mut self, src_w: u32, src_h: u32, pbgra: &[u8]) {
        if src_w == 0 || src_h == 0 || pbgra.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            if let Ok(bmp) = self.rt.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                    width: src_w,
                    height: src_h,
                },
                Some(pbgra.as_ptr() as *const _),
                src_w * 4,
                &props,
            ) {
                self.static_bg = Some((src_w, src_h, bmp));
            }
        }
    }

    /// Blits only the sub-rectangle `(x, y, w, h)` of the cached static background (1:1 pixels).
    pub fn draw_static_bg_rect(&self, x: f32, y: f32, w: f32, h: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some((_, _, ref bmp)) = self.static_bg {
            let rc = D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            unsafe {
                self.rt.DrawBitmap(
                    bmp,
                    Some(&rc),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    Some(&rc),
                );
            }
        }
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
        self.with_brush(col, |brush| unsafe {
            self.rt.FillRectangle(&rect, brush);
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
        self.with_brush(col, |brush| unsafe {
            self.rt.DrawRectangle(&rect, brush, stroke, None);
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
        self.with_brush(col, |brush| unsafe {
            self.rt.FillRoundedRectangle(&rr, brush);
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
        self.with_brush(col, |brush| unsafe {
            self.rt.DrawRoundedRectangle(&rr, brush, stroke, None);
        });
    }

    pub fn draw_line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: ColorF) {
        self.with_brush(col, |brush| unsafe {
            self.rt.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                brush,
                width,
                None,
            );
        });
    }

    pub fn draw_line_round(&self, ctx: &D2dContext, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: ColorF) {
        self.with_brush(col, |brush| unsafe {
            self.rt.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                brush,
                width,
                ctx.round_stroke.as_ref(),
            );
        });
    }

    pub fn draw_dashed_rect(&self, ctx: &D2dContext, x: f32, y: f32, w: f32, h: f32, stroke: f32, dash: f32, gap: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                ..Default::default()
            };
            let dashes = [dash / stroke.max(1.0), gap / stroke.max(1.0)];
            let style = ctx.d2d.CreateStrokeStyle(&props, Some(&dashes)).ok();
            let half = stroke * 0.5;
            let rect = D2D_RECT_F {
                left: x + half,
                top: y + half,
                right: x + w - half,
                bottom: y + h - half,
            };
            self.with_brush(col, |brush| {
                self.rt.DrawRectangle(&rect, brush, stroke, style.as_ref());
            });
        }
    }

    pub fn fill_triangle(&self, ctx: &D2dContext, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), col: ColorF) {
        unsafe {
            let Ok(geo) = ctx.d2d.CreatePathGeometry() else { return; };
            let Ok(sink) = geo.Open() else { return; };
            sink.BeginFigure(D2D_POINT_2F { x: p0.0, y: p0.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: p1.0, y: p1.1 });
            sink.AddLine(D2D_POINT_2F { x: p2.0, y: p2.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.with_brush(col, |brush| {
                self.rt.FillGeometry(&geo, brush, None);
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
        self.with_brush(col, |brush| unsafe {
            self.rt.FillEllipse(&ell, brush);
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
        self.with_brush(col, |brush| unsafe {
            self.rt.DrawEllipse(&ell, brush, stroke, None);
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
        unsafe {
            let Ok(geo) = ctx.d2d.CreatePathGeometry() else { return; };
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
            self.with_brush(col, |brush| {
                self.rt.DrawGeometry(&geo, brush, width, ctx.round_stroke.as_ref());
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
        self.with_brush(col, |brush| unsafe {
            self.rt.DrawText(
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
        unsafe {
            let rect = D2D_RECT_F {
                left: x,
                top: y,
                right: x + w.max(0.0),
                bottom: y + h.max(0.0),
            };
            self.rt.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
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
        unsafe {
            self.rt.SetTransform(&rot);
        }
    }

    fn end_diamond(&self) {
        unsafe { self.rt.SetTransform(&Matrix3x2::identity()); }
    }

    /// Uploads a PBGRA32 buffer (e.g. 180x158 pet stage) and draws it with crisp nearest-neighbor scaling.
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
        if src_w == 0 || src_h == 0 || pbgra.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        unsafe {
            let need_create = match &self.sprite_bmp {
                Some((bw, bh, _)) => *bw != src_w || *bh != src_h,
                None => true,
            };
            if need_create {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                if let Ok(bmp) = self.rt.CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: src_w,
                        height: src_h,
                    },
                    Some(pbgra.as_ptr() as *const _),
                    src_w * 4,
                    &props,
                ) {
                    self.sprite_bmp = Some((src_w, src_h, bmp));
                }
            } else if let Some((_, _, ref bmp)) = self.sprite_bmp {
                let _ = bmp.CopyFromMemory(None, pbgra.as_ptr() as *const _, src_w * 4);
            }

            if let Some((_, _, ref bmp)) = self.sprite_bmp {
                let dest = D2D_RECT_F {
                    left: dst_x,
                    top: dst_y,
                    right: dst_x + dst_w,
                    bottom: dst_y + dst_h,
                };
                self.rt.DrawBitmap(
                    bmp,
                    Some(&dest),
                    opacity.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
        }
    }

    /// Uploads a PBGRA32 buffer (e.g. Gaussian drop-shadow glow) into a cached bitmap and draws it with smooth linear filtering.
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
        if src_w == 0 || src_h == 0 || pbgra.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        unsafe {
            let mut slot = self.linear_bmp.borrow_mut();
            let need_create = match &*slot {
                Some((bw, bh, _)) => *bw != src_w || *bh != src_h,
                None => true,
            };
            if need_create {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                if let Ok(bmp) = self.rt.CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: src_w,
                        height: src_h,
                    },
                    Some(pbgra.as_ptr() as *const _),
                    src_w * 4,
                    &props,
                ) {
                    *slot = Some((src_w, src_h, bmp));
                }
            } else if let Some((_, _, ref bmp)) = *slot {
                let _ = bmp.CopyFromMemory(None, pbgra.as_ptr() as *const _, src_w * 4);
            }
            if let Some((_, _, ref bmp)) = *slot {
                let dest = D2D_RECT_F {
                    left: dst_x,
                    top: dst_y,
                    right: dst_x + dst_w,
                    bottom: dst_y + dst_h,
                };
                self.rt.DrawBitmap(
                    bmp,
                    Some(&dest),
                    opacity.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }

    /// Finishes drawing directly into the bound GDI DIBSection (zero WIC copy).
    pub fn end_draw_to_dib(&self) -> Result<(), String> {
        unsafe {
            self.rt
                .EndDraw(None, None)
                .map_err(|e| format!("D2D EndDraw failed: {e}"))?;
            let _ = &self.dc_rt;
            Ok(())
        }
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
        let fmt = ctx
            .make_text_format("Segoe UI", 14.0, true, false, TextAlign::Left, true, false)
            .expect("make_text_format");
        let rt_ptr_0 = surf.dc_rt.as_raw();

        for (w, h, col, label) in [
            (128, 64, ColorF::rgb(255, 60, 40), "A1"),
            (320, 180, ColorF::rgb(40, 210, 90), "ResizeUp"),
            (96, 48, ColorF::rgb(50, 130, 255), "Down"),
        ] {
            surf.resize_if_needed(&ctx, w, h).expect("resize_if_needed");
            assert_eq!(surf.width, w);
            assert_eq!(surf.height, h);
            assert_eq!(
                surf.dc_rt.as_raw(),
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
