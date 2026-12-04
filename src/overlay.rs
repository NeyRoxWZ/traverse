//! Animation au bord de l'écran, rendue en logiciel (BGRA prémultiplié).
//!
//! Avec une capture de l'écran sous la fenêtre (`src`) : l'image est réellement déformée
//! (aspirée vers le point de sortie, onde de choc, bombement à l'arrivée).
//! Sans capture (permission refusée sur Mac) : simple lueur.

use crate::detect::Edge;

/// Profondeur (perpendiculaire au bord) et longueur (le long du bord) de l'overlay, en points.
pub const DEPTH: i32 = 260;
pub const LEN: i32 = 520;

pub fn size(edge: Edge) -> (i32, i32) {
    if edge.is_vertical() {
        (DEPTH, LEN)
    } else {
        (LEN, DEPTH)
    }
}

#[derive(Clone, Copy)]
pub enum Fx {
    /// Poussée en cours, p dans [0, 1].
    Push(f32),
    /// Le curseur perce le bord et part. k = avancement [0, 1].
    Pop(f32),
    /// Le curseur arrive par ce bord. k = avancement [0, 1].
    Enter(f32),
    /// « Où est ma souris ? » : anneau qui se resserre sur le curseur. k = avancement [0, 1].
    Locate(f32),
}

/// Taille de l'overlay pour cet effet (carré centré sur le curseur pour Locate).
pub fn size_for(fx: Fx, edge: Edge) -> (i32, i32) {
    match fx {
        Fx::Locate(_) => (LOCATE, LOCATE),
        _ => size(edge),
    }
}

pub const LOCATE: i32 = 240;

/// Anneau lumineux centré, qui rétrécit et s'efface.
fn locate(f: &Frame, x: f32, y: f32, k: f32) -> u32 {
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    let dist = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / f.scale;
    let r = 110.0 - 90.0 * k;
    let ring = (-((dist - r) / 7.0).powi(2)).exp();
    let halo = (1.0 - dist / r).max(0.0) * 0.18;
    let fade = if k < 0.15 { k / 0.15 } else { 1.0 - (k - 0.15) / 0.85 };
    pack((ring + halo).min(1.0) * fade.clamp(0.0, 1.0), mix(BLUE, WHITE, 0.5))
}

/// Paramètres d'une image.
pub struct Frame<'a> {
    pub w: i32,
    pub h: i32,
    pub edge: Edge,
    pub fx: Fx,
    pub t: f32,
    /// Position du point de sortie le long du bord, relative au centre de l'overlay (px).
    pub s0: f32,
    /// Pixels par point (2 sur écran Retina).
    pub scale: f32,
    /// Capture de l'écran sous l'overlay (même taille), ou rien.
    pub src: Option<&'a [u32]>,
}

const BLUE: (f32, f32, f32) = (70.0, 165.0, 255.0);
const WHITE: (f32, f32, f32) = (255.0, 255.0, 255.0);

fn mix(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

/// (x, y) → (distance au bord, position le long du bord depuis le centre).
fn to_local(edge: Edge, w: i32, h: i32, x: f32, y: f32) -> (f32, f32) {
    let (wf, hf) = (w as f32, h as f32);
    match edge {
        Edge::Right => (wf - 1.0 - x, y - hf / 2.0),
        Edge::Left => (x, y - hf / 2.0),
        Edge::Bottom => (hf - 1.0 - y, x - wf / 2.0),
        Edge::Top => (y, x - wf / 2.0),
    }
}

fn to_xy(edge: Edge, w: i32, h: i32, d: f32, s: f32) -> (f32, f32) {
    let (wf, hf) = (w as f32, h as f32);
    match edge {
        Edge::Right => (wf - 1.0 - d, s + hf / 2.0),
        Edge::Left => (d, s + hf / 2.0),
        Edge::Bottom => (s + wf / 2.0, hf - 1.0 - d),
        Edge::Top => (s + wf / 2.0, d),
    }
}

/// Lecture bilinéaire (r, g, b) dans la capture.
fn sample(src: &[u32], w: i32, h: i32, x: f32, y: f32) -> (f32, f32, f32) {
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |xx: i32, yy: i32| {
        let v = src[(yy * w + xx) as usize];
        (((v >> 16) & 0xFF) as f32, ((v >> 8) & 0xFF) as f32, (v & 0xFF) as f32)
    };
    let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    let l = |p: f32, q: f32, r: f32, s: f32| (p * (1.0 - fx) + q * fx) * (1.0 - fy) + (r * (1.0 - fx) + s * fx) * fy;
    (l(a.0, b.0, c.0, d.0), l(a.1, b.1, c.1, d.1), l(a.2, b.2, c.2, d.2))
}

fn pack(a: f32, (r, g, b): (f32, f32, f32)) -> u32 {
    let a = a.clamp(0.0, 1.0);
    let ai = (a * 255.0) as u32;
    let c = |v: f32| (v.clamp(0.0, 255.0) * a) as u32;
    (ai << 24) | (c(r) << 16) | (c(g) << 8) | c(b)
}

pub fn render(buf: &mut [u32], f: &Frame) {
    if let Fx::Locate(k) = f.fx {
        for y in 0..f.h {
            for x in 0..f.w {
                buf[(y * f.w + x) as usize] = locate(f, x as f32, y as f32, k);
            }
        }
        return;
    }
    for y in 0..f.h {
        for x in 0..f.w {
            let (d, s) = to_local(f.edge, f.w, f.h, x as f32, y as f32);
            // Coordonnées en points, centrées sur le point de sortie.
            let (dp, sp) = (d / f.scale, (s - f.s0) / f.scale);
            let px = match f.src {
                Some(src) => warp(src, f, dp, sp),
                None => glow(f.fx, dp, sp, f.t),
            };
            buf[(y * f.w + x) as usize] = px;
        }
    }
}

/// Déformation réelle de l'image.
fn warp(src: &[u32], f: &Frame, d: f32, s: f32) -> u32 {
    let r = (d * d + s * s).sqrt().max(0.001);
    let (ud, us) = (d / r, s / r);
    // Nouvelle distance au point de sortie à laquelle on va lire l'image.
    let (read_r, alpha, tint) = match f.fx {
        Fx::Push(p) => {
            // Aspiration : l'image est tirée vers le point de sortie, comme un tissu.
            let big_r = 70.0 + 190.0 * p;
            if r >= big_r {
                return 0;
            }
            let fall = (1.0 - r / big_r).powi(2);
            let tremble = (f.t * 50.0).sin() * p * p * 1.5 * fall;
            let rr = r * (1.0 + 1.25 * p * fall) + tremble;
            (rr, 1.0, 0.0)
        }
        Fx::Pop(k) => {
            // Onde de choc qui part du trou et se calme.
            let big_r = 320.0;
            if r >= big_r {
                return 0;
            }
            // L'onde s'éteint avant le bord de la zone : pas de raccord visible.
            let amp = 18.0 * (1.0 - k) * (1.0 - r / big_r).powi(2);
            let rr = r + amp * (r * 0.07 - k * 20.0).sin() * (-r / 110.0).exp();
            (rr, 1.0, 0.0)
        }
        Fx::Locate(_) => return 0, // dessiné à part (render)
        Fx::Enter(k) => {
            // Bombement : l'image est poussée vers l'intérieur puis reprend sa place.
            let big_r = 240.0;
            if r >= big_r {
                return 0;
            }
            let fall = (1.0 - r / big_r).powi(2);
            let amp = 0.6 * (1.0 - k).powi(2);
            let rr = r * (1.0 - amp * fall) + 6.0 * (1.0 - k) * (r * 0.08 - k * 16.0).sin() * fall;
            (rr, 1.0, 0.0)
        }
    };
    let (rd, rs) = (ud * read_r * f.scale, us * read_r * f.scale + f.s0);
    let (sx, sy) = to_xy(f.edge, f.w, f.h, rd.max(0.0), rs);
    let mut c = sample(src, f.w, f.h, sx, sy);
    if tint > 0.0 {
        c = mix(c, mix(BLUE, WHITE, tint), tint.min(1.0));
    } else if tint < 0.0 {
        let k = 1.0 + tint; // assombrit : impression de profondeur
        c = (c.0 * k, c.1 * k, c.2 * k);
    }
    pack(alpha, c)
}

/// Repli sans capture d'écran : lueur au bord.
fn glow(fx: Fx, d: f32, s: f32, t: f32) -> u32 {
    let (a, c) = match fx {
        Fx::Push(p) => {
            let s = s + (t * 55.0).sin() * p * p * 3.0;
            let (rd, rs) = (8.0 + 70.0 * p, 50.0 + 130.0 * p);
            let v = 1.0 - (d / rd).powi(2) - (s / rs).powi(2);
            let mut a = if v > 0.0 { v.powf(1.6) * (0.25 + 0.75 * p) } else { 0.0 };
            a *= 0.78 + 0.22 * (d * 0.35 - t * 14.0).sin();
            if d < 3.0 {
                a = a.max((1.0 - s.abs() / (rs * 1.1)).max(0.0) * p);
            }
            (a, mix(BLUE, WHITE, p * p))
        }
        Fx::Pop(k) => {
            let r = 20.0 + 220.0 * k;
            let dist = (d * d + s * s * 0.5).sqrt();
            let ring = (-((dist - r) / 14.0).powi(2)).exp() * (1.0 - k);
            let flash = if d < 4.0 { (1.0 - k) * (1.0 - s.abs() / 220.0).max(0.0) } else { 0.0 };
            (ring.max(flash), mix(WHITE, BLUE, k))
        }
        Fx::Locate(_) => return 0, // dessiné à part (render)
        Fx::Enter(k) => {
            let (rd, rs) = (5.0 + 70.0 * (1.0 - k), 20.0 + 160.0 * (1.0 - k));
            let v = 1.0 - (d / rd).powi(2) - (s / rs).powi(2);
            (if v > 0.0 { v.powf(1.5) * (1.0 - k) } else { 0.0 }, mix(WHITE, BLUE, k))
        }
    };
    pack(a, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_roundtrip() {
        for e in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            let (d, s) = to_local(e, 200, 100, 37.0, 12.0);
            let (x, y) = to_xy(e, 200, 100, d, s);
            assert!((x - 37.0).abs() < 1e-3 && (y - 12.0).abs() < 1e-3, "{e:?}");
        }
    }

    #[test]
    fn warp_is_identity_far_away() {
        let src: Vec<u32> = (0..(260 * 520)).map(|i| i as u32 & 0xFFFFFF).collect();
        let mut out = vec![0u32; src.len()];
        let f = Frame { w: 260, h: 520, edge: Edge::Right, fx: Fx::Push(0.0), t: 0.0, s0: 0.0, scale: 1.0, src: Some(&src) };
        render(&mut out, &f);
        // Loin du point de sortie : rien n'est dessiné (transparent).
        assert_eq!(out[0], 0);
    }
}
