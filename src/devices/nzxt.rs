//! NZXT HUE 2 family: Kraken X53/X63/X73, Smart Device V2, RGB & Fan Controllers, HUE 2.
//!
//! 64-byte reports. `0x20 0x03` asks what's plugged in; the answer (`0x21 0x03`) lists six
//! accessory ids per channel from byte 15, which give the LED counts. Direct colors: `0x22 0x10`
//! with the channel as a bit mask and up to 20 GRB triples, `0x22 0x11` for LEDs 21-40, then
//! `0x22 0xa0` to show them. On the Kraken X3 channel 0 is the RGB header, 1 the pump ring and 2
//! the logo.
//!
//! Kraken X3 cooling: the device sends `0x75 0x02` status reports on its own (liquid °C at 15 +
//! 16/10, pump rpm at 17-18 LE, pump duty at 19). `0x72 0x01 0x00 0x00` + 40 duties sets the pump
//! curve for 20-59 °C liquid; halo sends the same duty 40 times for a fixed speed.

use std::io;
use std::time::Duration;

use super::{Cooling, Driver, FanInfo, Shape, ZoneInfo};
use crate::color::Rgb;
use crate::hid::{Device, Node};

const LEN: usize = 64;
const MAX_LEDS: usize = 40;

pub struct Hue2 {
    dev: Device,
    name: String,
    key: String,
    firmware: String,
    kraken: bool,
    /// Per channel: (accessory names, LED count).
    channels: Vec<(Vec<&'static str>, usize)>,
    path: String,
    /// Last status: liquid °C, pump rpm, pump duty.
    status: Option<(f64, u32, u8)>,
}

/// LED count and name for a HUE 2 accessory id.
fn accessory(id: u8) -> Option<(usize, &'static str)> {
    Some(match id {
        0x01 => (10, "HUE 1 strip"),
        0x02 => (8, "Aer RGB fan"),
        0x04 => (10, "HUE 2 strip"),
        0x05 => (8, "HUE 2 strip"),
        0x06 => (6, "HUE 2 strip"),
        0x08 => (14, "HUE 2 cable comb"),
        0x09 => (15, "HUE 2 underglow 300 mm"),
        0x0a => (10, "HUE 2 underglow 200 mm"),
        0x0b => (8, "Aer RGB 2 120 mm"),
        0x0c => (8, "Aer RGB 2 140 mm"),
        0x10 => (8, "Kraken ring"),
        0x11 => (1, "Kraken logo"),
        0x13 => (18, "F120 RGB"),
        0x14 => (18, "F140 RGB"),
        0x15 => (20, "F120 RGB Duo"),
        0x16 => (20, "F140 RGB Duo"),
        0x17 | 0x19 => (8, "F120 RGB Core"),
        0x18 => (8, "F140 RGB Core"),
        0x1c => (16, "F280 RGB Core"),
        0x1d => (24, "F360 RGB Core"),
        0x1e => (24, "Kraken Elite ring"),
        0x1f => (24, "F420 RGB"),
        _ => return None,
    })
}

impl Hue2 {
    pub fn open(node: &Node, name: &str, channels: u8) -> io::Result<Hue2> {
        let mut dev = Device::open(node)?;
        dev.drain();
        let kraken = name.contains("Kraken");
        let mut me = Hue2 {
            dev,
            name: name.to_owned(),
            key: node.key(),
            firmware: String::new(),
            kraken,
            channels: Vec::new(),
            path: node.dev.display().to_string(),
            status: None,
        };

        me.dev.write(&[0x10, 0x01], LEN)?;
        if let Some(r) = me.dev.read_until(Duration::from_millis(300), |r| r.len() > 19 && r[0] == 0x11 && r[1] == 0x01)? {
            me.firmware = format!("firmware {}.{}.{}", r[0x11], r[0x12], r[0x13]);
        }
        me.dev.write(&[0x20, 0x03], LEN)?;
        let list = me.dev.read_until(Duration::from_millis(500), |r| r.len() >= 0x0f + 36 && r[0] == 0x21 && r[1] == 0x03)?;
        for ch in 0..channels as usize {
            let mut names = Vec::new();
            let mut leds = 0;
            if let Some(r) = &list {
                for i in 0..6 {
                    if let Some((n, label)) = r.get(0x0f + 6 * ch + i).copied().and_then(accessory) {
                        leds += n;
                        names.push(label);
                    }
                }
            }
            if list.is_none() && kraken {
                // no answer: a Kraken X3 always has its ring and logo
                (leds, names) = match ch {
                    1 => (8, vec!["Kraken ring"]),
                    2 => (1, vec!["Kraken logo"]),
                    _ => (0, vec![]),
                };
            }
            me.channels.push((names, leds));
        }
        Ok(me)
    }
}

impl Driver for Hue2 {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn key(&self) -> String {
        self.key.clone()
    }
    fn detail(&self) -> String {
        self.firmware.clone()
    }

    fn zones(&self) -> Vec<ZoneInfo> {
        self.channels
            .iter()
            .enumerate()
            .map(|(i, (names, leds))| {
                let (name, shape) = match (self.kraken, i) {
                    (true, 0) => ("RGB header".to_owned(), Shape::Strip),
                    (true, 1) => ("Pump ring".to_owned(), Shape::Ring),
                    (true, 2) => ("Logo".to_owned(), Shape::Spots),
                    _ => (format!("Channel {}", i + 1), Shape::Strip),
                };
                let shape = if !self.kraken && names.iter().all(|n| n.contains("fan") || n.starts_with('F') || n.starts_with("Aer")) && !names.is_empty() {
                    Shape::Ring
                } else {
                    shape
                };
                ZoneInfo { name, shape, leds: *leds, configurable: false, max_leds: MAX_LEDS }
            })
            .collect()
    }

    fn set_zone(&mut self, zone: usize, colors: &[Rgb]) -> io::Result<()> {
        let mask = 1u8 << zone;
        let grb: Vec<u8> = colors.iter().take(MAX_LEDS).flat_map(|c| [c.1, c.0, c.2]).collect();
        for (group, chunk) in grb.chunks(60).enumerate() {
            let mut r = vec![0x22, 0x10 | group as u8, mask, 0x00];
            r.extend_from_slice(chunk);
            self.dev.write(&r, LEN)?;
        }
        let mut apply = [0u8; 16];
        apply[..3].copy_from_slice(&[0x22, 0xa0, mask]);
        apply[4] = 0x01;
        apply[7] = 0x28;
        apply[10] = 0x80;
        apply[12] = 0x32;
        apply[15] = 0x01;
        self.dev.write(&apply, LEN)?;
        // the device sends status reports on its own; keep the newest
        self.poll_status()
    }

    fn location(&self) -> String {
        self.path.clone()
    }

    fn fans(&self) -> Vec<FanInfo> {
        if self.kraken { vec![FanInfo { label: "Pump".into(), pump: true, min_duty: 50 }] } else { Vec::new() }
    }

    fn cooling(&mut self) -> io::Result<Cooling> {
        self.poll_status()?;
        let mut c = Cooling::default();
        if let Some((liquid, rpm, duty)) = self.status {
            c.fans.push((rpm, Some(duty)));
            c.temps.push(("Liquid".into(), liquid));
        } else if self.kraken {
            c.fans.push((0, None));
        }
        Ok(c)
    }

    fn set_fan(&mut self, fan: usize, duty: u8) -> io::Result<()> {
        if !self.kraken || fan != 0 {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut r = vec![0x72, 0x01, 0x00, 0x00];
        r.extend(std::iter::repeat_n(duty.clamp(20, 100), 40));
        self.dev.write(&r, LEN)
    }
}

impl Hue2 {
    fn poll_status(&mut self) -> io::Result<()> {
        while let Some(r) = self.dev.read(Duration::ZERO)? {
            if self.kraken && r.len() > 19 && r[0] == 0x75 && r[1] == 0x02 && !(r[15] == 0xff && r[16] == 0xff) {
                let liquid = r[15] as f64 + r[16] as f64 / 10.0;
                self.status = Some((liquid, u16::from_le_bytes([r[17], r[18]]) as u32, r[19]));
            }
        }
        Ok(())
    }
}
