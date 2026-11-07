//! Getting halo going on a new machine: device access (one udev rule, one password prompt),
//! starting with the desktop, and an entry in the app launcher.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::devices;

pub const RULES: &str = "/etc/udev/rules.d/60-halo.rules";
const ICON: &str = include_str!("../assets/halo.svg");

/// Where a distro package puts the same rule.
pub const PACKAGED_RULES: &str = "/usr/lib/udev/rules.d/60-halo.rules";

/// The rule is there and up to date: written by `halo setup`, or shipped by a package.
pub fn access_installed() -> bool {
    [RULES, PACKAGED_RULES].iter().any(|p| std::fs::read_to_string(p).is_ok_and(|s| s == devices::udev_rules()))
}

/// An older halo wrote the rule; this one needs a newer version of it. (A package's rule gets
/// updated with the package.)
pub fn access_outdated() -> bool {
    std::path::Path::new(RULES).exists() && !access_installed()
}

/// The launcher entry, as `halo setup` writes it and packages ship it.
pub fn desktop_entry(exe: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Halo\nGenericName=RGB lighting\nComment=Colors for your fans, cooler, strips and mainboard\n\
         Exec={exe}\nIcon=halo\nTerminal=false\nCategories=Settings;HardwareSettings;\nKeywords=rgb;led;lighting;fans;corsair;nzxt;aura;openrgb;\n\
         StartupWMClass={id}\n",
        id = crate::APP_ID
    )
}

/// Writes the udev rule as root (pkexec asks for the password) and applies it right away.
pub fn install_access() -> Result<(), String> {
    let script = format!(
        "cat > {RULES} && echo i2c-dev > /etc/modules-load.d/halo.conf && (modprobe i2c-dev || true) && udevadm control --reload-rules && udevadm trigger --subsystem-match=hidraw --subsystem-match=usb --subsystem-match=i2c-dev --action=change && udevadm settle -t 5"
    );
    let (cmd, args): (&str, Vec<&str>) = if unsafe { libc::geteuid() } == 0 {
        ("sh", vec!["-c", &script])
    } else if which("pkexec").is_some() {
        ("pkexec", vec!["sh", "-c", &script])
    } else {
        ("sudo", vec!["sh", "-c", &script])
    };
    let mut child = Command::new(cmd)
        .args(&args)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't run {cmd}: {e}"))?;
    child.stdin.take().unwrap().write_all(devices::udev_rules().as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) if cmd == "pkexec" => Err("cancelled".into()),
        _ => {
            let e = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if e.is_empty() { "failed".into() } else { e })
        }
    }
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?.to_str()?.split(':').map(|d| PathBuf::from(d).join(name)).find(|p| p.is_file())
}

/// The bare name when `halo` on PATH is this binary, else the full path.
fn exec_name() -> String {
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    match (which("halo").and_then(|p| p.canonicalize().ok()), &me) {
        (Some(a), Some(b)) if &a == b => "halo".into(),
        _ => me.map(|p| p.display().to_string()).unwrap_or_else(|| "halo".into()),
    }
}

fn data() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".local/share"))
}

fn config_home() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config"))
}

fn xdg_autostart() -> PathBuf {
    config_home().join("autostart").join(format!("{}.desktop", crate::APP_ID))
}

fn hypr() -> PathBuf {
    config_home().join("hypr")
}

const HYPR_OWN: &str = "halo-setup";

/// Adds halo to the launcher (with its icon).
pub fn install_launcher() -> Result<(), String> {
    // a package already put one in /usr/share
    if std::path::Path::new("/usr/share/applications").join(format!("{}.desktop", crate::APP_ID)).exists() {
        return Ok(());
    }
    let entry = desktop_entry(&exec_name());
    let apps = data().join("applications");
    let icons = data().join("icons/hicolor/scalable/apps");
    std::fs::create_dir_all(&apps).and_then(|_| std::fs::create_dir_all(&icons)).map_err(|e| e.to_string())?;
    std::fs::write(apps.join(format!("{}.desktop", crate::APP_ID)), entry).map_err(|e| e.to_string())?;
    std::fs::write(icons.join("halo.svg"), ICON).map_err(|e| e.to_string())
}

pub fn autostart() -> bool {
    xdg_autostart().exists() || hypr_autostart_line().is_some_and(|(file, line)| std::fs::read_to_string(file).is_ok_and(|s| s.contains(&line)))
}

/// Where Hyprland gets told to start halo, if this is a Hyprland setup: (file, line in it).
fn hypr_autostart_line() -> Option<(PathBuf, String)> {
    let dir = hypr();
    if dir.join("hyprland.lua").exists() {
        Some((dir.join("hyprland.lua"), format!("pcall(require, \"{HYPR_OWN}\")")))
    } else if dir.join("hyprland.conf").exists() {
        Some((dir.join("hyprland.conf"), format!("exec-once = {} --background", exec_name())))
    } else {
        None
    }
}

/// Starts halo (without a window) when you log in: an XDG autostart entry for GNOME, KDE and
/// friends, and a line in the Hyprland config when there is one. Starting twice is harmless.
pub fn set_autostart(on: bool) -> Result<(), String> {
    let exe = exec_name();
    let xdg = xdg_autostart();
    let lua_own = hypr().join(format!("{HYPR_OWN}.lua"));
    if on {
        std::fs::create_dir_all(xdg.parent().unwrap()).map_err(|e| e.to_string())?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Halo\nComment=Keeps your RGB lighting going\nExec={exe} --background\nIcon=halo\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
        );
        std::fs::write(&xdg, entry).map_err(|e| e.to_string())?;
        if let Some((file, line)) = hypr_autostart_line() {
            if file.extension().is_some_and(|e| e == "lua") {
                let own = format!(
                    "-- Written by halo (Setup > Start with the desktop). Starts it in the background.\n\
                     hl.on(\"hyprland.start\", function()\n    hl.exec_cmd(\"{exe} --background\")\nend)\n"
                );
                std::fs::write(&lua_own, own).map_err(|e| e.to_string())?;
            }
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            if !text.lines().any(|l| l.trim() == line) {
                let sep = if text.ends_with('\n') || text.is_empty() { "" } else { "\n" };
                std::fs::write(&file, format!("{text}{sep}{line}\n")).map_err(|e| e.to_string())?;
            }
        }
    } else {
        let _ = std::fs::remove_file(&xdg);
        let _ = std::fs::remove_file(&lua_own);
        if let Some((file, line)) = hypr_autostart_line() {
            if let Ok(text) = std::fs::read_to_string(&file) {
                let kept: Vec<&str> = text.lines().filter(|l| l.trim() != line && !(l.starts_with("exec-once") && l.contains("halo --background"))).collect();
                let mut out = kept.join("\n");
                out.push('\n');
                if out != text {
                    std::fs::write(&file, out).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}

/// `halo setup`: everything at once, from a terminal.
pub fn run_cli() -> i32 {
    let say = |s: &str| println!("\x1b[1;38;2;180;190;254m❯\x1b[0m {s}");
    if access_installed() {
        say("device access: already set up");
    } else {
        say("device access: installing a udev rule (asks for your password)");
        if let Err(e) = install_access() {
            eprintln!("  couldn't: {e}");
            return 1;
        }
    }
    match install_launcher() {
        Ok(()) => say("added Halo to your app launcher"),
        Err(e) => eprintln!("  launcher entry: {e}"),
    }
    match set_autostart(true) {
        Ok(()) => say("starts in the background when you log in"),
        Err(e) => eprintln!("  autostart: {e}"),
    }
    say("done. Open Halo from your launcher, or run: halo");
    0
}

#[cfg(test)]
mod tests {
    /// packaging/ holds copies for distro packages and the release tarball; they must match.
    #[test]
    fn packaged_files_match() {
        assert_eq!(include_str!("../packaging/60-halo.rules"), crate::devices::udev_rules(), "run: cargo run -- udev-rules > packaging/60-halo.rules");
        assert_eq!(include_str!("../packaging/ch.elyesghazel.halo.desktop"), super::desktop_entry("halo"));
    }
}
