# Choosing the desktop (Personalization > Desktop)

Shown only when the `zohara-compositor` package is installed (`/usr/share/wayland-sessions/zohara.desktop`). Choosing
runs `zohara-settings --use-desktop plasma|zohara` through the administrator prompt. That root helper changes the
`Session=` line of automatic sign-in (`/etc/sddm.conf`, `/etc/sddm.conf.d/*.conf`, section `[Autologin]`) and the
sign-in screen's remembered session (`/var/lib/sddm/state.conf`, section `[Last]`). It refuses when the chosen session is
not installed, writes through a new file beside the old one, and never follows links.

The sign-in screen's memory cannot be read without the administrator, so the page shows automatic sign-in's choice (only
when a user is named for it), else the desktop in use, and applies on a button press, also when nothing seems to change.

Turning on automatic sign-in (Accounts) now names the desktop in use, not always Plasma.

Tested 2026-11-30 in the VM: Plasma to Zohara through the page, sign-in starts Zohara; the page opened inside Zohara
switches back to Plasma. The VM does not ask for a password (its rules allow `tester`), so the password prompt itself is
not tested. 6 unit tests on the file changes.
