//! A captured screen made into the stream's picture, with no GPU help:
//! where the screen goes in the picture (scaled to fit, black bars around
//! a different shape), BGRA to NV12 (what H.264 encoders take), and a
//! point of the picture back to the screen (touch as mouse). Used by the
//! Windows capture (Desktop Duplication gives BGRA); pure, tested on every
//! platform.

/// Where the screen lands in the picture, in picture pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The screen (`src_w` × `src_h`) scaled to fit a `dst_w` × `dst_h`
/// picture, centred, its shape kept; even sizes and offsets (NV12 shares
/// one colour sample between 2 × 2 pixels).
#[must_use]
pub fn fit(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Fit {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Fit {
            x: 0,
            y: 0,
            width: dst_w,
            height: dst_h,
        };
    }
    let (sw, sh, dw, dh) = (
        u64::from(src_w),
        u64::from(src_h),
        u64::from(dst_w),
        u64::from(dst_h),
    );
    let (width, height) = if sw * dh > sh * dw {
        // Wider than the picture: full width, bars above and below.
        (dw, (sh * dw / sw).min(dh))
    } else {
        ((sw * dh / sh).min(dw), dh)
    };
    let even = |v: u64| u32::try_from(v & !1).unwrap_or(0);
    let (width, height) = (even(width), even(height));
    Fit {
        x: even((dw - u64::from(width)) / 2),
        y: even((dh - u64::from(height)) / 2),
        width,
        height,
    }
}

/// A captured screen: BGRA pixels, rows `stride` bytes apart.
#[derive(Debug, Clone, Copy)]
pub struct Screen<'a> {
    pub data: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub stride: usize,
}

/// Fills `out` with the NV12 picture (`dst_w` × `dst_h`: the Y plane, then
/// interleaved U and V at half size) of `screen`, scaled into `fit`
/// (nearest pixel), black around it. BT.601 limited range, as decoders
/// expect by default. Data shorter than its size reads as black.
pub fn bgra_to_nv12(screen: Screen<'_>, dst_w: u32, dst_h: u32, fit: Fit, out: &mut Vec<u8>) {
    let Screen {
        data: src,
        width: src_w,
        height: src_h,
        stride,
    } = screen;
    let (w, h) = (dst_w as usize, dst_h as usize);
    out.clear();
    out.resize(w * h + w * h / 2, 0);
    let (luma, chroma) = out.split_at_mut(w * h);
    // Black: Y 16, U and V 128.
    luma.fill(16);
    chroma.fill(128);
    if fit.width == 0 || fit.height == 0 || src_w == 0 || src_h == 0 {
        return;
    }
    // The source column and row of each picture column and row of the fit.
    let columns: Vec<usize> = (0..fit.width)
        .map(|x| (u64::from(x) * u64::from(src_w) / u64::from(fit.width)) as usize)
        .collect();
    let pixel = |sx: usize, sy: usize| -> (i32, i32, i32) {
        let at = sy * stride + sx * 4;
        match src.get(at..at + 3) {
            Some(&[b, g, r]) => (i32::from(r), i32::from(g), i32::from(b)),
            _ => (0, 0, 0),
        }
    };
    for row in 0..fit.height as usize {
        let sy = (row as u64 * u64::from(src_h) / u64::from(fit.height)) as usize;
        let y = fit.y as usize + row;
        let line = &mut luma[y * w + fit.x as usize..][..fit.width as usize];
        for (dst, &sx) in line.iter_mut().zip(&columns) {
            let (r, g, b) = pixel(sx, sy);
            *dst = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(0, 255) as u8;
        }
        // One colour sample for each 2 × 2 block: from its top-left pixel.
        if row % 2 == 0 {
            let cy = y / 2;
            for (pair, sx) in columns.iter().step_by(2).enumerate() {
                let (r, g, b) = pixel(*sx, sy);
                let at = cy * w + fit.x as usize + pair * 2;
                if let Some(uv) = chroma.get_mut(at..at + 2) {
                    uv[0] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
                    uv[1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
                }
            }
        }
    }
}

/// Radius of the pointer drawn in the picture (Desktop Duplication leaves
/// the pointer out of its pictures): a white dot ringed with black.
pub const POINTER_RADIUS: i64 = 7;

/// One row of the pointer: `dy` below its centre, its first pixel `dx`
/// from it, then each pixel white (`true`) or black.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerRow {
    pub dy: i64,
    pub dx: i64,
    pub white: Vec<bool>,
}

/// The pointer of `radius` as rows (a disc, its 2-pixel rim black), the
/// same on the CPU picture and on the GPU's.
#[must_use]
pub fn pointer_rows(radius: i64) -> Vec<PointerRow> {
    let inner = radius - 2;
    (-radius..=radius)
        .map(|dy| {
            let half = (0..=radius)
                .rev()
                .find(|dx| dx * dx + dy * dy <= radius * radius)
                .unwrap_or(0);
            PointerRow {
                dy,
                dx: -half,
                white: (-half..=half)
                    .map(|dx| dx * dx + dy * dy <= inner * inner)
                    .collect(),
            }
        })
        .collect()
}

/// Draws the pointer at (`x`, `y`) pixels of the NV12 `picture`
/// (`width` × `height`), clipped to it.
pub fn draw_pointer(picture: &mut [u8], width: u32, height: u32, x: i64, y: i64) {
    let (w, h) = (i64::from(width), i64::from(height));
    if picture.len() < (w * h * 3 / 2) as usize {
        return;
    }
    let (luma, chroma) = picture.split_at_mut((w * h) as usize);
    for row in pointer_rows(POINTER_RADIUS) {
        let py = y + row.dy;
        if py < 0 || py >= h {
            continue;
        }
        for (i, &white) in row.white.iter().enumerate() {
            let px = x + row.dx + i as i64;
            if px < 0 || px >= w {
                continue;
            }
            luma[(py * w + px) as usize] = if white { 235 } else { 16 };
            // No colour under the pointer.
            let at = ((py / 2) * w + (px & !1)) as usize;
            if let Some(uv) = chroma.get_mut(at..at + 2) {
                uv.fill(128);
            }
        }
    }
}

/// A point of the picture (0 to 1 on each axis) back on the screen (0 to
/// 1), through `fit` in a `dst_w` × `dst_h` picture; a point on the black
/// bars goes to the screen's nearest edge.
#[must_use]
pub fn to_screen(x: f64, y: f64, fit: Fit, dst_w: u32, dst_h: u32) -> (f64, f64) {
    let along = |p: f64, size: u32, start: u32, length: u32| {
        if length == 0 {
            return 0.0;
        }
        ((p * f64::from(size) - f64::from(start)) / f64::from(length)).clamp(0.0, 1.0)
    };
    (
        along(x, dst_w, fit.x, fit.width),
        along(y, dst_h, fit.y, fit.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(data: &[u8], width: u32, height: u32, stride: usize) -> Screen<'_> {
        Screen {
            data,
            width,
            height,
            stride,
        }
    }

    #[test]
    fn a_16_9_screen_fits_the_sm_t580_picture_with_bars_above_and_below() {
        let f = fit(1920, 1080, 1728, 1080);
        assert_eq!((f.x, f.width), (0, 1728));
        assert_eq!(f.height, 972);
        assert_eq!(f.y, 54);
        // Same shape: no bars.
        assert_eq!(
            fit(1728, 1080, 1728, 1080),
            Fit {
                x: 0,
                y: 0,
                width: 1728,
                height: 1080
            }
        );
        // Narrower: bars on the sides.
        let tall = fit(1200, 1200, 1728, 1080);
        assert_eq!((tall.width, tall.height, tall.y), (1080, 1080, 0));
        assert_eq!(tall.x, 324);
    }

    #[test]
    fn colours_become_bt601_and_the_bars_stay_black() {
        // A 2 × 2 screen, all white, into a 4 × 2 picture: white where it
        // fits, black bars beside it.
        let src = [255u8; 2 * 2 * 4];
        let f = fit(2, 2, 4, 2);
        assert_eq!((f.width, f.height), (2, 2));
        let mut out = Vec::new();
        bgra_to_nv12(screen(&src, 2, 2, 8), 4, 2, f, &mut out);
        assert_eq!(out.len(), 4 * 2 + 4);
        for (x, &y) in out[..4].iter().enumerate() {
            let inside = x >= f.x as usize && x < (f.x + f.width) as usize;
            assert_eq!(y, if inside { 235 } else { 16 }, "column {x}");
        }
        // White and black have no colour: U = V = 128.
        assert!(out[8..].iter().all(|&c| c == 128), "{:?}", &out[8..]);
    }

    #[test]
    fn red_gets_its_bt601_values() {
        // B, G, R, A.
        let src = [0u8, 0, 255, 255].repeat(4);
        let mut out = Vec::new();
        bgra_to_nv12(screen(&src, 2, 2, 8), 2, 2, fit(2, 2, 2, 2), &mut out);
        assert_eq!(out[0], 82);
        assert_eq!((out[4], out[5]), (90, 240));
    }

    #[test]
    fn a_short_source_reads_as_black_without_panicking() {
        let mut out = Vec::new();
        bgra_to_nv12(screen(&[255; 7], 4, 4, 16), 4, 4, fit(4, 4, 4, 4), &mut out);
        assert_eq!(out.len(), 24);
    }

    #[test]
    fn the_pointer_is_drawn_and_clipped() {
        let mut picture = vec![100u8; 32 * 32 * 3 / 2];
        draw_pointer(&mut picture, 32, 32, 16, 16);
        assert_eq!(picture[16 * 32 + 16], 235, "white centre");
        assert_eq!(picture[16 * 32 + 16 + 7], 16, "black ring");
        assert_eq!(picture[0], 100, "untouched far away");
        // Half outside: no panic, the visible part drawn.
        draw_pointer(&mut picture, 32, 32, 0, 31);
        assert_eq!(picture[31 * 32], 235);
        draw_pointer(&mut picture, 32, 32, -100, 500);
    }

    #[test]
    fn the_pointer_rows_make_a_ringed_disc() {
        let rows = pointer_rows(POINTER_RADIUS);
        assert_eq!(rows.len(), 15);
        // The middle row: 15 pixels, 2 black on each side.
        let middle = &rows[7];
        assert_eq!((middle.dy, middle.dx, middle.white.len()), (0, -7, 15));
        assert!(!middle.white[0] && !middle.white[1] && middle.white[2]);
        assert!(middle.white[7] && middle.white[12] && !middle.white[13]);
        // Top and bottom: black only, and symmetric.
        assert!(rows[0].white.iter().all(|&w| !w));
        for (top, bottom) in rows.iter().zip(rows.iter().rev()) {
            assert_eq!((top.dx, &top.white), (bottom.dx, &bottom.white));
            assert_eq!(top.white.len() as i64, -2 * top.dx + 1);
        }
    }

    #[test]
    fn picture_points_map_back_to_the_screen() {
        let f = fit(1920, 1080, 1728, 1080);
        // The picture's centre is the screen's centre.
        let (x, y) = to_screen(0.5, 0.5, f, 1728, 1080);
        assert!((x - 0.5).abs() < 1e-3 && (y - 0.5).abs() < 1e-3);
        // On the top bar: the screen's top edge.
        assert_eq!(to_screen(0.5, 0.01, f, 1728, 1080).1, 0.0);
        assert_eq!(to_screen(1.0, 1.0, f, 1728, 1080), (1.0, 1.0));
    }
}
