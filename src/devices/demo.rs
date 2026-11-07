//! Pretend devices for `HALO_DEMO=1`: screenshots and trying the app without the hardware.

use std::io;

use super::{Driver, Shape, ZoneInfo};
use crate::color::Rgb;

pub struct Demo {
    name: &'static str,
    key: &'static str,
    detail: &'static str,
    zones: Vec<ZoneInfo>,
}

fn zone(name: &str, shape: Shape, leds: usize, configurable: bool) -> ZoneInfo {
    ZoneInfo { name: name.into(), shape, leds, configurable, max_leds: if configurable { 204 } else { leds } }
}

pub fn all() -> Vec<Box<dyn Driver>> {
    vec![
        Box::new(Demo {
            name: "Corsair Commander PRO",
            key: "demo:corsair",
            detail: "firmware 0.10.112",
            zones: vec![zone("RGB channel 1", Shape::Strip, 0, true), zone("RGB channel 2", Shape::Strip, 0, true)],
        }),
        Box::new(Demo {
            name: "NZXT Kraken X3",
            key: "demo:kraken",
            detail: "firmware 1.2.0",
            zones: vec![zone("Pump ring", Shape::Ring, 8, false), zone("Logo", Shape::Spots, 1, false)],
        }),
        Box::new(Demo {
            name: "ASUS ROG STRIX B550-F GAMING (WI-FI)",
            key: "demo:aura",
            detail: "AULA3-AR32-0207",
            zones: vec![zone("Mainboard", Shape::Spots, 3, false), zone("ARGB header 1", Shape::Strip, 0, true)],
        }),
    ]
}

impl Driver for Demo {
    fn name(&self) -> String {
        self.name.into()
    }
    fn key(&self) -> String {
        self.key.into()
    }
    fn detail(&self) -> String {
        self.detail.into()
    }
    fn zones(&self) -> Vec<ZoneInfo> {
        self.zones.clone()
    }
    fn set_zone(&mut self, _zone: usize, _colors: &[Rgb]) -> io::Result<()> {
        Ok(())
    }
}
