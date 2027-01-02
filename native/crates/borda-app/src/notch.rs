use gpui::{
    Bounds, Corners, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled as _, Window, canvas,
    fill, hsla, point, px, rgb, size,
};

pub const BG_OLED: u32 = 0x000000;
pub const BORDER_OLED: u32 = 0x1e1e23;

/// Exact CSS `cubic-bezier(x1, y1, x2, y2)` solver (Newton-Raphson + bisection fallback).
pub fn cubic_bezier_f64(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f64| ((ax * u + bx) * u + cx) * u;
    let sample_dx = |u: f64| (3.0 * ax * u + 2.0 * bx) * u + cx;
    let sample_y = |u: f64| ((ay * u + by) * u + cy) * u;

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = t;

    for _ in 0..8 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-6 {
            return sample_y(u).clamp(0.0, 1.0);
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let dx = sample_dx(u);
        if dx.abs() > 1e-6 {
            let next = u - err / dx;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }

    for _ in 0..10 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-6 {
            break;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        u = 0.5 * (lo + hi);
    }
    sample_y(u).clamp(0.0, 1.0)
}

/// Borda signature liquid easing: `cubic-bezier(0.04, 0.78, 0.15, 0.98)` for GPUI animations.
pub fn borda_bezier(t: f32) -> f32 {
    cubic_bezier_f64(0.04, 0.78, 0.15, 0.98, t as f64) as f32
}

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

/// Signature Borda Abyss halftone dot-matrix backdrop rendered on GPU (Prints 1 & 2).
/// Two gently orbiting radial plumes illuminate a crisp 5.5px halftone dot grid while smoothly
/// feathering down to 0% alpha over the 56px approaching the Dock seam (zero abrupt cutoff!).
pub fn abyss_backdrop(phase: f32, is_top: bool) -> impl IntoElement {
    canvas(
        |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _cx| {
            let x0: f32 = bounds.origin.x.into();
            let y0: f32 = bounds.origin.y.into();
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            if w < 16.0 || h < 16.0 {
                return;
            }

            let step = 5.5_f32;
            let dot_d = 2.1_f32;
            let radii = Corners::all(px(1.05));

            // Slow organic figure-8 plume orbits matching Borda Abyss underwater mist
            let p1x = w * (0.18 + 0.14 * (phase * 0.52).sin());
            let p1y = h * (0.20 + 0.11 * (phase * 0.41).cos());
            let r1x = (w * 0.46).max(64.0);
            let r1y = (h * 0.44).max(64.0);

            let p2x = w * (0.82 + 0.13 * (phase * 0.45 + 1.4).cos());
            let p2y = h * (0.64 + 0.12 * (phase * 0.37 + 0.8).sin());
            let r2x = (w * 0.42).max(58.0);
            let r2y = (h * 0.40).max(58.0);

            // Subtle breathing pulse
            let breath = 0.90 + 0.10 * (phase * 0.65).sin();

            let mut y = 3.0_f32;
            while y < h - 2.0 {
                // Exact AbyssBackdrop.tsx gradient mask:
                // 0%..52% from outer edge = full glow; 52%..80% = 1.0 -> 0.25; 80%..100% = 0.25 -> 0.0
                // Guarantees a completely seamless dissolve into the OLED Dock with ZERO hard seam!
                let frac_toward_dock = if is_top {
                    (1.0 - y / h).clamp(0.0, 1.0)
                } else {
                    (y / h).clamp(0.0, 1.0)
                };
                let dock_fade = if frac_toward_dock <= 0.52 {
                    1.0
                } else if frac_toward_dock <= 0.80 {
                    let t = (frac_toward_dock - 0.52) / 0.28;
                    let s = t * t * (3.0 - 2.0 * t);
                    1.0 - 0.75 * s
                } else {
                    let t = (frac_toward_dock - 0.80) / 0.20;
                    let s = t * t * (3.0 - 2.0 * t);
                    0.25 * (1.0 - s)
                };

                if dock_fade > 0.01 {
                    let dy1 = (y - p1y) / r1y;
                    let dy2 = (y - p2y) / r2y;
                    let dy1_sq = dy1 * dy1;
                    let dy2_sq = dy2 * dy2;
                    if dy1_sq < 1.0 || dy2_sq < 1.0 {
                        let mut x = 3.0_f32;
                        while x < w - 2.0 {
                            let dx1 = (x - p1x) / r1x;
                            let d1 = dx1 * dx1 + dy1_sq;
                            let a1 = if d1 < 1.0 {
                                let f = 1.0 - d1;
                                f * f * 0.26
                            } else {
                                0.0
                            };

                            let dx2 = (x - p2x) / r2x;
                            let d2 = dx2 * dx2 + dy2_sq;
                            let a2 = if d2 < 1.0 {
                                let f = 1.0 - d2;
                                f * f * 0.20
                            } else {
                                0.0
                            };

                            let alpha = ((a1 + a2) * breath * dock_fade).min(0.28);
                            if alpha > 0.015 {
                                let quad = fill(
                                    Bounds::new(
                                        point(px(x0 + x), px(y0 + y)),
                                        size(px(dot_d), px(dot_d)),
                                    ),
                                    hsla(0.0, 0.0, 0.92, alpha),
                                )
                                .corner_radii(radii);
                                window.paint_quad(quad);
                            }
                            x += step;
                        }
                    }
                }
                y += step;
            }
        },
    )
    .absolute()
    .inset_0()
}
