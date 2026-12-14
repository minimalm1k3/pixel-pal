#[derive(Clone)]
pub struct ScreenCapture {
    pub vx: i32,
    pub vy: i32,
    pub width: i32,
    pub height: i32,
    /// Top-down 32-bit BGRA pixels (alpha set to 255).
    pub bgra: Vec<u8>,
    /// Monitor rectangles in capture-local pixel coordinates.
    pub monitors: Vec<MonitorRect>,
    pub cursor_x: i32,
    pub cursor_y: i32,
}

pub fn encode_bgra_to_png(bgra: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for px in bgra.chunks_exact(4) {
        rgba.push(px[2]);
        rgba.push(px[1]);
        rgba.push(px[0]);
        rgba.push(255);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

