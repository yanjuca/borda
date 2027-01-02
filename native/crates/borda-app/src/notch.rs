use gpui::{
    Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled as _, Window, canvas, point, px,
    rgb,
};

pub const BG_OLED: u32 = 0x000000;
pub const BORDER_OLED: u32 = 0x26262a;

/// Concave inverted-radius fillet ("notch ear") rendered directly on GPU via GPUI PathBuilder.
/// Quadrant specifies which corner of the box is SOLID OLED:
/// - `Br`: solid at bottom-right (sits on the LEFT of a panel above a bottom dock)
/// - `Bl`: solid at bottom-left  (sits on the RIGHT of a panel above a bottom dock)
/// - `Tr`: solid at top-right    (sits on the LEFT of a panel below a top dock)
/// - `Tl`: solid at top-left     (sits on the RIGHT of a panel below a top dock)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerQuadrant {
    Br,
    Bl,
    Tr,
    Tl,
}

/// Renders a pixel-exact concave inverted-radius corner (matching Borda's signature liquid weld).
/// Box width is `size_px + 1.0` so it overlaps the panel's 1px vertical border cleanly when painted
/// AFTER the panel via absolute positioning (zero interior border sticks, 0.00px seam at any DPI).
/// `progress` in `0.0..=1.0` grows the ear smoothly out of the dock edge during liquid open/retract.
pub fn inverted_corner(
    quadrant: CornerQuadrant,
    size_px: f32,
    progress: f32,
) -> impl IntoElement {
    let p = progress.clamp(0.0, 1.0);
    let fill_color: Hsla = rgb(BG_OLED).into();
    let stroke_color: Hsla = rgb(BORDER_OLED).into();
    let box_w = size_px + 1.0;
    let box_h = size_px;

    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _cx| {
            if p <= 0.01 {
                return;
            }
            let x0: f32 = bounds.origin.x.into();
            let y0: f32 = bounds.origin.y.into();
            let w = box_w;
            let h = box_h;
            // Exact centerlines of the 1px panel border (x = w - 0.5) and 1px dock border (y = h - 0.5)
            let rx = (w - 0.5).max(1.0);
            let ry = (h - 0.5).max(1.0);
            // Kappa for exact quarter-circle cubic bezier approximation
            let k = 0.55228475_f32;

            // Map canonical `Br` coordinates (solid at bottom-right, x in [0..w], y in [0..h])
            // into screen coordinates for any quadrant, keeping the dock border line anchored while
            // scaling the vertical rise by `p`.
            let map_pt = |cx: f32, cy: f32| -> Point<Pixels> {
                let scaled_y = if cy >= ry {
                    cy
                } else {
                    ry - (ry - cy) * p
                };
                let (lx, ly) = match quadrant {
                    CornerQuadrant::Br => (cx, scaled_y),
                    CornerQuadrant::Bl => (w - cx, scaled_y),
                    CornerQuadrant::Tr => (cx, h - scaled_y),
                    CornerQuadrant::Tl => (w - cx, h - scaled_y),
                };
                point(px(x0 + lx), px(y0 + ly))
            };

            // 1. Solid OLED fill overlapping the panel's 1px vertical border (x = w) and dock border (y = h)
            let mut fill = PathBuilder::fill();
            fill.move_to(map_pt(w, 0.0));
            fill.line_to(map_pt(w, h));
            fill.line_to(map_pt(0.0, h));
            fill.line_to(map_pt(0.0, ry));
            // Concave quarter-circle from (0, ry) [horizontal tangent] to (rx, 0) [vertical tangent]
            fill.cubic_bezier_to(
                map_pt(rx, 0.0),
                map_pt(rx * k, ry),
                map_pt(rx, ry * k),
            );
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, fill_color);
            }

            // 2. Crisp 1px hairline stroke joining panel border centerline to dock border centerline
            let mut stroke = PathBuilder::stroke(px(1.0));
            stroke.move_to(map_pt(rx, 0.0));
            stroke.cubic_bezier_to(
                map_pt(0.0, ry),
                map_pt(rx, ry * k),
                map_pt(rx * k, ry),
            );
            if let Ok(path) = stroke.build() {
                window.paint_path(path, stroke_color);
            }
        },
    )
    .w(px(box_w))
    .h(px(box_h))
    .flex_shrink_0()
}
