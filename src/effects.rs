//! Lighting effects, computed in software so every device can do every effect, in sync.

use serde::{Deserialize, Serialize};

use crate::color::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Static,
    Gradient,
    Breathing,
    #[default]
    Rainbow,
    Spectrum,
    Wave,
    Chase,
    Off,
}

pub struct Meta {
    pub effect: Effect,
    pub name: &'static str,
    pub id: &'static str,
    pub help: &'static str,
    /// How many colors it uses: (at least, at most). (0, 0) = none.
    pub colors: (usize, usize),
    pub speed: bool,
}

pub const ALL: &[Meta] = &[
    Meta { effect: Effect::Static, name: "Static", id: "static", help: "One color", colors: (1, 1), speed: false },
    Meta { effect: Effect::Gradient, name: "Gradient", id: "gradient", help: "Colors blended along each zone", colors: (2, 6), speed: false },
    Meta { effect: Effect::Breathing, name: "Breathing", id: "breathing", help: "Fades in and out, one color after another", colors: (1, 6), speed: true },
    Meta { effect: Effect::Rainbow, name: "Rainbow", id: "rainbow", help: "A rainbow running around", colors: (0, 0), speed: true },
    Meta { effect: Effect::Spectrum, name: "Spectrum", id: "spectrum", help: "Everything shifts through the colors together", colors: (0, 0), speed: true },
    Meta { effect: Effect::Wave, name: "Wave", id: "wave", help: "Your colors flowing along", colors: (2, 6), speed: true },
    Meta { effect: Effect::Chase, name: "Chase", id: "chase", help: "A light with a tail running around", colors: (1, 2), speed: true },
    Meta { effect: Effect::Off, name: "Off", id: "off", help: "All LEDs dark", colors: (0, 0), speed: false },
];

pub fn meta(e: Effect) -> &'static Meta {
    ALL.iter().find(|m| m.effect == e).unwrap_or(&ALL[0])
}

impl Effect {
    pub fn parse(s: &str) -> Option<Effect> {
        ALL.iter().find(|m| m.id == s.to_ascii_lowercase()).map(|m| m.effect)
    }

    pub fn animated(self) -> bool {
        meta(self).speed
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    pub effect: Effect,
    pub colors: Vec<Rgb>,
    /// 1 (slow) to 100 (fast).
    pub speed: u8,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting { effect: Effect::Rainbow, colors: vec![Rgb(0xb4, 0xbe, 0xfe), Rgb(0xf5, 0xc2, 0xe7)], speed: 35 }
    }
}

impl Lighting {
    /// The colors the effect gets: padded or cut to what it takes.
    pub fn palette(&self) -> Vec<Rgb> {
        let (min, max) = meta(self.effect).colors;
        let mut c: Vec<Rgb> = self.colors.iter().copied().take(max).collect();
        let defaults = [Rgb(0xb4, 0xbe, 0xfe), Rgb(0xf5, 0xc2, 0xe7), Rgb(0x89, 0xdc, 0xeb)];
        while c.len() < min {
            c.push(defaults[c.len() % defaults.len()]);
        }
        c
    }

    /// Cycles per second.
    fn rate(&self) -> f64 {
        0.04 + (self.speed.clamp(1, 100) as f64 / 100.0).powf(1.5) * 0.9
    }

    /// Colors for LEDs at `positions` (0..1 along a ring or strip) at `t` seconds.
    pub fn render(&self, t: f64, positions: &[f64], out: &mut Vec<Rgb>) {
        out.clear();
        let pal = self.palette();
        let phase = t * self.rate();
        let at = |p: f64| -> Rgb {
            match self.effect {
                Effect::Off => Rgb::BLACK,
                Effect::Static => pal[0],
                Effect::Gradient => along(&pal, p, false),
                Effect::Breathing => {
                    let n = pal.len() as f64;
                    let cycle = phase * 0.6;
                    let k = (cycle.floor() as i64).rem_euclid(n as i64) as usize;
                    let x = cycle.fract();
                    // smooth in, smooth out, a short dark pause
                    let v = (x * std::f64::consts::PI).sin().powi(2);
                    pal[k].scale(v)
                }
                Effect::Rainbow => Rgb::hsv(p - phase, 1.0, 1.0),
                Effect::Spectrum => Rgb::hsv(phase * 0.5, 1.0, 1.0),
                Effect::Wave => along(&pal, (p - phase).rem_euclid(1.0), true),
                Effect::Chase => {
                    let head = phase.rem_euclid(1.0);
                    let d = (head - p).rem_euclid(1.0);
                    let tail = (1.0 - d / 0.45).max(0.0).powi(2);
                    let bg = pal.get(1).map(|c| c.scale(0.12)).unwrap_or(Rgb::BLACK);
                    bg.mix(pal[0], tail)
                }
            }
        };
        out.extend(positions.iter().map(|&p| at(p)));
    }
}

/// A color from `pal` at `p` (0..1); `wrap` blends the last back into the first.
fn along(pal: &[Rgb], p: f64, wrap: bool) -> Rgb {
    match pal.len() {
        0 => Rgb::BLACK,
        1 => pal[0],
        n => {
            let segs = if wrap { n } else { n - 1 } as f64;
            let x = p.clamp(0.0, 1.0) * segs;
            let i = (x.floor() as usize).min(segs as usize - if wrap { 1 } else { 0 }).min(n - 1);
            let j = if wrap { (i + 1) % n } else { (i + 1).min(n - 1) };
            pal[i].mix(pal[j], x - i as f64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_is_one_color() {
        let l = Lighting { effect: Effect::Static, colors: vec![Rgb(255, 0, 0)], speed: 50 };
        let mut out = Vec::new();
        l.render(3.0, &[0.0, 0.5, 0.9], &mut out);
        assert_eq!(out, vec![Rgb(255, 0, 0); 3]);
    }

    #[test]
    fn gradient_ends() {
        let l = Lighting { effect: Effect::Gradient, colors: vec![Rgb(0, 0, 0), Rgb(255, 255, 255)], speed: 50 };
        let mut out = Vec::new();
        l.render(0.0, &[0.0, 1.0], &mut out);
        assert_eq!(out, vec![Rgb(0, 0, 0), Rgb(255, 255, 255)]);
    }

    #[test]
    fn palette_padding() {
        let l = Lighting { effect: Effect::Wave, colors: vec![], speed: 50 };
        assert_eq!(l.palette().len(), 2);
        let l = Lighting { effect: Effect::Static, colors: vec![Rgb(1, 2, 3), Rgb(4, 5, 6)], speed: 50 };
        assert_eq!(l.palette(), vec![Rgb(1, 2, 3)]);
    }

    #[test]
    fn parse_names() {
        assert_eq!(Effect::parse("Rainbow"), Some(Effect::Rainbow));
        assert_eq!(Effect::parse("nope"), None);
    }
}
