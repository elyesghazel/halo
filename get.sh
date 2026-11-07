#!/bin/sh
# Install or update halo:
#
#   curl -fsSL https://raw.githubusercontent.com/elyesghazel/halo/main/get.sh | sh
#
# Builds it with cargo into ~/.local/bin (installs GTK 4 and Rust first on Arch, tells you the
# command elsewhere), then runs `halo setup`: device access (asks for your password once),
# launcher entry, start with the desktop. Run it again to update.
#
#   … | sh -s -- --uninstall      remove halo (your config stays)
#   … | sh -s -- --no-setup       install only
set -eu

REPO="elyesghazel/halo"
ROOT="${HALO_ROOT:-$HOME/.local}"

say() { printf '\033[1;38;2;180;190;254m❯\033[0m %s\n' "$*"; }
die() { printf '\033[38;2;243;139;168m✗\033[0m %s\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }

setup=yes
action=install
for arg in "$@"; do
    case "$arg" in
        --uninstall) action=uninstall ;;
        --no-setup) setup=no ;;
        *) die "unknown option $arg" ;;
    esac
done

if [ "$action" = uninstall ]; then
    has halo && halo quit 2>/dev/null || true
    rm -f "$ROOT/bin/halo"
    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    conf="${XDG_CONFIG_HOME:-$HOME/.config}"
    rm -f "$data/applications/ch.elyesghazel.halo.desktop" "$data/icons/hicolor/scalable/apps/halo.svg" \
          "$conf/autostart/ch.elyesghazel.halo.desktop" "$conf/hypr/halo-setup.lua"
    for f in "$conf/hypr/hyprland.lua" "$conf/hypr/hyprland.conf"; do
        [ -f "$f" ] && sed -i '/^pcall(require, "halo-setup")$/d; /^exec-once = .*halo --background$/d' "$f"
    done
    if [ -f /etc/udev/rules.d/60-halo.rules ]; then
        say "removing the device access rule (asks for your password)"
        if has pkexec; then pkexec rm -f /etc/udev/rules.d/60-halo.rules /etc/modules-load.d/halo.conf; else sudo rm -f /etc/udev/rules.d/60-halo.rules /etc/modules-load.d/halo.conf; fi
    fi
    say "halo removed. Your settings are still in $conf/halo"
    exit 0
fi

[ "$(uname -s)" = Linux ] || die "halo is for Linux"

SUDO=""
[ "$(id -u)" = 0 ] || SUDO="sudo"

libs_ok() { has pkg-config && pkg-config --atleast-version=4.14 gtk4; }

if ! libs_ok || ! has cargo; then
    if has pacman; then
        pkgs="gtk4 pkgconf base-devel"
        has cargo || pkgs="$pkgs rust"
        say "installing $pkgs"
        $SUDO pacman -S --needed --noconfirm $pkgs
    elif ! libs_ok; then
        if has dnf; then cmd="sudo dnf install gtk4-devel gcc"
        elif has apt-get; then cmd="sudo apt install libgtk-4-dev pkg-config build-essential"
        elif has zypper; then cmd="sudo zypper install gtk4-devel gcc"
        else cmd="your package manager: GTK 4.14+ with its development files"
        fi
        die "halo needs GTK 4.14+. Install it with:
    $cmd
then run this again."
    fi
    has cargo || die "halo is built with Rust. Install it from https://rustup.rs, then run this again."
fi

say "building halo (a minute or two the first time)"
cargo install --locked --force --quiet --git "https://github.com/$REPO" --root "$ROOT" halo

bin="$ROOT/bin/halo"
case ":$PATH:" in
    *":$ROOT/bin:"*) ;;
    *) say "note: $ROOT/bin isn't on your PATH; setup uses the full path" ;;
esac

# a running halo keeps the old binary; restart it in the background
if "$bin" quit 2>/dev/null; then
    sleep 1
    restart=yes
else
    restart=no
fi
if [ "$setup" = yes ]; then
    "$bin" setup
fi
if [ "$restart" = yes ]; then
    nohup "$bin" --background >/dev/null 2>&1 &
    say "updated, halo restarted"
fi
say "done. Open Halo from your launcher, or run: halo"
