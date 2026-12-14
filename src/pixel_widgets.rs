// Shared geometry for the pet, Hub and speech bubbles.
impl LayeredSurface {
    /// Crisp 9x9 pixel-art close (×) icon matching index.html SVG 1-to-1.
    pub fn draw_pixel_close_icon(&self, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 9.0).max(1.0);
        let ox = bx + ((bw - u * 9.0) * 0.5).floor();
        let oy = by + ((bh - u * 9.0) * 0.5).floor();
        let rects = [
            (1.0, 1.0, 2.0, 2.0),
            (6.0, 1.0, 2.0, 2.0),
            (3.0, 3.0, 3.0, 3.0),
            (1.0, 6.0, 2.0, 2.0),
            (6.0, 6.0, 2.0, 2.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 10x10 pixel-art copy icon matching index.html SVG 1-to-1.
    pub fn draw_pixel_copy_icon(&self, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 10.0).max(1.0);
        let ox = bx + ((bw - u * 10.0) * 0.5).floor();
        let oy = by + ((bh - u * 10.0) * 0.5).floor();
        let rects = [
            (3.0, 1.0, 6.0, 1.0),
            (3.0, 1.0, 1.0, 2.0),
            (8.0, 1.0, 1.0, 6.0),
            (7.0, 6.0, 2.0, 1.0),
            (1.0, 3.0, 6.0, 1.0),
            (1.0, 3.0, 1.0, 6.0),
            (6.0, 3.0, 1.0, 6.0),
            (1.0, 8.0, 6.0, 1.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 10x10 pixel-art check icon matching companion.ts BUBBLE_ICON_CHECK.
    pub fn draw_pixel_check_icon(&self, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 10.0).max(1.0);
        let ox = bx + ((bw - u * 10.0) * 0.5).floor();
        let oy = by + ((bh - u * 10.0) * 0.5).floor();
        let rects = [
            (1.0, 5.0, 2.0, 2.0),
            (3.0, 7.0, 2.0, 2.0),
            (5.0, 5.0, 2.0, 2.0),
            (7.0, 3.0, 2.0, 2.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 10x10 pixel-art music note icon matching index.html .mp-note.
    pub fn draw_pixel_note_icon(&self, x: f32, y: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 10.0).max(1.0);
        let rects = [
            (4.0, 1.0, 5.0, 2.0),
            (4.0, 3.0, 1.0, 5.0),
            (8.0, 3.0, 1.0, 4.0),
            (2.0, 7.0, 3.0, 2.0),
            (6.0, 6.0, 3.0, 2.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(x + rx * u, y + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 12x12 pixel-art mini-player icons matching index.html & companion.ts 1-to-1.
    pub fn draw_pixel_media_icon(&self, kind: &str, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 12.0).max(1.0);
        let ox = bx + ((bw - u * 12.0) * 0.5).floor();
        let oy = by + ((bh - u * 12.0) * 0.5).floor();
        let rects: &[(f32, f32, f32, f32)] = match kind {
            "prev" => &[
                (1.0, 2.0, 2.0, 8.0),
                (4.0, 5.0, 1.0, 2.0),
                (5.0, 4.0, 1.0, 4.0),
                (6.0, 3.0, 2.0, 6.0),
                (8.0, 2.0, 2.0, 8.0),
            ],
            "next" => &[
                (2.0, 2.0, 2.0, 8.0),
                (4.0, 3.0, 2.0, 6.0),
                (6.0, 4.0, 1.0, 4.0),
                (7.0, 5.0, 1.0, 2.0),
                (9.0, 2.0, 2.0, 8.0),
            ],
            "pause" => &[
                (2.0, 2.0, 3.0, 8.0),
                (7.0, 2.0, 3.0, 8.0),
            ],
            _ => &[
                (3.0, 2.0, 2.0, 8.0),
                (5.0, 3.0, 2.0, 6.0),
                (7.0, 4.0, 2.0, 4.0),
                (9.0, 5.0, 1.0, 2.0),
            ],
        };
        for &(rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Draws an authentic Pixel Pal crisp pixel-art card matching companion.css 1-to-1:
    /// 4px hard shadow + 2px outer dark outline (#070b13) + fill (#101624) + 2px bright border (#38bdf8)
    /// + 2px top inner highlight + exact 10x10 CSS 45-deg diamond tail.
    pub fn draw_pixel_card(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        tail_x: Option<f32>,
        tail_top: bool,
        dpi: f32,
    ) {
        let d = dpi.max(1.0);
        let b2 = (2.0 * d).round();
        let sh = (4.0 * d).round();
        let outer = ColorF::rgb(7, 11, 19);

        // 4px hard pixel drop shadow
        self.fill_rect(x + sh, y + sh, w, h, shadow);
        // 2px outer black pixel outline (box-shadow: 0 0 0 2px #070b13)
        self.fill_rect(x - b2, y - b2, w + b2 * 2.0, h + b2 * 2.0, outer);
        // Main body fill
        self.fill_rect(x, y, w, h, bg);
        // Subtle 2px top inner highlight (inset 0 2px 0 rgba(255,255,255,0.08))
        self.fill_rect(x + b2, y + b2, (w - b2 * 2.0).max(0.0), b2, ColorF::rgba(255, 255, 255, 20));
        // Crisp 2px bright border
        self.stroke_rect(x, y, w, h, b2, border);

        // Exact CSS ::after 10x10px rotated 45° diamond tail (matches companion.css pixel-for-pixel!)
        if let Some(tx) = tail_x {
            let cx = tx.clamp(x + w * 0.14, x + w * 0.86).round();
            let sz = (10.0 * d).round();
            let half = sz * 0.5;
            // CSS: bottom: -7px with height: 10px => center of diamond sits right on card bottom edge (y + h - 2px + 2px = y + h)
            let cy = if tail_top { (y + b2 * 0.5).round() } else { (y + h - b2 * 0.5).round() };
            self.begin_diamond(cx, cy);
            // Fill rotated 10x10 square with card bg (cleanly bridges the 2px card border!)
            self.fill_rect(-half, -half, sz, sz, bg);
            // Draw only the two outer border edges of the rotated square (exact CSS border-right & border-bottom)
            if tail_top {
                // border-left + border-top
                self.fill_rect(-half, -half, b2, sz, border);
                self.fill_rect(-half, -half, sz, b2, border);
            } else {
                // border-right + border-bottom
                self.fill_rect(half - b2, -half, b2, sz, border);
                self.fill_rect(-half, half - b2, sz, b2, border);
            }
            self.end_diamond();
        }
    }
}
