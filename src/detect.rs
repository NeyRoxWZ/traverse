//! Détection du "forçage" contre un bord d'écran. Pur, sans dépendance OS.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn parse(s: &str) -> Option<Edge> {
        match s.to_ascii_lowercase().as_str() {
            "left" | "gauche" => Some(Edge::Left),
            "right" | "droite" => Some(Edge::Right),
            "top" | "haut" => Some(Edge::Top),
            "bottom" | "bas" => Some(Edge::Bottom),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        }
    }

    pub const ALL: [Edge; 4] = [Edge::Right, Edge::Left, Edge::Top, Edge::Bottom];

    pub fn opposite(self) -> Edge {
        match self {
            Edge::Left => Edge::Right,
            Edge::Right => Edge::Left,
            Edge::Top => Edge::Bottom,
            Edge::Bottom => Edge::Top,
        }
    }

    pub fn is_vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }

    /// Composante d'un déplacement qui pousse "vers l'extérieur" de ce bord.
    pub fn push_amount(self, dx: i32, dy: i32) -> i32 {
        match self {
            Edge::Right => dx,
            Edge::Left => -dx,
            Edge::Bottom => dy,
            Edge::Top => -dy,
        }
    }

}

/// Fenêtre pendant laquelle un mouvement compte encore comme "je pousse".
const PUSH_WINDOW: f32 = 0.12;
pub const REMOTE_PUSH_WINDOW: f32 = 0.18;
/// Temps pour que la jauge se vide entièrement quand on arrête de pousser.
const DECAY_SECS: f32 = 0.35;

/// Jauge de pression : se remplit en `hold` secondes de poussée continue,
/// se vide si on relâche, se remet à zéro si on quitte le bord.
pub struct Pressure {
    /// Délai pendant lequel une poussée compte encore (plus large quand les mouvements
    /// arrivent par le réseau : ils sont irréguliers en Wi-Fi).
    pub window: f32,
    hold: f32,
    progress: f32,
    last_push: Option<f32>,
}

impl Pressure {
    pub fn new(hold_secs: f32) -> Self {
        Pressure { window: PUSH_WINDOW, hold: hold_secs.max(0.05), progress: 0.0, last_push: None }
    }

    pub fn set_hold(&mut self, hold_secs: f32) {
        self.hold = hold_secs.max(0.05);
    }

    pub fn push(&mut self, now: f32, amount: i32) {
        if amount > 0 {
            self.last_push = Some(now);
        }
    }

    /// Avance la jauge. Renvoie `true` quand le passage doit se déclencher.
    pub fn tick(&mut self, now: f32, dt: f32, at_edge: bool) -> bool {
        if !at_edge {
            self.reset();
            return false;
        }
        let pushing = self.last_push.is_some_and(|t| now - t <= self.window);
        if pushing {
            self.progress += dt / self.hold;
        } else {
            self.progress -= dt / DECAY_SECS;
        }
        self.progress = self.progress.clamp(0.0, 1.0);
        if self.progress >= 1.0 {
            self.reset();
            return true;
        }
        false
    }

    pub fn progress(&self) -> f32 {
        self.progress
    }

    pub fn reset(&mut self) {
        self.progress = 0.0;
        self.last_push = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: &mut Pressure, from: f32, to: f32, push: bool, edge: bool) -> bool {
        let dt = 1.0 / 60.0;
        let mut t = from;
        while t < to {
            if push {
                p.push(t, 3);
            }
            if p.tick(t, dt, edge) {
                return true;
            }
            t += dt;
        }
        false
    }

    #[test]
    fn sustained_push_triggers_after_hold() {
        let mut p = Pressure::new(1.0);
        assert!(!run(&mut p, 0.0, 0.9, true, true));
        assert!(run(&mut p, 0.9, 1.2, true, true));
        assert_eq!(p.progress(), 0.0);
    }

    #[test]
    fn short_flick_does_not_trigger() {
        let mut p = Pressure::new(1.0);
        assert!(!run(&mut p, 0.0, 0.3, true, true));
        assert!(!run(&mut p, 0.3, 2.0, false, true));
        assert_eq!(p.progress(), 0.0);
    }

    #[test]
    fn leaving_edge_resets() {
        let mut p = Pressure::new(1.0);
        run(&mut p, 0.0, 0.8, true, true);
        p.tick(0.8, 0.016, false);
        assert_eq!(p.progress(), 0.0);
    }

    #[test]
    fn edge_directions() {
        assert_eq!(Edge::Right.push_amount(5, 0), 5);
        assert_eq!(Edge::Left.push_amount(5, 0), -5);
        assert_eq!(Edge::Top.push_amount(0, -4), 4);
        assert_eq!(Edge::parse("droite"), Some(Edge::Right));
        assert_eq!(Edge::Right.opposite(), Edge::Left);
    }
}
