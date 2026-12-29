//! Colours, fonts and the fish.

use egui::{
    pos2, vec2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Shape,
    Stroke,
};
use glowkit::prelude::{with_alpha, Theme};
use std::sync::Arc;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The log panel is dark in both themes.
pub const INK: Color32 = rgb(0x0E1B1A);
/// Log text.
pub const INK_TEXT: Color32 = rgb(0xC9DAD5);
/// Dimmed log text.
pub const INK_DIM: Color32 = rgb(0x6F8A84);
/// Lines from the error stream.
pub const INK_ERROR: Color32 = rgb(0xFF9B73);

/// Harbour by day, or by night.
pub fn theme(dark: bool) -> Theme {
    let buoy = if dark { rgb(0xFF6F3C) } else { rgb(0xE8501A) };
    let sea = if dark { rgb(0x3FC9A4) } else { rgb(0x0B8A6A) };
    let base = if dark { Theme::dark() } else { Theme::light() };
    let c = |day: u32, night: u32| rgb(if dark { night } else { day });
    Theme {
        name: if dark { "Night harbour" } else { "Harbour" },
        background: c(0xE6EDEA, 0x0A1413),
        foreground: c(0x10211E, 0xE3EEEA),
        card: c(0xF6F9F8, 0x11201E),
        card_foreground: c(0x10211E, 0xE3EEEA),
        popover: c(0xFFFFFF, 0x172A27),
        muted: c(0xD9E3DF, 0x1A2E2B),
        muted_foreground: c(0x56706A, 0x8AA39D),
        border: c(0xC8D5D0, 0x223A36),
        input: c(0xC8D5D0, 0x2A4641),
        ring: buoy,
        primary: c(0x10211E, 0xE3EEEA),
        primary_foreground: c(0xF6F9F8, 0x0A1413),
        secondary: c(0xDCE6E2, 0x1A2E2B),
        secondary_foreground: c(0x10211E, 0xE3EEEA),
        accent: buoy,
        accent_foreground: Color32::WHITE,
        destructive: c(0xC23616, 0xFF7A59),
        success: sea,
        warning: c(0xA86A00, 0xF2B94B),
        chart: [sea, buoy, base.chart[1], base.chart[3], base.chart[4], base.chart[5]],
        radius: 8.0,
        ..base
    }
}

/// The heavier text weight.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
/// Body text.
pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}
/// Numbers and logs.
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Install the fonts. egui's own stay as a fallback for scripts these do not cover.
pub fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8], family: FontFamily, like: FontFamily| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut list = f.families.get(&like).cloned().unwrap_or_default();
        list.insert(0, name.into());
        f.families.insert(family, list);
    };
    add(
        "ui-bold",
        include_bytes!("../fonts/SchibstedGrotesk-SemiBold.ttf"),
        FontFamily::Name("bold".into()),
        FontFamily::Proportional,
    );
    add(
        "ui",
        include_bytes!("../fonts/SchibstedGrotesk-Regular.ttf"),
        FontFamily::Proportional,
        FontFamily::Proportional,
    );
    add(
        "mono",
        include_bytes!("../../gallery/fonts/JetBrainsMono-Regular.ttf"),
        FontFamily::Monospace,
        FontFamily::Monospace,
    );
    ctx.set_fonts(f);
}

/// The fish, facing left, fitted into `rect`. `swim` moves the tail (-1 to 1).
pub fn fish(p: &Painter, rect: Rect, color: Color32, eye: Color32, swim: f32) {
    let at = |x: f32, y: f32| rect.min + vec2(x * rect.width(), y * rect.height());
    // the body is a strip between its two edges, bending more towards the tail
    let n = 32u32;
    let mut m = egui::Mesh::default();
    let (mut top, mut bottom) = (Vec::new(), Vec::new());
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let half = (t * std::f32::consts::PI).sin().max(0.0).powf(0.72) * 0.30 + 0.03 * t;
        let (x, y) = (0.02 + 0.72 * t, 0.5 + swim * 0.05 * t * t);
        top.push(at(x, y - half));
        bottom.push(at(x, y + half));
        m.colored_vertex(top[i as usize], color);
        m.colored_vertex(bottom[i as usize], color);
        if i > 0 {
            let k = i * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(Shape::mesh(m));
    // a thin line smooths the edge of the strip
    p.add(Shape::line(top, Stroke::new(1.0, color)));
    p.add(Shape::line(bottom, Stroke::new(1.0, color)));
    // the tail is two leaves
    let bend = swim * 0.10;
    for s in [-1.0, 1.0] {
        let mut leaf =
            vec![at(0.68, 0.5 + swim * 0.05), at(0.98, 0.5 + s * 0.34 + bend), at(0.89, 0.5 + s * 0.04 + bend)];
        if s > 0.0 {
            leaf.reverse();
        }
        p.add(Shape::convex_polygon(leaf, color, Stroke::NONE));
    }
    p.circle_filled(at(0.20, 0.42), rect.width() * 0.04, eye);
}

/// A sun, or a moon while `night` is on, for the colour switch.
pub fn sky(p: &Painter, c: Pos2, night: bool, color: Color32, behind: Color32) {
    if night {
        p.circle_filled(c, 6.5, color);
        p.circle_filled(c + vec2(3.2, -2.4), 5.6, behind);
    } else {
        p.circle_filled(c, 3.8, color);
        for i in 0..8 {
            let d = egui::Vec2::angled(i as f32 * std::f32::consts::TAU / 8.0);
            p.line_segment([c + d * 6.2, c + d * 8.4], Stroke::new(1.5, color));
        }
    }
}

/// The dock and taskbar icon.
pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()
}

/// A filled line of readings with room for `slots`, the newest at the right edge. `least` is the
/// smallest full-scale value.
pub fn trend(p: &Painter, r: Rect, values: &[f64], slots: usize, least: f64, color: Color32) {
    if values.is_empty() {
        return;
    }
    let top = values.iter().copied().fold(least, f64::max) * 1.12;
    let step = r.width() / (slots.max(2) - 1) as f32;
    let from = r.right() - (values.len() - 1) as f32 * step;
    let y = |v: f64| r.bottom() - (v / top) as f32 * (r.height() - 2.0) - 1.0;
    let line: Vec<Pos2> = values.iter().enumerate().map(|(i, v)| pos2(from + i as f32 * step, y(*v))).collect();
    p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, with_alpha(color, 0.18)));
    let mut m = egui::Mesh::default();
    for (i, q) in line.iter().enumerate() {
        m.colored_vertex(*q, with_alpha(color, 0.30));
        m.colored_vertex(pos2(q.x, r.bottom()), with_alpha(color, 0.03));
        if i > 0 {
            let k = i as u32 * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(Shape::mesh(m));
    if let ([_], Some(end)) = (values, line.first()) {
        p.circle_filled(*end, 1.6, color);
    }
    p.add(Shape::line(line, Stroke::new(1.6, color)));
}

/// A rounded "play" triangle centred on `c`.
pub fn play(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let points = vec![pos2(c.x - r * 0.7, c.y - r), pos2(c.x + r, c.y), pos2(c.x - r * 0.7, c.y + r)];
    p.add(Shape::convex_polygon(points, color, Stroke::new(1.5, color)));
}

/// A "stop" square centred on `c`.
pub fn stop(p: &Painter, c: Pos2, r: f32, color: Color32) {
    p.rect_filled(Rect::from_center_size(c, vec2(r, r) * 1.7), CornerRadius::same(2), color);
}

/// "12 MB", "1.4 GB".
pub fn bytes(b: f64) -> String {
    match b {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b if b >= 1e6 => format!("{:.0} MB", b / 1e6),
        b => format!("{:.0} KB", b / 1e3),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_read_well() {
        let got = [512e3, 46.4e6, 1.44e9].map(super::bytes);
        assert_eq!(got, ["512 KB", "46 MB", "1.4 GB"]);
    }

    #[test]
    fn icon_decodes() {
        assert_eq!((super::icon().width, super::icon().height), (1024, 1024));
    }
}
