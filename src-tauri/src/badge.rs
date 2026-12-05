//! The unread count drawn as a picture: Windows shows it over the taskbar
//! button (a pink circle with the number, as Discord's red one) and over
//! the tray icon (a pink dot). Drawn here, at run time, for any count:
//! 1 to 9, then "9+". Linux uses only the tray dot.
#![cfg_attr(not(windows), allow(dead_code))]

/// Zrzur's pink (the sign-in button's colour)
const PINK: [u8; 3] = [0xE2, 0x19, 0x5B];

/// 5 × 7 digits and a plus, one row a byte (the low 5 bits, left = 0x10)
const GLYPHS: [[u8; 7]; 11] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // 0
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // 1
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F], // 2
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E], // 3
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // 4
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // 5
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // 6
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // 7
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // 8
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // 9
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // +
];

/// What the badge says for a count
pub fn label(count: i64) -> String {
    match count {
        n if n <= 0 => String::new(),
        n if n <= 9 => n.to_string(),
        _ => "9+".into(),
    }
}

/// How much of the pixel at (x, y) lies inside the circle (0..=1), sampled
/// 4 × 4 for smooth edges
fn coverage(x: u32, y: u32, cx: f32, cy: f32, r: f32) -> f32 {
    let mut inside = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let px = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
            let py = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
            if px * px + py * py <= r * r {
                inside += 1;
            }
        }
    }
    inside as f32 / 16.0
}

/// Lays `src` (straight alpha) over the pixel at `i`
fn blend(rgba: &mut [u8], i: usize, src: [u8; 3], alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let da = rgba[i + 3] as f32 / 255.0;
    let out_a = alpha + da * (1.0 - alpha);
    for c in 0..3 {
        let s = src[c] as f32 / 255.0;
        let d = rgba[i + c] as f32 / 255.0;
        let v = (s * alpha + d * da * (1.0 - alpha)) / out_a.max(f32::EPSILON);
        rgba[i + c] = (v * 255.0).round() as u8;
    }
    rgba[i + 3] = (out_a * 255.0).round() as u8;
}

/// A disc with a thin edge of `edge` around it
fn disc(rgba: &mut [u8], size: u32, cx: f32, cy: f32, r: f32, edge: Option<[u8; 3]>) {
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            if let Some(edge) = edge {
                blend(rgba, i, edge, coverage(x, y, cx, cy, r + 1.0));
            }
            blend(rgba, i, PINK, coverage(x, y, cx, cy, r));
        }
    }
}

/// The taskbar's picture: a pink circle with the count in white, `size`
/// pixels square (RGBA)
pub fn count_picture(count: i64, size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 / 2.0;
    disc(&mut rgba, size, c, c, c - 1.0, Some([0xFF, 0xFF, 0xFF]));
    let text = label(count);
    let glyphs: Vec<usize> = text
        .chars()
        .map(|ch| ch.to_digit(10).map(|d| d as usize).unwrap_or(10))
        .collect();
    // as large as fits: one digit 7 rows tall in about 60 % of the circle
    let scale = ((size as f32 * 0.6) / 7.0).floor().max(1.0) as u32;
    let scale = if glyphs.len() > 1 {
        (((size as f32 * 0.78) / 11.0).floor().max(1.0) as u32).min(scale)
    } else {
        scale
    };
    let width = glyphs.len() as u32 * 5 * scale + (glyphs.len() as u32).saturating_sub(1) * scale;
    let left = size.saturating_sub(width).div_ceil(2);
    let top = size.saturating_sub(7 * scale).div_ceil(2);
    for (n, g) in glyphs.iter().enumerate() {
        let x0 = left + n as u32 * 6 * scale;
        for (row, bits) in GLYPHS[*g].iter().enumerate() {
            for col in 0..5u32 {
                if bits & (0x10 >> col) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = x0 + col * scale + dx;
                        let y = top + row as u32 * scale + dy;
                        if x < size && y < size {
                            let i = ((y * size + x) * 4) as usize;
                            rgba[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                        }
                    }
                }
            }
        }
    }
    rgba
}

/// The tray's picture: the app's icon with a pink dot in the lower right
/// corner (RGBA of `size` × `size`)
pub fn with_dot(icon: &[u8], size: u32) -> Vec<u8> {
    let mut rgba = icon.to_vec();
    let r = size as f32 * 0.22;
    let c = size as f32 - r - size as f32 * 0.04;
    // a ring of transparency first, so the dot stands apart from the icon
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            let cut = coverage(x, y, c, c, r + size as f32 * 0.06);
            rgba[i + 3] = (rgba[i + 3] as f32 * (1.0 - cut)).round() as u8;
        }
    }
    disc(&mut rgba, size, c, c, r, None);
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rgba: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn labels() {
        assert_eq!(label(0), "");
        assert_eq!(label(-3), "");
        assert_eq!(label(1), "1");
        assert_eq!(label(9), "9");
        assert_eq!(label(10), "9+");
        assert_eq!(label(12_345), "9+");
    }

    #[test]
    fn a_pink_circle_with_white_text_and_clear_corners() {
        for (count, size) in [(1, 32), (7, 24), (42, 32), (3, 16)] {
            let p = count_picture(count, size);
            assert_eq!(p.len(), (size * size * 4) as usize);
            assert_eq!(at(&p, size, 0, 0)[3], 0, "corner is clear");
            // some white text and plenty of pink
            let white = p.chunks(4).filter(|px| px == &[255, 255, 255, 255]).count();
            let pink = p
                .chunks(4)
                .filter(|px| px[..3] == PINK && px[3] == 255)
                .count();
            assert!(white > 4, "{count}@{size}: text drawn");
            assert!(pink > white, "{count}@{size}: circle drawn");
        }
    }

    #[test]
    fn the_dot_sits_in_the_lower_right() {
        let size = 32;
        let icon = vec![0x40u8; (size * size * 4) as usize];
        let p = with_dot(&icon, size);
        let lr = at(&p, size, 25, 25);
        assert_eq!(&lr[..3], &PINK);
        assert_eq!(at(&p, size, 4, 4), [0x40; 4], "the rest is the icon");
    }
}
