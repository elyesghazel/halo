//! Fans and temperatures. Reading comes from two places: the kernel's hwmon (every fan header
//! and sensor the system knows: mainboard, GPU, Corsair, NZXT...) and halo's own drivers, which
//! can also set speeds. Speed modes are curves against a temperature, run by the engine.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub struct Temp {
    pub id: String,
    pub device: String,
    pub label: String,
    pub celsius: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fan {
    pub id: String,
    pub device: String,
    pub label: String,
    pub rpm: u32,
    /// Current duty in percent, when the device says.
    pub duty: Option<u8>,
    pub pump: bool,
    /// halo can set its speed.
    pub controllable: bool,
    /// The lowest duty halo will set.
    pub min_duty: u8,
}

/// What a kernel driver name means to a person.
fn friendly(driver: &str) -> Option<&'static str> {
    Some(match driver {
        "k10temp" | "zenpower" => "CPU",
        "coretemp" => "CPU",
        "amdgpu" => "GPU",
        "nouveau" => "GPU",
        "nvme" => "SSD",
        "corsaircpro" => "Corsair Commander PRO",
        "kraken3" | "kraken2" | "nzxtkraken3" | "x53" | "z53" | "kraken2023" => "NZXT Kraken",
        "nzxtsmart2" => "NZXT Smart Device",
        "asus_ec_sensors" | "asusec" => "Mainboard",
        "nct6775" | "nct6683" | "nct6687" | "it87" | "it8686" | "it8688" | "f71882fg" | "w83627ehf" | "asus_wmi_sensors" => "Mainboard",
        "dell_smm" | "thinkpad" | "asus" | "applesmc" => "System",
        "acpitz" => return None,
        _ => return None,
    })
}

fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_owned())
}

/// Every fan and temperature in /sys/class/hwmon, minus the drivers in `skip`.
pub fn hwmon(skip: &[&str]) -> (Vec<Fan>, Vec<Temp>) {
    let (mut fans, mut temps) = (Vec::new(), Vec::new());
    let Ok(dir) = std::fs::read_dir("/sys/class/hwmon") else { return (fans, temps) };
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut entries: Vec<_> = dir.flatten().map(|e| e.path()).collect();
    entries.sort();
    for h in entries {
        let Some(name) = read(&h.join("name")) else { continue };
        if skip.contains(&name.as_str()) {
            continue;
        }
        // several of the same chip (two NVMe drives): number them
        let n = seen.entry(name.clone()).or_default();
        *n += 1;
        let inst = if *n > 1 { format!("{name}#{n}") } else { name.clone() };
        let device = match friendly(&name) {
            Some(f) if *n > 1 => format!("{f} {n}"),
            Some(f) => f.to_owned(),
            None => name.clone(),
        };
        let Ok(files) = std::fs::read_dir(&h) else { continue };
        let mut files: Vec<String> = files.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        files.sort();
        for f in &files {
            if let Some(idx) = f.strip_prefix("fan").and_then(|r| r.strip_suffix("_input")) {
                let rpm = read(&h.join(f)).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                let label = read(&h.join(format!("fan{idx}_label"))).unwrap_or_else(|| format!("Fan {idx}"));
                let pump = label.to_lowercase().contains("pump");
                fans.push(Fan {
                    id: format!("hw:{inst}:fan{idx}"),
                    device: device.clone(),
                    label,
                    rpm,
                    duty: None,
                    pump,
                    controllable: false,
                    min_duty: 0,
                });
            }
            // only sensors people care about: not Wi-Fi cards, mouse batteries, ACPI zones
            if let Some(idx) = f.strip_prefix("temp").and_then(|r| r.strip_suffix("_input")).filter(|_| friendly(&name).is_some()) {
                let Some(mc) = read(&h.join(f)).and_then(|v| v.parse::<i64>().ok()) else { continue };
                let c = mc as f64 / 1000.0;
                // unplugged probes and nonsense
                if !(1.0..=150.0).contains(&c) {
                    continue;
                }
                let label = read(&h.join(format!("temp{idx}_label"))).unwrap_or_else(|| if idx == "1" { device.clone() } else { format!("Temp {idx}") });
                temps.push(Temp { id: format!("hw:{inst}:{label}"), device: device.clone(), label, celsius: c });
            }
        }
    }
    (fans, temps)
}

/// The temperature a sensor name stands for: "cpu", "gpu", "liquid", or an exact id.
pub fn pick<'a>(temps: &'a [Temp], sensor: &str) -> Option<&'a Temp> {
    let first = |pred: &dyn Fn(&Temp) -> bool| temps.iter().find(|t| pred(t));
    match sensor {
        "cpu" => first(&|t| t.id.starts_with("hw:k10temp:Tctl") || t.id.starts_with("hw:zenpower:Tdie"))
            .or_else(|| first(&|t| t.id.starts_with("hw:coretemp:Package")))
            .or_else(|| first(&|t| t.device == "CPU" || t.label == "CPU")),
        "gpu" => first(&|t| t.device.starts_with("GPU") && (t.label == "junction" || t.label == "edge")).or_else(|| first(&|t| t.device.starts_with("GPU"))),
        "liquid" => first(&|t| t.label.to_lowercase().contains("liquid") || t.label.to_lowercase().contains("coolant")),
        id => first(&|t| t.id == id),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Leave it to the device.
    #[default]
    Auto,
    Silent,
    Balanced,
    Performance,
    Full,
    Fixed,
}

pub const MODES: &[(Mode, &str)] = &[
    (Mode::Auto, "Auto (device decides)"),
    (Mode::Silent, "Silent"),
    (Mode::Balanced, "Balanced"),
    (Mode::Performance, "Performance"),
    (Mode::Full, "Full speed"),
    (Mode::Fixed, "Fixed"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FanCfg {
    pub mode: Mode,
    /// For `Fixed`.
    pub duty: u8,
    /// What the curve follows: "cpu", "gpu", "liquid" or a sensor id.
    pub sensor: String,
}

impl Default for FanCfg {
    fn default() -> Self {
        FanCfg { mode: Mode::Auto, duty: 60, sensor: String::new() }
    }
}

/// (°C, duty %) points.
pub fn curve(mode: Mode, pump: bool) -> &'static [(f64, f64)] {
    match (mode, pump) {
        (Mode::Silent, false) => &[(30.0, 20.0), (50.0, 30.0), (65.0, 50.0), (75.0, 70.0), (85.0, 100.0)],
        (Mode::Balanced, false) => &[(30.0, 30.0), (50.0, 40.0), (65.0, 60.0), (75.0, 80.0), (85.0, 100.0)],
        (Mode::Performance, false) => &[(30.0, 45.0), (50.0, 60.0), (65.0, 80.0), (75.0, 100.0)],
        // pumps follow the liquid, which moves in a narrow range
        (Mode::Silent, true) => &[(25.0, 50.0), (35.0, 60.0), (42.0, 80.0), (50.0, 100.0)],
        (Mode::Balanced, true) => &[(25.0, 60.0), (33.0, 70.0), (40.0, 90.0), (45.0, 100.0)],
        (Mode::Performance, true) => &[(25.0, 80.0), (35.0, 100.0)],
        _ => &[(0.0, 100.0)],
    }
}

/// Duty for a temperature on a curve, linear between points.
pub fn interpolate(points: &[(f64, f64)], t: f64) -> f64 {
    let Some(&(t0, d0)) = points.first() else { return 100.0 };
    if t <= t0 {
        return d0;
    }
    for w in points.windows(2) {
        let ((ta, da), (tb, db)) = (w[0], w[1]);
        if t <= tb {
            return da + (db - da) * (t - ta) / (tb - ta).max(0.001);
        }
    }
    points.last().unwrap().1
}

/// The default sensor for a fan: pumps follow the liquid, fans the CPU.
pub fn default_sensor(pump: bool, temps: &[Temp]) -> &'static str {
    if pump && pick(temps, "liquid").is_some() { "liquid" } else { "cpu" }
}

/// The duty a fan should run at now, or None to leave it alone.
pub fn target(cfg: &FanCfg, fan: &Fan, temps: &[Temp]) -> Option<u8> {
    let duty = match cfg.mode {
        Mode::Auto => return None,
        Mode::Full => 100.0,
        Mode::Fixed => cfg.duty as f64,
        m => {
            let sensor = if cfg.sensor.is_empty() { default_sensor(fan.pump, temps) } else { cfg.sensor.as_str() };
            match pick(temps, sensor) {
                Some(t) => interpolate(curve(m, fan.pump), t.celsius),
                // can't see the temperature: run full rather than guess low
                None => 100.0,
            }
        }
    };
    Some((duty.round() as u8).clamp(fan.min_duty, 100))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation() {
        let c = [(30.0, 20.0), (50.0, 40.0)];
        assert_eq!(interpolate(&c, 10.0), 20.0);
        assert_eq!(interpolate(&c, 40.0), 30.0);
        assert_eq!(interpolate(&c, 90.0), 40.0);
    }

    fn fan(min: u8, pump: bool) -> Fan {
        Fan { id: "x".into(), device: "d".into(), label: "l".into(), rpm: 0, duty: None, pump, controllable: true, min_duty: min }
    }

    #[test]
    fn targets() {
        let temps = vec![Temp { id: "hw:k10temp:Tctl".into(), device: "CPU".into(), label: "Tctl".into(), celsius: 50.0 }];
        let mut cfg = FanCfg { mode: Mode::Balanced, ..Default::default() };
        assert_eq!(target(&cfg, &fan(20, false), &temps), Some(40));
        cfg.mode = Mode::Fixed;
        cfg.duty = 5;
        assert_eq!(target(&cfg, &fan(20, false), &temps), Some(20));
        cfg.mode = Mode::Auto;
        assert_eq!(target(&cfg, &fan(20, false), &temps), None);
        // pump with no liquid sensor falls back to the cpu
        cfg.mode = Mode::Silent;
        assert!(target(&cfg, &fan(50, true), &temps).unwrap() >= 50);
        // no sensor at all: full speed
        assert_eq!(target(&cfg, &fan(20, false), &[]), Some(100));
    }
}
