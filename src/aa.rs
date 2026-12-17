//! Device-pixel coverage for small UI elements. Use premultiplied 32-bit DIBs,
//! not a supersampled whole window. All objects stay on the window thread.
use super::*;
use std::collections::HashMap;
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Shape {
    Band([i32; 4], u32),
    Round(i32, u32, u32, i32),
    Icon(&'static str, u32),
}
#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct Key {
    w: i32,
    h: i32,
    shape: Shape,
}
struct Tile {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}
impl Drop for Tile {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
impl Tile {
    unsafe fn make(key: Key) -> Option<Self> {
        let Key { w, h, shape } = key;
        let count = w as usize * h as usize;
        let mut ptr = null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let bm = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bm.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() || ptr.is_null() {
            if !dc.is_null() {
                DeleteDC(dc);
            }
            DeleteObject(bm);
            return None;
        }
        let tile = Self {
            dc,
            bitmap: bm,
            old: SelectObject(dc, bm),
        };
        // The new top-down DIB owns exactly w*h four-byte pixels; do not access
        // this slice after handing it off to the GDI compositor.
        let pixels = std::slice::from_raw_parts_mut(ptr.cast::<u32>(), count);
        match shape {
            Shape::Band(edges, color) => band(pixels, w as usize, edges, color),
            Shape::Round(d, fill, stroke, border) => rounded(pixels, w, h, d, fill, stroke, border),
            Shape::Icon(code, color) => icon(pixels, w, h, code, color),
        }
        Some(tile)
    }
}
#[derive(Default)]
struct Store {
    items: HashMap<Key, Tile>,
    pixels: usize,
}
#[derive(Default)]
pub struct Cache(RefCell<Store>);
pub fn device(dc: HDC, r: RECT) -> RECT {
    let mut p = [
        POINT {
            x: r.left,
            y: r.top,
        },
        POINT {
            x: r.right,
            y: r.bottom,
        },
    ];
    unsafe {
        LPtoDP(dc, p.as_mut_ptr(), 2);
    }
    RECT {
        left: p[0].x,
        top: p[0].y,
        right: p[1].x,
        bottom: p[1].y,
    }
}
impl Cache {
    fn place(&self, dc: HDC, r: RECT, d: RECT, shape: Shape) -> bool {
        let (w, h) = (d.right - d.left, d.bottom - d.top);
        if w <= 0 || h <= 0 {
            return true;
        }
        let n = w as usize * h as usize;
        if n > 1024 * 1024 {
            return false;
        }
        let key = Key { w, h, shape };
        let mut store = self.0.borrow_mut();
        unsafe {
            if !store.items.contains_key(&key) {
                if store.items.len() >= 192 || store.pixels + n > 1024 * 1024 {
                    store.items.clear();
                    store.pixels = 0;
                }
                let Some(tile) = Tile::make(key) else {
                    return false;
                };
                store.items.insert(key, tile);
                store.pixels += n;
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as _,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as _,
            };
            GdiAlphaBlend(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                store.items[&key].dc,
                0,
                0,
                w,
                h,
                blend,
            ) != 0
        }
    }
    pub fn round(&self, dc: HDC, r: RECT, fill: u32, edge: u32, diameter: i32) -> bool {
        let (fill, edge) = (prefs::color(fill), prefs::color(edge));
        let d = device(dc, r);
        let scale = (d.bottom - d.top) as f32 / (r.bottom - r.top).max(1) as f32;
        self.place(
            dc,
            r,
            d,
            Shape::Round(
                (diameter as f32 * scale).round() as i32,
                fill,
                edge,
                if fill == edge {
                    0
                } else {
                    scale.round().max(1.) as i32
                },
            ),
        )
    }
    pub fn glyph(&self, dc: HDC, r: RECT, name: &'static str, color: u32) -> bool {
        let sz = (r.bottom - r.top).min(r.right - r.left).min(16);
        let x = (r.left + r.right - sz) / 2;
        let y = (r.top + r.bottom - sz) / 2;
        let out = RECT {
            left: x,
            right: x + sz,
            top: y,
            bottom: y + sz,
        };
        self.place(
            dc,
            out,
            device(dc, out),
            Shape::Icon(name, prefs::color(color)),
        )
    }
    pub fn ribbon(&self, dc: HDC, rect: RECT, start: [i32; 2], end: [i32; 2], color: u32) -> bool {
        let d = device(dc, rect);
        let sides = device(
            dc,
            RECT {
                top: start[0],
                bottom: start[1],
                ..Default::default()
            },
        );
        let bases = device(
            dc,
            RECT {
                top: end[0],
                bottom: end[1],
                ..Default::default()
            },
        );
        let edges = [sides.top, sides.bottom, bases.top, bases.bottom].map(|y| y - d.top);
        self.place(dc, rect, d, Shape::Band(edges, prefs::color(color)))
    }
}
fn premul(rgb: u32, t: f32) -> u32 {
    let alpha = (t.clamp(0., 1.) * 255. + 0.5) as u32;
    let component = |shift: u32| ((((rgb >> shift) & 255) * alpha + 127) / 255) << shift;
    (alpha << 24) | component(16) | component(8) | component(0)
}
// Integrate the vertical overlap exactly at each of 32 horizontal subpixel
// positions. Both boundaries use the same cubic easing. Even nearly vertical
// edges get continuous coverage instead of one rounded y value per column.
fn band(out: &mut [u32], w: usize, [a, b, c, d]: [i32; 4], color: u32) {
    const N: usize = 32;
    let h = out.len() / w;
    let mut coverage = vec![0f32; h];
    for x in 0..w {
        coverage.fill(0.);
        for sub in 0..N {
            let t = (x as f64 + (sub as f64 + 0.5) / N as f64) / w as f64;
            let t = t * t * (3. - 2. * t);
            let lo = (a as f64 + (b - a) as f64 * t).clamp(0., h as f64);
            let hi = (c as f64 + (d - c) as f64 * t).clamp(lo, h as f64);
            if hi <= lo {
                continue;
            }
            let start = lo.floor() as usize;
            let stop = hi.ceil() as usize;
            if stop == start + 1 {
                coverage[start] += (hi - lo) as f32
            } else {
                coverage[start] += (start as f64 + 1. - lo) as f32;
                coverage[stop - 1] += (hi - stop as f64 + 1.) as f32;
                for a in &mut coverage[start + 1..stop - 1] {
                    *a += 1.
                }
            }
        }
        for (y, v) in coverage.iter().enumerate() {
            out[y * w + x] = premul(color, *v / N as f32)
        }
    }
}
fn rounded(out: &mut [u32], w: i32, h: i32, d: i32, fill: u32, edge: u32, border: i32) {
    let radius = d.min(w).min(h) as f32 * 0.5;
    let inner = (radius - border as f32).max(0.);
    for y in 0..h {
        let py = y.min(h - 1 - y);
        for x in 0..w {
            let px = x.min(w - 1 - x);
            let pixel = if px as f32 >= radius || py as f32 >= radius {
                0xff000000
                    | if px < border || py < border {
                        edge
                    } else {
                        fill
                    }
            } else {
                let mut outer = 0.;
                let mut inside = 0.;
                for j in 0..8 {
                    let dy = (radius - py as f32 - (j as f32 + 0.5) / 8.).max(0.);
                    let part = |r: f32| {
                        if r <= dy {
                            0.
                        } else {
                            (px as f32 + 1. - radius + (r * r - dy * dy).sqrt()).clamp(0., 1.)
                        }
                    };
                    outer += part(radius);
                    inside += part(inner);
                }
                let a = (outer / 8.).min(1.);
                let f = if outer > 0. { inside / outer } else { 0. };
                let mix = |i: u32| {
                    (((((fill >> i) & 255) as f32) * f + (((edge >> i) & 255) as f32) * (1. - f))
                        .round() as u32)
                        << i
                };
                premul(mix(16) | mix(8) | mix(0), a)
            };
            out[(y * w + x) as usize] = pixel
        }
    }
}
// Monoline icons are defined on the same 16-unit grid. Rasterize just once
// per size/color, retaining round caps and joins at fractional display scales.
fn icon(out: &mut [u32], w: i32, h: i32, name: &str, color: u32) {
    let mut segments = Vec::new();
    let mut line = |points: &[(f32, f32)]| {
        for p in points.windows(2) {
            segments.push((p[0], p[1]))
        }
    };
    let mut radius = 0.57;
    match name {
        "\u{e774}" | "\u{e706}" => {
            let globe = name == "\u{e774}";
            let polar = |i: i32, radius: f32| {
                let a = i as f32 * std::f32::consts::TAU / 32.;
                (8. + radius * a.cos(), 8. + radius * a.sin())
            };
            let ring = (0..=32)
                .map(|i| polar(i, if globe { 6.4 } else { 3.3 }))
                .collect::<Vec<_>>();
            line(&ring);
            if globe {
                line(&[(1.7, 8.), (14.3, 8.)]);
                let meridian = ring
                    .iter()
                    .map(|&(x, y)| (8. + (x - 8.) * 0.45, y))
                    .collect::<Vec<_>>();
                line(&meridian);
            } else {
                for i in 0..8 {
                    line(&[polar(i * 4, 5.6), polar(i * 4, 7.1)]);
                }
            }
        }
        "\u{e708}" => {
            let arc = (0..=32)
                .map(|i| {
                    let a = (15. + i as f32 * 238. / 32.).to_radians();
                    (8. + 6.2 * a.cos(), 8. + 6.2 * a.sin())
                })
                .collect::<Vec<_>>();
            line(&arc);
            line(&[
                arc[32],
                (5.95, 3.6),
                (6.2, 5.35),
                (7., 7.05),
                (8.4, 8.4),
                (10.2, 9.3),
                (12., 9.7),
                arc[0],
            ]);
        }
        "minimize" => line(&[(3., 8.5), (13., 8.5)]),
        "maximize" => line(&[
            (3.5, 3.5),
            (12.5, 3.5),
            (12.5, 12.5),
            (3.5, 12.5),
            (3.5, 3.5),
        ]),
        "restore" => {
            line(&[
                (2.5, 5.5),
                (10.5, 5.5),
                (10.5, 13.5),
                (2.5, 13.5),
                (2.5, 5.5),
            ]);
            line(&[
                (5.5, 5.5),
                (5.5, 2.5),
                (13.5, 2.5),
                (13.5, 10.5),
                (10.5, 10.5),
            ]);
        }
        "close-window" => {
            line(&[(3., 3.), (13., 13.)]);
            line(&[(3., 13.), (13., 3.)]);
        }
        "home" => {
            line(&[(1.3, 7.2), (8., 1.7), (14.7, 7.2)]);
            line(&[
                (3., 5.9),
                (3., 14.),
                (6.3, 14.),
                (6.3, 9.3),
                (9.7, 9.3),
                (9.7, 14.),
                (13., 14.),
                (13., 5.9),
            ]);
        }
        "trash" => {
            line(&[(2., 4.), (14., 4.)]);
            line(&[(3.5, 4.), (4., 14.), (12., 14.), (12.5, 4.)]);
            line(&[(6., 4.), (6., 1.9), (10., 1.9), (10., 4.)]);
            for x in [6.6, 9.4] {
                line(&[(x, 6.4), (x, 11.7)]);
            }
        }
        "commit" => {
            let ring = (0..=28)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 28.;
                    (8. + 3.4 * a.cos(), 8. + 3.4 * a.sin())
                })
                .collect::<Vec<_>>();
            line(&ring);
            line(&[(1., 8.), (4.5, 8.)]);
            line(&[(11.5, 8.), (15., 8.)]);
        }
        "split" | "single" => {
            line(&[
                (2.5, 2.5),
                (13.5, 2.5),
                (13.5, 13.5),
                (2.5, 13.5),
                (2.5, 2.5),
            ]);
            if name == "split" {
                line(&[(8., 2.5), (8., 13.5)])
            }
        }
        "expand" | "collapse" => {
            let (y, tip) = if name == "expand" {
                (6., 10.)
            } else {
                (10., 6.)
            };
            line(&[(3.5, y), (8., tip), (12.5, y)]);
        }
        "pin" => {
            line(&[(6.5, 2.), (14., 9.5)]);
            line(&[
                (7.6, 3.1),
                (4.6, 7.),
                (2., 7.5),
                (8.5, 14.),
                (9., 11.4),
                (12.9, 8.4),
            ]);
            line(&[(5.25, 10.75), (1.8, 14.2)]);
        }
        "find" => {
            let ring = (0..=32)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 32.;
                    (6.5 + 4.6 * a.cos(), 6.5 + 4.6 * a.sin())
                })
                .collect::<Vec<_>>();
            line(&ring);
            line(&[(10., 10.), (14., 14.)]);
        }
        "left" | "right" | "\u{e76b}" | "\u{e76c}" => {
            let dir = if matches!(name, "left" | "\u{e76b}") {
                -1.
            } else {
                1.
            };
            let two = matches!(name, "left" | "right");
            for dx in if two { &[-2.6, 2.6][..] } else { &[0.][..] } {
                let x = 8. + dx;
                line(&[
                    (x - dir * 2.2, 3.5),
                    (x + dir * 2.2, 8.),
                    (x - dir * 2.2, 12.5),
                ])
            }
        }
        "\u{e711}" => {
            line(&[(4., 4.), (12., 12.)]);
            line(&[(4., 12.), (12., 4.)])
        }
        "\u{e74a}" | "\u{e74b}" => {
            let (y, a, b) = if name == "\u{e74a}" {
                (2.5, 7., 13.5)
            } else {
                (13.5, 9., 2.5)
            };
            line(&[(3.5, a), (8., y), (12.5, a)]);
            line(&[(8., y), (8., b)])
        }
        "\u{e710}" | "\u{e738}" => {
            line(&[(3., 8.), (13., 8.)]);
            if name == "\u{e710}" {
                line(&[(8., 3.), (8., 13.)])
            }
        }
        "\u{e700}" => {
            for y in [3.5, 8., 12.5] {
                line(&[(2., y), (14., y)])
            }
        }
        "\u{e712}" => {
            radius = 1.1;
            for x in [3., 8., 13.] {
                line(&[(x, 8.), (x, 8.)])
            }
        }
        "\u{e838}" => {
            line(&[
                (1.5, 13.),
                (1.5, 3.),
                (6., 3.),
                (7.8, 5.),
                (14., 5.),
                (14., 13.),
                (1.5, 13.),
            ]);
            line(&[(2., 6.5), (14., 6.5)])
        }
        "\u{e8c8}" => {
            line(&[(5.5, 10.), (1.5, 10.), (1.5, 1.5), (8.5, 1.5), (8.5, 5.5)]);
            line(&[(5.5, 5.5), (14., 5.5), (14., 14.5), (5.5, 14.5), (5.5, 5.5)])
        }
        "\u{e73f}" | "\u{e740}" => {
            let (a, b) = if name == "\u{e73f}" {
                (2., 5.3)
            } else {
                (5.3, 2.)
            };
            line(&[(4.5, a), (8., b), (11.5, a)]);
            line(&[(4.5, 16. - a), (8., 16. - b), (11.5, 16. - a)]);
            line(&[(2., 8.), (14., 8.)])
        }
        "\u{e74e}" => {
            line(&[
                (2., 2.),
                (10.5, 2.),
                (14., 5.5),
                (14., 14.),
                (2., 14.),
                (2., 2.),
            ]);
            line(&[(5., 2.), (5., 6.), (10., 6.), (10., 2.)]);
            line(&[(5., 14.), (5., 9.), (11., 9.), (11., 14.)])
        }
        "\u{e7a7}" => {
            line(&[(5.5, 2.), (2., 5.5), (5.5, 9.)]);
            line(&[
                (2., 5.5),
                (10., 5.5),
                (12., 6.),
                (13.5, 7.5),
                (14., 9.4),
                (13.5, 11.),
                (12., 12.5),
                (10., 13.),
                (7., 13.),
            ])
        }
        "\u{e72c}" => {
            let pts = (0..=24)
                .map(|i| {
                    let t = (i as f32 * 12. + 18.).to_radians();
                    (8. + 5.65 * t.cos(), 8. + 5.65 * t.sin())
                })
                .collect::<Vec<_>>();
            line(&pts);
            line(&[(11.5, 1.5), (11.5, 4.), (8.7, 4.)])
        }
        _ => {}
    }
    let size = w.min(h) as f32 / 16.;
    for y in 0..h {
        for x in 0..w {
            let sx = (x as f32 + 0.5 - w as f32 / 2.) / size + 8.;
            let sy = (y as f32 + 0.5 - h as f32 / 2.) / size + 8.;
            let mut best = f32::MAX;
            for &((a, b), (c, d)) in &segments {
                let (u, v) = (c - a, d - b);
                let t = (((sx - a) * u + (sy - b) * v) / (u * u + v * v).max(0.0001)).clamp(0., 1.);
                let (dx, dy) = (sx - a - t * u, sy - b - t * v);
                best = best.min(dx * dx + dy * dy);
            }
            out[(y * w + x) as usize] = premul(color, 0.5 + (radius - best.sqrt()) * size);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smooth_bands() {
        for w in [24, 30, 36, 48] {
            let mut data = vec![0; w * 180];
            band(&mut data, w, [0, 96, 24, 120], 0xc1d8f5);
            let partial = data
                .iter()
                .filter(|&&p| (1..255).contains(&(p >> 24)))
                .count();
            assert!(partial >= 150);
            let total = data.iter().map(|p| p >> 24).sum::<u32>() as f64 / 255.;
            assert!((total - 24. * w as f64).abs() < 1.);
            band(&mut data, w, [-500000, 100000, 1, 100001], 0xc1d8f5);
        }
    }
    #[test]
    fn premultiplied() {
        assert_eq!(premul(0x345678, 1.), 0xff345678);
        assert_eq!(premul(0x345678, 0.), 0);
        let mut data = vec![0; 256];
        icon(&mut data, 16, 16, "left", 0x617087);
        assert!(data.iter().any(|p| (1..250).contains(&(p >> 24))));
    }
}
