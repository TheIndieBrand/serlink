//! The picture behind `/:handle`: a brain drawn as a small galaxy, with no
//! titles, paths or text, so it shows its shape and nothing it contains.

use crate::index::Graph;
use std::collections::HashMap;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point,
    RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 630;
const MAX_STARS: usize = 320;

// Same palette as web/atlas.js.
const HUES: [[u8; 3]; 8] = [
    [0xe0, 0xc3, 0x6a],
    [0x8f, 0xb8, 0xff],
    [0xf0, 0x8a, 0x64],
    [0xb9, 0xa3, 0xff],
    [0x7f, 0xd6, 0xc2],
    [0xff, 0x9d, 0xb0],
    [0xd8, 0xe1, 0xea],
    [0xc7, 0xd9, 0x6b],
];
const ROOT: [u8; 3] = [0xf4, 0xe4, 0xb0];

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
}

struct Star {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    group: usize,
    degree: usize,
}

pub fn render(graph: &Graph) -> Option<Vec<u8>> {
    let mut nodes: Vec<_> = graph.nodes.iter().collect();
    nodes.sort_by(|a, b| b.degree.cmp(&a.degree).then_with(|| a.id.cmp(&b.id)));
    nodes.truncate(MAX_STARS);

    // One constellation per top folder; the root notes sit at the core.
    let top = |folder: &str| folder.split('/').next().unwrap_or("").to_lowercase();
    let mut folders: Vec<String> = nodes
        .iter()
        .map(|n| top(&n.folder))
        .filter(|f| !f.is_empty())
        .collect();
    folders.sort();
    folders.dedup();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for node in &nodes {
        *counts.entry(top(&node.folder)).or_default() += 1;
    }
    let mut ordered = folders.clone();
    ordered.sort_by(|a, b| counts[b].cmp(&counts[a]).then_with(|| a.cmp(b)));
    let scale = 70.0 + (nodes.len() as f32).sqrt() * 16.0;
    let mut anchors: HashMap<String, (f32, f32, [u8; 3])> = HashMap::new();
    anchors.insert(String::new(), (0.0, 0.0, ROOT));
    for (i, folder) in ordered.iter().enumerate() {
        let arm = (i % 2) as f32;
        let step = 1.0 + (i / 2) as f32;
        let angle = arm * std::f32::consts::PI + step * 1.15;
        let radius = scale * (0.95 + step * 0.7);
        let hue = HUES[folders.iter().position(|f| f == folder).unwrap_or(0) % HUES.len()];
        anchors.insert(
            folder.clone(),
            (angle.cos() * radius, angle.sin() * radius, hue),
        );
    }
    let groups: Vec<(f32, f32, [u8; 3])> = {
        let mut keys: Vec<&String> = anchors.keys().collect();
        keys.sort();
        keys.iter().map(|k| anchors[*k]).collect()
    };
    let group_of: HashMap<String, usize> = {
        let mut keys: Vec<&String> = anchors.keys().collect();
        keys.sort();
        keys.iter()
            .enumerate()
            .map(|(i, k)| ((*k).clone(), i))
            .collect()
    };

    let mut rng = Rng(nodes.len() as u32 * 7919 + 17);
    let mut stars: Vec<Star> = nodes
        .iter()
        .map(|n| {
            let group = group_of[&top(&n.folder)];
            let (ax, ay, _) = groups[group];
            let a = rng.next() * std::f32::consts::TAU;
            let d = 20.0 + rng.next() * 60.0;
            Star {
                x: ax + a.cos() * d,
                y: ay + a.sin() * d,
                vx: 0.0,
                vy: 0.0,
                group,
                degree: n.degree,
            }
        })
        .collect();
    let position: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let edges: Vec<(usize, usize)> = graph
        .links
        .iter()
        .filter_map(|l| {
            Some((
                *position.get(l.source.as_str())?,
                *position.get(l.target.as_str())?,
            ))
        })
        .collect();

    // A short force layout: repulsion, springs and a pull towards each arm.
    for step in 0..160 {
        let alpha = 1.0 - step as f32 / 160.0;
        for i in 0..stars.len() {
            for j in (i + 1)..stars.len() {
                let dx = stars[j].x - stars[i].x;
                let dy = stars[j].y - stars[i].y;
                let d2 = (dx * dx + dy * dy).max(25.0);
                let force = 900.0 / d2 * alpha;
                let d = d2.sqrt();
                stars[i].vx -= dx / d * force;
                stars[i].vy -= dy / d * force;
                stars[j].vx += dx / d * force;
                stars[j].vy += dy / d * force;
            }
        }
        for &(a, b) in &edges {
            let dx = stars[b].x - stars[a].x;
            let dy = stars[b].y - stars[a].y;
            let d = (dx * dx + dy * dy).sqrt().max(1.0);
            let pull = (d - 60.0) * 0.012 * alpha;
            stars[a].vx += dx / d * pull;
            stars[a].vy += dy / d * pull;
            stars[b].vx -= dx / d * pull;
            stars[b].vy -= dy / d * pull;
        }
        for star in &mut stars {
            let (ax, ay, _) = groups[star.group];
            star.vx += (ax - star.x) * 0.02 * alpha;
            star.vy += (ay - star.y) * 0.02 * alpha;
            star.vx *= 0.6;
            star.vy *= 0.6;
            star.x += star.vx;
            star.y += star.vy;
        }
    }

    let mut pixmap = Pixmap::new(WIDTH, HEIGHT)?;
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    fill_rect(
        &mut pixmap,
        Rect::from_xywh(0.0, 0.0, w, h)?,
        LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, h),
            vec![
                GradientStop::new(0.0, rgba([6, 11, 21], 1.0)),
                GradientStop::new(1.0, rgba([14, 26, 43], 1.0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )?,
    );

    // Fit the galaxy, leaving room around it.
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for s in &stars {
        x0 = x0.min(s.x);
        y0 = y0.min(s.y);
        x1 = x1.max(s.x);
        y1 = y1.max(s.y);
    }
    if stars.is_empty() {
        (x0, y0, x1, y1) = (-100.0, -100.0, 100.0, 100.0);
    }
    let k = ((w - 220.0) / (x1 - x0).max(160.0))
        .min((h - 160.0) / (y1 - y0).max(120.0))
        .min(2.2);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let map = |x: f32, y: f32| (w / 2.0 + (x - cx) * k, h / 2.0 + (y - cy) * k);

    // Distant stars and the dust of two spiral arms.
    let mut sky = Rng(4242);
    for _ in 0..420 {
        let (x, y) = (sky.next() * w, sky.next() * h);
        dot(
            &mut pixmap,
            x,
            y,
            0.4 + sky.next() * 0.9,
            [233, 238, 245],
            0.18 + sky.next() * 0.45,
        );
    }
    let radius = ((x1 - x0) * k).max((y1 - y0) * k / 0.62).max(260.0) * 0.62;
    for i in 0..1400 {
        let arm = (i % 2) as f32;
        let t = sky.next().powf(0.8);
        let spread = (sky.next() - 0.5) * (0.35 + t * 0.5);
        let angle = arm * std::f32::consts::PI + t * 4.4 + spread;
        let r = radius * (0.06 + t * 0.95) * (0.9 + sky.next() * 0.2);
        let warm = sky.next() < 0.5 - t * 0.35;
        let color = if warm {
            [255, 214, 160]
        } else {
            [170, 196, 255]
        };
        dot(
            &mut pixmap,
            w / 2.0 + angle.cos() * r,
            h / 2.0 + angle.sin() * r * 0.62,
            0.5 + sky.next() * 1.1,
            color,
            0.12 + sky.next() * 0.3,
        );
    }

    // A soft nebula around each constellation, where its stars ended up.
    for (group, (_, _, hue)) in groups.iter().enumerate() {
        let members: Vec<&Star> = stars.iter().filter(|s| s.group == group).collect();
        if members.is_empty() {
            continue;
        }
        let n = members.len() as f32;
        let gx = members.iter().map(|s| s.x).sum::<f32>() / n;
        let gy = members.iter().map(|s| s.y).sum::<f32>() / n;
        let spread = members
            .iter()
            .map(|s| ((s.x - gx).powi(2) + (s.y - gy).powi(2)).sqrt())
            .fold(0.0f32, f32::max);
        let (x, y) = map(gx, gy);
        glow(
            &mut pixmap,
            x,
            y,
            (spread * k + 70.0).min(260.0),
            *hue,
            0.16,
        );
    }
    let mut lines = PathBuilder::new();
    for &(a, b) in &edges {
        let (xa, ya) = map(stars[a].x, stars[a].y);
        let (xb, yb) = map(stars[b].x, stars[b].y);
        lines.move_to(xa, ya);
        lines.line_to(xb, yb);
    }
    if let Some(path) = lines.finish() {
        let mut paint = Paint::default();
        paint.set_color(rgba([200, 215, 235], 0.18));
        paint.anti_alias = true;
        pixmap.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: 1.0,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    for star in &stars {
        let (x, y) = map(star.x, star.y);
        let hue = groups[star.group].2;
        let r = (3.2 + (star.degree as f32).sqrt() * 1.7).min(10.0) * k.clamp(0.8, 1.4);
        glow(&mut pixmap, x, y, r * 6.0, hue, 0.6);
        dot(&mut pixmap, x, y, r * 0.75, hue, 0.9);
        dot(&mut pixmap, x, y, r * 0.42, [255, 255, 255], 1.0);
    }
    pixmap.encode_png().ok()
}

fn rgba(c: [u8; 3], a: f32) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn fill_rect(pixmap: &mut Pixmap, rect: Rect, shader: Shader<'static>) {
    let paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pixmap.fill_rect(rect, &paint, Transform::identity(), None);
}

fn dot(pixmap: &mut Pixmap, x: f32, y: f32, r: f32, c: [u8; 3], a: f32) {
    let Some(path) = PathBuilder::from_circle(x, y, r.max(0.3)) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(rgba(c, a));
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn glow(pixmap: &mut Pixmap, x: f32, y: f32, r: f32, c: [u8; 3], a: f32) {
    let Some(shader) = RadialGradient::new(
        Point::from_xy(x, y),
        0.0,
        Point::from_xy(x, y),
        r,
        vec![
            GradientStop::new(0.0, rgba(c, a)),
            GradientStop::new(0.35, rgba(c, a * 0.35)),
            GradientStop::new(1.0, rgba(c, 0.0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let Some(rect) = Rect::from_xywh(x - r, y - r, r * 2.0, r * 2.0) else {
        return;
    };
    fill_rect(pixmap, rect, shader);
}
