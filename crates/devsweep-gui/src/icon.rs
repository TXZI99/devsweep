use egui::IconData;

/// Generates a crisp 64x64 anti-aliased RGBA icon for the native window & taskbar.
/// Zero external image decoder dependencies required at runtime.
pub fn app_window_icon() -> IconData {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            // 2x2 supersampling for crisp edges
            let mut acc = [0.0_f32; 4];
            for sy in 0..2 {
                for sx in 0..2 {
                    let fx = (x as f32 + 0.25 + 0.5 * sx as f32) / SIZE as f32;
                    let fy = (y as f32 + 0.25 + 0.5 * sy as f32) / SIZE as f32;
                    let c = sample_icon(fx, fy);
                    for i in 0..4 {
                        acc[i] += c[i];
                    }
                }
            }
            let idx = (y * SIZE + x) * 4;
            for i in 0..4 {
                rgba[idx + i] = ((acc[i] * 0.25).clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
    }

    IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

/// Evaluates the minimalist devsweep icon at normalized coordinates (0..1, 0..1):
/// Deep slate rounded square + cobalt sweeping arc + warm amber reclaimed disk wedge.
fn sample_icon(x: f32, y: f32) -> [f32; 4] {
    let cx = x - 0.5;
    let cy = y - 0.5;

    // Rounded square SDF (radius 0.20, half-size 0.46)
    let half = 0.46;
    let rad = 0.18;
    let qx = cx.abs() - (half - rad);
    let qy = cy.abs() - (half - rad);
    let outside = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - rad;
    if outside > 0.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }

    // Subtle 1px-like slate border
    if outside > -0.032 {
        return [0.19, 0.23, 0.31, 1.0];
    }

    // Base deep slate canvas (#12161F)
    let mut color = [0.071, 0.086, 0.122, 1.0];

    let r = cx.hypot(cy);
    let angle = cy.atan2(cx); // -PI..PI

    // Outer disk ring representing scanned storage
    if (0.20..=0.34).contains(&r) {
        if (-2.4..=0.55).contains(&angle) {
            // Cobalt sweep arc (#4C8DF6)
            color = [0.298, 0.553, 0.965, 1.0];
        } else if (0.78..=1.95).contains(&angle) {
            // Reclaimed amber wedge (#E6A832)
            color = [0.902, 0.659, 0.196, 1.0];
        } else {
            // Subtle dark track
            color = [0.145, 0.176, 0.235, 1.0];
        }
    }

    // Crisp diagonal sweep slash cutting across lower-left to upper-right
    let slash_dist = ((cx + cy) * std::f32::consts::FRAC_1_SQRT_2).abs();
    let along = (cx - cy) * std::f32::consts::FRAC_1_SQRT_2;
    if slash_dist < 0.042 && (-0.28..=0.28).contains(&along) {
        color = [0.91, 0.93, 0.97, 1.0];
    }

    // Center hub dot
    if r < 0.085 {
        color = [0.071, 0.086, 0.122, 1.0];
    }

    color
}
