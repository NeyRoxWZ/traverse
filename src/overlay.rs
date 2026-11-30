//! Rendu logiciel de l'animation au bord de l'écran, dans un buffer BGRA prémultiplié.

use crate::detect::Edge;

/// Profondeur (perpendiculaire au bord) et longueur (le long du bord) de l'overlay, en px.
pub const DEPTH: i32 = 110;
pub const LEN: i32 = 440;

pub fn size(edge: Edge) -> (i32, i32) {
    if edge.is_vertical() {
        (DEPTH, LEN)
    } else {
        (LEN, DEPTH)
    }
}

#[derive(Clone, Copy)]
pub enum Fx {
    /// Jauge de poussée, p dans [0, 1].
    Push(f32),
    /// Le curseur "perce" le bord et part. k = avancement [0, 1].
    Pop(f32),
    /// Le curseur revient par ce bord. k = avancement [0, 1].
    Enter(f32),
}

fn mix(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

const BLUE: (f32, f32, f32) = (70.0, 165.0, 255.0);
const WHITE: (f32, f32, f32) = (255.0, 255.0, 255.0);

/// Remplit `buf` (w*h pixels, ligne par ligne, haut en premier).
pub fn render(buf: &mut [u32], w: i32, h: i32, edge: Edge, fx: Fx, t: f32) {
    let half = LEN as f32 / 2.0;
    for y in 0..h {
        for x in 0..w {
            // d : distance au bord, s : décalage le long du bord depuis le centre.
            let (d, s) = match edge {
                Edge::Right => ((w - 1 - x) as f32, y as f32 - half),
                Edge::Left => (x as f32, y as f32 - half),
                Edge::Bottom => ((h - 1 - y) as f32, x as f32 - half),
                Edge::Top => (y as f32, x as f32 - half),
            };
            let (a, c) = shade(fx, d, s, t);
            buf[(y * w + x) as usize] = pack(a, c);
        }
    }
}

fn shade(fx: Fx, d: f32, s: f32, t: f32) -> (f32, (f32, f32, f32)) {
    match fx {
        Fx::Push(p) => {
            // Le bord "gonfle" : demi-ellipse qui grossit, vibre et blanchit avec la pression.
            let tremble = (t * 55.0).sin() * p * p * 3.0;
            let s = s + tremble;
            let rd = 8.0 + 70.0 * p;
            let rs = 50.0 + 130.0 * p;
            let v = 1.0 - (d / rd).powi(2) - (s / rs).powi(2);
            let mut a = if v > 0.0 { v.powf(1.6) * (0.25 + 0.75 * p) } else { 0.0 };
            a *= 0.78 + 0.22 * (d * 0.35 - t * 14.0).sin();
            if d < 3.0 {
                let line = (1.0 - s.abs() / (rs * 1.1)).max(0.0) * p;
                a = a.max(line);
            }
            (a, mix(BLUE, WHITE, p * p))
        }
        Fx::Pop(k) => {
            // Onde de choc qui part du bord + flash.
            let r = 20.0 + 220.0 * k;
            let dist = (d * d + s * s * 0.5).sqrt();
            let ring = (-((dist - r) / 14.0).powi(2)).exp() * (1.0 - k);
            let flash = if d < 4.0 { (1.0 - k) * (1.0 - s.abs() / 220.0).max(0.0) } else { 0.0 };
            (ring.max(flash), mix(WHITE, BLUE, k))
        }
        Fx::Enter(k) => {
            // Lueur qui se résorbe là où le curseur rentre.
            let rd = 5.0 + 70.0 * (1.0 - k);
            let rs = 20.0 + 160.0 * (1.0 - k);
            let v = 1.0 - (d / rd).powi(2) - (s / rs).powi(2);
            let a = if v > 0.0 { v.powf(1.5) * (1.0 - k) } else { 0.0 };
            (a, mix(WHITE, BLUE, k))
        }
    }
}

fn pack(a: f32, (r, g, b): (f32, f32, f32)) -> u32 {
    let a = a.clamp(0.0, 1.0);
    let ai = (a * 255.0) as u32;
    let r = (r * a) as u32;
    let g = (g * a) as u32;
    let b = (b * a) as u32;
    (ai << 24) | (r << 16) | (g << 8) | b
}
