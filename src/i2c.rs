//! SMBus transactions through /dev/i2c-* (the kernel's i2c-dev), for RAM lighting.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

const I2C_SLAVE: libc::c_ulong = 0x0703;
const I2C_SMBUS: libc::c_ulong = 0x0720;
const READ: u8 = 1;
const WRITE: u8 = 0;
const BYTE: u32 = 1;
const BYTE_DATA: u32 = 2;
const WORD_DATA: u32 = 3;
const BLOCK_DATA: u32 = 5;

#[repr(C)]
struct Args {
    read_write: u8,
    command: u8,
    size: u32,
    data: *mut [u8; 34],
}

/// A mainboard SMBus with RAM on it (the kernel found SPD chips at 0x50-0x57).
#[derive(Clone, Debug)]
pub struct Bus {
    pub dev: PathBuf,
    pub name: String,
    /// sysfs dirs of the SPD chips, for the part number.
    pub spd: Vec<PathBuf>,
}

/// SMBus adapters that have RAM on them. Graphics card DDC buses and the like are left out:
/// halo never sends anything there.
pub fn ram_buses() -> Vec<Bus> {
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/sys/class/i2c-dev") else { return out };
    let mut names: Vec<String> = dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    for n in names {
        let name = std::fs::read_to_string(Path::new("/sys/class/i2c-dev").join(&n).join("name")).unwrap_or_default().trim().to_owned();
        if !name.starts_with("SMBus") {
            continue;
        }
        let Some(num) = n.strip_prefix("i2c-") else { continue };
        let spd: Vec<PathBuf> = (0x50..=0x57)
            .map(|a| PathBuf::from(format!("/sys/bus/i2c/devices/{num}-{a:04x}")))
            .filter(|p| {
                let drv = std::fs::read_to_string(p.join("name")).unwrap_or_default();
                matches!(drv.trim(), "ee1004" | "spd" | "spd5118" | "eeprom" | "at24")
            })
            .collect();
        if !spd.is_empty() {
            out.push(Bus { dev: PathBuf::from("/dev").join(&n), name, spd });
        }
    }
    out
}

pub struct Smbus {
    file: File,
    addr: Option<u8>,
}

impl Smbus {
    pub fn open(dev: &Path) -> io::Result<Smbus> {
        Ok(Smbus { file: OpenOptions::new().read(true).write(true).open(dev)?, addr: None })
    }

    fn select(&mut self, addr: u8) -> io::Result<()> {
        if self.addr != Some(addr) {
            // plain I2C_SLAVE, never FORCE: addresses a kernel driver owns (SPD) stay off limits
            // SAFETY: ioctl with an integer argument on an open i2c-dev file
            if unsafe { libc::ioctl(self.file.as_raw_fd(), I2C_SLAVE as _, addr as libc::c_ulong) } < 0 {
                return Err(io::Error::last_os_error());
            }
            self.addr = Some(addr);
        }
        Ok(())
    }

    fn xfer(&mut self, addr: u8, rw: u8, command: u8, size: u32, data: &mut [u8; 34]) -> io::Result<()> {
        self.select(addr)?;
        let mut args = Args { read_write: rw, command, size, data };
        // SAFETY: args and the buffer it points to live across the call
        if unsafe { libc::ioctl(self.file.as_raw_fd(), I2C_SMBUS as _, &mut args) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// "Receive byte": is anything at `addr`?
    pub fn read_byte(&mut self, addr: u8) -> io::Result<u8> {
        let mut d = [0u8; 34];
        self.xfer(addr, READ, 0, BYTE, &mut d)?;
        Ok(d[0])
    }

    pub fn read_byte_data(&mut self, addr: u8, cmd: u8) -> io::Result<u8> {
        let mut d = [0u8; 34];
        self.xfer(addr, READ, cmd, BYTE_DATA, &mut d)?;
        Ok(d[0])
    }

    pub fn write_byte_data(&mut self, addr: u8, cmd: u8, v: u8) -> io::Result<()> {
        let mut d = [0u8; 34];
        d[0] = v;
        self.xfer(addr, WRITE, cmd, BYTE_DATA, &mut d)
    }

    pub fn write_word_data(&mut self, addr: u8, cmd: u8, v: u16) -> io::Result<()> {
        let mut d = [0u8; 34];
        d[..2].copy_from_slice(&v.to_le_bytes());
        self.xfer(addr, WRITE, cmd, WORD_DATA, &mut d)
    }

    pub fn write_block_data(&mut self, addr: u8, cmd: u8, data: &[u8]) -> io::Result<()> {
        let mut d = [0u8; 34];
        let n = data.len().min(32);
        d[0] = n as u8;
        d[1..=n].copy_from_slice(&data[..n]);
        self.xfer(addr, WRITE, cmd, BLOCK_DATA, &mut d)
    }
}
