//! Self-contained iOS Safari PWA asset module for Pixel Pal Remote Display.
//!
//! Serves a zero-dependency LAN web app (`INDEX_HTML`), Web App Manifest
//! (`MANIFEST_JSON`), and lazily PNG-encoded crisp pixel-art app icons
//! (`icon_180_png`, `icon_512_png`) directly from the local WebSocket/HTTP port.

use std::io::Write;
use std::sync::OnceLock;

/// Web App Manifest for iOS / iPadOS / mobile standalone PWA installation.
pub const MANIFEST_JSON: &str = r##"{
  "name": "Pixel Pal — StandBy Desk Buddy",
  "short_name": "Pixel Pal",
  "description": "Pixel Pal LAN StandBy desk display and interactive companion",
  "start_url": "/",
  "scope": "/",
  "display": "standalone",
  "orientation": "any",
  "background_color": "#090d14",
  "theme_color": "#090d14",
  "icons": [
    {
      "src": "/icon-180.png",
      "sizes": "180x180",
      "type": "image/png",
      "purpose": "any maskable"
    },
    {
      "src": "/icon-512.png",
      "sizes": "512x512",
      "type": "image/png",
      "purpose": "any maskable"
    }
  ]
}"##;

/// Lazily encoded crisp `180x180` RGBA PNG icon for `<link rel="apple-touch-icon">`.
pub fn icon_180_png() -> &'static [u8] {
    static ICON_180: OnceLock<Vec<u8>> = OnceLock::new();
    ICON_180.get_or_init(|| encode_pwa_icon(180)).as_slice()
}

/// Lazily encoded crisp `512x512` RGBA PNG icon for manifest and high-DPI displays.
pub fn icon_512_png() -> &'static [u8] {
    static ICON_512: OnceLock<Vec<u8>> = OnceLock::new();
    ICON_512.get_or_init(|| encode_pwa_icon(512)).as_slice()
}

/// 18x18 pixel-art mascot badge (cute chunky robot companion with antenna & cyan/emerald visor).
const ICON_GRID: [&str; 18] = [
    "........gg........",
    ".......gGGg.......",
    "........oo........",
    "....oooooooooo....",
    "...oHHBBBBBBSSo...",
    "..oHBBBBBBBBBBSo..",
    "..oBooooooooooBo..",
    ".oBoVVVVVVVVVVoBo.",
    ".oBoVEEVVVVEEVoBo.",
    ".oBoVeEVVVVeEVoBo.",
    ".oBoVPPVVVVPPVoBo.",
    "..oBoVVVMMVVVoBo..",
    "..oBooooooooooBo..",
    "...oBBBBBBBBSSo...",
    "....oSSSSSSSSo....",
    ".....ooo..ooo.....",
    "....oSSo..oSSo....",
    "....ooo....ooo....",
];

fn icon_palette(ch: u8) -> Option<[u8; 4]> {
    match ch {
        b'o' => Some([2, 6, 23, 255]),      // crisp dark outline #020617
        b'B' => Some([56, 189, 248, 255]),  // primary cyan body #38bdf8
        b'H' => Some([186, 230, 253, 255]), // top-left highlight #bae6fd
        b'S' => Some([14, 165, 233, 255]),  // lower shade #0ea5e9
        b'V' => Some([11, 17, 32, 255]),    // dark visor #0b1120
        b'E' => Some([52, 211, 153, 255]),  // luminous emerald eyes #34d399
        b'e' => Some([224, 242, 254, 255]), // bright eye glint #e0f2fe
        b'P' => Some([244, 114, 182, 255]), // rosy blush #f472b6
        b'M' => Some([125, 211, 252, 255]), // happy pixel smile #7dd3fc
        b'g' => Some([16, 185, 129, 255]),  // antenna glow rim #10b981
        b'G' => Some([167, 243, 208, 255]), // antenna bright core #a7f3d0
        _ => None,
    }
}

fn blend_rgba(dst: &mut [u8], src: [u8; 4]) {
    let a = src[3] as f32 / 255.0;
    let inv = 1.0 - a;
    dst[0] = (src[0] as f32 * a + dst[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[1] = (src[1] as f32 * a + dst[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[2] = (src[2] as f32 * a + dst[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[3] = 255;
}

fn encode_pwa_icon(size: u32) -> Vec<u8> {
    let s = size as usize;
    let sf = size as f32;
    let cx = sf * 0.5;
    let cy = sf * 0.52;
    let max_r = sf * 0.56;
    let inset = sf * 0.065;
    let rad = sf * 0.19;
    let stroke = (sf * 0.016).max(1.5);

    // 2. Crisp nearest-neighbor 18x18 pixel mascot metrics centered in safe zone.
    let grid_n = ICON_GRID.len() as u32;
    let cell = ((size * 72) / (100 * grid_n)).max(1);
    let sprite_px = cell * grid_n;
    let ox = (size - sprite_px) / 2;
    let oy = (size - sprite_px) / 2 + (size / 60);

    // Subtle soft drop shadow bounds beneath feet
    let sh_y0 = (oy + sprite_px).saturating_sub(cell);
    let sh_y1 = (oy + sprite_px + cell / 2).min(size);
    let sh_x0 = ox + cell * 3;
    let sh_x1 = (ox + sprite_px).saturating_sub(cell * 3);

    // Corner pixel sparkle accents (2x2 virtual cells)
    let sparkles: [(u32, u32, [u8; 4]); 4] = [
        (ox.saturating_sub(cell), oy + cell * 2, [56, 189, 248, 220]),
        (ox + sprite_px, oy + cell * 3, [52, 211, 153, 220]),
        (ox + cell, oy + cell, [125, 211, 252, 180]),
        (ox + sprite_px.saturating_sub(cell * 2), oy + cell, [167, 243, 208, 180]),
    ];
    let sp = (cell / 2).max(2);

    // Stream row-by-row using a single 1-row buffer (`size * 4` = 2 KB for 512px)
    // instead of allocating a 1.05 MB full-image RGBA Vec!
    let mut out = Vec::with_capacity(s * 24);
    let mut row_buf = vec![0u8; s * 4];
    {
        let mut enc = png::Encoder::new(&mut out, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("encode pwa icon png header");
        let mut stream = writer.stream_writer().expect("create pwa icon png stream writer");

        for y_u32 in 0..size {
            let yf = y_u32 as f32 + 0.5;
            let dy = yf - cy;
            let ry = (yf - sf * 0.5).abs() - (sf * 0.5 - inset - rad);
            let in_shadow_y = y_u32 >= sh_y0 && y_u32 < sh_y1;
            let grid_row_bytes = if y_u32 >= oy && y_u32 < oy + sprite_px {
                let gy = ((y_u32 - oy) / cell) as usize;
                ICON_GRID.get(gy).map(|r| r.as_bytes())
            } else {
                None
            };

            for x_u32 in 0..size {
                let xf = x_u32 as f32 + 0.5;
                let dx = xf - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let halo = (1.0 - (dist / max_r).clamp(0.0, 1.0)).powf(2.1);

                // Subtle upper-right emerald & lower-left cyan pixel aura
                let top_glow = (1.0
                    - (((xf - sf * 0.5).powi(2) + (yf - sf * 0.16).powi(2)).sqrt() / (sf * 0.36))
                        .clamp(0.0, 1.0))
                .powf(2.0);
                let mut r = 15.0 + halo * 16.0 + top_glow * 14.0;
                let mut g = 23.0 + halo * 52.0 + top_glow * 56.0;
                let mut b = 42.0 + halo * 78.0 + top_glow * 40.0;

                // Subtle rounded inner pixel border (inset ~6.5% from edge, radius ~20%)
                let rx = (xf - sf * 0.5).abs() - (sf * 0.5 - inset - rad);
                let sdf = (rx.max(0.0).powi(2) + ry.max(0.0).powi(2)).sqrt()
                    + rx.max(ry).min(0.0)
                    - rad;
                if sdf.abs() < stroke {
                    let t = 1.0 - (sdf.abs() / stroke);
                    r += t * 34.0;
                    g += t * 124.0;
                    b += t * 164.0;
                }

                let idx = (x_u32 as usize) * 4;
                let dst = &mut row_buf[idx..idx + 4];
                dst[0] = r.round().clamp(0.0, 255.0) as u8;
                dst[1] = g.round().clamp(0.0, 255.0) as u8;
                dst[2] = b.round().clamp(0.0, 255.0) as u8;
                dst[3] = 255;

                if in_shadow_y && x_u32 >= sh_x0 && x_u32 < sh_x1 {
                    blend_rgba(dst, [2, 6, 23, 115]);
                }

                if let Some(bytes) = grid_row_bytes {
                    if x_u32 >= ox && x_u32 < ox + sprite_px {
                        let gx = ((x_u32 - ox) / cell) as usize;
                        if let Some(&ch) = bytes.get(gx) {
                            if let Some(col) = icon_palette(ch) {
                                dst.copy_from_slice(&col);
                            }
                        }
                    }
                }

                for &(sx, sy, col) in &sparkles {
                    if y_u32 >= sy && y_u32 < sy + sp && x_u32 >= sx && x_u32 < sx + sp {
                        blend_rgba(dst, col);
                    }
                }
            }
            stream.write_all(&row_buf).expect("write pwa icon png row");
        }
        stream.finish().expect("finish pwa icon png stream");
    }
    out
}

/// Complete, self-contained HTML5 + CSS3 + Vanilla JS iOS Safari PWA with StandBy Desk Buddy mode.
pub const INDEX_HTML: &str = r####"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
<meta name="apple-mobile-web-app-title" content="Pixel Pal">
<meta name="theme-color" content="#090d14" id="metaThemeColor">
<link rel="manifest" href="/manifest.json">
<link rel="apple-touch-icon" sizes="180x180" href="/icon-180.png">
<link rel="icon" type="image/png" sizes="180x180" href="/icon-180.png">
<title>Pixel Pal — StandBy Desk Buddy</title>
<style>
:root {
  --bg: #070a10;
  --bg-elev: #0d1320;
  --card: rgba(14, 21, 36, 0.84);
  --card-solid: #0f1728;
  --accent: #38bdf8;
  --accent-rgb: 56, 189, 248;
  --text: #f1f5f9;
  --muted: #94a3b8;
  --ok: #34d399;
  --warn: #fbbf24;
  --crit: #f87171;
  --border: rgba(148, 163, 184, 0.16);
  --accent-border: rgba(var(--accent-rgb), 0.34);
  --safe-top: env(safe-area-inset-top, 0px);
  --safe-right: env(safe-area-inset-right, 0px);
  --safe-bottom: env(safe-area-inset-bottom, 0px);
  --safe-left: env(safe-area-inset-left, 0px);
  --font-ui: -apple-system, BlinkMacSystemFont, "SF Pro Rounded", "SF Pro Display", system-ui, sans-serif;
  --font-mono: "SF Mono", ui-monospace, Menlo, Consolas, monospace;
}

* {
  box-sizing: border-box;
  -webkit-tap-highlight-color: transparent;
  -webkit-touch-callout: none;
  -webkit-user-select: none;
  user-select: none;
}

html, body {
  margin: 0;
  padding: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: var(--bg);
  color: var(--text);
  font-family: var(--font-ui);
  touch-action: manipulation;
  overscroll-behavior: none;
}

body {
  background-image:
    radial-gradient(ellipse 75% 55% at 24% 28%, rgba(var(--accent-rgb), 0.14), transparent 72%),
    radial-gradient(ellipse 60% 50% at 82% 80%, rgba(var(--accent-rgb), 0.08), transparent 70%),
    linear-gradient(180deg, #06090f 0%, #090e18 100%);
  display: flex;
  flex-direction: column;
}

/* Subtle OLED desk dot-matrix sheen in StandBy mode */
body.standby-active::before {
  content: "";
  position: fixed;
  inset: 0;
  pointer-events: none;
  opacity: 0.22;
  background-image: radial-gradient(rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 16px 16px;
  z-index: 0;
}

button {
  font-family: inherit;
  color: inherit;
  background: none;
  border: none;
  cursor: pointer;
  padding: 0;
  touch-action: manipulation;
}

button:active {
  transform: scale(0.95);
}

.hidden {
  display: none !important;
}

/* Install Banner (iOS Safari non-standalone) */
.install-banner {
  position: relative;
  z-index: 40;
  margin: calc(var(--safe-top) + 8px) calc(var(--safe-right) + 12px) 0 calc(var(--safe-left) + 12px);
  padding: 9px 12px;
  border-radius: 14px;
  background: linear-gradient(135deg, rgba(var(--accent-rgb), 0.18), rgba(15, 23, 42, 0.94));
  border: 1px solid var(--accent-border);
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 12.5px;
  line-height: 1.3;
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.45);
}

.install-banner .share-ic {
  width: 22px;
  height: 22px;
  flex-shrink: 0;
  color: var(--accent);
}

.install-banner .install-text {
  flex: 1;
  color: var(--text);
}

.install-banner .install-close {
  width: 28px;
  height: 28px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.08);
  display: grid;
  place-items: center;
  font-size: 16px;
  color: var(--muted);
  flex-shrink: 0;
}

/* Rotatable Viewport Root (bypasses iOS Portrait Orientation Lock!) */
#rotRoot {
  position: fixed;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  transform-origin: center center;
  --eff-w: 100vw;
  --eff-h: 100vh;
}

#rotRoot.rot-90 {
  --safe-top: env(safe-area-inset-right, 0px);
  --safe-right: env(safe-area-inset-bottom, 0px);
  --safe-bottom: env(safe-area-inset-left, 0px);
  --safe-left: env(safe-area-inset-top, 0px);
}

#rotRoot.rot-m90 {
  --safe-top: env(safe-area-inset-left, 0px);
  --safe-right: env(safe-area-inset-top, 0px);
  --safe-bottom: env(safe-area-inset-right, 0px);
  --safe-left: env(safe-area-inset-bottom, 0px);
}

#rotRoot.rot-180 {
  --safe-top: env(safe-area-inset-bottom, 0px);
  --safe-right: env(safe-area-inset-left, 0px);
  --safe-bottom: env(safe-area-inset-top, 0px);
  --safe-left: env(safe-area-inset-right, 0px);
}

/* Main App Shell */
.app-shell {
  position: relative;
  z-index: 1;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: calc(var(--safe-top) + 8px) calc(var(--safe-right) + 14px) calc(var(--safe-bottom) + 10px) calc(var(--safe-left) + 14px);
  gap: 10px;
}

body.has-install-banner .app-shell {
  padding-top: 8px;
}

/* Top Status Strip */
.top-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 34px;
  flex-shrink: 0;
}

.status-pill {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  border-radius: 999px;
  background: rgba(15, 23, 42, 0.78);
  border: 1px solid var(--border);
  font-size: 12.5px;
  font-weight: 600;
  max-width: 68%;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.status-pill.offline {
  border-color: rgba(251, 191, 36, 0.36);
  background: rgba(30, 24, 14, 0.82);
  color: #fde68a;
}

.status-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--ok);
  box-shadow: 0 0 10px var(--ok);
  flex-shrink: 0;
}

.status-dot.connecting {
  background: var(--warn);
  box-shadow: 0 0 10px var(--warn);
  animation: pulseDot 1.2s ease-in-out infinite;
}

.status-dot.offline {
  background: #94a3b8;
  box-shadow: none;
}

@keyframes pulseDot {
  0%, 100% { opacity: 0.35; transform: scale(0.85); }
  50% { opacity: 1; transform: scale(1.15); }
}

.top-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.mini-btn {
  height: 32px;
  padding: 0 10px;
  border-radius: 10px;
  background: rgba(15, 23, 42, 0.8);
  border: 1px solid var(--border);
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  transition: border-color 0.18s, color 0.18s, background 0.18s;
}

.mini-btn.active {
  color: var(--accent);
  border-color: var(--accent-border);
  background: rgba(var(--accent-rgb), 0.15);
}

/* Main Workspace (Portrait stack -> StandBy 2-column in landscape) */
.workspace {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: hidden;
}

.col-buddy {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  position: relative;
  flex: 0 0 auto;
  padding: 4px 0;
}

.col-info {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow-y: auto;
  -webkit-overflow-scrolling: touch;
  padding-right: 2px;
}

.col-info::-webkit-scrollbar {
  width: 0;
  height: 0;
}

/* StandBy / Landscape Dual-Column Desk Layout (driven by effective rotated dimensions) */
body.standby-landscape .workspace {
  flex-direction: row;
  align-items: stretch;
  gap: 14px;
}
body.standby-landscape .col-buddy {
  flex: 0 0 42%;
  justify-content: center;
  padding: 2px 6px;
}
body.standby-landscape .col-info {
  flex: 1;
  justify-content: center;
  padding: 2px 4px;
}
body.standby-landscape .retro-clock-time {
  font-size: clamp(42px, calc(var(--eff-w) * 0.088), 84px);
}
body.standby-landscape .pet-stage-wrap {
  width: min(310px, calc(var(--eff-w) * 0.39), calc(var(--eff-h) * 0.56));
}
body.standby-landscape .app-shell {
  gap: 6px;
}

/* Explicit StandBy Mode Polish (portrait or landscape) */
body.standby-active .top-bar {
  opacity: 0.78;
}
body.standby-active .retro-clock-card {
  background: linear-gradient(145deg, rgba(var(--accent-rgb), 0.08), rgba(7, 10, 16, 0.85));
  border-color: rgba(var(--accent-rgb), 0.28);
  box-shadow: 0 0 34px rgba(var(--accent-rgb), 0.09);
}
body.standby-active.standby-portrait .pet-stage-wrap {
  width: min(290px, calc(var(--eff-w) * 0.76), calc(var(--eff-h) * 0.34));
}
body.standby-active.standby-portrait .retro-clock-time {
  font-size: clamp(54px, calc(var(--eff-w) * 0.16), 76px);
}

/* Pet Stage */
.pet-stage-wrap {
  position: relative;
  width: min(240px, calc(var(--eff-w) * 0.64), calc(var(--eff-h) * 0.29));
  aspect-ratio: 180 / 158;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 24px;
  background: radial-gradient(circle at 50% 62%, rgba(var(--accent-rgb), 0.16), rgba(10, 15, 26, 0.55) 68%, transparent 100%);
  cursor: pointer;
  transition: transform 0.16s ease;
}

.pet-stage-wrap.tapped {
  transform: scale(1.06) translateY(-4px);
}

.pet-stage-wrap.shaking {
  animation: petWobble 0.52s ease-in-out;
}

@keyframes petWobble {
  0%, 100% { transform: translateX(0) rotate(0deg); }
  20% { transform: translateX(-10px) rotate(-5deg); }
  40% { transform: translateX(10px) rotate(5deg); }
  60% { transform: translateX(-7px) rotate(-3deg); }
  80% { transform: translateX(6px) rotate(2deg); }
}

#petCanvas {
  width: 100%;
  height: 100%;
  display: block;
  image-rendering: -moz-crisp-edges;
  image-rendering: -webkit-crisp-edges;
  image-rendering: pixelated;
  image-rendering: crisp-edges;
  filter: drop-shadow(0 12px 20px rgba(0, 0, 0, 0.55));
}

.particle-layer {
  position: absolute;
  inset: 0;
  pointer-events: none;
  overflow: visible;
}

.float-particle {
  position: absolute;
  top: 12%;
  font-size: 18px;
  font-weight: 700;
  text-shadow: 0 2px 6px rgba(0, 0, 0, 0.7);
  transition: transform 0.12s linear, opacity 0.12s linear;
}

.tap-ripple {
  position: absolute;
  inset: 14%;
  border-radius: 50%;
  border: 2px solid rgba(var(--accent-rgb), 0.7);
  pointer-events: none;
  animation: rippleOut 0.45s ease-out forwards;
}

@keyframes rippleOut {
  from { transform: scale(0.5); opacity: 0.9; }
  to { transform: scale(1.25); opacity: 0; }
}

.offline-badge-overlay {
  position: absolute;
  bottom: 8px;
  left: 50%;
  transform: translateX(-50%);
  padding: 4px 10px;
  border-radius: 999px;
  background: rgba(7, 10, 16, 0.86);
  border: 1px solid rgba(251, 191, 36, 0.4);
  color: #fde68a;
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}

/* 5-Bar Audio Spectrum */
.buddy-meta {
  margin-top: 6px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  flex-wrap: wrap;
}

.eq-bars {
  display: inline-flex;
  align-items: flex-end;
  gap: 4px;
  height: 22px;
  padding: 3px 8px;
  border-radius: 10px;
  background: rgba(15, 23, 42, 0.72);
  border: 1px solid var(--border);
}

.eq-bar {
  width: 5px;
  height: 4px;
  border-radius: 2px;
  background: linear-gradient(180deg, #e0f2fe 0%, var(--accent) 100%);
  box-shadow: 0 0 8px rgba(var(--accent-rgb), 0.55);
  transition: height 80ms ease-out;
}

.mood-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border-radius: 999px;
  background: rgba(var(--accent-rgb), 0.12);
  border: 1px solid var(--accent-border);
  font-size: 12px;
  font-weight: 600;
  color: var(--text);
  max-width: 240px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.mood-pill .skin-tag {
  color: var(--accent);
}

.buddy-hint {
  margin-top: 3px;
  font-size: 10.5px;
  color: rgba(148, 163, 184, 0.62);
  letter-spacing: 0.01em;
}

/* Retro StandBy Clock */
.retro-clock-card {
  padding: 10px 14px;
  border-radius: 18px;
  background: var(--card);
  border: 1px solid var(--border);
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
}

.retro-clock-time {
  font-family: var(--font-mono);
  font-size: clamp(38px, calc(var(--eff-w) * 0.11), 58px);
  font-weight: 800;
  letter-spacing: -0.04em;
  line-height: 1;
  font-variant-numeric: tabular-nums;
  color: #f8fafc;
  text-shadow: 0 0 24px rgba(var(--accent-rgb), 0.42);
}

.retro-clock-colon {
  display: inline-block;
  color: var(--accent);
  animation: blinkColon 1s steps(1, end) infinite;
}

@keyframes blinkColon {
  0%, 49% { opacity: 1; }
  50%, 100% { opacity: 0.25; }
}

.retro-clock-right {
  text-align: right;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 2px;
}

.retro-clock-sec {
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 700;
  color: var(--accent);
  font-variant-numeric: tabular-nums;
}

.retro-clock-date {
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
  text-transform: capitalize;
}

/* Speech Bubbles */
.bubbles-stack {
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex-shrink: 0;
}

.bubble-card {
  position: relative;
  padding: 11px 13px;
  border-radius: 16px;
  background: var(--card);
  border: 1px solid var(--accent-border);
  border-left: 4px solid var(--accent);
  box-shadow: 0 8px 22px rgba(0, 0, 0, 0.35);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.bubble-card.style-escalated {
  background: linear-gradient(135deg, rgba(69, 26, 3, 0.88), rgba(30, 18, 16, 0.92));
  border-color: rgba(251, 146, 60, 0.55);
  border-left-color: #fb923c;
}

.bubble-card.style-achievement {
  background: linear-gradient(135deg, rgba(66, 48, 8, 0.86), rgba(18, 22, 34, 0.92));
  border-color: rgba(250, 204, 21, 0.55);
  border-left-color: #facc15;
}

.bubble-card.style-bsod {
  background: #0b4db8;
  border-color: #93c5fd;
  border-left-color: #ffffff;
  font-family: var(--font-mono);
}

.bubble-card.style-rest {
  background: linear-gradient(135deg, rgba(6, 46, 32, 0.85), rgba(12, 24, 28, 0.92));
  border-color: rgba(74, 222, 128, 0.45);
  border-left-color: #4ade80;
}

.bubble-head {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 20px;
}

.bubble-badge {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--accent);
  padding: 2px 7px;
  border-radius: 6px;
  background: rgba(var(--accent-rgb), 0.14);
}

.bubble-swatch {
  width: 14px;
  height: 14px;
  border-radius: 4px;
  border: 1px solid rgba(255, 255, 255, 0.45);
  flex-shrink: 0;
}

.bubble-head-spacer {
  flex: 1;
}

.bubble-icon-btn {
  width: 26px;
  height: 26px;
  border-radius: 8px;
  background: rgba(255, 255, 255, 0.08);
  color: var(--muted);
  display: grid;
  place-items: center;
  font-size: 13px;
  font-weight: 700;
}

.bubble-icon-btn.copied {
  color: var(--ok);
  background: rgba(52, 211, 153, 0.16);
}

.bubble-body.clickable {
  cursor: pointer;
}

.bubble-title {
  font-size: 13.5px;
  font-weight: 700;
  color: #f8fafc;
  margin-bottom: 2px;
}

.bubble-text {
  font-size: 13px;
  line-height: 1.38;
  color: #dbeafe;
  white-space: pre-wrap;
  word-break: break-word;
}

.bubble-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 7px;
  margin-top: 4px;
}

.bubble-act-btn {
  padding: 7px 12px;
  border-radius: 10px;
  font-size: 12.5px;
  font-weight: 700;
  background: rgba(255, 255, 255, 0.09);
  border: 1px solid rgba(255, 255, 255, 0.16);
  color: var(--text);
}

.bubble-act-btn.primary {
  background: var(--accent);
  border-color: transparent;
  color: #04101c;
  box-shadow: 0 4px 14px rgba(var(--accent-rgb), 0.35);
}

/* Mini-Player Card */
.media-card {
  padding: 10px 12px;
  border-radius: 16px;
  background: var(--card);
  border: 1px solid var(--border);
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}

.media-disc {
  width: 34px;
  height: 34px;
  border-radius: 10px;
  background: rgba(var(--accent-rgb), 0.16);
  border: 1px solid var(--accent-border);
  display: grid;
  place-items: center;
  color: var(--accent);
  flex-shrink: 0;
}

.media-meta {
  flex: 1;
  min-width: 0;
}

.media-title {
  font-size: 13px;
  font-weight: 700;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.media-artist {
  font-size: 11.5px;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.media-ctrls {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.media-btn {
  width: 34px;
  height: 34px;
  border-radius: 10px;
  background: rgba(255, 255, 255, 0.08);
  display: grid;
  place-items: center;
  color: var(--text);
}

.media-btn.play {
  background: var(--accent);
  color: #04101c;
}

/* PC Monitor Telemetry Card */
.hud-card {
  padding: 10px 12px;
  border-radius: 16px;
  background: var(--card);
  border: 1px solid var(--border);
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(135px, 1fr));
  gap: 8px 12px;
  flex-shrink: 0;
}

.hud-row {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.hud-row-top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 6px;
  font-size: 11.5px;
  font-family: var(--font-mono);
}

.hud-label {
  color: var(--muted);
  font-weight: 700;
}

.hud-val {
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}

.hud-val.lvl-ok, .hud-val.lvl-good { color: var(--ok); }
.hud-val.lvl-warn { color: var(--warn); }
.hud-val.lvl-crit { color: var(--crit); }

.hud-bar-track {
  height: 6px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.08);
  overflow: hidden;
}

.hud-bar-fill {
  height: 100%;
  border-radius: 999px;
  transition: width 200ms ease-out;
}

.hud-bar-fill.lvl-ok, .hud-bar-fill.lvl-good { background: linear-gradient(90deg, var(--accent), var(--ok)); }
.hud-bar-fill.lvl-warn { background: linear-gradient(90deg, #f59e0b, #fbbf24); }
.hud-bar-fill.lvl-crit { background: linear-gradient(90deg, #ef4444, #f87171); }

/* Bottom Controls & Volume Dock */
.controls-dock {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.vol-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 12px;
  border-radius: 14px;
  background: rgba(13, 19, 32, 0.85);
  border: 1px solid var(--border);
}

.vol-mute-btn {
  width: 30px;
  height: 30px;
  border-radius: 9px;
  background: rgba(255, 255, 255, 0.07);
  display: grid;
  place-items: center;
  color: var(--text);
  flex-shrink: 0;
}

.vol-mute-btn.muted {
  color: var(--crit);
  background: rgba(248, 113, 113, 0.16);
}

.vol-step-btn {
  width: 28px;
  height: 28px;
  border-radius: 8px;
  background: rgba(255, 255, 255, 0.07);
  border: 1px solid rgba(255, 255, 255, 0.1);
  display: grid;
  place-items: center;
  color: var(--text);
  font-size: 16px;
  font-weight: 700;
  line-height: 1;
  flex-shrink: 0;
}

.vol-track {
  position: relative;
  flex: 1;
  height: 28px;
  display: flex;
  align-items: center;
  cursor: pointer;
  touch-action: none;
}

.vol-track::before {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  height: 6px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.14);
}

.vol-fill {
  position: relative;
  height: 6px;
  border-radius: 999px;
  background: linear-gradient(90deg, rgba(var(--accent-rgb), 0.72), var(--accent));
  pointer-events: none;
}

.vol-thumb {
  position: absolute;
  top: 50%;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: var(--accent);
  border: 2px solid #070a10;
  box-shadow: 0 0 10px rgba(var(--accent-rgb), 0.6);
  transform: translate(-50%, -50%);
  pointer-events: none;
}

.vol-pct {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 700;
  color: var(--muted);
  width: 36px;
  text-align: right;
  font-variant-numeric: tabular-nums;
}

.dock-row {
  display: flex;
  align-items: center;
  gap: 6px;
  overflow-x: auto;
  -webkit-overflow-scrolling: touch;
  padding-bottom: 1px;
}

.dock-row::-webkit-scrollbar {
  display: none;
}

.dock-btn {
  flex: 0 0 auto;
  height: 38px;
  padding: 0 11px;
  border-radius: 12px;
  background: rgba(15, 23, 42, 0.86);
  border: 1px solid var(--border);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: #cbd5e1;
  white-space: nowrap;
  position: relative;
}

.dock-btn.active {
  background: rgba(var(--accent-rgb), 0.18);
  border-color: var(--accent-border);
  color: #f8fafc;
}

.dock-btn.warn-active {
  background: rgba(251, 191, 36, 0.18);
  border-color: rgba(251, 191, 36, 0.45);
  color: #fde68a;
}

.dock-btn .badge-num {
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--accent);
  color: #04101c;
  font-size: 10.5px;
  font-weight: 800;
  display: inline-grid;
  place-items: center;
}

/* Tactile 6-Digit Pairing Overlay */
.pair-overlay {
  position: absolute;
  inset: 0;
  z-index: 60;
  background: radial-gradient(circle at 50% 25%, rgba(var(--accent-rgb), 0.18), rgba(5, 8, 14, 0.97) 68%);
  backdrop-filter: blur(14px);
  -webkit-backdrop-filter: blur(14px);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(var(--safe-top) + 16px) calc(var(--safe-right) + 16px) calc(var(--safe-bottom) + 16px) calc(var(--safe-left) + 16px);
  overflow-y: auto;
}

.pair-card {
  width: 100%;
  max-width: 360px;
  padding: 20px 18px;
  border-radius: 24px;
  background: rgba(13, 19, 32, 0.94);
  border: 1px solid var(--accent-border);
  box-shadow: 0 22px 60px rgba(0, 0, 0, 0.65);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
}

.pair-logo {
  width: 56px;
  height: 56px;
  border-radius: 14px;
  border: 1px solid var(--accent-border);
  image-rendering: pixelated;
}

.pair-title {
  font-size: 18px;
  font-weight: 800;
  text-align: center;
  margin: 0;
}

.pair-sub {
  font-size: 12.5px;
  color: var(--muted);
  text-align: center;
  line-height: 1.4;
  margin: 0;
}

.pair-err {
  width: 100%;
  padding: 8px 10px;
  border-radius: 10px;
  background: rgba(248, 113, 113, 0.14);
  border: 1px solid rgba(248, 113, 113, 0.4);
  color: #fecaca;
  font-size: 12px;
  font-weight: 600;
  text-align: center;
}

.pin-slots {
  display: flex;
  gap: 8px;
  justify-content: center;
  margin: 4px 0;
  cursor: text;
}

.pin-slot {
  width: 42px;
  height: 50px;
  border-radius: 12px;
  background: #070b14;
  border: 1.5px solid rgba(148, 163, 184, 0.28);
  display: grid;
  place-items: center;
  font-family: var(--font-mono);
  font-size: 24px;
  font-weight: 800;
  color: #f8fafc;
}

.pin-slot.filled {
  border-color: var(--accent);
  box-shadow: 0 0 14px rgba(var(--accent-rgb), 0.25);
}

.pin-slot.active {
  border-color: var(--accent);
}

.pin-hidden-input {
  position: absolute;
  opacity: 0;
  width: 1px;
  height: 1px;
  pointer-events: none;
}

.keypad {
  width: 100%;
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
}

.key-btn {
  height: 48px;
  border-radius: 13px;
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid rgba(255, 255, 255, 0.1);
  font-family: var(--font-mono);
  font-size: 20px;
  font-weight: 700;
  color: #f8fafc;
  display: grid;
  place-items: center;
}

.key-btn.action {
  font-family: var(--font-ui);
  font-size: 14px;
  color: var(--muted);
}

.key-btn.submit {
  background: var(--accent);
  color: #04101c;
  border-color: transparent;
  font-family: var(--font-ui);
  font-size: 14px;
  font-weight: 800;
}

.key-btn.submit:disabled {
  opacity: 0.4;
}

/* Slide-Up Pixel Hub Drawer */
.hub-backdrop {
  position: absolute;
  inset: 0;
  z-index: 50;
  background: rgba(3, 6, 12, 0.68);
  backdrop-filter: blur(6px);
  -webkit-backdrop-filter: blur(6px);
  display: flex;
  align-items: flex-end;
  justify-content: center;
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.22s ease;
}

.hub-backdrop.open {
  opacity: 1;
  pointer-events: auto;
}

.hub-sheet {
  width: 100%;
  max-width: 680px;
  height: min(calc(var(--eff-h) * 0.84), 620px);
  background: #0c1220;
  border-top: 1px solid var(--accent-border);
  border-radius: 24px 24px 0 0;
  padding: 10px calc(var(--safe-right) + 14px) calc(var(--safe-bottom) + 14px) calc(var(--safe-left) + 14px);
  display: flex;
  flex-direction: column;
  gap: 10px;
  transform: translateY(100%);
  transition: transform 0.25s cubic-bezier(0.22, 1, 0.36, 1);
}

.hub-backdrop.open .hub-sheet {
  transform: translateY(0);
}

.hub-handle {
  width: 42px;
  height: 4px;
  border-radius: 999px;
  background: rgba(148, 163, 184, 0.35);
  margin: 0 auto;
}

.hub-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.hub-title {
  font-size: 16px;
  font-weight: 800;
  margin: 0;
}

.hub-tabs {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
  padding: 4px;
  border-radius: 13px;
  background: rgba(255, 255, 255, 0.05);
}

.hub-tab {
  height: 34px;
  border-radius: 10px;
  font-size: 12.5px;
  font-weight: 700;
  color: var(--muted);
}

.hub-tab.active {
  background: var(--accent);
  color: #04101c;
}

.hub-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  -webkit-overflow-scrolling: touch;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.hub-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  color: var(--muted);
}

.hub-clear-btn {
  padding: 5px 10px;
  border-radius: 8px;
  background: rgba(248, 113, 113, 0.14);
  border: 1px solid rgba(248, 113, 113, 0.32);
  color: #fca5a5;
  font-size: 11.5px;
  font-weight: 700;
}

.hub-item {
  padding: 10px 12px;
  border-radius: 14px;
  background: rgba(17, 26, 44, 0.9);
  border: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.hub-item-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11.5px;
}

.hub-app {
  font-weight: 700;
  color: var(--accent);
}

.hub-time {
  font-family: var(--font-mono);
  color: var(--muted);
}

.hub-item-title {
  font-size: 13px;
  font-weight: 700;
  color: #f8fafc;
}

.hub-item-text {
  font-size: 12.5px;
  color: #cbd5e1;
  line-height: 1.38;
  white-space: pre-wrap;
  word-break: break-word;
  max-height: 110px;
  overflow: hidden;
}

.hub-item-actions {
  display: flex;
  gap: 6px;
  margin-top: 2px;
}

.hub-chip-btn {
  padding: 5px 9px;
  border-radius: 8px;
  background: rgba(255, 255, 255, 0.08);
  border: 1px solid rgba(255, 255, 255, 0.12);
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text);
}

.hub-chip-btn.ok {
  border-color: rgba(52, 211, 153, 0.45);
  color: var(--ok);
}

.hub-empty {
  margin: auto;
  text-align: center;
  color: var(--muted);
  font-size: 13px;
  padding: 28px 12px;
}

/* Stats Grid & 7-Day Chart */
.stats-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
}

.stat-box {
  padding: 10px;
  border-radius: 14px;
  background: rgba(17, 26, 44, 0.9);
  border: 1px solid var(--border);
  text-align: center;
}

.stat-val {
  font-family: var(--font-mono);
  font-size: 15px;
  font-weight: 800;
  color: #f8fafc;
}

.stat-lbl {
  font-size: 11px;
  color: var(--muted);
  margin-top: 2px;
}

.stats-card {
  padding: 11px 12px;
  border-radius: 14px;
  background: rgba(17, 26, 44, 0.9);
  border: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.stats-card-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
  font-weight: 700;
  color: var(--accent);
}

.hist-row {
  display: grid;
  grid-template-columns: 62px 1fr 68px;
  align-items: center;
  gap: 8px;
  font-size: 11.5px;
}

.hist-bar-wrap {
  height: 10px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.08);
  overflow: hidden;
  display: flex;
}

.hist-bar-work {
  height: 100%;
  background: linear-gradient(90deg, var(--accent), #60a5fa);
}

.hist-bar-rest {
  height: 100%;
  background: var(--ok);
}

.typing-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  font-family: var(--font-mono);
  padding: 4px 0;
  border-top: 1px solid rgba(255, 255, 255, 0.06);
}

/* Toast Notification */
.toast {
  position: absolute;
  left: 50%;
  bottom: calc(var(--safe-bottom) + 74px);
  transform: translateX(-50%) translateY(16px);
  z-index: 80;
  padding: 8px 14px;
  border-radius: 999px;
  background: rgba(12, 19, 34, 0.96);
  border: 1px solid var(--accent-border);
  color: #f8fafc;
  font-size: 12.5px;
  font-weight: 700;
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.55);
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.2s, transform 0.2s;
}

.toast.show {
  opacity: 1;
  transform: translateX(-50%) translateY(0);
}

/* Hidden NoSleep Video Element */
#noSleepVideo {
  position: fixed;
  width: 1px;
  height: 1px;
  opacity: 0.001;
  pointer-events: none;
  left: -10px;
  top: -10px;
}
</style>
</head>
<body>

<div id="rotRoot">
<div id="installBanner" class="install-banner hidden" role="status">
  <svg class="share-ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M12 3v12"></path>
    <path d="M8 7l4-4 4 4"></path>
    <path d="M4 12v7a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7"></path>
  </svg>
  <span id="installText" class="install-text"></span>
  <button id="installClose" class="install-close" type="button" aria-label="Close">&times;</button>
</div>

<main class="app-shell">
  <header class="top-bar">
    <div id="statusPill" class="status-pill">
      <span id="statusDot" class="status-dot connecting"></span>
      <span id="statusLabel">Pixel Pal</span>
    </div>
    <div class="top-actions">
      <button id="btnRotateTop" class="mini-btn" type="button" aria-label="Rotate 90°">⟳ 90°</button>
      <button id="btnStandbyTop" class="mini-btn" type="button"></button>
      <button id="btnUnpair" class="mini-btn" type="button" title="PIN / Pair">PIN</button>
    </div>
  </header>

  <section class="workspace">
    <!-- Left Column (StandBy) / Top Hero (Portrait): Pixel Companion + Spectrum -->
    <div class="col-buddy">
      <div id="petStage" class="pet-stage-wrap" role="button" tabindex="0">
        <canvas id="petCanvas" width="180" height="158"></canvas>
        <div id="particleLayer" class="particle-layer"></div>
        <div id="offlineOverlay" class="offline-badge-overlay hidden"></div>
      </div>

      <div class="buddy-meta">
        <div id="eqBars" class="eq-bars" aria-hidden="true">
          <div class="eq-bar"></div>
          <div class="eq-bar"></div>
          <div class="eq-bar"></div>
          <div class="eq-bar"></div>
          <div class="eq-bar"></div>
        </div>
        <div id="moodPill" class="mood-pill">
          <span id="skinNameLabel" class="skin-tag">Pixel Pal</span>
          <span id="activityLabel"></span>
        </div>
      </div>
      <div id="buddyHint" class="buddy-hint"></div>
    </div>

    <!-- Right Column (StandBy) / Lower Stack (Portrait): Clock, Bubbles, Media, PC Monitor -->
    <div class="col-info">
      <div class="retro-clock-card">
        <div class="retro-clock-time">
          <span id="clockHH">00</span><span class="retro-clock-colon">:</span><span id="clockMM">00</span>
        </div>
        <div class="retro-clock-right">
          <span id="clockSS" class="retro-clock-sec">:00</span>
          <span id="clockDate" class="retro-clock-date"></span>
        </div>
      </div>

      <div id="bubblesStack" class="bubbles-stack hidden"></div>

      <div id="mediaCard" class="media-card hidden">
        <div class="media-disc" aria-hidden="true">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M12 3v10.55A4 4 0 1 0 14 17V7h4V3h-6z"/></svg>
        </div>
        <div class="media-meta">
          <div id="mediaTitle" class="media-title"></div>
          <div id="mediaArtist" class="media-artist"></div>
        </div>
        <div class="media-ctrls">
          <button id="btnMediaPrev" class="media-btn" type="button" aria-label="Previous">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M6 6h2v12H6zm3.5 6 8.5 6V6z"/></svg>
          </button>
          <button id="btnMediaPlay" class="media-btn play" type="button" aria-label="Play / Pause"></button>
          <button id="btnMediaNext" class="media-btn" type="button" aria-label="Next">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z"/></svg>
          </button>
        </div>
      </div>

      <div id="hudCard" class="hud-card hidden"></div>
    </div>
  </section>

  <!-- Quick Controls + Volume -->
  <footer class="controls-dock">
    <div id="volRow" class="vol-row hidden">
      <button id="btnMute" class="vol-mute-btn" type="button" aria-label="Mute"></button>
      <button id="btnVolDown" class="vol-step-btn" type="button" aria-label="Volume Down">&minus;</button>
      <div id="volTrack" class="vol-track" role="slider" aria-valuemin="0" aria-valuemax="100" aria-valuenow="50" tabindex="0">
        <div id="volFill" class="vol-fill" style="width:50%"></div>
        <div id="volThumb" class="vol-thumb" style="left:50%"></div>
      </div>
      <button id="btnVolUp" class="vol-step-btn" type="button" aria-label="Volume Up">+</button>
      <span id="volPct" class="vol-pct">50%</span>
    </div>

    <div class="dock-row">
      <button id="btnHub" class="dock-btn" type="button">
        <span>Hub</span>
        <span id="hubBadge" class="badge-num hidden">0</span>
      </button>
      <button id="btnDnd" class="dock-btn" type="button"></button>
      <button id="btnAway" class="dock-btn" type="button"></button>
      <button id="btnSysMon" class="dock-btn" type="button"></button>
      <button id="btnShake" class="dock-btn" type="button"></button>
      <button id="btnSound" class="dock-btn" type="button"></button>
      <button id="btnAwake" class="dock-btn" type="button"></button>
    </div>
  </footer>
</main>

<!-- Tactile 6-Digit Pairing Overlay -->
<div id="pairOverlay" class="pair-overlay hidden">
  <div class="pair-card">
    <img class="pair-logo" src="/icon-180.png" alt="Pixel Pal">
    <h1 id="pairTitle" class="pair-title"></h1>
    <p id="pairSub" class="pair-sub"></p>
    <div id="pairErr" class="pair-err hidden"></div>

    <div id="pinSlots" class="pin-slots" role="group" aria-label="PIN">
      <div class="pin-slot"></div>
      <div class="pin-slot"></div>
      <div class="pin-slot"></div>
      <div class="pin-slot"></div>
      <div class="pin-slot"></div>
      <div class="pin-slot"></div>
    </div>
    <input id="pinInput" class="pin-hidden-input" type="tel" inputmode="numeric" maxlength="6" autocomplete="one-time-code">

    <div class="keypad" id="keypad">
      <button class="key-btn" type="button" data-k="1">1</button>
      <button class="key-btn" type="button" data-k="2">2</button>
      <button class="key-btn" type="button" data-k="3">3</button>
      <button class="key-btn" type="button" data-k="4">4</button>
      <button class="key-btn" type="button" data-k="5">5</button>
      <button class="key-btn" type="button" data-k="6">6</button>
      <button class="key-btn" type="button" data-k="7">7</button>
      <button class="key-btn" type="button" data-k="8">8</button>
      <button class="key-btn" type="button" data-k="9">9</button>
      <button class="key-btn action" type="button" data-k="back">&larr;</button>
      <button class="key-btn" type="button" data-k="0">0</button>
      <button id="btnPinGo" class="key-btn submit" type="button" data-k="go" disabled>OK</button>
    </div>
  </div>
</div>

<!-- Slide-Up Pixel Hub Drawer -->
<div id="hubBackdrop" class="hub-backdrop">
  <div class="hub-sheet" role="dialog" aria-modal="true">
    <div class="hub-handle"></div>
    <div class="hub-top">
      <h2 id="hubHeading" class="hub-title">Pixel Hub</h2>
      <button id="btnHubClose" class="mini-btn" type="button">&times;</button>
    </div>
    <div class="hub-tabs">
      <button class="hub-tab active" type="button" data-tab="notifs" id="tabNotifs"></button>
      <button class="hub-tab" type="button" data-tab="clips" id="tabClips"></button>
      <button class="hub-tab" type="button" data-tab="stats" id="tabStats"></button>
    </div>
    <div id="hubBody" class="hub-body"></div>
  </div>
</div>

<div id="toast" class="toast"></div>
</div>
<video id="noSleepVideo" playsinline webkit-playsinline muted loop preload="none"></video>

<script>
(function () {
  "use strict";

  const LS_TOKEN = "pixelpal_pwa_token";
  const LS_PCNAME = "pixelpal_pwa_pcname";
  const LS_SLEEP_FRAME = "pixelpal_pwa_sleep_frame";
  const LS_SOUND = "pixelpal_pwa_sound";
  const LS_STANDBY = "pixelpal_pwa_standby";
  const LS_ROT = "pixelpal_pwa_rot";
  const LS_INSTALL_DISMISSED = "pixelpal_pwa_install_dismissed";
  const DEVICE_NAME = "iPhone / iPad (PWA)";

  // Valid minimal 16x16 H.264 Baseline 1s black MP4 for iOS HTTP LAN NoSleep fallback.
  const NOSLEEP_MP4_B64 =
    "AAAAIGZ0eXBpc29tAAACAGlzb21pc28yYXZjMW1wNDEAAAJsbW9vdgAAAGxtdmhkAAAAAAAAAAAAAAAAAAAD6AAAA+gAAQAAAQAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgAAAfh0cmFrAAAAXHRraGQAAAADAAAAAAAAAAAAAAABAAAAAAAAA+gAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAABAAAAAQAAAAAAGUbWRpYQAAACBtZGhkAAAAAAAAAAAAAAAAAAAD6AAAA+hVxAAAAAAALWhkbHIAAAAAAAAAAHZpZGUAAAAAAAAAAAAAAABWaWRlb0hhbmRsZXIAAAABP21pbmYAAAAUdm1oZAAAAAEAAAAAAAAAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAP9zdGJsAAAAg3N0c2QAAAAAAAAAAQAAAHNhdmMxAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAABAAEABIAAAASAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAGP//AAAAHWF2Y0MBQsAK/+EABmdCwArdxAEABGjOOIAAAAAYc3R0cwAAAAAAAAABAAAAAQAAA+gAAAAUc3RzcwAAAAAAAAABAAAAAQAAABxzdHNjAAAAAAAAAAEAAAABAAAAAQAAAAEAAAAYc3RzegAAAAAAAAAAAAAAAQAAAYkAAAAUc3RjbwAAAAAAAAABAAAClAAAAZFtZGF0AAABhWW4SGgQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICA";

  const $ = (id) => document.getElementById(id);

  // ---- State ----
  let lang = (navigator.language || "").toLowerCase().startsWith("en") ? "en" : "ru";
  let pcName = localStorage.getItem(LS_PCNAME) || "Pixel Pal";
  let savedToken = localStorage.getItem(LS_TOKEN) || "";
  let pendingPin = "";
  let pinDraft = "";
  let ws = null;
  let wsStatus = "disconnected"; // disconnected | connecting | connected | auth_err
  let reconnectDelay = 1000;
  let reconnectTimer = null;
  let pingTimer = null;
  let shouldReconnect = false;
  let remoteState = null;
  let remoteHub = null;
  let activeHubTab = "notifs";
  let hubOpen = false;
  let standbyManual = localStorage.getItem(LS_STANDBY) === "1";
  let forcedRot = parseInt(localStorage.getItem(LS_ROT) || "0", 10);
  if (forcedRot !== 90 && forcedRot !== -90) forcedRot = 0;
  let effectiveRot = 0;
  let standbyAutoRot = false;
  let pwaSoundEnabled = localStorage.getItem(LS_SOUND) !== "0";
  let keepAwakeEnabled = false;
  let wakeLockSentinel = null;
  let usePureInflate = (typeof DecompressionStream === "undefined");
  let frameSeq = 0;
  let lastRenderedSeq = 0;
  let lastSleepCacheAt = 0;
  let cachedImgData = null;
  let volSendTimer = null;
  let volDragging = false;
  let currentVol = 50;
  let toastTimer = null;

  const canvas = $("petCanvas");
  const ctx = canvas.getContext("2d");
  ctx.imageSmoothingEnabled = false;

  // ---- Localization ----
  function t(ru, en) {
    return lang === "en" ? en : ru;
  }

  function activityText(act) {
    if (remoteState && remoteState.dnd) return t("Не беспокоить", "Do Not Disturb");
    if (remoteState && remoteState.sleeping) return t("Спит", "Sleeping");
    if (remoteState && remoteState.awayActive) return t("Перерыв", "Away Break");
    if (!act) return t("Рядом", "Idle");
    if (act.isInCall) return t("На звонке", "In a Call");
    if (act.isTyping) return t("Печатает", "Typing");
    if (act.isMusic || act.kind === "music") return t("Слушает музыку", "Listening");
    if (act.isWatching || act.kind === "watching") return t("Смотрит видео", "Watching");
    const map = {
      coding: ["Кодит", "Coding"],
      gaming: ["Играет", "Gaming"],
      browsing: ["В браузере", "Browsing"],
      chatting: ["В чате", "Chatting"],
      design: ["Дизайнит", "Designing"],
      writing: ["Пишет", "Writing"],
      reading: ["Читает", "Reading"],
      terminal: ["В терминале", "Terminal"],
      idle: ["Рядом", "Idle"],
    };
    const pair = map[(act.kind || "idle").toLowerCase()];
    const base = pair ? t(pair[0], pair[1]) : (act.kind || t("Рядом", "Idle"));
    return act.appName ? base + " · " + act.appName : base;
  }

  // ---- Toast ----
  function showToast(msg) {
    const el = $("toast");
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 2000);
  }

  // ---- Clipboard Helper (works over HTTP LAN on iOS Safari) ----
  function copyTextLocal(text) {
    if (!text) return;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        () => showToast(t("Скопировано на iPhone", "Copied to iPhone")),
        () => copyFallback(text)
      );
    } else {
      copyFallback(text);
    }
  }

  function copyFallback(text) {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.left = "-9999px";
      document.body.appendChild(ta);
      ta.select();
      ta.setSelectionRange(0, text.length);
      document.execCommand("copy");
      document.body.removeChild(ta);
      showToast(t("Скопировано на iPhone", "Copied to iPhone"));
    } catch (_) {
      showToast(t("Не удалось скопировать", "Copy failed"));
    }
  }

  // ---- Dynamic Accent Color ----
  function applyAccent(hex) {
    if (!hex || typeof hex !== "string") return;
    const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
    if (!m) return;
    const n = parseInt(m[1], 16);
    const r = (n >> 16) & 255;
    const g = (n >> 8) & 255;
    const b = n & 255;
    const root = document.documentElement.style;
    root.setProperty("--accent", "#" + m[1]);
    root.setProperty("--accent-rgb", r + ", " + g + ", " + b);
  }

  // ---- Pure-JS RFC-1950 Zlib / RFC-1951 DEFLATE Inflate Fallback ----
  const CL_ORDER = new Uint8Array([16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]);
  const LEN_BASE = new Uint16Array([
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
    35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258
  ]);
  const LEN_EXTRA = new Uint8Array([
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
    3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0
  ]);
  const DIST_BASE = new Uint16Array([
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
    257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577
  ]);
  const DIST_EXTRA = new Uint8Array([
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
    7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13
  ]);

  function buildHuffman(lengths, offset, count) {
    const counts = new Int32Array(16);
    for (let i = 0; i < count; i++) counts[lengths[offset + i]]++;
    counts[0] = 0;
    const offs = new Int32Array(16);
    let total = 0;
    for (let len = 1; len <= 15; len++) {
      offs[len] = total;
      total += counts[len];
    }
    const syms = new Uint16Array(total);
    for (let i = 0; i < count; i++) {
      const l = lengths[offset + i];
      if (l !== 0) syms[offs[l]++] = i;
    }
    return { counts, syms };
  }

  const FIXED_LIT = (() => {
    const l = new Uint8Array(288);
    l.fill(8, 0, 144);
    l.fill(9, 144, 256);
    l.fill(7, 256, 280);
    l.fill(8, 280, 288);
    return buildHuffman(l, 0, 288);
  })();

  const FIXED_DIST = (() => {
    const l = new Uint8Array(32);
    l.fill(5);
    return buildHuffman(l, 0, 32);
  })();

  function inflateZlibPure(src, expectedHint) {
    if (src.length < 6) throw new Error("zlib short");
    const cmf = src[0];
    const flg = src[1];
    if ((cmf & 0x0f) !== 8 || (((cmf << 8) | flg) % 31) !== 0) {
      throw new Error("zlib header");
    }
    let pos = (flg & 0x20) ? 6 : 2;
    let bitBuf = 0;
    let bitCnt = 0;

    function getBits(n) {
      while (bitCnt < n) {
        if (pos >= src.length) throw new Error("deflate eof");
        bitBuf |= src[pos++] << bitCnt;
        bitCnt += 8;
      }
      const v = bitBuf & ((1 << n) - 1);
      bitBuf >>>= n;
      bitCnt -= n;
      return v;
    }

    function decodeSym(tree) {
      let code = 0;
      let first = 0;
      let index = 0;
      const counts = tree.counts;
      const syms = tree.syms;
      for (let len = 1; len <= 15; len++) {
        if (bitCnt === 0) {
          if (pos >= src.length) throw new Error("deflate eof");
          bitBuf = src[pos++];
          bitCnt = 8;
        }
        code |= bitBuf & 1;
        bitBuf >>>= 1;
        bitCnt--;
        const c = counts[len];
        if (code - c < first) return syms[index + (code - first)];
        index += c;
        first = (first + c) << 1;
        code <<= 1;
      }
      throw new Error("deflate huffman");
    }

    let out = new Uint8Array(expectedHint > 0 ? expectedHint : 114688);
    let outLen = 0;

    function ensure(extra) {
      if (outLen + extra <= out.length) return;
      let cap = out.length;
      while (cap < outLen + extra) cap = Math.max(cap * 2, 4096);
      const next = new Uint8Array(cap);
      next.set(out.subarray(0, outLen));
      out = next;
    }

    let bfinal = 0;
    while (!bfinal) {
      bfinal = getBits(1);
      const btype = getBits(2);
      if (btype === 0) {
        const drop = bitCnt & 7;
        bitBuf >>>= drop;
        bitCnt -= drop;
        pos -= (bitCnt >> 3);
        bitBuf = 0;
        bitCnt = 0;
        if (pos + 4 > src.length) throw new Error("stored eof");
        const len = src[pos] | (src[pos + 1] << 8);
        const nlen = src[pos + 2] | (src[pos + 3] << 8);
        pos += 4;
        if ((len ^ 0xffff) !== nlen || pos + len > src.length) {
          throw new Error("stored len");
        }
        ensure(len);
        out.set(src.subarray(pos, pos + len), outLen);
        outLen += len;
        pos += len;
      } else if (btype === 1 || btype === 2) {
        let litTree = FIXED_LIT;
        let distTree = FIXED_DIST;
        if (btype === 2) {
          const hlit = getBits(5) + 257;
          const hdist = getBits(5) + 1;
          const hclen = getBits(4) + 4;
          const clens = new Uint8Array(19);
          for (let i = 0; i < hclen; i++) clens[CL_ORDER[i]] = getBits(3);
          const clTree = buildHuffman(clens, 0, 19);
          const totalLens = hlit + hdist;
          const lens = new Uint8Array(totalLens);
          let idx = 0;
          while (idx < totalLens) {
            const sym = decodeSym(clTree);
            if (sym < 16) {
              lens[idx++] = sym;
            } else {
              let rep = 0;
              let val = 0;
              if (sym === 16) {
                if (idx === 0) throw new Error("dyn rep");
                val = lens[idx - 1];
                rep = 3 + getBits(2);
              } else if (sym === 17) {
                rep = 3 + getBits(3);
              } else {
                rep = 11 + getBits(7);
              }
              if (idx + rep > totalLens) throw new Error("dyn overflow");
              while (rep-- > 0) lens[idx++] = val;
            }
          }
          litTree = buildHuffman(lens, 0, hlit);
          distTree = buildHuffman(lens, hlit, hdist);
        }

        for (;;) {
          const sym = decodeSym(litTree);
          if (sym < 256) {
            ensure(1);
            out[outLen++] = sym;
          } else if (sym === 256) {
            break;
          } else {
            const li = sym - 257;
            if (li >= 29) throw new Error("bad len");
            const len = LEN_BASE[li] + (LEN_EXTRA[li] ? getBits(LEN_EXTRA[li]) : 0);
            const di = decodeSym(distTree);
            if (di >= 30) throw new Error("bad dist");
            const dist = DIST_BASE[di] + (DIST_EXTRA[di] ? getBits(DIST_EXTRA[di]) : 0);
            if (dist > outLen) throw new Error("dist range");
            ensure(len);
            let srcPos = outLen - dist;
            for (let k = 0; k < len; k++) out[outLen++] = out[srcPos++];
          }
        }
      } else {
        throw new Error("bad btype");
      }
    }
    return out.subarray(0, outLen);
  }

  async function inflateZlib(compressed, expectedLen) {
    if (!usePureInflate) {
      try {
        const ds = new DecompressionStream("deflate");
        const writer = ds.writable.getWriter();
        const writeP = writer.write(compressed).then(() => writer.close());
        const reader = ds.readable.getReader();
        const chunks = [];
        let total = 0;
        for (;;) {
          const res = await reader.read();
          if (res.done) break;
          chunks.push(res.value);
          total += res.value.byteLength;
        }
        await writeP;
        if (chunks.length === 1) return chunks[0];
        const merged = new Uint8Array(total);
        let off = 0;
        for (const c of chunks) {
          merged.set(c, off);
          off += c.byteLength;
        }
        return merged;
      } catch (_) {
        usePureInflate = true;
      }
    }
    return inflateZlibPure(compressed, expectedLen);
  }

  // ---- Web Audio 8-Bit Chiptune Synth (exact match to src/sound.rs) ----
  let audioCtx = null;
  const soundCache = Object.create(null);

  const SOUND_DEFS = {
    click: [
      { f: 660.0, fe: 660.0, s: 0.0, d: 0.08, a: 0.015, w: "sine", g: 0.20 },
      { f: 880.0, fe: 880.0, s: 0.06, d: 0.12, a: 0.015, w: "sine", g: 0.20 },
    ],
    notify: [
      { f: 740.0, fe: 740.0, s: 0.0, d: 0.11, a: 0.015, w: "sine", g: 0.22 },
      { f: 987.77, fe: 987.77, s: 0.07, d: 0.14, a: 0.015, w: "sine", g: 0.22 },
    ],
    reminder: [
      { f: 880.0, fe: 880.0, s: 0.0, d: 0.09, a: 0.015, w: "triangle", g: 0.29 },
      { f: 880.0, fe: 880.0, s: 0.12, d: 0.09, a: 0.015, w: "triangle", g: 0.29 },
      { f: 1174.66, fe: 1174.66, s: 0.28, d: 0.09, a: 0.015, w: "triangle", g: 0.29 },
    ],
    break_soft: [
      { f: 523.25, fe: 523.25, s: 0.0, d: 0.25, a: 0.015, w: "sine", g: 0.32 },
      { f: 659.25, fe: 659.25, s: 0.14, d: 0.35, a: 0.015, w: "sine", g: 0.32 },
    ],
    break_escalated: [
      { f: 587.33, fe: 587.33, s: 0.0, d: 0.16, a: 0.015, w: "triangle", g: 0.34 },
      { f: 783.99, fe: 783.99, s: 0.16, d: 0.16, a: 0.015, w: "triangle", g: 0.34 },
      { f: 587.33, fe: 587.33, s: 0.34, d: 0.22, a: 0.015, w: "triangle", g: 0.34 },
    ],
    bounce_soft: [
      { f: 210.0, fe: 92.0, s: 0.0, d: 0.075, a: 0.003, w: "sine", g: 0.22 },
      { f: 330.0, fe: 175.0, s: 0.0, d: 0.032, a: 0.002, w: "triangle", g: 0.10 },
    ],
    bounce_hard: [
      { f: 260.0, fe: 68.0, s: 0.0, d: 0.11, a: 0.002, w: "triangle", g: 0.34 },
      { f: 420.0, fe: 165.0, s: 0.0, d: 0.048, a: 0.001, w: "sine", g: 0.16 },
      { f: 0.0, fe: 0.0, s: 0.0, d: 0.028, a: 0.001, w: "noise", g: 0.14 },
    ],
  };

  function unlockAudio() {
    try {
      const Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      if (!audioCtx) audioCtx = new Ctx();
      if (audioCtx.state === "suspended") audioCtx.resume().catch(() => {});
    } catch (_) {}
  }

  function getSoundBuffer(kind) {
    if (!audioCtx) return null;
    if (soundCache[kind]) return soundCache[kind];
    const tones = SOUND_DEFS[kind] || SOUND_DEFS.click;
    const sr = 22050;
    let totalSec = 0.1;
    for (const tn of tones) totalSec = Math.max(totalSec, tn.s + tn.d + 0.03);
    const numSamples = Math.ceil(totalSec * sr);
    const buf = audioCtx.createBuffer(1, numSamples, sr);
    const data = buf.getChannelData(0);

    for (const tn of tones) {
      const startI = Math.floor(tn.s * sr);
      const lenI = Math.floor((tn.d + 0.02) * sr);
      const attackSec = Math.max(0.0005, tn.a);
      const attackI = Math.max(1, attackSec * sr);
      let phase = 0;
      let lfsr = 0xace11337 >>> 0;
      for (let k = 0; k < lenI; k++) {
        const idx = startI + k;
        if (idx >= numSamples) break;
        const localT = k / sr;
        let env;
        if (k < attackI) {
          env = k / attackI;
        } else {
          const decayT = Math.max(0, localT - attackSec) / Math.max(0.01, tn.d);
          env = Math.pow(Math.max(0, Math.min(1, 1 - decayT)), 2.2);
        }
        let raw = 0;
        if (tn.w === "noise") {
          lfsr = (lfsr ^ (lfsr << 13)) >>> 0;
          lfsr = (lfsr ^ (lfsr >>> 17)) >>> 0;
          lfsr = (lfsr ^ (lfsr << 5)) >>> 0;
          raw = (lfsr / 4294967295) * 2 - 1;
        } else {
          const frac = Math.max(0, Math.min(1, localT / Math.max(0.001, tn.d)));
          const instFreq = tn.f + (tn.fe - tn.f) * frac;
          if (tn.w === "sine") {
            raw = Math.sin(phase * Math.PI * 2);
          } else {
            raw = 4 * Math.abs(phase - 0.5) - 1;
          }
          phase = (phase + instFreq / sr) % 1;
        }
        data[idx] = Math.max(-0.98, Math.min(0.98, data[idx] + raw * env * tn.g));
      }
    }
    soundCache[kind] = buf;
    return buf;
  }

  function playChipSound(kind, volume) {
    if (!pwaSoundEnabled || volume <= 0) return;
    try {
      if (!audioCtx) unlockAudio();
      if (!audioCtx || audioCtx.state === "suspended") return;
      const buf = getSoundBuffer(kind);
      if (!buf) return;
      const src = audioCtx.createBufferSource();
      src.buffer = buf;
      const gain = audioCtx.createGain();
      gain.gain.value = Math.max(0, Math.min(100, volume)) / 100;
      src.connect(gain);
      gain.connect(audioCtx.destination);
      src.start();
    } catch (_) {}
  }

  // ---- Keep Screen Awake (Screen Wake Lock + iOS Inline MP4 NoSleep Fallback) ----
  const noSleepVideo = $("noSleepVideo");
  let noSleepSrcReady = false;

  async function enableKeepAwake() {
    keepAwakeEnabled = true;
    if (navigator.wakeLock && navigator.wakeLock.request) {
      try {
        wakeLockSentinel = await navigator.wakeLock.request("screen");
        wakeLockSentinel.addEventListener("release", () => {
          wakeLockSentinel = null;
        });
      } catch (_) {}
    }
    try {
      if (!noSleepSrcReady) {
        noSleepVideo.src = "data:video/mp4;base64," + NOSLEEP_MP4_B64;
        noSleepSrcReady = true;
      }
      const p = noSleepVideo.play();
      if (p && p.catch) p.catch(() => {});
    } catch (_) {}
    renderStaticLabels();
    showToast(t("Экран не уснёт", "Keep Screen Awake: ON"));
  }

  function disableKeepAwake() {
    keepAwakeEnabled = false;
    if (wakeLockSentinel) {
      wakeLockSentinel.release().catch(() => {});
      wakeLockSentinel = null;
    }
    try {
      noSleepVideo.pause();
    } catch (_) {}
    renderStaticLabels();
    showToast(t("Автоблокировка включена", "Keep Screen Awake: OFF"));
  }

  // ---- Cached Sleep Frame Rendering ----
  function drawCachedSleepFrame() {
    const url = localStorage.getItem(LS_SLEEP_FRAME);
    if (!url) return;
    const img = new Image();
    img.onload = () => {
      ctx.imageSmoothingEnabled = false;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    };
    img.src = url;
  }

  async function handleBinaryFrame(ab) {
    const u8 = new Uint8Array(ab);
    if (u8.length < 9 || u8[0] !== 0x01) return;
    const flags = u8[1];
    const isSleep = (flags & 1) !== 0;
    const w = u8[2] | (u8[3] << 8);
    const h = u8[4] | (u8[5] << 8);
    if (w <= 0 || h <= 0 || w > 512 || h > 512) return;

    const seq = ++frameSeq;
    const expected = w * h * 4;
    let rgba;
    try {
      rgba = await inflateZlib(u8.subarray(8), expected);
    } catch (_) {
      return;
    }
    if (seq < lastRenderedSeq || !rgba || rgba.length < expected) return;
    lastRenderedSeq = seq;

    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      ctx.imageSmoothingEnabled = false;
      cachedImgData = null;
    }
    if (!cachedImgData || cachedImgData.width !== w || cachedImgData.height !== h) {
      cachedImgData = ctx.createImageData(w, h);
    }
    cachedImgData.data.set(rgba.subarray(0, expected));
    ctx.putImageData(cachedImgData, 0, 0);

    const now = Date.now();
    if ((isSleep && now - lastSleepCacheAt > 15000) || !localStorage.getItem(LS_SLEEP_FRAME)) {
      lastSleepCacheAt = now;
      try {
        localStorage.setItem(LS_SLEEP_FRAME, canvas.toDataURL("image/png"));
      } catch (_) {}
    }
  }

  // ---- WebSocket Connection + Pairing + Backoff ----
  function wsSend(obj) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      try {
        ws.send(JSON.stringify(obj));
        return true;
      } catch (_) {}
    }
    return false;
  }

  function clearTimers() {
    clearTimeout(reconnectTimer);
    clearInterval(pingTimer);
    reconnectTimer = null;
    pingTimer = null;
  }

  function connectSocket(pinOverride) {
    clearTimers();
    if (ws) {
      try {
        ws.onopen = ws.onmessage = ws.onerror = ws.onclose = null;
        ws.close();
      } catch (_) {}
      ws = null;
    }

    if (pinOverride) {
      pendingPin = pinOverride.replace(/\D+/g, "").slice(0, 6);
    }

    if (!pendingPin && !savedToken) {
      wsStatus = "disconnected";
      showPairingCard("");
      updateConnectionUI();
      return;
    }

    wsStatus = "connecting";
    updateConnectionUI();

    const proto = location.protocol === "https:" ? "wss://" : "ws://";
    const url = proto + location.host + "/";
    let sock;
    try {
      sock = new WebSocket(url);
    } catch (_) {
      scheduleReconnect();
      return;
    }
    sock.binaryType = "arraybuffer";
    ws = sock;

    sock.onopen = () => {
      if (ws !== sock) return;
      if (pendingPin) {
        sock.send(JSON.stringify({
          type: "pair",
          pin: pendingPin,
          deviceName: DEVICE_NAME,
        }));
      } else {
        sock.send(JSON.stringify({
          type: "auth",
          token: savedToken,
          deviceName: DEVICE_NAME,
        }));
      }
    };

    sock.onmessage = (ev) => {
      if (ws !== sock) return;
      if (ev.data instanceof ArrayBuffer) {
        handleBinaryFrame(ev.data);
        return;
      }
      if (typeof ev.data !== "string") return;
      let msg;
      try {
        msg = JSON.parse(ev.data);
      } catch (_) {
        return;
      }
      handleTextMessage(msg);
    };

    sock.onerror = () => {
      // onclose handles reconnect
    };

    sock.onclose = (ev) => {
      if (ws !== sock) return;
      ws = null;
      clearInterval(pingTimer);
      pingTimer = null;

      const reason = (ev && ev.reason) || "";
      if (reason === "unpaired") {
        savedToken = "";
        pendingPin = "";
        shouldReconnect = false;
        localStorage.removeItem(LS_TOKEN);
        wsStatus = "auth_err";
        showPairingCard(t("Устройство отвязано на ПК. Введите новый PIN.", "Unpaired on PC. Enter new PIN."));
        updateConnectionUI();
        return;
      }
      if (reason === "replaced") {
        shouldReconnect = false;
        wsStatus = "disconnected";
        updateConnectionUI();
        showToast(t("Подключено другое устройство", "Replaced by another display"));
        drawCachedSleepFrame();
        return;
      }

      if (wsStatus !== "auth_err") {
        wsStatus = "disconnected";
        updateConnectionUI();
        drawCachedSleepFrame();
        if (shouldReconnect && savedToken) {
          scheduleReconnect();
        }
      }
    };
  }

  function scheduleReconnect() {
    clearTimeout(reconnectTimer);
    const delay = reconnectDelay;
    reconnectDelay = Math.min(6000, Math.round(reconnectDelay * 1.5));
    reconnectTimer = setTimeout(() => {
      if (shouldReconnect && savedToken && !ws) {
        connectSocket();
      }
    }, delay);
  }

  function handleTextMessage(msg) {
    switch (msg.type) {
      case "auth_ok":
        savedToken = msg.token || savedToken;
        pcName = msg.pcName || pcName;
        pendingPin = "";
        pinDraft = "";
        shouldReconnect = true;
        reconnectDelay = 1000;
        wsStatus = "connected";
        localStorage.setItem(LS_TOKEN, savedToken);
        localStorage.setItem(LS_PCNAME, pcName);
        hidePairingCard();
        updateConnectionUI();
        clearInterval(pingTimer);
        pingTimer = setInterval(() => wsSend({ type: "ping" }), 12000);
        if (hubOpen) wsSend({ type: "hub_request" });
        break;

      case "auth_err": {
        const reason = msg.reason || "invalid_credentials";
        wsStatus = "auth_err";
        shouldReconnect = false;
        if (!pendingPin && savedToken) {
          savedToken = "";
          localStorage.removeItem(LS_TOKEN);
        }
        pendingPin = "";
        pinDraft = "";
        renderPinSlots();
        const errText = reason === "invalid_credentials"
          ? t("Неверный PIN или токен сброшен на ПК", "Invalid PIN or token reset on PC")
          : t("Ошибка авторизации: ", "Auth error: ") + reason;
        showPairingCard(errText);
        updateConnectionUI();
        break;
      }

      case "state":
        remoteState = msg;
        if (msg.lang === "en" || msg.lang === "ru") {
          lang = msg.lang;
          document.documentElement.lang = lang;
        }
        if (msg.skinAccent) applyAccent(msg.skinAccent);
        renderState();
        break;

      case "hub":
        remoteHub = msg;
        if (hubOpen) renderHubBody();
        break;

      case "sound":
        playChipSound(msg.kind || "click", typeof msg.volume === "number" ? msg.volume : 100);
        break;

      case "pong":
        break;
    }
  }

  // ---- UI Rendering ----
  function updateConnectionUI() {
    const pill = $("statusPill");
    const dot = $("statusDot");
    const lbl = $("statusLabel");
    const ov = $("offlineOverlay");

    dot.className = "status-dot";
    pill.classList.remove("offline");
    ov.classList.add("hidden");

    if (wsStatus === "connected") {
      lbl.textContent = pcName;
    } else if (wsStatus === "connecting") {
      dot.classList.add("connecting");
      lbl.textContent = t("Подключение…", "Connecting…");
    } else {
      dot.classList.add("offline");
      pill.classList.add("offline");
      const offTxt = t("ПК спит / Нет связи", "PC asleep / Offline");
      lbl.textContent = offTxt;
      ov.textContent = offTxt;
      ov.classList.remove("hidden");
    }
  }

  function applyRotationLayout() {
    const root = $("rotRoot");
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const physPortrait = vw < vh;

    root.classList.remove("rot-90", "rot-m90", "rot-180");

    let effW = vw;
    let effH = vh;

    if ((forcedRot === 90 || forcedRot === -90) && physPortrait) {
      effectiveRot = forcedRot;
      effW = vh;
      effH = vw;
      root.style.top = "50%";
      root.style.left = "50%";
      root.style.width = vh + "px";
      root.style.height = vw + "px";
      root.style.transform = "translate(-50%, -50%) rotate(" + forcedRot + "deg)";
      root.style.transformOrigin = "center center";
      root.classList.add(forcedRot === 90 ? "rot-90" : "rot-m90");
    } else if (!physPortrait && forcedRot === -90) {
      effectiveRot = 180;
      effW = vw;
      effH = vh;
      root.style.top = "50%";
      root.style.left = "50%";
      root.style.width = vw + "px";
      root.style.height = vh + "px";
      root.style.transform = "translate(-50%, -50%) rotate(180deg)";
      root.style.transformOrigin = "center center";
      root.classList.add("rot-180");
    } else {
      effectiveRot = 0;
      effW = vw;
      effH = vh;
      root.style.top = "0";
      root.style.left = "0";
      root.style.width = vw + "px";
      root.style.height = vh + "px";
      root.style.transform = "none";
      root.style.transformOrigin = "center center";
    }

    root.style.setProperty("--eff-w", effW + "px");
    root.style.setProperty("--eff-h", effH + "px");

    const isEffLand = effW > effH && effW >= 560;
    document.body.classList.toggle("standby-landscape", isEffLand);
    document.body.classList.toggle("standby-active", standbyManual || isEffLand);
    document.body.classList.toggle("standby-portrait", standbyManual && !isEffLand);
    $("btnStandbyTop").classList.toggle("active", standbyManual || isEffLand);

    const rotBtn = $("btnRotateTop");
    rotBtn.classList.toggle("active", forcedRot !== 0);
    if (forcedRot === 90) {
      rotBtn.textContent = "⟳ +90°";
    } else if (forcedRot === -90) {
      rotBtn.textContent = "⟳ −90°";
    } else {
      rotBtn.textContent = "⟳ 90°";
    }
    rotBtn.title = t("Повернуть экран 90° / Перевернуть", "Rotate Screen 90° / Flip");
  }

  function updateStandbyClass() {
    applyRotationLayout();
  }

  function renderVolumeUI(lvl, muted) {
    currentVol = Math.max(0, Math.min(100, Math.round(Number(lvl) || 0)));
    const track = $("volTrack");
    if (track) track.setAttribute("aria-valuenow", String(currentVol));
    $("volFill").style.width = currentVol + "%";
    $("volThumb").style.left = currentVol + "%";
    $("volPct").textContent = muted ? t("ВЫКЛ", "MUTE") : currentVol + "%";
  }

  function renderStaticLabels() {
    $("installText").textContent = t(
      "Нажмите «Поделиться» → «На экран Домой» для полноэкранного режима PWA",
      "Tap Share → Add to Home Screen for full-screen PWA mode"
    );
    $("btnStandbyTop").textContent = standbyManual ? "StandBy ✓" : "StandBy";
    $("buddyHint").textContent = t("Тап — погладить · Удержание — укачать", "Tap to pet · Hold to shake");
    $("pairTitle").textContent = t("Подключить Pixel Pal", "Pair with Pixel Pal");
    $("pairSub").textContent = t(
      "Введите 6-значный PIN из настроек «Экран» на ПК или отсканируйте QR-код.",
      "Enter the 6-digit PIN from Pixel Pal Display settings on your PC, or scan the QR code."
    );
    $("btnPinGo").textContent = t("Вход", "Pair");
    $("tabNotifs").textContent = t("Уведомления", "Notifications");
    $("tabClips").textContent = t("Буфер", "Clipboard");
    $("tabStats").textContent = t("Статистика", "Stats");

    const st = remoteState;
    $("btnDnd").textContent = t("Не беспокоить", "DND");
    $("btnDnd").classList.toggle("warn-active", !!(st && st.dnd));

    $("btnAway").textContent = (st && st.awayActive)
      ? t("Я вернулся", "I'm Back")
      : t("Перерыв", "Away");
    $("btnAway").classList.toggle("active", !!(st && st.awayActive));

    $("btnSysMon").textContent = t("Монитор ПК", "PC Monitor");
    $("btnSysMon").classList.toggle("active", !!(st && st.sysMonitorEnabled));

    $("btnShake").textContent = t("Укачать", "Shake");
    $("btnSound").textContent = pwaSoundEnabled ? t("8-бит ✓", "8-bit ✓") : t("8-бит ✕", "8-bit ✕");
    $("btnSound").classList.toggle("active", pwaSoundEnabled);

    $("btnAwake").textContent = keepAwakeEnabled ? t("Не гасить ✓", "Awake ✓") : t("Не гасить", "Awake");
    $("btnAwake").classList.toggle("active", keepAwakeEnabled);

    updateConnectionUI();
    updateStandbyClass();
  }

  function renderState() {
    const st = remoteState;
    if (!st) return;

    renderStaticLabels();

    // Skin & Activity badge
    $("skinNameLabel").textContent = st.skinName || "Pixel Pal";
    $("activityLabel").textContent = "· " + activityText(st.activity);

    // 5-bar real-time audio spectrum
    const bars = $("eqBars").children;
    const bands = Array.isArray(st.audioBands) ? st.audioBands : [0, 0, 0, 0, 0];
    for (let i = 0; i < 5 && i < bars.length; i++) {
      const v = Math.max(0, Math.min(100, Number(bands[i]) || 0));
      bars[i].style.height = Math.round(3 + (v / 100) * 14) + "px";
    }

    // Floating particles above companion
    const pLayer = $("particleLayer");
    pLayer.innerHTML = "";
    if (Array.isArray(st.particles) && st.particles.length) {
      for (const pt of st.particles) {
        const el = document.createElement("span");
        el.className = "float-particle";
        el.textContent = pt.sym || "✦";
        el.style.color = pt.color || "#7dd3fc";
        const p = Math.max(0, Math.min(1, (pt.ageMs || 0) / 1300));
        const alpha = p < 0.2 ? p / 0.2 : Math.max(0, 1 - (p - 0.2) / 0.8);
        const leftPct = 50 + (pt.xOffset || 0) * 75;
        el.style.left = leftPct + "%";
        el.style.opacity = alpha.toFixed(2);
        el.style.transform = "translate(-50%, " + Math.round(-36 * p) + "px)";
        pLayer.appendChild(el);
      }
    }

    // Hub badge count
    const totalHub = (st.notifCount || 0) + (st.clipCount || 0);
    const hb = $("hubBadge");
    if (totalHub > 0) {
      hb.textContent = totalHub > 99 ? "99+" : String(totalHub);
      hb.classList.remove("hidden");
    } else {
      hb.classList.add("hidden");
    }

    // Speech Bubbles
    renderBubbles(Array.isArray(st.bubbles) ? st.bubbles : []);

    // Now Playing Mini-Player
    const act = st.activity || {};
    const showMedia = !!(st.miniPlayerEnabled && act.hasMediaSession && (act.mediaTitle || act.mediaArtist));
    const mCard = $("mediaCard");
    if (showMedia) {
      mCard.classList.remove("hidden");
      $("mediaTitle").textContent = act.mediaTitle || t("Медиа", "Now Playing");
      $("mediaArtist").textContent = act.mediaArtist || (act.mediaPlaying ? t("Играет", "Playing") : t("Пауза", "Paused"));
      $("btnMediaPlay").innerHTML = act.mediaPlaying
        ? '<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M6 5h4v14H6zm8 0h4v14h-4z"/></svg>'
        : '<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>';
    } else {
      mCard.classList.add("hidden");
    }

    // PC Monitor Telemetry
    renderHudRows(Array.isArray(st.hudRows) ? st.hudRows : []);

    // PC System Volume
    const volRow = $("volRow");
    if (typeof st.sysVolume === "number") {
      volRow.classList.remove("hidden");
      if (!volDragging) {
        renderVolumeUI(st.sysVolume, !!st.sysMuted);
      }
      const muteBtn = $("btnMute");
      muteBtn.classList.toggle("muted", !!st.sysMuted);
      muteBtn.innerHTML = st.sysMuted
        ? '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M11 5L6 9H2v6h4l5 4V5z"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/></svg>'
        : '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M11 5L6 9H2v6h4l5 4V5z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>';
    } else {
      volRow.classList.add("hidden");
    }
  }

  function renderBubbles(bubbles) {
    const stack = $("bubblesStack");
    if (!bubbles.length) {
      stack.classList.add("hidden");
      stack.innerHTML = "";
      return;
    }
    stack.classList.remove("hidden");
    stack.innerHTML = "";

    for (const b of bubbles) {
      const card = document.createElement("div");
      const stName = b.style || "normal";
      card.className = "bubble-card style-" + stName;
      if (b.accentBorder && stName === "normal") {
        card.style.borderLeftColor = b.accentBorder;
      }

      const isReadOnlyRest = stName === "rest" || b.index >= 2147483647;

      const head = document.createElement("div");
      head.className = "bubble-head";

      if (b.badge) {
        const badge = document.createElement("span");
        badge.className = "bubble-badge";
        badge.textContent = b.badge;
        head.appendChild(badge);
      }
      if (b.colorSwatch) {
        const sw = document.createElement("span");
        sw.className = "bubble-swatch";
        sw.style.background = b.colorSwatch;
        head.appendChild(sw);
      }

      const sp = document.createElement("span");
      sp.className = "bubble-head-spacer";
      head.appendChild(sp);

      if (b.copyableText) {
        const copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.className = "bubble-icon-btn" + (b.copied ? " copied" : "");
        copyBtn.textContent = b.copied ? "✓" : "⧉";
        copyBtn.setAttribute("aria-label", t("Копировать", "Copy"));
        copyBtn.onclick = (e) => {
          e.stopPropagation();
          wsSend({ type: "bubble_copy", index: b.index });
          copyTextLocal(b.copyableText);
        };
        head.appendChild(copyBtn);
      }

      if (!isReadOnlyRest) {
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "bubble-icon-btn";
        closeBtn.innerHTML = "&times;";
        closeBtn.setAttribute("aria-label", t("Закрыть", "Close"));
        closeBtn.onclick = (e) => {
          e.stopPropagation();
          wsSend({ type: "bubble_close", index: b.index });
        };
        head.appendChild(closeBtn);
      }

      if (head.childNodes.length > 1) {
        card.appendChild(head);
      }

      const body = document.createElement("div");
      body.className = "bubble-body" + (b.clickable ? " clickable" : "");
      if (b.clickable) {
        body.onclick = () => wsSend({ type: "bubble_body_click", index: b.index });
      }
      if (b.title) {
        const ttl = document.createElement("div");
        ttl.className = "bubble-title";
        ttl.textContent = b.title;
        body.appendChild(ttl);
      }
      if (b.text) {
        const txt = document.createElement("div");
        txt.className = "bubble-text";
        txt.textContent = b.text;
        body.appendChild(txt);
      }
      card.appendChild(body);

      if (Array.isArray(b.actions) && b.actions.length) {
        const acts = document.createElement("div");
        acts.className = "bubble-actions";
        for (const a of b.actions) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "bubble-act-btn" + (a.primary ? " primary" : "");
          btn.textContent = a.label;
          btn.onclick = (e) => {
            e.stopPropagation();
            wsSend({ type: "bubble_action", index: b.index, actionId: a.id });
          };
          acts.appendChild(btn);
        }
        card.appendChild(acts);
      }

      stack.appendChild(card);
    }
  }

  function renderHudRows(rows) {
    const card = $("hudCard");
    if (!rows.length) {
      card.classList.add("hidden");
      card.innerHTML = "";
      return;
    }
    card.classList.remove("hidden");
    card.innerHTML = "";
    for (const r of rows) {
      const item = document.createElement("div");
      item.className = "hud-row";
      const lvl = r.level || "ok";

      const top = document.createElement("div");
      top.className = "hud-row-top";
      const lbl = document.createElement("span");
      lbl.className = "hud-label";
      lbl.textContent = r.label || "";
      const val = document.createElement("span");
      val.className = "hud-val lvl-" + lvl;
      val.textContent = r.value || "";
      top.appendChild(lbl);
      top.appendChild(val);
      item.appendChild(top);

      if (r.isBar && typeof r.pct === "number") {
        const track = document.createElement("div");
        track.className = "hud-bar-track";
        const fill = document.createElement("div");
        fill.className = "hud-bar-fill lvl-" + lvl;
        const pct = Math.max(0, Math.min(100, r.pct));
        fill.style.width = pct.toFixed(1) + "%";
        track.appendChild(fill);
        item.appendChild(track);
      }
      card.appendChild(item);
    }
  }

  // ---- Pixel Hub Slide-Up Drawer ----
  function openHub() {
    hubOpen = true;
    $("hubBackdrop").classList.add("open");
    wsSend({ type: "hub_request" });
    renderHubBody();
  }

  function closeHub() {
    hubOpen = false;
    $("hubBackdrop").classList.remove("open");
  }

  function renderHubBody() {
    const body = $("hubBody");
    body.innerHTML = "";
    if (!remoteHub) {
      const empty = document.createElement("div");
      empty.className = "hub-empty";
      empty.textContent = t("Загрузка данных с ПК…", "Loading data from PC…");
      body.appendChild(empty);
      return;
    }

    if (activeHubTab === "notifs") {
      const list = Array.isArray(remoteHub.notifs) ? remoteHub.notifs : [];
      if (list.length) {
        const bar = document.createElement("div");
        bar.className = "hub-toolbar";
        bar.innerHTML = "<span>" + list.length + " " + t("уведомл.", "items") + "</span>";
        const clr = document.createElement("button");
        clr.type = "button";
        clr.className = "hub-clear-btn";
        clr.textContent = t("Очистить", "Clear All");
        clr.onclick = () => wsSend({ type: "hub_clear", tab: "notifs" });
        bar.appendChild(clr);
        body.appendChild(bar);
      }
      if (!list.length) {
        const e = document.createElement("div");
        e.className = "hub-empty";
        e.textContent = t("Нет уведомлений", "No notifications yet");
        body.appendChild(e);
        return;
      }
      for (const n of list) {
        const el = document.createElement("div");
        el.className = "hub-item";
        el.onclick = () => wsSend({ type: "hub_notif_click", index: n.index });
        const hd = document.createElement("div");
        hd.className = "hub-item-head";
        const ap = document.createElement("span");
        ap.className = "hub-app";
        ap.textContent = n.appName || "App";
        const tm = document.createElement("span");
        tm.className = "hub-time";
        tm.textContent = n.timeStr || "";
        hd.appendChild(ap);
        hd.appendChild(tm);
        el.appendChild(hd);
        if (n.title) {
          const tt = document.createElement("div");
          tt.className = "hub-item-title";
          tt.textContent = n.title;
          el.appendChild(tt);
        }
        if (n.body) {
          const bd = document.createElement("div");
          bd.className = "hub-item-text";
          bd.textContent = n.body;
          el.appendChild(bd);
        }
        const acts = document.createElement("div");
        acts.className = "hub-item-actions";
        const bPc = document.createElement("button");
        bPc.type = "button";
        bPc.className = "hub-chip-btn" + (n.copied ? " ok" : "");
        bPc.textContent = n.copied ? t("Скопировано ✓", "Copied ✓") : t("Копировать", "Copy");
        bPc.onclick = (ev) => {
          ev.stopPropagation();
          wsSend({ type: "hub_notif_copy", index: n.index });
          copyTextLocal([n.title, n.body].filter(Boolean).join("\n"));
        };
        acts.appendChild(bPc);
        el.appendChild(acts);
        body.appendChild(el);
      }
    } else if (activeHubTab === "clips") {
      const list = Array.isArray(remoteHub.clips) ? remoteHub.clips : [];
      if (list.length) {
        const bar = document.createElement("div");
        bar.className = "hub-toolbar";
        bar.innerHTML = "<span>" + list.length + " " + t("записей", "clips") + "</span>";
        const clr = document.createElement("button");
        clr.type = "button";
        clr.className = "hub-clear-btn";
        clr.textContent = t("Очистить", "Clear All");
        clr.onclick = () => wsSend({ type: "hub_clear", tab: "clip" });
        bar.appendChild(clr);
        body.appendChild(bar);
      }
      if (!list.length) {
        const e = document.createElement("div");
        e.className = "hub-empty";
        e.textContent = t("История буфера пуста", "Clipboard history is empty");
        body.appendChild(e);
        return;
      }
      for (const c of list) {
        const el = document.createElement("div");
        el.className = "hub-item";
        const hd = document.createElement("div");
        hd.className = "hub-item-head";
        const ap = document.createElement("span");
        ap.className = "hub-app";
        ap.textContent = t("Буфер обмена", "Clipboard");
        const tm = document.createElement("span");
        tm.className = "hub-time";
        tm.textContent = c.timeStr || "";
        hd.appendChild(ap);
        hd.appendChild(tm);
        el.appendChild(hd);

        const tx = document.createElement("div");
        tx.className = "hub-item-text";
        tx.textContent = c.text || "";
        el.appendChild(tx);

        const acts = document.createElement("div");
        acts.className = "hub-item-actions";

        const toPc = document.createElement("button");
        toPc.type = "button";
        toPc.className = "hub-chip-btn" + (c.copied ? " ok" : "");
        toPc.textContent = c.copied ? t("На ПК ✓", "On PC ✓") : t("→ ПК", "→ PC");
        toPc.onclick = () => wsSend({ type: "hub_clip_copy", index: c.index });

        const toPhone = document.createElement("button");
        toPhone.type = "button";
        toPhone.className = "hub-chip-btn";
        toPhone.textContent = t("→ iPhone", "→ iPhone");
        toPhone.onclick = () => copyTextLocal(c.text || "");

        acts.appendChild(toPc);
        acts.appendChild(toPhone);
        el.appendChild(acts);
        body.appendChild(el);
      }
    } else {
      const s = remoteHub.stats || {};
      const ty = remoteHub.typing || {};

      const grid = document.createElement("div");
      grid.className = "stats-grid";
      const cells = [
        [s.workText || "0", t("Работа сегодня", "Work Today")],
        [s.restText || "0", t("Отдых", "Rest")],
        [String(s.breaks || 0), t("Перерывов", "Breaks")],
      ];
      for (const [val, lbl] of cells) {
        const box = document.createElement("div");
        box.className = "stat-box";
        box.innerHTML = '<div class="stat-val"></div><div class="stat-lbl"></div>';
        box.children[0].textContent = val;
        box.children[1].textContent = lbl;
        grid.appendChild(box);
      }
      body.appendChild(grid);

      // Break progress card
      if (s.breakIntervalMin > 0) {
        const bCard = document.createElement("div");
        bCard.className = "stats-card";
        const top = document.createElement("div");
        top.className = "stats-card-title";
        const spanL = document.createElement("span");
        spanL.textContent = t("До перерыва", "Next Break") + ": " + (s.activeWorkMin || 0) + " / " + s.breakIntervalMin + " " + t("мин", "min");
        const rst = document.createElement("button");
        rst.type = "button";
        rst.className = "hub-chip-btn";
        rst.textContent = t("Сброс", "Reset");
        rst.onclick = () => {
          wsSend({ type: "reset_break" });
          setTimeout(() => wsSend({ type: "hub_request" }), 350);
        };
        top.appendChild(spanL);
        top.appendChild(rst);
        bCard.appendChild(top);

        const track = document.createElement("div");
        track.className = "hud-bar-track";
        const fill = document.createElement("div");
        fill.className = "hud-bar-fill lvl-ok";
        fill.style.width = Math.min(100, Math.round(((s.activeWorkMin || 0) / s.breakIntervalMin) * 100)) + "%";
        track.appendChild(fill);
        bCard.appendChild(track);
        body.appendChild(bCard);
      }

      // 7-Day History Chart
      const hist = Array.isArray(s.history) ? s.history : [];
      if (hist.length) {
        const hCard = document.createElement("div");
        hCard.className = "stats-card";
        const ttl = document.createElement("div");
        ttl.className = "stats-card-title";
        ttl.textContent = t("7 дней (работа / отдых)", "7-Day Work / Rest");
        hCard.appendChild(ttl);

        let maxSec = 1;
        for (const d of hist) maxSec = Math.max(maxSec, (d.workSec || 0) + (d.restSec || 0));
        for (const d of hist) {
          const row = document.createElement("div");
          row.className = "hist-row";
          const dt = document.createElement("span");
          dt.textContent = d.date || "";
          dt.style.color = "var(--muted)";
          const bw = document.createElement("div");
          bw.className = "hist-bar-wrap";
          const wBar = document.createElement("div");
          wBar.className = "hist-bar-work";
          wBar.style.width = Math.round(((d.workSec || 0) / maxSec) * 100) + "%";
          const rBar = document.createElement("div");
          rBar.className = "hist-bar-rest";
          rBar.style.width = Math.round(((d.restSec || 0) / maxSec) * 100) + "%";
          bw.appendChild(wBar);
          bw.appendChild(rBar);
          const wt = document.createElement("span");
          wt.style.textAlign = "right";
          wt.style.fontFamily = "var(--font-mono)";
          wt.textContent = d.workText || "0";
          row.appendChild(dt);
          row.appendChild(bw);
          row.appendChild(wt);
          hCard.appendChild(row);
        }
        body.appendChild(hCard);
      }

      // Typing Speed Stats
      const tCard = document.createElement("div");
      tCard.className = "stats-card";
      const tTtl = document.createElement("div");
      tTtl.className = "stats-card-title";
      tTtl.textContent = t("Скорость печати (CPM)", "Typing Speed (CPM)");
      tCard.appendChild(tTtl);

      const tSum = document.createElement("div");
      tSum.style.fontSize = "12.5px";
      tSum.style.color = "#cbd5e1";
      tSum.textContent =
        t("Средн.: ", "Avg: ") + (ty.todayAvgCpm || 0) +
        " · " + t("Рекорд: ", "Best: ") + (ty.todayBestCpm || 0) +
        " · " + t("Сессий: ", "Sessions: ") + (ty.todaySessions || 0);
      tCard.appendChild(tSum);

      if (Array.isArray(ty.top) && ty.top.length) {
        for (const r of ty.top.slice(0, 5)) {
          const row = document.createElement("div");
          row.className = "typing-row";
          const left = document.createElement("span");
          left.textContent = (r.cpm || 0) + " CPM (" + (r.keys || 0) + " " + t("кл.", "keys") + ")";
          const right = document.createElement("span");
          right.style.color = "var(--muted)";
          right.textContent = (r.durationSec || 0) + "s · " + (r.timeStr || "");
          row.appendChild(left);
          row.appendChild(right);
          tCard.appendChild(row);
        }
      }
      body.appendChild(tCard);
    }
  }

  // ---- Pairing Card & Keypad ----
  function showPairingCard(errMsg) {
    $("pairOverlay").classList.remove("hidden");
    const err = $("pairErr");
    if (errMsg) {
      err.textContent = errMsg;
      err.classList.remove("hidden");
    } else {
      err.classList.add("hidden");
    }
    renderPinSlots();
  }

  function hidePairingCard() {
    $("pairOverlay").classList.add("hidden");
    $("pairErr").classList.add("hidden");
  }

  function renderPinSlots() {
    const slots = $("pinSlots").children;
    for (let i = 0; i < 6; i++) {
      const ch = pinDraft[i] || "";
      slots[i].textContent = ch;
      slots[i].classList.toggle("filled", !!ch);
      slots[i].classList.toggle("active", i === pinDraft.length);
    }
    $("btnPinGo").disabled = pinDraft.length !== 6;
    $("pinInput").value = pinDraft;
  }

  function submitPin() {
    if (pinDraft.length !== 6) return;
    $("pairErr").classList.add("hidden");
    connectSocket(pinDraft);
  }

  // ---- Retro Digital Clock ----
  function updateClock() {
    const d = new Date();
    const pad = (n) => (n < 10 ? "0" + n : String(n));
    $("clockHH").textContent = pad(d.getHours());
    $("clockMM").textContent = pad(d.getMinutes());
    $("clockSS").textContent = ":" + pad(d.getSeconds());
    try {
      const locale = lang === "en" ? "en-US" : "ru-RU";
      $("clockDate").textContent = d.toLocaleDateString(locale, {
        weekday: "short",
        day: "numeric",
        month: "short",
      });
    } catch (_) {
      $("clockDate").textContent = d.toDateString();
    }
  }

  // ---- Pet Stage Tap & Long-Press Shake ----
  const petStage = $("petStage");
  let pressTimer = null;
  let longPressFired = false;

  function triggerTapFeedback() {
    petStage.classList.remove("tapped");
    void petStage.offsetWidth;
    petStage.classList.add("tapped");
    setTimeout(() => petStage.classList.remove("tapped"), 180);
    const rip = document.createElement("span");
    rip.className = "tap-ripple";
    petStage.appendChild(rip);
    setTimeout(() => rip.remove(), 460);
  }

  function triggerShakeAction() {
    petStage.classList.remove("shaking");
    void petStage.offsetWidth;
    petStage.classList.add("shaking");
    setTimeout(() => petStage.classList.remove("shaking"), 540);
    if (navigator.vibrate) try { navigator.vibrate(25); } catch (_) {}
    wsSend({ type: "pet_shake" });
  }

  petStage.addEventListener("pointerdown", () => {
    unlockAudio();
    longPressFired = false;
    clearTimeout(pressTimer);
    pressTimer = setTimeout(() => {
      longPressFired = true;
      triggerShakeAction();
    }, 520);
  });

  function endPetPress(fireTap) {
    clearTimeout(pressTimer);
    if (fireTap && !longPressFired) {
      triggerTapFeedback();
      wsSend({ type: "pet_tap" });
    }
  }

  petStage.addEventListener("pointerup", () => endPetPress(true));
  petStage.addEventListener("pointercancel", () => endPetPress(false));
  petStage.addEventListener("pointerleave", () => clearTimeout(pressTimer));

  // ---- Event Bindings ----
  document.addEventListener("pointerdown", unlockAudio, { passive: true });
  document.addEventListener("touchstart", unlockAudio, { passive: true });

  $("btnStandbyTop").onclick = () => {
    standbyManual = !standbyManual;
    localStorage.setItem(LS_STANDBY, standbyManual ? "1" : "0");
    if (standbyManual) {
      // If iPhone has Portrait Orientation Lock ON, automatically engage +90° Forced Landscape!
      if (window.innerWidth < window.innerHeight && forcedRot === 0) {
        forcedRot = 90;
        standbyAutoRot = true;
        localStorage.setItem(LS_ROT, "90");
        showToast(t("StandBy · Ландшафт +90° (обход блокировки)", "StandBy · Landscape +90° (Lock bypass)"));
      }
    } else if (standbyAutoRot) {
      forcedRot = 0;
      standbyAutoRot = false;
      localStorage.setItem(LS_ROT, "0");
    }
    applyRotationLayout();
    renderStaticLabels();
  };

  $("btnRotateTop").onclick = () => {
    if (forcedRot === 0) {
      forcedRot = 90;
    } else if (forcedRot === 90) {
      forcedRot = -90;
    } else {
      forcedRot = 0;
      standbyAutoRot = false;
    }
    localStorage.setItem(LS_ROT, String(forcedRot));
    applyRotationLayout();
    renderStaticLabels();
    if (forcedRot === 90) {
      showToast(t("Поворот +90° (Ландшафт)", "Rotated +90° (Landscape)"));
    } else if (forcedRot === -90) {
      showToast(t("Поворот −90° (Перевёрнутый)", "Rotated −90° (Flipped)"));
    } else {
      showToast(t("Автоориентация (0°)", "Auto Orientation (0°)"));
    }
  };

  $("btnUnpair").onclick = () => {
    pinDraft = "";
    showPairingCard("");
  };

  $("btnHub").onclick = () => openHub();
  $("btnHubClose").onclick = () => closeHub();
  $("hubBackdrop").onclick = (e) => {
    if (e.target === $("hubBackdrop")) closeHub();
  };

  for (const btn of document.querySelectorAll(".hub-tab")) {
    btn.onclick = () => {
      activeHubTab = btn.getAttribute("data-tab") || "notifs";
      for (const b of document.querySelectorAll(".hub-tab")) {
        b.classList.toggle("active", b === btn);
      }
      wsSend({ type: "hub_request" });
      renderHubBody();
    };
  }

  $("btnDnd").onclick = () => wsSend({ type: "toggle_dnd" });
  $("btnAway").onclick = () => wsSend({ type: "toggle_away" });
  $("btnSysMon").onclick = () => wsSend({ type: "toggle_sys_monitor" });
  $("btnShake").onclick = () => triggerShakeAction();

  $("btnSound").onclick = () => {
    unlockAudio();
    pwaSoundEnabled = !pwaSoundEnabled;
    localStorage.setItem(LS_SOUND, pwaSoundEnabled ? "1" : "0");
    renderStaticLabels();
    if (pwaSoundEnabled) playChipSound("click", 70);
  };

  $("btnAwake").onclick = () => {
    if (keepAwakeEnabled) disableKeepAwake();
    else enableKeepAwake();
  };

  $("btnMediaPrev").onclick = () => wsSend({ type: "media", cmd: "prev" });
  $("btnMediaPlay").onclick = () => wsSend({ type: "media", cmd: "play_pause" });
  $("btnMediaNext").onclick = () => wsSend({ type: "media", cmd: "next" });

  $("btnMute").onclick = () => wsSend({ type: "toggle_mute" });
  const volTrack = $("volTrack");
  function volFromPointerEvent(e) {
    const rect = volTrack.getBoundingClientRect();
    let frac;
    if (effectiveRot === 90) {
      frac = rect.height > 0 ? (e.clientY - rect.top) / rect.height : 0.5;
    } else if (effectiveRot === -90) {
      frac = rect.height > 0 ? (rect.bottom - e.clientY) / rect.height : 0.5;
    } else if (effectiveRot === 180) {
      frac = rect.width > 0 ? (rect.right - e.clientX) / rect.width : 0.5;
    } else {
      frac = rect.width > 0 ? (e.clientX - rect.left) / rect.width : 0.5;
    }
    return Math.max(0, Math.min(100, Math.round(frac * 100)));
  }
  function pushVolLevel(lvl, immediate) {
    renderVolumeUI(lvl, false);
    clearTimeout(volSendTimer);
    if (immediate) {
      wsSend({ type: "set_volume", level: currentVol });
    } else {
      volSendTimer = setTimeout(() => wsSend({ type: "set_volume", level: currentVol }), 55);
    }
  }
  volTrack.addEventListener("pointerdown", (e) => {
    volDragging = true;
    try { volTrack.setPointerCapture(e.pointerId); } catch (_) {}
    pushVolLevel(volFromPointerEvent(e), false);
  });
  volTrack.addEventListener("pointermove", (e) => {
    if (!volDragging) return;
    pushVolLevel(volFromPointerEvent(e), false);
  });
  function endVolDrag(e) {
    if (!volDragging) return;
    volDragging = false;
    try { volTrack.releasePointerCapture(e.pointerId); } catch (_) {}
    pushVolLevel(volFromPointerEvent(e), true);
  }
  volTrack.addEventListener("pointerup", endVolDrag);
  volTrack.addEventListener("pointercancel", () => { volDragging = false; });
  $("btnVolDown").onclick = () => pushVolLevel(currentVol - 5, true);
  $("btnVolUp").onclick = () => pushVolLevel(currentVol + 5, true);

  // Keypad + hidden numeric input for paste/hardware keyboard
  $("pinSlots").onclick = () => $("pinInput").focus();
  $("pinInput").addEventListener("input", () => {
    pinDraft = $("pinInput").value.replace(/\D+/g, "").slice(0, 6);
    renderPinSlots();
    if (pinDraft.length === 6) submitPin();
  });

  $("keypad").onclick = (e) => {
    const btn = e.target.closest("[data-k]");
    if (!btn) return;
    const k = btn.getAttribute("data-k");
    if (k === "back") {
      pinDraft = pinDraft.slice(0, -1);
      renderPinSlots();
    } else if (k === "go") {
      submitPin();
    } else if (/^\d$/.test(k) && pinDraft.length < 6) {
      pinDraft += k;
      renderPinSlots();
      if (pinDraft.length === 6) submitPin();
    }
  };

  // iOS Safari Add-to-Home-Screen Banner
  const isIosBrowser = /iPhone|iPad|iPod/i.test(navigator.userAgent);
  const isStandalone = !!window.navigator.standalone ||
    (window.matchMedia && window.matchMedia("(display-mode: standalone)").matches);
  if (isIosBrowser && !isStandalone && !localStorage.getItem(LS_INSTALL_DISMISSED)) {
    $("installBanner").classList.remove("hidden");
    document.body.classList.add("has-install-banner");
  }
  $("installClose").onclick = () => {
    $("installBanner").classList.add("hidden");
    document.body.classList.remove("has-install-banner");
    localStorage.setItem(LS_INSTALL_DISMISSED, "1");
  };

  window.addEventListener("resize", applyRotationLayout);
  window.addEventListener("orientationchange", applyRotationLayout);
  if (window.visualViewport) {
    window.visualViewport.addEventListener("resize", applyRotationLayout);
  }
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) {
      if (keepAwakeEnabled && !wakeLockSentinel && navigator.wakeLock && navigator.wakeLock.request) {
        navigator.wakeLock.request("screen").then((s) => { wakeLockSentinel = s; }).catch(() => {});
      }
      if (shouldReconnect && savedToken && (!ws || ws.readyState === WebSocket.CLOSED)) {
        reconnectDelay = 1000;
        connectSocket();
      }
    }
  });
  window.addEventListener("online", () => {
    if (shouldReconnect && savedToken && (!ws || ws.readyState === WebSocket.CLOSED)) {
      reconnectDelay = 1000;
      connectSocket();
    }
  });

  // ---- Boot ----
  drawCachedSleepFrame();
  renderStaticLabels();
  updateClock();
  setInterval(updateClock, 1000);

  const params = new URLSearchParams(location.search);
  const urlPin = (params.get("pin") || "").replace(/\D+/g, "").slice(0, 6);
  if (urlPin) {
    try {
      history.replaceState(null, "", location.pathname);
    } catch (_) {}
    connectSocket(urlPin);
  } else if (savedToken) {
    shouldReconnect = true;
    connectSocket();
  } else {
    showPairingCard("");
    updateConnectionUI();
  }
})();
</script>
</body>
</html>
"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_json_with_required_pwa_fields() {
        let v: serde_json::Value =
            serde_json::from_str(MANIFEST_JSON).expect("manifest json parses");
        assert_eq!(v["display"], "standalone");
        assert_eq!(v["background_color"], "#090d14");
        assert_eq!(v["theme_color"], "#090d14");
        let icons = v["icons"].as_array().expect("icons array");
        assert!(icons.iter().any(|i| i["src"] == "/icon-180.png"));
        assert!(icons.iter().any(|i| i["src"] == "/icon-512.png"));
    }

    #[test]
    fn icons_encode_valid_pngs_with_exact_dimensions() {
        for (bytes, expected) in [(icon_180_png(), 180u32), (icon_512_png(), 512u32)] {
            assert!(bytes.len() > 64);
            assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            assert_eq!(w, expected);
            assert_eq!(h, expected);
        }
    }

    #[test]
    fn index_html_contains_ios_meta_and_protocol_markers() {
        assert!(INDEX_HTML.contains("apple-mobile-web-app-capable"));
        assert!(INDEX_HTML.contains("viewport-fit=cover"));
        assert!(INDEX_HTML.contains("pixelpal_pwa_token"));
        assert!(INDEX_HTML.contains("inflateZlibPure"));
        assert!(INDEX_HTML.contains("bubble_action"));
        assert!(INDEX_HTML.contains("id=\"rotRoot\""));
        assert!(INDEX_HTML.contains("applyRotationLayout"));
        assert!(INDEX_HTML.contains("pixelpal_pwa_rot"));
        assert!(INDEX_HTML.contains("btnRotateTop"));
        assert!(INDEX_HTML.contains("forcedRot === 90"));
        assert!(INDEX_HTML.contains("forcedRot === -90"));
        assert!(INDEX_HTML.contains("standby-landscape"));
        assert!(INDEX_HTML.contains("volFromPointerEvent"));
    }
}
