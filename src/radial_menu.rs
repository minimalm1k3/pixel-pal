//! Adaptive 4-side semi-radial hover quick-action menu around Pixel Pal.
//! 5 floating circular icon buttons arranged in a half-ring (Top / Bottom / Left / Right
//! chosen automatically from monitor margins & permanent overlays like the Mini-Player).

use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::i18n::{self, Lang};
use crate::win_monitor::MonitorWorkArea;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialSide {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialAction {
    Screenshot,
    ToggleMonitor,
    ToggleDock,
    AwayBreak,
    Reminder,
}

const ACTIONS: [RadialAction; 5] = [
    RadialAction::AwayBreak,
    RadialAction::Reminder,
    RadialAction::Screenshot,
    RadialAction::ToggleMonitor,
    RadialAction::ToggleDock,
];

#[derive(Clone, Copy, Debug)]
pub struct RadialHit {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub action: RadialAction,
}

pub struct RadialMenuState {
    pub progress: f32,
    pub side: RadialSide,
    pub side_locked: bool,
    pub hovered_action: Option<RadialAction>,
    pub hover_progress: [f32; ACTIONS.len()],
    pub pressed_action: Option<RadialAction>,
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub hits: Vec<RadialHit>,
}

impl Default for RadialMenuState {
    fn default() -> Self {
        Self {
            progress: 0.0,
            side: RadialSide::Top,
            side_locked: false,
            hovered_action: None,
            hover_progress: [0.0; ACTIONS.len()],
            pressed_action: None,
            win_x: 0,
            win_y: 0,
            win_w: 260,
            win_h: 260,
            hits: Vec::new(),
        }
    }
}

impl RadialMenuState {
    /// Chooses the cleanest half-circle orientation based on monitor space around the pet
    /// and whether permanent overlays (Mini-Player / Break bubble) occupy the space above or below the pet.
    pub fn pick_side(
        pet_bounds: (i32, i32, i32, i32, i32, i32),
        wa: MonitorWorkArea,
        dpi: f32,
        top_occupied: bool,
        bottom_occupied: bool,
    ) -> RadialSide {
        let (_, _, l, t, r, b) = pet_bounds;
        let d = dpi.max(1.0);
        let space_top = (t - wa.work.y) as f32;
        let space_bottom = ((wa.work.y + wa.work.h) - b) as f32;
        let space_left = (l - wa.work.x) as f32;
        let space_right = ((wa.work.x + wa.work.w) - r) as f32;

        let need_main = 88.0 * d;
        let need_cross = 68.0 * d;

        if !top_occupied && space_top >= need_main {
            if space_right < need_cross && space_left >= need_main {
                return RadialSide::Left;
            }
            if space_left < need_cross && space_right >= need_main {
                return RadialSide::Right;
            }
            return RadialSide::Top;
        }
        if !bottom_occupied && space_bottom >= need_main && space_left >= need_cross && space_right >= need_cross {
            return RadialSide::Bottom;
        }
        if space_left >= space_right {
            RadialSide::Left
        } else {
            RadialSide::Right
        }
    }

    pub fn reset(&mut self) {
        self.progress = 0.0;
        self.side_locked = false;
        self.hovered_action = None;
        self.hover_progress.fill(0.0);
        self.pressed_action = None;
        self.hits.clear();
    }

    pub fn hover_animating(&self) -> bool {
        ACTIONS.iter().zip(self.hover_progress).any(|(&action, t)| {
            if self.hovered_action == Some(action) { t < 1.0 } else { t > 0.0 }
        })
    }

    fn hover_scale(&self, index: usize) -> f32 {
        let t = self.hover_progress[index];
        1.0 + 0.15 * t * t * (3.0 - 2.0 * t)
    }

    /// Steps smooth 160ms open/close animation; returns true while visually animating or visible.
    pub fn step(&mut self, active: bool, dt: f32) -> bool {
        let target = if active { 1.0 } else { 0.0 };
        let speed = if active { 1.0 / 0.16 } else { 1.0 / 0.12 };
        let prev = self.progress;
        if self.progress < target {
            self.progress = (self.progress + dt * speed).min(1.0);
        } else if self.progress > target {
            self.progress = (self.progress - dt * speed).max(0.0);
        }
        if self.progress <= 0.001 {
            self.reset();
        } else {
            // Separate progress per button lets the old and new highlights cross-fade.
            for (&action, t) in ACTIONS.iter().zip(&mut self.hover_progress) {
                let direction = if self.hovered_action == Some(action) { 1.0 } else { -1.0 };
                *t = (*t + direction * dt / 0.16).clamp(0.0, 1.0);
            }
        }
        (self.progress - prev).abs() > 0.0005 || self.progress > 0.001
    }

    // A mouse-up from the Hub or from a previous menu must never trigger an action.
    pub fn release(&mut self, hit: Option<RadialAction>) -> Option<RadialAction> {
        self.pressed_action.take().filter(|pressed| Some(*pressed) == hit)
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<RadialAction> {
        for h in &self.hits {
            if (lx - h.cx).hypot(ly - h.cy) <= h.radius + 3.0 {
                return Some(h.action);
            }
        }
        None
    }

    /// Keep an already open menu visible across transparent gaps. This is separate
    /// from hit_test so the gaps are neither clickable nor highlighted.
    pub fn keeps_open(
        &self,
        cursor: (i32, i32),
        pet: (i32, i32, i32, i32, i32, i32),
        dpi: f32,
    ) -> bool {
        if self.progress <= 0.001 || self.hits.is_empty() {
            return false;
        }
        let (cx, cy, left, top, right, bottom) = pet;
        let (x, y) = ((cursor.0 - self.win_x) as f32, (cursor.1 - self.win_y) as f32);
        let (px, py) = ((cx - self.win_x) as f32, (cy - self.win_y) as f32);
        let padding = 10.0 * dpi.max(1.0);
        // Approximate the convex hull of the padded circles and the pet's midline
        // with 16 supporting lines. Use the actual animated, screen-clamped centres.
        (0..16).all(|i| {
            let (ny, nx) = (i as f32 * std::f32::consts::TAU / 16.0).sin_cos();
            let half_span = match self.side {
                RadialSide::Top | RadialSide::Bottom => nx.abs() * (right - left) as f32 * 0.5,
                RadialSide::Left | RadialSide::Right => ny.abs() * (bottom - top) as f32 * 0.5,
            };
            let pet_edge = px * nx + py * ny + half_span;
            let edge = self.hits.iter().fold(pet_edge, |edge, h| {
                edge.max(h.cx * nx + h.cy * ny + h.radius)
            });
            x * nx + y * ny <= edge + padding
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        pet_bounds: (i32, i32, i32, i32, i32, i32),
        wa: MonitorWorkArea,
        dpi: f32,
        lang: Lang,
        sys_monitor_on: bool,
        dock_on: bool,
        away_on: bool,
        top_occupied: bool,
        bottom_occupied: bool,
        overlay_bottom_screen_y: Option<i32>,
    ) -> Result<(), String> {
        let (pet_cx, pet_cy, pet_l, pet_t, pet_r, pet_b) = pet_bounds;
        let d = dpi.max(1.0);

        if !self.side_locked
            || (top_occupied && self.side == RadialSide::Top)
            || (bottom_occupied && self.side == RadialSide::Bottom)
        {
            self.side = Self::pick_side(pet_bounds, wa, d, top_occupied, bottom_occupied);
            self.side_locked = true;
        }

        let btn_r_base = (19.0 * d).round();
        let pet_half_w = ((pet_r - pet_l).max(32) as f32) * 0.5;
        let pet_half_h = ((pet_b - pet_t).max(32) as f32) * 0.5;
        // 5 buttons arranged symmetrically so every circle clears the pet's corners cleanly
        let sin_outer = 60.0f32.to_radians().sin();
        let cos_outer = 60.0f32.to_radians().cos();
        let orbit_r = match self.side {
            RadialSide::Top | RadialSide::Bottom => ((pet_half_h + btn_r_base + 12.0 * d)
                .max((pet_half_w + btn_r_base + 10.0 * d) / sin_outer)
                .max((pet_half_h + btn_r_base + 4.0 * d) / cos_outer.max(0.65)))
            .clamp(94.0 * d, 152.0 * d),
            RadialSide::Left | RadialSide::Right => ((pet_half_w + btn_r_base + 12.0 * d)
                .max((pet_half_h + btn_r_base + 10.0 * d) / sin_outer)
                .max((pet_half_w + btn_r_base + 4.0 * d) / cos_outer.max(0.65)))
            .clamp(94.0 * d, 152.0 * d),
        };

        // Generous surface around pet center so buttons (including 5-button horizontal strip) + tooltip never clip
        let half_ext = (orbit_r + btn_r_base + 130.0 * d)
            .max(pet_half_w + btn_r_base * 2.0 + 4.0 * (btn_r_base * 2.35) + 40.0 * d)
            .ceil() as i32;
        let sw = (half_ext * 2).max(220);
        let sh = (half_ext * 2).max(220);

        // Anchor centered on pet, clamped softly to monitor so tooltip stays on screen
        let raw_wx = pet_cx - sw / 2;
        let raw_wy = pet_cy - sh / 2;
        let min_wx = wa.monitor.x;
        let max_wx = (wa.monitor.x + wa.monitor.w - sw).max(min_wx);
        let min_wy = wa.monitor.y;
        let max_wy = (wa.monitor.y + wa.monitor.h - sh).max(min_wy);
        self.win_x = raw_wx.clamp(min_wx, max_wx);
        self.win_y = raw_wy.clamp(min_wy, max_wy);
        self.win_w = sw;
        self.win_h = sh;

        surf.resize_if_needed(ctx, sw, sh)?;
        surf.begin_draw();
        self.hits.clear();

        let origin_x = (pet_cx - self.win_x) as f32;
        let origin_y = (pet_cy - self.win_y) as f32;

        // Half-circle angles for Top/Bottom; compact staggered side cluster for Left/Right
        // so buttons NEVER overlap the Mini-Player/Bubbles above the head OR the Windows taskbar below!
        let center_deg: f32 = match self.side {
            RadialSide::Top => -90.0,
            RadialSide::Bottom => 90.0,
            RadialSide::Left => 180.0,
            RadialSide::Right => 0.0,
        };
        let offsets_deg: [f32; 5] = match self.side {
            RadialSide::Bottom => [60., 30., 0., -30., -60.], // Keep left-to-right order visually
            _ => [-60., -30., 0., 30., 60.],
        };

        // Compute work-area bounds in window-local coordinates so buttons never clip onto the taskbar
        let min_local_x = ((wa.work.x - self.win_x) as f32 + btn_r_base + 6.0 * d)
            .clamp(btn_r_base + 6.0 * d, sw as f32 - btn_r_base - 6.0 * d);
        let max_local_x = (((wa.work.x + wa.work.w) - self.win_x) as f32 - btn_r_base - 6.0 * d)
            .clamp(min_local_x, sw as f32 - btn_r_base - 6.0 * d);
        let min_local_y = ((wa.work.y - self.win_y) as f32 + btn_r_base + 6.0 * d)
            .clamp(btn_r_base + 6.0 * d, sh as f32 - btn_r_base - 6.0 * d);
        let max_local_y = (((wa.work.y + wa.work.h) - self.win_y) as f32 - btn_r_base - 6.0 * d)
            .clamp(min_local_y, sh as f32 - btn_r_base - 6.0 * d);

        let mut hovered_tip: Option<(f32, f32, String)> = None;

        for (i, &action) in ACTIONS.iter().enumerate() {
            // Subtle staggered wave pop-out
            let stagger = (i as f32) * 0.10;
            let t = ((self.progress - stagger) / (1.0 - stagger * 0.85)).clamp(0.0, 1.0);
            if t <= 0.005 {
                continue;
            }
            // Gentle ease-out-back (4% spring settle)
            let inv = t - 1.0;
            let ease = (1.0 + 1.45 * inv * inv * inv + 0.45 * inv * inv).clamp(0.0, 1.06);
            let alpha = t.sqrt().clamp(0.0, 1.0);

            let (target_x, target_y) = match self.side {
                RadialSide::Left | RadialSide::Right => {
                    let dir = if self.side == RadialSide::Left { -1.0f32 } else { 1.0f32 };
                    let near_x = origin_x + dir * (pet_half_w + btn_r_base + 14.0 * d);
                    let row_step = (btn_r_base * 2.40).ceil();
                    let ov_top_bound = overlay_bottom_screen_y
                        .map(|y| ((y - self.win_y) as f32 + btn_r_base + 4.0 * d).max(min_local_y))
                        .unwrap_or(min_local_y);
                    let avail_h = max_local_y - ov_top_bound;
                    if overlay_bottom_screen_y.is_some() && avail_h < row_step * 2.1 {
                        // Pet is near/docked on the taskbar with a top overlay (Mini-Player / bubble):
                        // arrange all 5 buttons in a sleek horizontal row beside the pet inside [ov_top_bound, max_local_y].
                        let cy = if ov_top_bound <= max_local_y {
                            (ov_top_bound + max_local_y) * 0.5
                        } else {
                            max_local_y
                        };
                        let step_x = (btn_r_base * 2.32).ceil();
                        let tx = near_x + dir * (i as f32) * step_x;
                        (tx, cy)
                    } else {
                        // Balanced 2-column staggered layout: 3 inner buttons (0, 1, 2) + 2 outer buttons (3, 4)
                        // vertically centered so the 5th button never juts out into a 3rd column.
                        let row_half = row_step * 0.5;
                        let col_step = (btn_r_base * 2.18).ceil();
                        let min_cy_work = min_local_y + row_step;
                        let max_cy_work = (max_local_y - row_step).max(min_cy_work);
                        let min_cy = (ov_top_bound + row_step).max(min_cy_work).min(max_cy_work);
                        let safe_cy = (origin_y + 6.0 * d).clamp(min_cy, max_cy_work);
                        if i < 3 {
                            let ty = safe_cy + (i as f32 - 1.0) * row_step;
                            (near_x, ty)
                        } else {
                            let tx = near_x + dir * col_step;
                            let ty = safe_cy + if i == 3 { -row_half } else { row_half };
                            (tx, ty)
                        }
                    }
                }
                RadialSide::Top | RadialSide::Bottom => {
                    let angle = (center_deg + offsets_deg[i]).to_radians();
                    (origin_x + angle.cos() * orbit_r, origin_y + angle.sin() * orbit_r)
                }
            };

            let pop = 0.35 + 0.65 * ease;
            let bx = (origin_x + (target_x - origin_x) * pop).clamp(min_local_x, max_local_x);
            let by = (origin_y + (target_y - origin_y) * pop).clamp(min_local_y, max_local_y);

            let is_hov = self.hovered_action == Some(action);
            let r = btn_r_base * (0.65 + 0.35 * ease) * self.hover_scale(i);

            let (fill, border_col, icon_col) = match action {
                RadialAction::Reminder => (
                    ColorF::rgb(223, 115, 41),
                    ColorF::rgb(255, 214, 129),
                    ColorF::rgb(255, 255, 255),
                ),
                RadialAction::Screenshot => (
                    if is_hov { ColorF::rgb(102, 206, 252) } else { ColorF::rgb(56, 189, 248) },
                    ColorF::rgb(186, 230, 253),
                    ColorF::rgb(255, 255, 255),
                ),
                RadialAction::ToggleMonitor => {
                    if sys_monitor_on {
                        (
                            if is_hov { ColorF::rgb(74, 222, 128) } else { ColorF::rgb(34, 197, 94) },
                            ColorF::rgb(187, 247, 208),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            if is_hov { ColorF::rgb(45, 59, 82) } else { ColorF::rgb(24, 34, 52) },
                            if is_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(71, 85, 105) },
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
                RadialAction::ToggleDock => {
                    if dock_on {
                        (
                            if is_hov { ColorF::rgb(167, 139, 250) } else { ColorF::rgb(139, 92, 246) },
                            ColorF::rgb(221, 214, 254),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            if is_hov { ColorF::rgb(45, 59, 82) } else { ColorF::rgb(24, 34, 52) },
                            if is_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(71, 85, 105) },
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
                RadialAction::AwayBreak => {
                    if away_on {
                        (
                            if is_hov { ColorF::rgb(251, 191, 36) } else { ColorF::rgb(245, 158, 11) },
                            ColorF::rgb(254, 243, 199),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            if is_hov { ColorF::rgb(45, 59, 82) } else { ColorF::rgb(24, 34, 52) },
                            if is_hov { ColorF::rgb(251, 191, 36) } else { ColorF::rgb(71, 85, 105) },
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
            };

            let with_a = |c: ColorF, mul: f32| ColorF { a: c.a * alpha * mul, ..c };

            // Soft subtle rim shadow + crisp outer dark ring for contrast on any wallpaper
            surf.fill_circle(bx, by + 2.0 * d, r + 1.0 * d, with_a(ColorF::rgba(0, 0, 0, 82), 1.0));
            surf.fill_circle(bx, by, r + 1.5 * d, with_a(ColorF::rgb(7, 11, 19), 0.92));
            surf.fill_circle(bx, by, r, with_a(fill, 1.0));
            surf.stroke_circle(bx, by, r - 0.75 * d, 1.5 * d, with_a(border_col, if is_hov { 0.95 } else { 0.55 }));

            // Crisp vector icon inside the circle
            draw_radial_icon(ctx, surf, action, bx, by, r * 0.56, with_a(icon_col, 1.0), d);

            self.hits.push(RadialHit {
                cx: bx,
                cy: by,
                radius: btn_r_base * 1.15,
                action,
            });

            if is_hov && self.progress > 0.55 {
                let label = match action {
                    RadialAction::Reminder => i18n::tr(lang, "Напомнить", "Reminder").into(),
                    RadialAction::Screenshot => i18n::tr(lang, "Скриншот", "Screenshot").to_string(),
                    RadialAction::ToggleMonitor => {
                        if sys_monitor_on {
                            i18n::tr(lang, "Мониторинг: ВКЛ", "Monitor: ON").to_string()
                        } else {
                            i18n::tr(lang, "Мониторинг: ВЫКЛ", "Monitor: OFF").to_string()
                        }
                    }
                    RadialAction::ToggleDock => {
                        if dock_on {
                            i18n::tr(lang, "На панели: ВКЛ", "Taskbar: ON").to_string()
                        } else {
                            i18n::tr(lang, "На панели: ВЫКЛ", "Taskbar: OFF").to_string()
                        }
                    }
                    RadialAction::AwayBreak => {
                        if away_on {
                            i18n::tr(lang, "Перерыв: ВКЛ", "Break: ON").to_string()
                        } else {
                            i18n::tr(lang, "Перерыв", "Break").to_string()
                        }
                    }
                };
                hovered_tip = Some((bx, by, label));
            }
        }

        // Crisp tooltip pill for the hovered button (no shadow, pixel-art theme!)
        if let Some((bx, by, label)) = hovered_tip {
            if let Ok(fmt) = ctx.make_text_format("Consolas", 11.5 * d, true, false, TextAlign::Center, true, false) {
                let tw = ctx.measure_text(&label, &fmt, 220.0 * d, 22.0 * d).0;
                let pw = (tw + 16.0 * d).ceil();
                let ph = (22.0 * d).round();
                let b15 = (1.5 * d).round().max(1.0);
                let tip_min_x = ((wa.work.x - self.win_x) as f32 + 4.0 * d).max(4.0 * d);
                let tip_max_x = (((wa.work.x + wa.work.w) - self.win_x) as f32 - pw - 4.0 * d)
                    .min(sw as f32 - pw - 4.0 * d)
                    .max(tip_min_x);
                let tip_min_y = ((wa.work.y - self.win_y) as f32 + 4.0 * d).max(4.0 * d);
                let tip_max_y = (((wa.work.y + wa.work.h) - self.win_y) as f32 - ph - 4.0 * d)
                    .min(sh as f32 - ph - 4.0 * d)
                    .max(tip_min_y);
                let (mut tx, mut ty) = match self.side {
                    RadialSide::Top => {
                        let above = by - btn_r_base - ph - 8.0 * d;
                        let y = if above < tip_min_y { by + btn_r_base + 8.0 * d } else { above };
                        (bx - pw * 0.5, y)
                    }
                    RadialSide::Bottom => {
                        let below = by + btn_r_base + 8.0 * d;
                        let y = if below > tip_max_y { by - btn_r_base - ph - 8.0 * d } else { below };
                        (bx - pw * 0.5, y)
                    }
                    RadialSide::Left => {
                        let left = bx - btn_r_base - pw - 8.0 * d;
                        if left < tip_min_x {
                            let above = by - btn_r_base - ph - 8.0 * d;
                            let y = if above < tip_min_y { by + btn_r_base + 8.0 * d } else { above };
                            (bx - pw * 0.5, y)
                        } else {
                            (left, by - ph * 0.5)
                        }
                    }
                    RadialSide::Right => {
                        let right = bx + btn_r_base + 8.0 * d;
                        if right > tip_max_x {
                            let above = by - btn_r_base - ph - 8.0 * d;
                            let y = if above < tip_min_y { by + btn_r_base + 8.0 * d } else { above };
                            (bx - pw * 0.5, y)
                        } else {
                            (right, by - ph * 0.5)
                        }
                    }
                };
                tx = tx.clamp(tip_min_x, tip_max_x).round();
                ty = ty.clamp(tip_min_y, tip_max_y).round();
                surf.fill_rounded_rect(tx, ty, pw, ph, 6.0 * d, ColorF::rgba(16, 22, 36, 242));
                surf.stroke_rounded_rect(tx, ty, pw, ph, 6.0 * d, b15, ColorF::rgb(56, 189, 248));
                surf.draw_text(&label, &fmt, tx, ty, pw, ph, ColorF::rgb(241, 245, 249));
            }
        }

        Ok(())
    }
}

fn draw_radial_icon(
    ctx: &D2dContext,
    surf: &LayeredSurface,
    action: RadialAction,
    cx: f32,
    cy: f32,
    s: f32,
    col: ColorF,
    dpi: f32,
) {
    let sw = (1.9 * dpi).max(1.5);
    match action {
        RadialAction::Reminder => {
            surf.stroke_circle(cx, cy, s * 0.72, sw, col);
            surf.draw_line(cx, cy, cx, cy - s * 0.5, sw, col);
            surf.draw_line(cx, cy, cx + s * 0.4, cy, sw, col);
            for side in [-1., 1.] {
                surf.fill_rect(cx + side * s * 0.72 - sw, cy - s, sw * 2., sw * 2., col)
            }
        }
        RadialAction::Screenshot => {
            // Crisp viewfinder / camera icon
            let w = s * 1.75;
            let h = s * 1.32;
            let x = cx - w * 0.5;
            let y = cy - h * 0.5 + 1.0 * dpi;
            surf.stroke_rounded_rect(x, y, w, h, 2.5 * dpi, sw, col);
            // Top camera hump
            let nw = w * 0.36;
            let nh = 2.6 * dpi;
            surf.fill_rounded_rect(cx - nw * 0.5, y - nh + 0.5 * dpi, nw, nh, 1.2 * dpi, col);
            // Center lens ring
            surf.stroke_circle(cx, y + h * 0.5, h * 0.27, sw * 0.9, col);
        }
        RadialAction::ToggleMonitor => {
            // Crisp EKG pulse activity wave
            let pts = [
                (cx - s * 0.90, cy + s * 0.08),
                (cx - s * 0.45, cy + s * 0.08),
                (cx - s * 0.22, cy - s * 0.62),
                (cx + s * 0.12, cy + s * 0.66),
                (cx + s * 0.40, cy - s * 0.16),
                (cx + s * 0.56, cy + s * 0.08),
                (cx + s * 0.90, cy + s * 0.08),
            ];
            surf.draw_polyline_round(ctx, &pts, 0.0, 0.0, sw, col);
        }
        RadialAction::ToggleDock => {
            // Crisp "dock down onto taskbar" icon (downward arrow + horizontal bar)
            let bar_y = cy + s * 0.68;
            surf.draw_line_round(ctx, cx - s * 0.78, bar_y, cx + s * 0.78, bar_y, sw * 1.15, col);
            let arrow_tip_y = cy + s * 0.26;
            let arrow_top_y = cy - s * 0.78;
            surf.draw_line_round(ctx, cx, arrow_top_y, cx, arrow_tip_y, sw, col);
            surf.draw_line_round(ctx, cx - s * 0.42, arrow_tip_y - s * 0.42, cx, arrow_tip_y, sw, col);
            surf.draw_line_round(ctx, cx + s * 0.42, arrow_tip_y - s * 0.42, cx, arrow_tip_y, sw, col);
        }
        RadialAction::AwayBreak => {
            // Crisp filled coffee cup + rounded handle + saucer (matching reference icon)
            let cup_w = s * 1.12;
            let cup_h = s * 0.92;
            let cup_l = cx - s * 0.66;
            let cup_t = cy - s * 0.48;
            // Filled cup body (flat top, gently rounded bottom)
            surf.fill_rounded_rect(cup_l, cup_t, cup_w, cup_h, 3.0 * dpi, col);
            surf.fill_rect(cup_l, cup_t, cup_w, cup_h * 0.42, col);
            // Rounded cup handle on the right
            let h_w = s * 0.44;
            let h_h = cup_h * 0.60;
            surf.stroke_rounded_rect(
                cup_l + cup_w - 1.5 * dpi,
                cup_t + cup_h * 0.14,
                h_w,
                h_h,
                h_h * 0.45,
                sw * 0.95,
                col,
            );
            // Clean saucer pill underneath
            let saucer_w = s * 1.46;
            let saucer_h = (2.1 * dpi).max(1.8);
            let saucer_x = cx - saucer_w * 0.52;
            let saucer_y = cup_t + cup_h + 2.2 * dpi;
            surf.fill_rounded_rect(saucer_x, saucer_y, saucer_w, saucer_h, saucer_h * 0.5, col);
        }
    }
}

#[test]
fn hover_grows_and_shrinks_smoothly_even_when_switching_buttons() {
    let mut menu = RadialMenuState::default();
    menu.step(true, 0.2);
    menu.hovered_action = Some(ACTIONS[0]);
    assert!(menu.hover_animating());
    menu.step(true, 0.08);
    let half = menu.hover_scale(0);
    assert!(half > 1.0 && half < 1.15);
    menu.step(true, 0.08);
    assert!((menu.hover_scale(0) - 1.15).abs() < 0.001);
    assert!(!menu.hover_animating());
    menu.hovered_action = Some(ACTIONS[1]);
    menu.step(true, 0.08);
    assert_eq!(menu.hover_scale(0), half);
    assert_eq!(menu.hover_scale(1), half);
    menu.hovered_action = None;
    menu.step(true, 0.08);
    assert!(!menu.hover_animating());
    assert_eq!(menu.hover_scale(1), 1.0);
    menu.hovered_action = Some(ACTIONS[2]);
    menu.step(true, 0.1);
    menu.reset();
    assert_eq!(menu.hover_scale(2), 1.0);
}

#[test]
fn rejects_stale_mouse_release() {
    let mut menu = RadialMenuState::default();
    let action = Some(RadialAction::Reminder);
    assert_eq!(menu.release(action), None);
    menu.pressed_action = action;
    menu.step(false, 0.2);
    assert_eq!(menu.release(action), None);
    menu.pressed_action = action;
    assert_eq!(menu.release(Some(RadialAction::Screenshot)), None);
    menu.pressed_action = action;
    assert_eq!(menu.release(action), action);
    assert_eq!(menu.release(action), None);
}

#[test]
fn side_layout_uses_two_columns_and_clears_persistent_overlay_above() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 320, 320).unwrap();
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor: area, work: area };
    let pet_bounds = (960, 700, 900, 620, 1020, 780);
    let overlay_bottom = 660;

    for side in [RadialSide::Left, RadialSide::Right] {
        let mut menu = RadialMenuState {
            side,
            side_locked: true,
            progress: 1.0,
            ..Default::default()
        };
        menu.render(
            &ctx,
            &mut surf,
            pet_bounds,
            wa,
            1.0,
            Lang::Ru,
            false,
            false,
            false,
            true,
            false,
            Some(overlay_bottom),
        )
        .unwrap();
        let _ = surf.end_draw_to_dib();
        assert_eq!(menu.hits.len(), 5);

        // Distinct rounded X coordinates must be at most 2 columns (3 inner + 2 outer)
        let mut cols: Vec<i32> = menu.hits.iter().map(|h| h.cx.round() as i32).collect();
        cols.sort_unstable();
        cols.dedup_by(|a, b| (*a - *b).abs() <= 2);
        assert_eq!(cols.len(), 2, "{side:?} must lay out 5 buttons in 2 columns, got {cols:?}");

        // No overlapping buttons
        for (i, a) in menu.hits.iter().enumerate() {
            for b in &menu.hits[..i] {
                assert!(
                    (a.cx - b.cx).hypot(a.cy - b.cy) >= a.radius + b.radius - 0.5,
                    "{side:?} buttons {i} overlap"
                );
            }
            // Top edge of every button must clear overlay_bottom_screen_y
            let top_screen = menu.win_y as f32 + a.cy - 19.0;
            assert!(
                top_screen >= overlay_bottom as f32,
                "{side:?} button top ({top_screen}) overlapped persistent overlay bottom ({overlay_bottom})"
            );
        }
    }
}

#[test]
fn taskbar_docked_pet_with_mini_player_uses_horizontal_strip_with_zero_overlap() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 320, 320).unwrap();
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: area,
    };

    // Bottom-right taskbar-docked pet + Mini-Player rect right above its head
    let cases = [
        (
            RadialSide::Left,
            (1855, 995, 1805, 950, 1905, 1040),
            (1680.0f32, 892.0f32, 1912.0f32, 958.0f32),
            964,
        ),
        (
            RadialSide::Right,
            (65, 995, 15, 950, 115, 1040),
            (8.0f32, 892.0f32, 240.0f32, 958.0f32),
            964,
        ),
    ];

    for (expected_side, pet_bounds, (mp_l, mp_t, mp_r, mp_b), ov_bot) in cases {
        let mut menu = RadialMenuState {
            progress: 1.0,
            ..Default::default()
        };
        menu.render(
            &ctx,
            &mut surf,
            pet_bounds,
            wa,
            1.0,
            Lang::En,
            false,
            true,
            false,
            true,
            false,
            Some(ov_bot),
        )
        .unwrap();
        let _ = surf.end_draw_to_dib();
        assert_eq!(menu.side, expected_side);
        assert_eq!(menu.hits.len(), 5);

        let y0 = menu.hits[0].cy;
        for (i, h) in menu.hits.iter().enumerate() {
            assert!(
                (h.cy - y0).abs() <= 1.0,
                "{expected_side:?} button {i} must lie on the same horizontal row"
            );
            assert!(
                h.cx - h.radius >= 0.0 && h.cx + h.radius <= menu.win_w as f32,
                "{expected_side:?} button {i} clipped horizontally outside surface"
            );
            let bx = menu.win_x as f32 + h.cx;
            let by = menu.win_y as f32 + h.cy;
            let closest_x = bx.clamp(mp_l, mp_r);
            let closest_y = by.clamp(mp_t, mp_b);
            let dist = (bx - closest_x).hypot(by - closest_y);
            assert!(
                dist >= h.radius,
                "{expected_side:?} button {i} intersects Mini-Player (dist={dist:.1}, r={:.1})",
                h.radius
            );
            assert!(
                by + h.radius <= 1040.0,
                "{expected_side:?} button {i} exceeds work_bottom (bottom={:.1})",
                by + h.radius
            );
            for (j, prev) in menu.hits[..i].iter().enumerate() {
                assert!(
                    (h.cx - prev.cx).hypot(h.cy - prev.cy) >= h.radius + prev.radius - 0.5,
                    "{expected_side:?} buttons {i} and {j} overlap"
                );
            }
        }
    }
}
