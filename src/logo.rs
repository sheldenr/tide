use eframe::egui;

const LOGO_COLOR: [u8; 3] = [0xFF, 0xFF, 0xFF]; // #FFFFFF

fn cubic_bezier(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    (
        uuu * p0.0 + 3.0 * uu * t * p1.0 + 3.0 * u * tt * p2.0 + ttt * p3.0,
        uuu * p0.1 + 3.0 * uu * t * p1.1 + 3.0 * u * tt * p2.1 + ttt * p3.1,
    )
}

fn flatten_logo_polygon() -> Vec<(f32, f32)> {
    let segments: [((f32, f32), (f32, f32), (f32, f32), (f32, f32)); 7] = [
        ((88.0, 603.0), (170.0, 355.0), (345.0, 232.0), (545.0, 232.0)),
        ((545.0, 232.0), (775.0, 232.0), (858.0, 415.0), (817.0, 582.0)),
        ((817.0, 582.0), (775.0, 455.0), (700.0, 374.0), (612.0, 374.0)),
        ((612.0, 374.0), (568.0, 374.0), (548.0, 392.0), (548.0, 428.0)),
        ((548.0, 428.0), (548.0, 535.0), (690.0, 715.0), (914.0, 740.0)),
        ((914.0, 740.0), (865.0, 768.0), (812.0, 775.0), (762.0, 775.0)),
        ((762.0, 775.0), (630.0, 775.0), (350.0, 558.0), (88.0, 603.0)),
    ];

    let steps = 20;
    let mut pts = Vec::with_capacity(segments.len() * steps);
    for &(p0, p1, p2, p3) in &segments {
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            pts.push(cubic_bezier(p0, p1, p2, p3, t));
        }
    }
    pts
}

fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn rasterize_logo_rgba(size: usize) -> Vec<u8> {
    let poly = flatten_logo_polygon();
    let mut rgba = vec![0u8; size * size * 4];
    let scale = 1000.0 / size as f32;
    let sub = 4;

    for py in 0..size {
        for px in 0..size {
            let mut hits = 0u32;
            for sy in 0..sub {
                for sx in 0..sub {
                    let x = (px as f32 + (sx as f32 + 0.5) / sub as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / sub as f32) * scale;
                    if point_in_polygon(x, y, &poly) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let alpha = ((hits as f32 / (sub * sub) as f32) * 255.0).round() as u8;
                let idx = (py * size + px) * 4;
                rgba[idx] = LOGO_COLOR[0];
                rgba[idx + 1] = LOGO_COLOR[1];
                rgba[idx + 2] = LOGO_COLOR[2];
                rgba[idx + 3] = alpha;
            }
        }
    }
    rgba
}

pub fn window_icon() -> egui::IconData {
    let size = 64;
    egui::IconData {
        rgba: rasterize_logo_rgba(size),
        width: size as u32,
        height: size as u32,
    }
}

pub fn load_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let size = 64;
    let rgba = rasterize_logo_rgba(size);
    let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &rgba);
    ctx.load_texture("tide_logo", image, egui::TextureOptions::LINEAR)
}
