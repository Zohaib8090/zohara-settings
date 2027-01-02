# Maintainer: Zohara OS Team <https://github.com/Zohaib8090/zohara>
# PKGBUILD for zohara-settings
#
# This file is used by the GitHub Actions workflow (.github/workflows/build.yml)
# to package the freshly-compiled binary into a proper Arch package suitable
# for `pacman -Syu` from the [zohara-stable] / [zohara-beta] / [zohara-alpha]
# repos hosted at https://github.com/Zohaib8090/zohara-packages/releases.
#
# Local install (for testing): makepkg -si
# CI: the workflow runs `makepkg --nocheck` and uploads the .pkg.tar.zst.

pkgname=zohara-settings
# Version: pkgver is the Zohara release in VERSION; pkgrel is the date and time of the build (UTC), so it shows as
# 1.2.0-202701010600. Change VERSION only after that release has gone to stable.
pkgver=${_PKGVER:-$(cat "$startdir/VERSION")}
pkgrel=${_PKGREL:-1}
pkgdesc="Zohara OS system settings application (GTK4 + libadwaita)"
arch=('x86_64')
url="https://github.com/Zohaib8090/zohara-settings"
license=('GPL-3.0-or-later')
depends=(
  # the Wi-Fi channel and power rules each country allows (was missing from installs)
  'wireless-regdb'

  'gtk4'
  'libadwaita'
  'glib2'
  'dbus'
  'zohara-keyring' # Zohara's package-signing key; a new package only reaches existing machines if an installed one needs it
  'zohara-wallpapers' # the pictures in Personalization > Background
  'polkit'         # the administrator prompt for system updates
  'qt6-quick3d'    # the 3D scene of the desktop cube
  'qt6-multimedia'         # the video player of the live wallpaper
  'qt6-multimedia-ffmpeg'  # ...and the codecs it plays with
  'udisks2'        # USB drives, SD cards and external disks: list, format, rename, check, write an image
  'curl'           # downloads the signed update approval list
  'lzip'           # unpacks the ARM translation library for Android apps (Waydroid) when it is turned on
  'fakeroot'       # lets the update check use a private copy of the package lists
  # Windows programs (Gaming > Windows programs): the Windows layer and what it needs on first use, so a double-click works out of the box
  'wine'           # runs .exe files; Proton-GE (downloaded on first use) is used for games
  'winetricks'     # adds Windows parts (runtimes, fonts) to a program's Windows folder
  'wine-mono'      # Wine's own .NET: without it Wine stops to download it when a Windows folder is made
  'wine-gecko'     # Wine's own web view for old installers, for the same reason
  'cabextract'     # winetricks unpacks Microsoft downloads with it
  'libinput-tools' # the Mouse page's "Which one am I using?" listens to input devices with `libinput debug-events`
  # voice typing on every install, not only those from an ISO that carried it (it brings the model and ydotool)
  'zohara-voice'
)
makedepends=(
  'rust'
  'cargo'
  'pkgconf'
)
optdepends=(
  'ntfs-3g: format and repair NTFS drives'
  'exfatprogs: format and repair exFAT drives'
  'dosfstools: format and repair FAT32 drives'
  'libnotify: problem notifications from the background health check'
  'wl-clipboard: voice typing'
  'ydotool: voice typing types into apps instead of copying'
  'networkmanager: Network settings page'
  'bluez: Bluetooth settings page'
  'upower: Power settings page'
)
# !strip: keep function names so a coredump (coredumpctl) has a readable backtrace.
options=(!debug !strip)
install=zohara-settings.install
provides=('zohara-settings')
conflicts=('zohara-settings-git')

# Source: the workflow has already cloned this repo at $srcdir. The binary
# is prebuilt at ../target/release/zohara-settings so we don't re-cargo here
# (the workflow does that with proper caching).
backup=('etc/pam.d/kde')
source=()
sha256sums=()

build() {
  # Build happens in the workflow before makepkg is invoked; this stub is
  # here so makepkg's tarball-extraction step doesn't fail when there are
  # no sources.
  if [ ! -f "$startdir/target/release/zohara-settings" ]; then
    echo "ERROR: prebuilt binary not found at $startdir/target/release/zohara-settings"
    echo "The workflow is supposed to cargo build --release before running makepkg."
    return 1
  fi
}

package() {
  # Binary. startdir is the dir makepkg was invoked from (the workflow's
  # workspace root), where the prebuilt binary and the data/ directory live.
  install -Dm755 "$startdir/target/release/zohara-settings" \
    "$pkgdir/usr/bin/zohara-settings"

  # App icon: zohara-settings.desktop's Icon=zohara-settings resolves to
  # this, in the hicolor theme's standard scalable/apps location.
  install -Dm644 "$startdir/data/icons/scalable/apps/zohara-settings.svg" \
    "$pkgdir/usr/share/icons/hicolor/scalable/apps/zohara-settings.svg"

  # The Zohara logo for the start button (the hicolor theme is the fallback every icon set can see), and the
  # autostart that points the start menu at it once.
  install -Dm644 "$startdir/data/icons/scalable/apps/zohara-start.svg" \
    "$pkgdir/usr/share/icons/hicolor/scalable/apps/zohara-start.svg"
  # The Zohara Link and Zohara Agent icons for the sidebar and the page titles. Own names, so they never clash with the files
  # the zohara-link and zohara-agent packages install.
  for n in agent link; do
    install -Dm644 "$startdir/data/icons/scalable/apps/zohara-settings-$n.svg" \
      "$pkgdir/usr/share/icons/hicolor/scalable/apps/zohara-settings-$n.svg"
  done
  install -Dm644 "$startdir/data/zohara-branding.desktop" "$pkgdir/etc/xdg/autostart/zohara-branding.desktop"
  # the round-button window decoration
  (cd "$startdir/data/kwin/decorations/kwin4_decoration_qml_zohara" && find . -type f -print0) | while IFS= read -r -d '' f; do
    install -Dm644 "$startdir/data/kwin/decorations/kwin4_decoration_qml_zohara/$f" "$pkgdir/usr/share/kwin/decorations/kwin4_decoration_qml_zohara/${f#./}"
  done

  # Zohara Cube: the 3D desktop cube, a QML-only KWin effect (no compiling). KDE's own layout: metadata.json at the root.
  # The same files live in ~/Documents/zohara-cube (the development home); this is the copy that ships.
  (cd "$startdir/data/cube-effect" && find . -type f -print0) | while IFS= read -r -d '' f; do
    install -Dm644 "$startdir/data/cube-effect/$f" "$pkgdir/usr/share/kwin/effects/zoharacube/${f#./}"
  done
  # Dynamic desktops: a KWin script (JavaScript, nothing to compile). Settings > Personalization > Desktops.
  (cd "$startdir/data/dynamic-desktops" && find . -type f -print0) | while IFS= read -r -d '' f; do
    install -Dm644 "$startdir/data/dynamic-desktops/$f" "$pkgdir/usr/share/kwin/scripts/zoharadynamicdesktops/${f#./}"
  done
  # Live wallpaper: a small Plasma wallpaper plugin that loops a video (QML only). Settings > Personalization > Background.
  (cd "$startdir/data/live-wallpaper" && find . -type f -print0) | while IFS= read -r -d '' f; do
    install -Dm644 "$startdir/data/live-wallpaper/$f" "$pkgdir/usr/share/plasma/wallpapers/org.zohara.livewallpaper/${f#./}"
  done
  # The lock screen must not lock the account out when it wakes from sleep (see the comments inside the file).
  install -Dm644 "$startdir/data/pam-kde" "$pkgdir/etc/pam.d/kde"
  install -Dm644 "$startdir/data/zohara-wallet-default.desktop" "$pkgdir/etc/xdg/autostart/zohara-wallet-default.desktop"
  install -Dm644 "$startdir/data/zohara-wallet-check.desktop" "$pkgdir/etc/xdg/autostart/zohara-wallet-check.desktop"

  # The terminal banner logo (copied over the ISO's old one by the install hook on machines installed earlier).
  install -Dm644 "$startdir/data/zohara-logo.txt" "$pkgdir/usr/share/zohara/zohara-logo.txt"

  # The boot screen: Zohara's own Plymouth theme (the stock spinner with the Zohara logo). A theme of our own, because the
  # plymouth package owns the spinner's files and put the Arch logo back at every update.
  (cd "$startdir/data/plymouth-zohara" && find . -type f -print0) | while IFS= read -r -d '' f; do
    install -Dm644 "$startdir/data/plymouth-zohara/$f" "$pkgdir/usr/share/plymouth/themes/zohara-splash/${f#./}"
  done

  # Android apps (Waydroid): the helper and its two root services (docs/WAYDROID-ARM-AND-ROOT.md). The first runs before every
  # container start (offline, quick); the second only does something when ARM support was turned on in Settings.
  install -Dm755 "$startdir/data/zohara-waydroid-fix" "$pkgdir/usr/lib/zohara/zohara-waydroid-fix"
  install -Dm644 "$startdir/data/zohara-waydroid-fix.service" "$pkgdir/usr/lib/systemd/system/zohara-waydroid-fix.service"
  install -Dm644 "$startdir/data/zohara-waydroid-arm.service" "$pkgdir/usr/lib/systemd/system/zohara-waydroid-arm.service"
  install -Dm644 "$startdir/docs/WAYDROID-ARM-AND-ROOT.md" "$pkgdir/usr/share/doc/zohara-settings/WAYDROID-ARM-AND-ROOT.md"

  # Opening an Android app from the menu in one step: the launcher and the user path unit that points Waydroid's menu entries at it.
  install -Dm755 "$startdir/data/zohara-android-launch" "$pkgdir/usr/lib/zohara/zohara-android-launch"
  install -Dm755 "$startdir/data/zohara-android-menu" "$pkgdir/usr/lib/zohara/zohara-android-menu"
  install -Dm644 "$startdir/data/zohara-android-menu.path" "$pkgdir/usr/lib/systemd/user/zohara-android-menu.path"
  install -Dm644 "$startdir/data/zohara-android-menu.service" "$pkgdir/usr/lib/systemd/user/zohara-android-menu.service"

  # The login lock that gets stricter when it is abused (docs/LOGIN-LOCK.md): the helper PAM calls, the installer that puts it into
  # system-auth, and the pacman hook that puts it back after each update of pambase (which owns that file).
  install -Dm755 "$startdir/data/zohara-faillock-policy" "$pkgdir/usr/lib/zohara/zohara-faillock-policy"
  install -Dm755 "$startdir/data/zohara-faillock-install" "$pkgdir/usr/lib/zohara/zohara-faillock-install"
  install -Dm644 "$startdir/data/hooks/zohara-faillock.hook" "$pkgdir/usr/share/libalpm/hooks/zohara-faillock.hook"
  install -Dm644 "$startdir/docs/LOGIN-LOCK.md" "$pkgdir/usr/share/doc/zohara-settings/LOGIN-LOCK.md"

  # The equalizer's service (started and enabled per user by Settings > Sound > Equalizer, not by default).
  install -Dm644 "$startdir/data/zohara-equalizer.service" "$pkgdir/usr/lib/systemd/user/zohara-equalizer.service"

  # High contrast colour scheme for Accessibility > High contrast (this Plasma ships none).
  install -Dm644 "$startdir/data/color-schemes/ZoharaHighContrast.colors" "$pkgdir/usr/share/color-schemes/ZoharaHighContrast.colors"

  # The programs Zohara recommends after a computer was set up (Zohara Update offers the missing ones).
  install -Dm644 "$startdir/data/recommended.json" "$pkgdir/usr/share/zohara/recommended.json"

  # Desktop entry
  install -Dm644 "$startdir/data/zohara-settings.desktop" \
    "$pkgdir/usr/share/applications/zohara-settings.desktop"

  # Windows programs open with Zohara by default (Proton-GE or Wine; the switch is in Settings > Gaming).
  install -Dm644 "$startdir/data/zohara-windows.desktop" "$pkgdir/usr/share/applications/zohara-windows.desktop"
  install -Dm644 "$startdir/data/zohara-windows-servicemenu.desktop" "$pkgdir/usr/share/kio/servicemenus/zohara-windows.desktop"
  install -Dm644 "$startdir/data/zohara-archive-servicemenu.desktop" "$pkgdir/usr/share/kio/servicemenus/zohara-archive.desktop"
  install -Dm644 "$startdir/data/zohara-mimeapps.list" "$pkgdir/usr/share/applications/mimeapps.list"

  # Optional systemd user service (used by some distros for dbus activation)
  if [ -f "$startdir/data/zohara-settings.service" ]; then
    install -Dm644 "$startdir/data/zohara-settings.service" \
      "$pkgdir/usr/lib/systemd/user/zohara-settings.service"
  fi

  # Background health check (enabled per user by the ISO, or with
  # `systemctl --user enable --now zohara-settings-health.timer`).
  install -Dm644 "$startdir/data/zohara-settings-health.service"     "$pkgdir/usr/lib/systemd/user/zohara-settings-health.service"
  install -Dm644 "$startdir/data/zohara-settings-health.timer"     "$pkgdir/usr/lib/systemd/user/zohara-settings-health.timer"

  # Background check for system updates (notification only; turned on for every user by zohara-settings.install).
  install -Dm644 "$startdir/data/zohara-settings-update-check.service" "$pkgdir/usr/lib/systemd/user/zohara-settings-update-check.service"
  install -Dm644 "$startdir/data/zohara-settings-update-check.timer" "$pkgdir/usr/lib/systemd/user/zohara-settings-update-check.timer"

  # Automatic time zone (turned on for every user by zohara-settings.install) and the polkit rule that lets it run without a password.
  install -Dm644 "$startdir/data/zohara-settings-timezone.service" "$pkgdir/usr/lib/systemd/user/zohara-settings-timezone.service"
  install -Dm644 "$startdir/data/zohara-settings-timezone.timer" "$pkgdir/usr/lib/systemd/user/zohara-settings-timezone.timer"
  install -Dm644 "$startdir/data/50-zohara-timezone.rules" "$pkgdir/usr/share/polkit-1/rules.d/50-zohara-timezone.rules"

  # On-screen keyboard button for the taskbar, and the first-login setup that adds it on a touch screen computer.
  install -Dm644 "$startdir/data/zohara-keyboard.desktop" "$pkgdir/usr/share/applications/zohara-keyboard.desktop"
  install -Dm644 "$startdir/data/zohara-touch-setup.desktop" "$pkgdir/etc/xdg/autostart/zohara-touch-setup.desktop"

  # After sleep, if the Wi-Fi chip did not wake up, reload its driver (does nothing when Wi-Fi is fine).
  install -Dm755 "$startdir/data/zohara-wifi-resume" "$pkgdir/usr/lib/systemd/system-sleep/zohara-wifi-resume"

  # Voice typing (Meta+H). kglobalaccel picks up the default shortcut from
  # desktop files linked into its own directory.
  install -Dm644 "$startdir/data/zohara-dictation.desktop"     "$pkgdir/usr/share/applications/zohara-dictation.desktop"
  install -d "$pkgdir/usr/share/kglobalaccel"
  ln -s /usr/share/applications/zohara-dictation.desktop     "$pkgdir/usr/share/kglobalaccel/zohara-dictation.desktop"

  # Tray indicators for microphone / camera / location use (autostarted).
  install -Dm644 "$startdir/data/zohara-privacy-indicator.desktop" \
    "$pkgdir/etc/xdg/autostart/zohara-privacy-indicator.desktop"

  # How many computers use Zohara OS: at most one download a day of a fixed file, no personal data (docs/ACTIVE-COUNT.md).
  install -Dm755 "$startdir/data/zohara-active-count" "$pkgdir/usr/lib/zohara/zohara-active-count"
  install -Dm644 "$startdir/data/zohara-active-count.service" "$pkgdir/usr/lib/systemd/system/zohara-active-count.service"
  install -Dm644 "$startdir/data/zohara-active-count.timer" "$pkgdir/usr/lib/systemd/system/zohara-active-count.timer"
  install -Dm644 "$startdir/docs/ACTIVE-COUNT.md" "$pkgdir/usr/share/doc/zohara-settings/ACTIVE-COUNT.md"

  # Cinnamon and Xfce: this app stands in for their settings programs (docs/EVERY-DESKTOP.md). Their own files are not touched.
  sh "$startdir/data/desktop-settings/install-files" "$pkgdir"
  install -Dm644 "$startdir/docs/EVERY-DESKTOP.md" "$pkgdir/usr/share/doc/zohara-settings/EVERY-DESKTOP.md"

  # License
  if [ -f "$startdir/LICENSE" ]; then
    install -Dm644 "$startdir/LICENSE" "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  fi
}
