use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut icons = ico::IconDir::new(ico::ResourceType::Icon);
    for n in [16, 24, 32, 48, 64, 128, 256] {
        let mut pixels = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let mut sum = [0u32; 4];
                for v in 0..4 {
                    for u in 0..4 {
                        let x = (i as f32 + (u as f32 + 0.5) / 4.) / n as f32 - 0.5;
                        let y = (j as f32 + (v as f32 + 0.5) / 4.) / n as f32 - 0.5;
                        let mut color = [0, 0, 0, 0];
                        if (x.abs() - 0.27).max(0.).hypot((y.abs() - 0.27).max(0.)) < 0.223 {
                            color = [18, 25, 30, 255];
                            if y.abs() < 0.245 {
                                for k in -1..=1 {
                                    if (x + 0.44 * y - k as f32 * 0.19).abs() < 0.069 {
                                        color = [
                                            (119 + 22 * k) as u32,
                                            (222 + 13 * k) as u32,
                                            (184 + 17 * k) as u32,
                                            255,
                                        ];
                                    }
                                }
                            }
                        }
                        for c in 0..4 {
                            sum[c] += color[c];
                        }
                    }
                }
                pixels.extend(sum.map(|a| (a / 16) as u8));
            }
        }
        let image = ico::IconImage::from_rgba_data(n, n, pixels);
        icons.add_entry(ico::IconDirEntry::encode(&image).unwrap());
    }
    let file = out.join("relay.ico");
    icons.write(fs::File::create(&file).unwrap()).unwrap();
    tauri_build::build();
}
