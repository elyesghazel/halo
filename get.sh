#!/bin/sh
# Install or update halo:
#
#   curl -fsSL https://raw.githubusercontent.com/elyesghazel/halo/main/get.sh | sh
#
# Downloads the ready-built halo from the latest GitHub release into ~/.local/bin (installs
# GTK 4 first if it's missing), or builds it with cargo when there's no build for this machine.
# Then `halo setup`: device access (one password prompt), launcher entry, start with the
# desktop. Run it again to update.
#
#   … | sh -s -- --uninstall      remove halo (your config stays)
#   … | sh -s -- --no-setup       install only
#   … | sh -s -- --source         build from source instead of downloading
set -eu

REPO="elyesghazel/halo"
ROOT="${HALO_ROOT:-$HOME/.local}"

say() { printf '\033[1;38;2;180;190;254m❯\033[0m %s\n' "$*"; }
die() { printf '\033[38;2;243;139;168m✗\033[0m %s\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }

setup=yes
action=install
source=no
for arg in "$@"; do
    case "$arg" in
        --uninstall) action=uninstall ;;
        --no-setup) setup=no ;;
        --source) source=yes ;;
        *) die "unknown option $arg" ;;
    esac
done

root() {
    if [ "$(id -u)" = 0 ]; then "$@"
    elif has sudo; then sudo "$@"
    elif has pkexec; then pkexec "$@"
    else die "need root for: $*"
    fi
}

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
    if [ -f /etc/udev/rules.d/60-halo.rules ] || [ -f /etc/modules-load.d/halo.conf ]; then
        say "removing the device access rule (asks for your password)"
        root rm -f /etc/udev/rules.d/60-halo.rules /etc/modules-load.d/halo.conf
    fi
    say "halo removed. Your settings are still in $conf/halo"
    exit 0
fi

[ "$(uname -s)" = Linux ] || die "halo is for Linux"
has curl || die "needs curl"

# GTK 4.14 or newer, as the program needs it at run time (version from the library's file name)
gtk_ok() {
    for f in /usr/lib*/libgtk-4.so.1.* /usr/lib/*/libgtk-4.so.1.* /usr/lib64/libgtk-4.so.1.*; do
        [ -e "$f" ] || continue
        minor=$(printf '%s' "$f" | sed -n 's/.*libgtk-4\.so\.1\.\([0-9]*\)\..*/\1/p')
        [ -n "$minor" ] && [ "$minor" -ge 1400 ] && return 0
    done
    return 1
}

install_gtk() {
    dev=$1   # "yes": with the files needed to build
    if has pacman; then
        pkgs="gtk4"
        [ "$dev" = yes ] && pkgs="gtk4 pkgconf base-devel"
        say "installing $pkgs (asks for your password)"
        # stale package lists: a full upgrade, never a partial -Sy
        root pacman -S --needed --noconfirm $pkgs || root pacman -Syu --needed --noconfirm $pkgs
    elif has apt-get; then
        pkgs="libgtk-4-1"
        [ "$dev" = yes ] && pkgs="libgtk-4-dev pkg-config build-essential"
        say "installing $pkgs (asks for your password)"
        root apt-get install -y $pkgs || { root apt-get update && root apt-get install -y $pkgs; }
    elif has dnf; then
        pkgs="gtk4"
        [ "$dev" = yes ] && pkgs="gtk4-devel gcc"
        say "installing $pkgs (asks for your password)"
        root dnf install -y $pkgs
    elif has zypper; then
        pkgs="libgtk-4-1"
        [ "$dev" = yes ] && pkgs="gtk4-devel gcc"
        say "installing $pkgs (asks for your password)"
        root zypper install -y $pkgs
    else
        die "halo needs GTK 4.14 or newer. Install it with your package manager, then run this again."
    fi
}

bin="$ROOT/bin/halo"
mkdir -p "$ROOT/bin"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

got=no
if [ "$source" = no ] && [ "$(uname -m)" = x86_64 ]; then
    say "downloading halo"
    url="${HALO_URL:-https://github.com/$REPO/releases/latest/download/halo-x86_64-linux.tar.gz}"
    if curl -fsSL "$url" -o "$tmp/halo.tar.gz" && curl -fsSL "$url.sha256" -o "$tmp/halo.tar.gz.sha256"; then
        (cd "$tmp" && sed 's/ .*/  halo.tar.gz/' halo.tar.gz.sha256 | sha256sum -c --quiet) || die "the download is damaged; try again"
        tar xzf "$tmp/halo.tar.gz" -C "$tmp"
        gtk_ok || install_gtk no
        # a distro older than the build (glibc) can't run it: build instead
        if "$tmp/halo-x86_64-linux/halo" --version >/dev/null 2>&1; then
            got=yes
        else
            say "the ready-built halo doesn't run on this system; building it instead"
        fi
    else
        say "no ready-built halo to download; building it instead"
    fi
fi

if [ "$got" = no ]; then
    if ! (has pkg-config && pkg-config --atleast-version=4.14 gtk4); then
        install_gtk yes
    fi
    if ! has cargo; then
        if has pacman; then
            root pacman -S --needed --noconfirm rust || root pacman -Syu --needed --noconfirm rust
        else
            die "building halo needs Rust. Install it from https://rustup.rs, then run this again."
        fi
    fi
    say "building halo (a minute or two the first time)"
    cargo install --locked --force --quiet --git "https://github.com/$REPO" --root "$tmp/build" halo
    mkdir -p "$tmp/halo-x86_64-linux"
    cp "$tmp/build/bin/halo" "$tmp/halo-x86_64-linux/halo"
fi

# a running halo keeps the old binary; stop it and start the new one after
if [ -x "$bin" ] && "$bin" quit 2>/dev/null; then
    sleep 1
    restart=yes
else
    restart=no
fi
install -m755 "$tmp/halo-x86_64-linux/halo" "$bin"

case ":$PATH:" in
    *":$ROOT/bin:"*) ;;
    *) say "note: $ROOT/bin isn't on your PATH; setup uses the full path" ;;
esac

if [ "$setup" = yes ]; then
    "$bin" setup
fi
if [ "$restart" = yes ]; then
    nohup "$bin" --background >/dev/null 2>&1 &
    say "updated, halo restarted"
fi
say "done. Open Halo from your launcher, or run: halo"
