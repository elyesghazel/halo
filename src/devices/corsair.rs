//! Corsair Commander PRO / Lighting Node PRO / CORE and relatives.
//!
//! 64-byte output reports without a report id; every command gets a 16-byte answer. Direct mode:
//! put a channel into software state (0x38 ch 0x02), send red, green and blue planes for up to 50
//! LEDs per report (0x32 ch start count plane values...), then commit (0x33 0xff). Without a
//! commit for a few seconds the device goes back to its stored hardware effect, so `keepalive`
//! commits every 2 s. The channel can't tell how many LEDs hang on it: the user says.
//!
//! Fans (Commander PRO and 1000D only): `0x20` gives the six fan modes (0 = nothing plugged in),
//! `0x21 n` a fan's rpm, `0x23 n duty` sets a fixed duty in percent. `0x10` says which of the
//! four temperature probes are connected, `0x11 n` reads one in 1/100 °C.
//!
//! The firmware handles one command at a time: send the next before the answer to the last
//! one has come and it eventually stops answering at all (only a USB reset or power cycle
//! brings it back). So every command waits for its answer, and frames are capped at 20 a second.

use std::io;
use std::time::{Duration, Instant};

use super::{Cooling, Driver, FanInfo, Shape, ZoneInfo};
use crate::color::Rgb;
use crate::hid::{Device, Node};

const LEN: usize = 65;
/// What a channel takes at most (OpenRGB's limit for the Commander PRO).
const MAX_LEDS: usize = 204;

pub struct LightingNode {
    dev: Device,
    name: String,
    key: String,
    firmware: String,
    channels: u8,
    last_commit: Instant,
    path: String,
    /// Fan header numbers with something plugged in.
    fans: Vec<u8>,
    probes: Vec<u8>,
    /// When each channel was last put into software mode.
    software: Vec<Option<Instant>>,
    /// Commands in a row that got no answer.
    silent: u32,
}

impl LightingNode {
    pub fn open(node: &Node, name: &str, channels: u8) -> io::Result<LightingNode> {
        let mut dev = Device::open(node)?;
        dev.drain();
        let mut me = LightingNode {
            dev,
            name: name.to_owned(),
            key: node.key(),
            firmware: String::new(),
            channels,
            last_commit: Instant::now(),
            path: node.dev.display().to_string(),
            fans: Vec::new(),
            probes: Vec::new(),
            software: vec![None; channels as usize],
            silent: 0,
        };
        match me.cmd(&[0x02])? {
            Some(r) if r.len() >= 4 => me.firmware = format!("firmware {}.{}.{}", r[1], r[2], r[3]),
            Some(_) => {}
            // took the command, never answered: hung
            None => return Err(io::Error::new(io::ErrorKind::TimedOut, "not answering")),
        }
        if name.contains("Commander") || name.contains("1000D") {
            if let Some(r) = me.cmd(&[0x20])? {
                me.fans = (0..6u8).filter(|&i| r.get(1 + i as usize).is_some_and(|&m| m == 1 || m == 2)).collect();
            }
            if let Some(r) = me.cmd(&[0x10])? {
                me.probes = (0..4u8).filter(|&i| r.get(1 + i as usize).is_some_and(|&c| c == 1)).collect();
            }
        }
        Ok(me)
    }

    /// Sends one command and waits for its answer (the device needs that before the next).
    fn cmd(&mut self, body: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let mut buf = vec![0u8; 1 + body.len()];
        buf[1..].copy_from_slice(body);
        // the kernel driver talks to it too; don't take its answers for ours
        self.dev.drain();
        self.dev.write(&buf, LEN)?;
        let r = self.dev.read(Duration::from_millis(250))?;
        if r.is_some() {
            self.silent = 0;
        } else {
            self.silent += 1;
            if self.silent >= 5 {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "stopped answering"));
            }
        }
        Ok(r)
    }
}

impl Driver for LightingNode {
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
        (0..self.channels)
            .map(|c| ZoneInfo {
                name: format!("RGB channel {}", c + 1),
                shape: Shape::Strip,
                leds: 0,
                configurable: true,
                max_leds: MAX_LEDS,
            })
            .collect()
    }

    fn set_zone(&mut self, zone: usize, colors: &[Rgb]) -> io::Result<()> {
        let ch = zone as u8;
        let colors = &colors[..colors.len().min(MAX_LEDS)];
        if colors.is_empty() {
            return Ok(());
        }
        // software mode once in a while, not every frame
        if self.software.get(zone).copied().flatten().is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            self.cmd(&[0x38, ch, 0x02])?;
            if let Some(s) = self.software.get_mut(zone) {
                *s = Some(Instant::now());
            }
        }
        for (i, chunk) in colors.chunks(50).enumerate() {
            let start = (i * 50) as u8;
            for plane in 0..3u8 {
                let mut body = vec![0x32, ch, start, chunk.len() as u8, plane];
                body.extend(chunk.iter().map(|c| match plane {
                    0 => c.0,
                    1 => c.1,
                    _ => c.2,
                }));
                self.cmd(&body)?;
            }
        }
        Ok(())
    }

    fn commit(&mut self) -> io::Result<()> {
        self.last_commit = Instant::now();
        self.cmd(&[0x33, 0xff]).map(|_| ())
    }

    fn keepalive(&mut self) -> io::Result<()> {
        if self.last_commit.elapsed() > Duration::from_secs(2) {
            self.commit()?;
        }
        Ok(())
    }

    fn location(&self) -> String {
        self.path.clone()
    }

    fn min_interval(&self) -> Duration {
        Duration::from_millis(50)
    }

    fn fans(&self) -> Vec<FanInfo> {
        self.fans.iter().map(|n| FanInfo { label: format!("Fan {}", n + 1), pump: false, min_duty: 20 }).collect()
    }

    fn cooling(&mut self) -> io::Result<Cooling> {
        let mut c = Cooling::default();
        for n in self.fans.clone() {
            let rpm = self.cmd(&[0x21, n])?.filter(|r| r.len() >= 3).map(|r| u16::from_be_bytes([r[1], r[2]]) as u32).unwrap_or(0);
            c.fans.push((rpm, None));
        }
        for n in self.probes.clone() {
            if let Some(r) = self.cmd(&[0x11, n])?.filter(|r| r.len() >= 3) {
                let t = u16::from_be_bytes([r[1], r[2]]) as f64 / 100.0;
                if (1.0..=120.0).contains(&t) {
                    c.temps.push((format!("Probe {}", n + 1), t));
                }
            }
        }
        Ok(c)
    }

    fn set_fan(&mut self, fan: usize, duty: u8) -> io::Result<()> {
        let n = *self.fans.get(fan).ok_or(io::ErrorKind::NotFound)?;
        self.cmd(&[0x23, n, duty.min(100)]).map(|_| ())
    }
}
