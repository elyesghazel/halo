//! Corsair Commander PRO / Lighting Node PRO / CORE and relatives.
//!
//! 64-byte output reports without a report id; every command gets a 16-byte answer. Direct mode:
//! put a channel into software state (0x38 ch 0x02), send red, green and blue planes for up to 50
//! LEDs per report (0x32 ch start count plane values...), then commit (0x33 0xff). Without a
//! commit for a few seconds the device goes back to its stored hardware effect, so `keepalive`
//! commits every 2 s. The channel can't tell how many LEDs hang on it: the user says.

use std::io;
use std::time::{Duration, Instant};

use super::{Driver, Shape, ZoneInfo};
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
        };
        if let Some(r) = me.cmd(&[0x02])? {
            if r.len() >= 4 {
                me.firmware = format!("firmware {}.{}.{}", r[1], r[2], r[3]);
            }
        }
        Ok(me)
    }

    /// Sends one command and waits briefly for its answer.
    fn cmd(&mut self, body: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let mut buf = vec![0u8; 1 + body.len()];
        buf[1..].copy_from_slice(body);
        self.dev.write(&buf, LEN)?;
        self.dev.read(Duration::from_millis(15))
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
        self.cmd(&[0x38, ch, 0x02])?;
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
}
