//! NZXT Kraken X42 / X52 / X62 / X72 (the generation before the X3).
//!
//! 65-byte reports with id 0x02, from liquidctl's kraken2 driver. Colors for the logo and the
//! 8-LED ring go out together in one "super-fixed" report: `0x02 0x4c 0x00 0x00 0x02`, then the
//! logo as GRB and the ring as RGB. The device reports on its own: liquid °C at 1 + 2/10, fan rpm
//! at 3-4 and pump rpm at 5-6 (big endian). `0x02 0x4d 0x00 0 duty` sets the fan, `0x02 0x4d
//! 0x40 0 duty` the pump.
//!
//! Not tried on real hardware yet.

use std::io;
use std::time::Duration;

use super::{Cooling, Driver, FanInfo, Shape, ZoneInfo};
use crate::color::Rgb;
use crate::hid::{Device, Node};

const LEN: usize = 65;

pub struct Kraken2 {
    dev: Device,
    name: String,
    key: String,
    path: String,
    logo: Rgb,
    ring: [Rgb; 8],
    status: Option<(f64, u32, u32)>,
}

impl Kraken2 {
    pub fn open(node: &Node, name: &str) -> io::Result<Kraken2> {
        let mut dev = Device::open(node)?;
        dev.drain();
        Ok(Kraken2 {
            dev,
            name: name.to_owned(),
            key: node.key(),
            path: node.dev.display().to_string(),
            logo: Rgb::BLACK,
            ring: [Rgb::BLACK; 8],
            status: None,
        })
    }

    fn poll(&mut self) -> io::Result<()> {
        while let Some(r) = self.dev.read(Duration::ZERO)? {
            if r.len() >= 7 && r[0] == 0x04 {
                let liquid = r[1] as f64 + r[2] as f64 / 10.0;
                let fan = u16::from_be_bytes([r[3], r[4]]) as u32;
                let pump = u16::from_be_bytes([r[5], r[6]]) as u32;
                self.status = Some((liquid, fan, pump));
            }
        }
        Ok(())
    }
}

impl Driver for Kraken2 {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn key(&self) -> String {
        self.key.clone()
    }
    fn detail(&self) -> String {
        String::new()
    }
    fn location(&self) -> String {
        self.path.clone()
    }

    fn zones(&self) -> Vec<ZoneInfo> {
        vec![
            ZoneInfo { name: "Pump ring".into(), shape: Shape::Ring, leds: 8, configurable: false, max_leds: 8 },
            ZoneInfo { name: "Logo".into(), shape: Shape::Spots, leds: 1, configurable: false, max_leds: 1 },
        ]
    }

    fn set_zone(&mut self, zone: usize, colors: &[Rgb]) -> io::Result<()> {
        match zone {
            0 => colors.iter().take(8).enumerate().for_each(|(i, c)| self.ring[i] = *c),
            _ => self.logo = colors.first().copied().unwrap_or_default(),
        }
        Ok(())
    }

    fn commit(&mut self) -> io::Result<()> {
        let mut r = vec![0x02, 0x4c, 0x00, 0x00, 0x02, self.logo.1, self.logo.0, self.logo.2];
        r.extend(self.ring.iter().flat_map(|c| [c.0, c.1, c.2]));
        self.dev.write(&r, LEN)?;
        self.poll()
    }

    fn fans(&self) -> Vec<FanInfo> {
        vec![FanInfo { label: "Pump".into(), pump: true, min_duty: 50 }, FanInfo { label: "Fans".into(), pump: false, min_duty: 25 }]
    }

    fn cooling(&mut self) -> io::Result<Cooling> {
        self.poll()?;
        let (liquid, fan, pump) = self.status.unwrap_or((0.0, 0, 0));
        let mut c = Cooling { fans: vec![(pump, None), (fan, None)], temps: Vec::new() };
        if self.status.is_some() {
            c.temps.push(("Liquid".into(), liquid));
        }
        Ok(c)
    }

    fn set_fan(&mut self, fan: usize, duty: u8) -> io::Result<()> {
        let (base, min) = if fan == 0 { (0x40, 50) } else { (0x00, 25) };
        self.dev.write(&[0x02, 0x4d, base, 0x00, duty.clamp(min, 100)], LEN)
    }
}
