#!/bin/sh
# Makes the Arch container of tests.yml ready: the same Arch day as build.yml, what a build needs, and the packages named.
# usage: tests/ci-install.sh [PACKAGE...]
set -eu
D=$(curl -fsSL https://raw.githubusercontent.com/Zohaib8090/zohara-pipeline/main/manifest.json | sed -n 's/.*"approved_date": *"\([0-9/]*\)".*/\1/p')
[ -n "$D" ] || { echo "::error::could not read approved_date from zohara-pipeline"; exit 1; }
echo "Server = https://archive.archlinux.org/repos/$D/\$repo/os/\$arch" > /etc/pacman.d/mirrorlist
retry() { n=0; until "$@"; do n=$((n + 1)); [ "$n" -ge 5 ] && return 1; echo "::warning::download failed, trying again ($n/5)"; sleep 20; done; }
retry pacman -Syuu --noconfirm
retry pacman -S --noconfirm --needed base-devel git rust gtk4 libadwaita dbus pkgconf "$@"
