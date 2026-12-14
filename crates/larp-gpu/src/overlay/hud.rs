//! F9 and F10. Drawn with an embedded Inter
//! coverage atlas so changing DPI or opening the panel needs no font service.
use super::{Band, Look, Panel, Picture, Tone, blend, palette};

type Rgb = [u8; 3];
const WIDTH: u32 = 400;
const PAD: u32 = 18;
const RIGHT: u32 = WIDTH - PAD;
const TILE: usize = 52;
const STRIDE: usize = TILE * TILE + 1;
const COUNT: usize = 95 + 64 + 7;
const FONT: &[u8; STRIDE * COUNT * 2] = include_bytes!("hud.alpha");

fn glyph(c: char, bold: bool) -> &'static [u8] {
    let index = match c {
        ' '..='~' => c as usize - 32,
        'А'..='я' => 95 + c as usize - 'А' as usize,
        _ => "Ёё×·—→°"
            .chars()
            .position(|v| v == c)
            .map_or(31, |i| 159 + i),
    };
    let start = (index + usize::from(bold) * COUNT) * STRIDE;
    &FONT[start..start + STRIDE]
}

pub(super) fn is_hud(panel: &Panel) -> bool {
    panel.rows.first().is_some_and(|r| r.band == Band::Head)
}

fn height(band: &Band) -> u32 {
    match band {
        Band::Head => 112,
        Band::Bars(_) => 50,
        Band::Title => 35,
        Band::Meter { thick, .. } => u32::from(*thick) + 5,
        _ => 25,
    }
}

pub(super) fn size(panel: &Panel) -> (u32, u32) {
    (
        WIDTH,
        12 + panel.rows.iter().map(|r| height(&r.band)).sum::<u32>(),
    )
}

struct Canvas {
    image: Picture,
    look: Look,
}

impl Canvas {
    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, colour: Rgb) {
        let px = |n| self.look.px(n);
        let stride = self.image.width as usize;
        let left = (px(x) as usize).min(stride);
        let right = (px(x + w).max(px(x) + u32::from(w > 0)) as usize).min(stride);
        for row in px(y)..px(y + h).max(px(y) + 1).min(self.image.height) {
            let at = row as usize * stride;
            self.image.pixels[at + left..at + right].fill(colour);
        }
    }

    fn text(&mut self, text: &str, x: u32, baseline: u32, em: u32, bold: bool, colour: Rgb) {
        let scale = self.look.scale * em as f32 / 40.0;
        let mut pen = self.look.px(x) as f32;
        let base = self.look.px(baseline) as f32;
        for c in text.chars() {
            let tile = glyph(c, bold);
            let advance = f32::from(tile[0]) / 4.0;
            if c != ' ' {
                let left = pen - 4.0 * scale;
                let top = base - 39.0 * scale;
                let right = (left + (advance + 8.0) * scale).ceil() as u32;
                let bottom = (top + TILE as f32 * scale).ceil() as u32;
                for py in top as u32..bottom.min(self.image.height) {
                    let v = (py as f32 + 0.5 - top) / scale - 0.5;
                    if !(0.0..51.0).contains(&v) {
                        continue;
                    }
                    let row = 1 + v as usize * TILE;
                    for px in left as u32..right.min(self.image.width) {
                        let u = (px as f32 + 0.5 - left) / scale - 0.5;
                        if !(0.0..51.0).contains(&u) {
                            continue;
                        }
                        let at = row + u as usize;
                        let sample = |i: usize| {
                            f32::from(tile[i]) * (1.0 - u.fract())
                                + f32::from(tile[i + 1]) * u.fract()
                        };
                        let coverage =
                            sample(at) * (1.0 - v.fract()) + sample(at + TILE) * v.fract();
                        if coverage > 0.0 {
                            let dst = &mut self.image.pixels[(py * self.image.width + px) as usize];
                            *dst = blend(*dst, colour, coverage / 255.0);
                        }
                    }
                }
            }
            pen += advance * scale;
        }
    }

    fn right(&mut self, text: &str, baseline: u32, em: u32, bold: bool, colour: Rgb) {
        let advance: u32 = text.chars().map(|c| u32::from(glyph(c, bold)[0])).sum();
        self.text(
            text,
            RIGHT.saturating_sub((advance * em + 80) / 160),
            baseline,
            em,
            bold,
            colour,
        );
    }

    fn chart(&mut self, y: u32, bars: &[(u8, Tone)], tint: Rgb) {
        let p = palette();
        let base = y + 41;
        for dy in [0, 18, 36] {
            self.rect(PAD, base - dy, RIGHT - PAD, 1, blend(p.bg, p.fg, 0.12));
        }
        let samples = &bars[bars.len().saturating_sub(120)..];
        let bottom = self.look.px(base);
        let mut previous = None;
        let mut left = self.look.px(RIGHT - samples.len() as u32 * 3);
        for (i, &(level, tone)) in samples.iter().enumerate() {
            let end = self.look.px(RIGHT - (samples.len() - 1 - i) as u32 * 3);
            let h = self.look.px(36) as f32 * f32::from(level) / 255.0;
            let last = previous.unwrap_or(h);
            let ink = if tone == Tone::Fixed { p.danger } else { tint };
            let mut prior = bottom.saturating_sub(last.round() as u32);
            for x in left..end {
                let v = last + (h - last) * (x - left + 1) as f32 / (end - left) as f32;
                let top = bottom.saturating_sub(v.round() as u32);
                let stroke = self.look.px(2).max(1);
                for py in top.min(prior).saturating_sub(stroke)..bottom {
                    let dst = &mut self.image.pixels[(py * self.image.width + x) as usize];
                    *dst = if py < top.max(prior) {
                        ink
                    } else {
                        blend(*dst, ink, 0.06 + 0.26 * (bottom - py) as f32 / v.max(1.0))
                    };
                }
                prior = top;
            }
            left = end;
            previous = Some(h);
        }
    }
}

// Keep the track, reset button and pointer hit testing on the same grid.
pub(super) fn settings(panel: &Panel, look: Look) -> Picture {
    use super::{CELL_W, row_height, size, top};
    let p = palette();
    let (w, h) = size(panel, &look);
    let (width, height) = (look.px(w), look.px(h));
    let image = Picture { width, height, pixels: vec![p.bg; (width * height) as usize] };
    let mut c = Canvas { image, look };
    let accent = if p.bg[1] > 160 { [154, 79, 5] } else { blend([255, 184, 69], p.accent, 0.32) };
    let mint = if p.bg[1] > 160 { [4, 106, 81] } else { [105, 234, 195] };
    let muted = blend(p.fg_muted, p.fg, 0.19);
    let line = blend(p.bg, p.fg, 0.14);
    let edge = |col: u16| look.margin + u32::from(col) * CELL_W;
    let mut y = top(panel, &look);
    let mut section = 0;
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        let mid = y + rh / 2;
        let selected = matches!(row.band, Band::Selected | Band::Slider { selected: true, .. });
        match row.band {
            Band::Settings => {
                c.rect(0, y, w, rh, p.bg_elevated);
                for (i, bar) in [10, 22, 16].into_iter().enumerate() {
                    c.rect(30 + 8 * i as u32, mid + 10 - bar, 5, bar, accent);
                }
                c.text("PIVO", 62, mid + 8, 24, true, p.fg);
                c.text("Настройки", 144, mid + 7, 19, false, muted);
                for (i, tab) in row.spans.iter().enumerate() {
                    let x = [342, 496, 721][i];
                    let active = tab.tone == Tone::Value;
                    let ink = if active { accent } else { muted };
                    c.text(&tab.text, x, mid + 6, 17, active, ink);
                    if active { c.rect(x, y + rh - 4, text_width(&tab.text, 17, true), 3, accent); }
                }
                c.text("F10", w - 63, mid + 6, 16, true, muted);
            }
            Band::Rule => {
                section += 1;
                c.rect(24, mid, w - 48, 1, line);
            }
            _ if section == 3 => {
                c.rect(0, y, w, h - y, p.bg_elevated);
                let mut x = 30;
                for hint in &row.spans {
                    let (key, action) = hint.text.split_once(' ').unwrap_or((&hint.text, ""));
                    let len = text_width(key, 15, true) + 18;
                    c.rect(x, y + 7, len, 27, p.surface_hover);
                    c.text(key, x + 9, y + 26, 15, true, accent);
                    c.text(action, x + len + 9, y + 26, 16, false, p.fg);
                    x += len + text_width(action, 16, false) + 38;
                }
            }
            _ => {
                if selected {
                    c.rect(16, y, w - 32, rh, blend(p.bg, accent, 0.16));
                    c.rect(16, y, 4, rh, accent);
                }
                if section == 2 { c.rect(16, y, w - 32, rh, p.bg_elevated); }
                if let Band::Slider { start, end, mark, .. } = row.band {
                    let len = edge(end) - edge(start);
                    let filled = len * u32::from(mark) / 65535;
                    c.rect(edge(start), mid - 2, len, 4, p.border_strong);
                    c.rect(edge(start), mid - 2, filled, 4, accent);
                    c.rect(edge(start) + filled - 4, mid - 8, 8, 16, p.fg);
                }
                for (index, span) in row.spans.iter().enumerate() {
                    let mut x = edge(span.column);
                    let status = section == 1 && span.column >= 60;
                    let bold = section == 1 && selected && !status;
                    let em = if status || section == 0 { 15 } else if section == 2 { 16 } else { 17 };
                    let colour = match span.tone {
                        Tone::Value if selected => accent,
                        Tone::Value => p.fg,
                        Tone::Now => mint,
                        Tone::Fixed | Tone::Later => accent,
                        Tone::Dim => muted,
                        _ if selected => p.fg,
                        _ => blend(p.fg, p.bg, 0.11),
                    };
                    if status && !matches!(row.band, Band::Slider { .. }) {
                        c.rect(x, mid - 3, 6, 6, colour);
                        x += 15;
                    }
                    let right = row.spans.get(index + 1).map_or(w - 20, |s| edge(s.column) - 12);
                    let limit = right.saturating_sub(x);
                    let text = &span.text;
                    if text_width(text, em, bold) <= limit {
                        c.text(text, x, mid + 6, em, bold, colour);
                    } else {
                        let mut clipped = String::new();
                        let mut len = text_width("...", em, bold) * 160;
                        for ch in text.chars() {
                            len += u32::from(glyph(ch, bold)[0]) * em;
                            if len > limit * 160 { break; }
                            clipped.push(ch);
                        }
                        clipped.push_str("...");
                        c.text(&clipped, x, mid + 6, em, bold, colour);
                    }
                }
            }
        }
        y += rh;
    }
    c.rect(0, 0, w, 3, accent);
    c.image
}

fn text_width(text: &str, em: u32, bold: bool) -> u32 {
    let advance: u32 = text.chars().map(|ch| u32::from(glyph(ch, bold)[0])).sum();
    (advance * em + 80) / 160
}

pub(super) fn draw(panel: &Panel, look: Look) -> Picture {
    let p = palette();
    let (w, h) = size(panel);
    let (width, height) = (look.px(w), look.px(h));
    let image = Picture {
        width,
        height,
        pixels: vec![p.bg; (width * height) as usize],
    };
    let mut c = Canvas { image, look };
    let light = p.bg[1] > 160;
    let gold = if light { [157, 82, 8] } else { [255, 184, 69] };
    let mint = if light { [4, 106, 81] } else { [105, 234, 195] };
    let accent = blend(gold, p.accent, 0.25);
    let dim = blend(p.fg_muted, p.fg, 0.23);
    let edge = blend(p.bg, p.fg, 0.15);
    let mut y = 0;
    for row in &panel.rows {
        let rh = self::height(&row.band);
        let text = |n: usize| row.spans.get(n).map_or("", |s| s.text.as_str());
        match &row.band {
            Band::Head => {
                c.rect(0, 0, w, 39, p.bg_elevated);
                c.rect(0, 0, w, 3, accent);
                for (i, h) in [8, 15, 11].into_iter().enumerate() {
                    c.rect(PAD + 7 * i as u32, 29 - h, 4, h, accent);
                }
                c.text("PIVO", 45, 29, 19, true, p.fg);
                c.text(text(2), 106, 28, 15, true, accent);
                c.right(text(3), 28, 15, false, dim);
                let fg = !text(1).is_empty();
                let stats = if fg {
                    [
                        ("С генерацией", text(1), mint),
                        ("Игра", text(0), p.fg),
                        ("Кадр", text(4), p.fg),
                    ]
                } else {
                    [
                        ("Игра", text(0), mint),
                        ("Кадр", text(4), p.fg),
                        ("", "", p.fg),
                    ]
                };
                for (i, (name, value, colour)) in stats.iter().enumerate() {
                    if name.is_empty() {
                        continue;
                    }
                    let x = if fg {
                        [PAD, 160, 277][i]
                    } else {
                        [PAD, 218, 0][i]
                    };
                    if i > 0 {
                        c.rect(x - 16, 52, 1, 47, edge);
                    }
                    let units = if *name == "Кадр" { "мс" } else { "FPS" };
                    c.text(name, x, 64, 16, false, dim);
                    let em = if value.len() > 3 && fg { 28 } else { 35 };
                    c.text(value, x, 99, em, true, *colour);
                    let advance: u32 = value.chars().map(|ch| u32::from(glyph(ch, true)[0])).sum();
                    c.text(units, x + advance * em / 160 + 6, 98, 14, true, dim);
                }
            }
            Band::Bars(bars) => c.chart(y, bars, mint),
            Band::Title => {
                c.rect(PAD, y + 6, RIGHT - PAD, 1, edge);
                c.text(text(0), PAD, y + 28, 15, true, accent);
                c.right(text(1), y + 28, 15, false, dim);
            }
            Band::Meter { parts, mark, thick } => {
                let thick = u32::from(*thick);
                let offset = |n: u32| PAD + n.min(65535) * (RIGHT - PAD) / 65535;
                c.rect(PAD, y, RIGHT - PAD, thick, p.surface_hover);
                let mut pos = 0;
                for &(len, colour) in parts {
                    let left = offset(pos);
                    pos += u32::from(len);
                    c.rect(left, y, offset(pos) - left, thick, colour);
                }
                if let Some(at) = mark {
                    c.rect(offset(u32::from(*at)), y - 1, 2, thick + 2, p.fg);
                }
            }
            _ => {
                let colour = match row.spans.first().map(|s| s.tone) {
                    Some(Tone::Rgb(rgb)) => blend(rgb, p.fg, if light { 0.5 } else { 0.17 }),
                    _ => dim,
                };
                let value = match row.spans.get(1).map(|s| s.tone) {
                    Some(Tone::Fixed) => p.danger,
                    Some(Tone::Dim) => dim,
                    Some(Tone::Rgb(_)) => mint,
                    _ => p.fg,
                };
                c.text(text(0), PAD, y + 18, 17, false, colour);
                c.right(text(1), y + 18, 17, true, value);
            }
        }
        y += rh;
    }
    c.image
}
