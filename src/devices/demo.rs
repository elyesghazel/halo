//! Pretend devices for `HALO_DEMO=1`: screenshots and trying the app without the hardware.

use std::io;

use super::{Cooling, Driver, FanInfo, Shape, ZoneInfo};
use crate::color::Rgb;

pub struct Demo {
    name: &'static str,
    key: &'static str,
    detail: &'static str,
    zones: Vec<ZoneInfo>,
    fans: Vec<FanInfo>,
    duty: Vec<u8>,
    temps: Vec<(&'static str, f64)>,
}

fn fan(label: &str, pump: bool) -> FanInfo {
    FanInfo { label: label.into(), pump, min_duty: if pump { 50 } else { 20 } }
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
            fans: vec![fan("Fan 1", false), fan("Fan 2", false), fan("Fan 3", false), fan("Fan 4", false)],
            duty: vec![45, 45, 45, 60],
            temps: vec![("Probe 1", 31.5)],
        }),
        Box::new(Demo {
            name: "NZXT Kraken X3",
            key: "demo:kraken",
            detail: "firmware 1.2.0",
            zones: vec![zone("Pump ring", Shape::Ring, 8, false), zone("Logo", Shape::Spots, 1, false)],
            fans: vec![fan("Pump", true)],
            duty: vec![70],
            temps: vec![("Liquid", 33.4)],
        }),
        Box::new(Demo {
            name: "ASUS ROG STRIX B550-F GAMING (WI-FI)",
            key: "demo:aura",
            detail: "AULA3-AR32-0207",
            zones: vec![zone("Mainboard", Shape::Spots, 3, false), zone("ARGB header 1", Shape::Strip, 0, true)],
            fans: vec![],
            duty: vec![],
            temps: vec![("CPU", 52.0)],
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
    fn fans(&self) -> Vec<FanInfo> {
        self.fans.clone()
    }
    fn cooling(&mut self) -> io::Result<Cooling> {
        let max = |i: usize| if self.fans[i].pump { 2800.0 } else { 1600.0 };
        Ok(Cooling {
            fans: (0..self.fans.len()).map(|i| ((max(i) * self.duty[i] as f64 / 100.0) as u32, Some(self.duty[i]))).collect(),
            temps: self.temps.iter().map(|(l, c)| (l.to_string(), *c)).collect(),
        })
    }
    fn set_fan(&mut self, fan: usize, duty: u8) -> io::Result<()> {
        self.duty[fan] = duty;
        Ok(())
    }
}
