# Zohara Update: how system updates work (Settings)

Since 2026-10-06 **Settings updates the operating system and Zohara Store updates apps.** They are two separate programs
that share no code and can be used one without the other. This page describes Settings' half.

## What each program updates

| Program | Updates | Engine |
|---|---|---|
| **Settings > Zohara Update** | the system: the kernel, Zohara's own programs, the apps Zohara ships, and (counted, not listed) the person's apps from the official Arch repositories | `src/sysupdate/` |
| **Zohara Store > Updates** | apps: the person's apps from Chaotic-AUR, Flathub, the AUR and AppImages | `zohara-store-rs/src/` (in the `zohara` repo) |

Owner's rule since 2026-12-03 (full table: `docs/APP-UPDATES.md` in the `zohara` repo; code: `src/sysupdate/ownership.rs`):
a Chaotic-AUR app the person installed is left out of the system update (`--ignore`) and not listed; a shipped app is
the system's until it is removed once; if the upgrade cannot be installed without a Store app, that app is taken along
and named. Official-repository apps are built for the approved day, so they move with the system. The shipped list is
`data/shipped-packages.txt`, a copy of the ISO's `packages.x86_64`.

## What the page does

* **Check** (on open, or the refresh button): reads the signed approval list, then asks a *private copy* of the package
  databases what is newer. Looking never changes the system.
* **Update all / Update selected**: Zohara's own packages can be updated one at a time; system packages go together.
  One administrator prompt. A restore point is saved before and after (snapper hooks).
* **Update channel**: stable, beta or alpha (`zohara-channel`); beta and alpha ask for confirmation.
* **Go back**: *Undo the last update* (from `/var/log/pacman.log` and the package cache), older versions of Zohara
  packages, and **restore points** (whole-system snapshots, Btrfs).
* **Health check** after an update (`zohara-settings --health-json`), with a banner if something looks wrong.
* **Background check**: `zohara-settings --check-updates`, run by the user timer `zohara-settings-update-check.timer`
  (every 6 hours); one desktop notification per new set of updates; skipped while updates are paused.
* Pause updates, update history and advanced options (cache cleanup) are separate rows lower on the page.
* **Pause updates** (1 to 4 weeks) writes `paused_until` (Unix seconds) to `~/.config/zohara/update-pause.json`. While it is in the
  future: the page shows a banner, and **both** background checks stay quiet, Settings' `--check-updates` and the Store's
  `zohara-store --check-updates` (read from the same file; checked on 2026-10-14: 0.025 s and nothing done when paused, a real
  check otherwise). Updating by hand is never blocked, since nothing installs by itself. The dropdown shows the active pause when the
  page is reopened; "Don't pause" ends it.

## The signed approval list (why updates are "pinned")

Machines never follow live Arch. `Zohaib8090/zohara-pipeline/manifest.json` names an **approved Arch Linux Archive day**
(`approved_date`), signed with minisign (key `E2D2009325647762`). A system update first verifies the signature, then moves
the mirror to that day (`/etc/pacman.d/mirrorlist`), then runs one full upgrade. It refuses to go backwards in time.

* The public key is **built into the program** (`data/manifest.pub`, `include_str!`), not read from a file, so it cannot be
  missing and Settings and the Store never fight over a shared file.
* The root part is `zohara-settings --pin-date MANIFEST SIGNATURE` (run through pkexec): it re-verifies everything itself
  instead of trusting the caller.
* The private check uses `pacman --disable-sandbox`: under `fakeroot` pacman's download sandbox cannot start on a real
  install (found 2026-10-06), and that sync only downloads into a private temp folder.

## Files

`src/sysupdate/{manifest,channel,updates,ui}.rs` and `mod.rs`; the page itself is `src/pages/updates.rs`; units
`data/zohara-settings-update-check.{service,timer}`; `zohara-settings.install` turns the timer on for existing machines
when Settings is upgraded (the ISO enables it in `customize_airootfs.sh`); tests in the modules and `tests/` (a throwaway
key for the signature tests).

## Verified (2026-10-06, VM on alpha)

Found a pending Settings update through the real signed-approval path, installed it from the page with the administrator
prompt (restore points before and after), "Everything is up to date" afterwards; the root helper accepted the real signed
manifest and refused a tampered one. **Not yet verified**: a full system update with many Arch packages through the page.

## Download routes (2026-11-22)

System updates are the Arch packages of an approved day, read from `archive.archlinux.org`. When a network cannot reach that one server (found on the owner's StormFiber line: the host answers ping but ports 80 and 443 time out) the update failed with only pacman timeouts. Zohara Update > **Download routes** now lets the person add more servers:

- **Snapshot server**: another server that keeps daily snapshots (`https://host/repos`, then `/YYYY/MM/DD/...`). Same approved day, tried right after the archive. No public second archive is known today; this is for a mirror the person or Zohara runs.
- **Live Arch mirror**: tried only when every snapshot route failed. It is NOT the approved day (it can hold newer packages than Zohara tested), so it is opt-in and labelled.

How it works: routes are kept in `/etc/zohara/update-routes.conf` (`dated URL` / `live URL`, https only, at most 4 of each, strictly validated when read). `sudo zohara-settings --apply-routes` (run through pkexec by the page) rewrites `/etc/pacman.d/mirrorlist` for the current pinned day with extra `Server =` lines; pacman tries them in order and skips a server that keeps failing, so the extra lines are the failover. A new approved date keeps the routes. Packages and databases stay signed by Arch, so a route cannot forge a package. Each route has a Test button (fetches the first database of the day). When the archive cannot be reached the update dialog now says so and what to do.

Not tested: on a machine where the archive is really blocked, and the page on screen.

## Plasma (X11) going away (2026-11-29)

Plasma 6.8 has no X11 session, so a later approved day removes `plasma-x11-session` and `kwin-x11`.

**Two approval lists.** `manifest.json` is read by every Settings, including older ones, which would remove X11 without saying anything. Days without `kwin-x11` therefore go only to `manifest-v2.json` (same format and key), which only Settings with this protection reads. Settings falls back to `manifest.json` when the second list does not exist (HTTP 404 only; any other error stops the check). Publish a new Settings to a channel **before** approving a day in `manifest-v2.json`.

**What a person sees** (`sysupdate/x11_gate.rs`): "going away" while X11 is installed or in use; a warning and a question before an update that removes it; and while Plasma (X11) is in use the update buttons are off, with steps and a Sign out button. Plasma (Wayland), Cinnamon and Xfce are fine; Settings can add Cinnamon or Xfce.

**The administrator script** (`updates::PINNED_ROOT_SCRIPT`) checks again on its own: it creates the package-list folder a fresh install lacks, keeps a spare copy of Plasma (X11) when one can be had (a missing copy never stops the update; Plasma (X11) is then fetched again if it has to come back), pins the day, stops if Plasma (X11) is in use (exit 3) or the person was not asked (exit 4), downloads everything before removing anything, and puts the previous day and Plasma (X11) back if nothing was upgraded. `zohara-settings --leave-plasma-x11` moves the sign-in screen's saved session to Plasma (Wayland).

**Verified in the VM** with a throwaway key: the notice, the block, the script run while in X11, the question, and a full 2026/10/13 to 2026/11/28 update. Failed downloads, failed upgrades, a fresh install without package lists and a missing spare copy were tested with real pacman against small local repositories in a container, not on an installed Zohara system. Not tested on real hardware.
