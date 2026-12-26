//! Đuôi gắn ở cạnh phải. Phần chừa bên ngoài cố định suốt nhịp vẫy.

use super::{Pen, Pose, Values, ribbon, smooth};
use eframe::egui::{Painter, Rect, vec2};

pub(super) fn width(kind: &str) -> f32 {
    match kind {
        "cat" => 34.,
        "dog" => 36.,
        "rabbit" => 21.,
        "bear" => 15.,
        _ => 0.,
    }
}

pub(super) fn paint(
    p: &Painter,
    v: &Values,
    panel: Rect,
    k: f32,
    pose: Pose,
    hits: &mut Vec<Rect>,
) {
    let kind = v.str("shape");
    let ink = v.color("accent");
    let shade = |amount| ink.lerp_to_gamma(v.color("window.background"), amount);
    let pen = Pen { p, origin: panel.right_center(), k, flip: 1. };
    let area = Rect::from_min_size(panel.right_top(), vec2(width(kind) * k, panel.height()));
    if matches!(kind, "rabbit" | "bear") {
        let rabbit = kind == "rabbit";
        let (x, r, bounce) = if rabbit { (7.5, 10., 4.) } else { (5., 7., 2.5) };
        let offset = if rabbit { vec2(0., -5. * pose.flex) } else { vec2(-6. * pose.flex, 0.) };
        let puff = pen.moved(x + pose.tip + offset.x, bounce * pose.wag + offset.y);
        let stretch = if rabbit { 0.19 * pose.flex } else { 0. };
        // Mép lông thỏ hơi gợn, đuôi gấu tròn và ngắn hơn.
        let edge = |side: f32| {
            (0..=32)
                .map(|i| {
                    let a = side * std::f32::consts::PI * (1. - i as f32 / 32.);
                    let fluff = if rabbit {
                        0.65 * (7. * a + pose.tip).sin() + 0.35 * (12. * a).cos()
                    } else {
                        0.
                    };
                    puff.at(
                        (r + fluff) * a.cos() * (1. - stretch),
                        (r + fluff) * a.sin() * (1. + stretch),
                    )
                })
                .collect::<Vec<_>>()
        };
        ribbon(p, &edge(-1.), &edge(1.), |i, lower| {
            let light = (i as f32 * std::f32::consts::PI / 32.).sin();
            shade(0.2 + light * if lower { 0.22 } else { -0.2 })
        });
        let size = vec2(1. - stretch, 1. + stretch) * (2. * (r + 2.) * k);
        hits.push(Rect::from_center_size(puff.origin, size).intersect(area));
        return;
    }

    // Xoay từng đốt quanh gốc, phần ngọn theo sau. Mèo quặp chóp, chó vẫy rộng.
    let cat = kind == "cat";
    let spine = if cat {
        let f = pose.flex;
        smooth(&[
            (-1., 0.),
            (9., 1.),
            (18., -1.),
            (24., -8.),
            (24., -16. + 2. * f),
            (19. + 3. * f, -21. + f),
            (13. + 5. * f, -20. - 4. * f),
            (10. + 2. * f, -14. - 11. * f),
        ])
    } else {
        smooth(&[(-1., 0.), (8., 0.), (16., -2.), (23., -8.), (27., -15.), (28., -20.)])
    };
    let last = spine.len() - 1;
    let path: Vec<_> = spine
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            let t = i as f32 / last as f32;
            let swing = if cat { 0.28 } else { 0.49 };
            let angle = swing * (pose.wag * (1. - t) + pose.tip * t) * (t * 4.).min(1.);
            let (s, c) = angle.sin_cos();
            pen.at(c * x - s * y, 7. + s * x + c * y)
        })
        .collect();
    let mut top = Vec::with_capacity(path.len());
    let mut bottom = Vec::with_capacity(path.len());
    for (i, &at) in path.iter().enumerate() {
        let t = i as f32 / last as f32;
        let tangent = (path[(i + 1).min(last)] - path[i.saturating_sub(1)]).normalized();
        let radius = if cat { 4.7 - 1.8 * t } else { 6. - 4.1 * t * t };
        // Bo chóp ngay trên lưới để giữ màu chuyển liên tục.
        let end = ((t - 0.92) / 0.08).max(0.);
        let normal = vec2(tangent.y, -tangent.x) * (radius * (1. - end * end).max(0.).sqrt() * k);
        top.push(at + normal);
        bottom.push(at - normal);
        // Chừa lỗ trong vòng đuôi mèo cho thao tác bấm xuyên cửa sổ.
        if i % 3 == 0 {
            hits.push(
                Rect::from_center_size(at, vec2(2., 2.) * (radius + 1.5) * k).intersect(area),
            );
        }
    }
    ribbon(p, &top, &bottom, |i, underside| {
        let t = i as f32 / last as f32;
        let band = if cat && ((0.46..0.54).contains(&t) || (0.68..0.76).contains(&t)) {
            0.24
        } else if t > 0.81 {
            0.
        } else {
            0.12
        };
        shade(band + if underside { 0.23 } else { 0. })
    });
}
