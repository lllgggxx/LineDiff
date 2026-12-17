// The same split-pane mark is rasterized independently at each shell size.
// ICO stores unpremultiplied BGRA rows bottom-up, followed by an AND mask.
use std::{env, fs, path::PathBuf, process::Command};
const SIZES: &[u32] = &[16, 20, 24, 32, 40, 48, 64, 80, 96, 128, 256];

fn pixel(x: f32, y: f32, small: bool) -> Option<[f32; 3]> {
    let plus = x >= 32.;
    let cx = if plus { 48. } else { 16. };
    let cy = if small {
        if plus { 36. } else { 28. }
    } else if plus {
        35.
    } else {
        29.
    };
    let u = (x - cx).abs();
    let v = (y - cy).abs();
    let (half, high) = if small { (14., 24.) } else { (14.75, 25.) };
    let radius = if (x > cx) == plus { 9. } else { 5. };
    let dx = (u - half + radius).max(0.);
    let dy = (v - high + radius).max(0.);
    if dx * dx + dy * dy > radius * radius {
        return None;
    }
    let r = if small { 2.55 } else { 2.25 };
    let bar = |a: f32, b: f32| (a - 6.3).max(0.).powi(2) + b * b <= r * r;
    if bar(u, v) || (plus && bar(v, u)) {
        return Some([255.; 3]);
    }
    let (top, bottom) = if plus {
        ([33., 207., 181.], [0., 143., 131.])
    } else {
        ([83., 158., 255.], [53., 81., 224.])
    };
    let t = (0.5 + 0.72 * (y - cy) / (2. * high) + 0.28 * (x - cx) / (2. * half)).clamp(0., 1.);
    Some(std::array::from_fn(|i| top[i] + t * (bottom[i] - top[i])))
}
fn icon() -> Vec<u8> {
    let mut bytes = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut images = Vec::new();
    for &n in SIZES {
        let mask = n.div_ceil(32) * 4 * n;
        let len = 40 + n * n * 4 + mask;
        let offset = 6 + 16 * SIZES.len() as u32 + images.len() as u32;
        bytes.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        bytes.extend(len.to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        for v in [40, n, n * 2, 0x200001, 0, n * n * 4, 0, 0, 0, 0] {
            images.extend(v.to_le_bytes());
        }
        let mut and = vec![0u8; mask as usize];
        let samples = if n <= 48 { 8 } else { 4 };
        for y in (0..n).rev() {
            for x in 0..n {
                let at = |p: u32, i: u32| {
                    64. * (p as f32 + (i as f32 + 0.5) / samples as f32) / n as f32
                };
                let mut sum = [0.; 3];
                let mut a = 0u32;
                for j in 0..samples {
                    for i in 0..samples {
                        if let Some(c) = pixel(at(x, i), at(y, j), n <= 20) {
                            a += 1;
                            for k in 0..3 {
                                sum[k] += c[k];
                            }
                        }
                    }
                }
                if a == 0 {
                    and[((n - 1 - y) * n.div_ceil(32) * 4 + x / 8) as usize] |= 128 >> (x % 8);
                }
                for c in sum.iter().rev() {
                    images.push((c / a.max(1) as f32).round() as u8);
                }
                images.push(((a * 255 + samples * samples / 2) / (samples * samples)) as u8);
            }
        }
        images.extend(and);
    }
    bytes.extend(images);
    bytes
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let bytes = icon();
    fs::write(dir.join("app.ico"), bytes).unwrap();
    fs::write(dir.join("app.rc"), "1 ICON \"app.ico\"\r\n").unwrap();
    let mut rc = PathBuf::from("rc.exe");
    if let Some(base) = env::var_os("ProgramFiles(x86)")
        && let Ok(list) = fs::read_dir(PathBuf::from(base).join("Windows Kits/10/bin"))
        && let Some(path) = list
            .flatten()
            .map(|d| d.path().join("x64/rc.exe"))
            .filter(|p| p.is_file())
            .max()
    {
        rc = path
    }
    if Command::new(rc)
        .current_dir(&dir)
        .args(["/nologo", "app.rc"])
        .status()
        .is_ok_and(|r| r.success())
    {
        println!("cargo:rustc-link-arg={}", dir.join("app.res").display())
    }
}
