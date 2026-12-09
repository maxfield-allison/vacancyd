//! The unlit tray icon, derived from the lit one.
//!
//! `docs/assets/brand/mark-idle.svg` is `mark-lit.svg` with one change: the V
//! is slate instead of amber. The tray icon the console embeds is the lit
//! mark, so its unlit twin is the same pixels with the V recoloured. That
//! needs no second asset to keep in step with the first, and no image decoder.

/// The V of `mark-lit.svg` (`--vac-amber-400`).
const LIT: [u8; 3] = [0xFF, 0xB4, 0x54];
/// The V of `mark-idle.svg` (`--vac-slate-600`), also the frame and rail.
const UNLIT: [u8; 3] = [0x55, 0x63, 0x7A];
/// Red minus blue of the plate (`--vac-night-950`, #0B0F17).
const PLATE_RED_OVER_BLUE: i32 = 0x0B - 0x17;
/// How much more red than blue the lit V is than the plate.
const SPAN: i32 = (LIT[0] as i32 - LIT[2] as i32) - PLATE_RED_OVER_BLUE;

/// `lit` as RGBA8 pixels with the V recoloured to its unlit slate. Alpha is
/// kept as it is.
///
/// A pixel on the V's edge is a blend of lit V and plate. Red minus blue runs
/// linearly from the plate's to the V's, so it gives the share of V in the
/// pixel, and that share moves from the lit colour to the unlit one. The
/// plate and the slate frame, whose red minus blue is no higher than the
/// plate's, come out unchanged.
pub fn unlit_rgba(lit: &[u8]) -> Vec<u8> {
    let mut unlit = lit.to_vec();
    let (pixels, _) = unlit.as_chunks_mut::<4>();
    for pixel in pixels {
        if pixel[3] == 0 {
            continue;
        }
        let share =
            (i32::from(pixel[0]) - i32::from(pixel[2]) - PLATE_RED_OVER_BLUE).clamp(0, SPAN);
        for channel in 0..3 {
            let moved = share * (i32::from(UNLIT[channel]) - i32::from(LIT[channel]));
            // Round half away from zero, so a full share lands exactly.
            let rounded = (moved + SPAN / 2 * moved.signum()) / SPAN;
            pixel[channel] = (i32::from(pixel[channel]) + rounded) as u8;
        }
    }
    unlit
}

#[cfg(test)]
mod tests {
    use super::unlit_rgba;

    const PLATE: [u8; 4] = [0x0B, 0x0F, 0x17, 0xFF];
    const AMBER: [u8; 4] = [0xFF, 0xB4, 0x54, 0xFF];
    const SLATE: [u8; 4] = [0x55, 0x63, 0x7A, 0xFF];

    fn one(pixel: [u8; 4]) -> [u8; 4] {
        unlit_rgba(&pixel).try_into().unwrap()
    }

    #[test]
    fn the_lit_v_becomes_the_unlit_slate() {
        assert_eq!(one(AMBER), SLATE);
    }

    #[test]
    fn the_plate_and_the_slate_frame_stay_as_they_are() {
        assert_eq!(one(PLATE), PLATE);
        assert_eq!(one(SLATE), SLATE);
    }

    #[test]
    fn an_edge_pixel_keeps_its_share_of_plate() {
        // Half amber over plate, as an anti-aliased edge of the V is drawn.
        let half_lit = [0x85, 0x61, 0x35, 0xFF];
        let half_unlit = one(half_lit);
        // Half slate over plate, within a unit of rounding.
        for (got, want) in half_unlit.iter().zip([0x30, 0x39, 0x49, 0xFF]) {
            assert!(got.abs_diff(want) <= 1, "{half_unlit:?}");
        }
    }

    #[test]
    fn transparency_and_alpha_are_untouched() {
        assert_eq!(one([0, 0, 0, 0]), [0, 0, 0, 0]);
        let faint_v = one([AMBER[0], AMBER[1], AMBER[2], 0x40]);
        assert_eq!(faint_v, [SLATE[0], SLATE[1], SLATE[2], 0x40]);
    }

    #[test]
    fn pixels_come_back_in_the_same_number() {
        let image = [PLATE, AMBER, SLATE, [0; 4]].concat();
        assert_eq!(unlit_rgba(&image).len(), image.len());
    }
}
