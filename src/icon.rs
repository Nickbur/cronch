//! Tray icon derived from the bundled brand asset (`assets/tray.png`).
//! Active = full colour; paused = desaturated so the state reads at a glance.
//! A failing rule adds a danger-coloured dot in the bottom-right corner.

/// Brand tray glyph (transparent background), embedded at compile time.
static TRAY_PNG: &[u8] = include_bytes!("../assets/tray.png");

/// The failure dot's radius and the clear ring around it, as fractions of the
/// icon's width. The ring keeps the dot readable over the glyph.
const DOT_RADIUS: f32 = 0.19;
const RING_RADIUS: f32 = 0.27;

pub fn make_icon(active: bool, failing: bool) -> tray_icon::Icon {
    let (rgba, w, h) = render(active, failing);
    tray_icon::Icon::from_rgba(rgba, w, h).expect("valid tray icon")
}

/// The icon's pixels as RGBA, with its width and height.
fn render(active: bool, failing: bool) -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(TRAY_PNG).expect("valid tray png");
    let (w, h) = (img.width(), img.height());
    let mut rgba = img.into_rgba8().into_raw();

    if !active {
        // Blend mostly toward luma (keep a hint of colour) while preserving
        // the alpha channel, so paused looks muted rather than a flat block.
        for px in rgba.as_chunks_mut::<4>().0 {
            let luma =
                (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32) as u16;
            px[0] = (px[0] as u16 / 5 + luma * 4 / 5) as u8;
            px[1] = (px[1] as u16 / 5 + luma * 4 / 5) as u8;
            px[2] = (px[2] as u16 / 5 + luma * 4 / 5) as u8;
        }
    }

    if failing {
        draw_dot(&mut rgba, w, h);
    }
    (rgba, w, h)
}

/// Cut a clear ring into the bottom-right corner and fill a dot inside it.
fn draw_dot(rgba: &mut [u8], w: u32, h: u32) {
    let size = w as f32;
    let dot = DOT_RADIUS * size;
    let ring = RING_RADIUS * size;
    let (cx, cy) = (size - ring, h as f32 - ring);
    let [_, r, g, b] = crate::ui::theme::TRAY_DANGER.to_be_bytes();
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i as u32 % w) as f32 + 0.5;
        let y = (i as u32 / w) as f32 + 0.5;
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if d <= dot {
            *px = [r, g, b, 255];
        } else if d <= ring {
            px[3] = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn a_failing_rule_puts_a_danger_dot_in_the_corner() {
        let (rgba, w, h) = render(true, true);
        let [_, r, g, b] = crate::ui::theme::TRAY_DANGER.to_be_bytes();
        let centre = (w as f32 - RING_RADIUS * w as f32) as u32;
        assert_eq!(pixel(&rgba, w, centre, h - (w - centre)), [r, g, b, 255]);

        let (plain, _, _) = render(true, false);
        assert_eq!(
            pixel(&plain, w, 1, 1),
            pixel(&rgba, w, 1, 1),
            "the rest of the glyph is untouched"
        );
    }

    #[test]
    fn the_ring_around_the_dot_is_clear() {
        let (rgba, w, h) = render(false, true);
        let centre = w as f32 - RING_RADIUS * w as f32;
        let gap = (centre - (DOT_RADIUS + RING_RADIUS) / 2.0 * w as f32) as u32;
        assert_eq!(
            pixel(&rgba, w, gap, (h as f32 - RING_RADIUS * w as f32) as u32)[3],
            0
        );
    }
}
