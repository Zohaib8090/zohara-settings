# One Settings app for every desktop

Zohara Settings manages the desktop that is on the screen: Plasma, Cinnamon, Xfce or Zohara's own (experimental) one. Plasma's
tools are installed next to the others, so before this the pages wrote Plasma's files in every session and nothing happened.

## Which desktop is in use

`src/backend/desktop_env.rs` answers it once, when it is first asked:

1. `XDG_CURRENT_DESKTOP`, which the session sets (`KDE`, `X-Cinnamon`, `XFCE`, `Zohara`). A name that is none of the four stops
   here: nothing is guessed.
2. The sign-in entry (`DESKTOP_SESSION`), when the first says nothing.
3. The desktop's own program among this person's processes (`plasmashell`, `cinnamon`, `xfce4-session`, `zohara-session`).
   Two of them at once (two consoles) tell nothing.

About shows the answer in its "Desktop environment" row. In Plasma the pages are what they were. In a desktop that is none of the four they
are too.

## How a page manages another desktop

A row is data: a title, what it can be, and the place where the desktop itself keeps it (`src/backend/native/mod.rs`).

| Desktop | Table | Place |
| --- | --- | --- |
| Cinnamon | `cinnamon_rows.rs` | GSettings, through `gsettings` |
| Xfce | `xfce_rows.rs` | xfconf, through `xfconf-query` |
| Zohara | `zohara_rows.rs` | `~/.config/zohara/compositor.toml`, `desktop.toml`, and the compositor's control socket |

`src/pages/native.rs` draws them. Rules that hold for every row:

* The value shown is read from the desktop. A setting that this version does not have, or whose program is not installed, is left
  out, or the section says what is missing.
* A change is read back. When the desktop did not take it, the row goes back to what is true and says why.
* Only the changed key is written. In the two `.toml` files comments, order and keys that this app does not know stay.

To add a setting, add a line to the table. Search finds it by itself, and the tests check it against the real desktop.

### Zohara's compositor

It looks at `compositor.toml` every second, and it refuses the *whole* file for one key it does not know. So after a change the app
waits for its answer (`$XDG_RUNTIME_DIR/zohara-settings-notice-$WAYLAND_DISPLAY`). If the file was refused, the old text is put
back and the row shows the compositor's reason. If the file was refused before the change, nothing is written. Builds that give
no answer are older ones: there only the keys that they know are shown (`toml` and not `later` in the table).

What can be switched while it runs (night light, sticky keys, text size, colour filter) goes over its control socket, the same way
its quick settings do it. The compositor remembers those by itself.

`desktop.toml` (bars, parts, look, taskbar, clock, notifications) is written the first time something in it is changed. The
desktop's package has the settings it starts with in `/usr/share/zohara/desktop.toml`: the rows show them until then, and the
first change starts from that file. Where the file is, a changed text is first given to `zohara-shell --check-settings`, and only
saved when the shell would take it. Older builds have neither: there Personalization has a button that opens the desktop's own
"Desktop sizes" window, and nothing is written before that.

An empty choice ("Automatic", "As the look") takes its key out of the file. Quiet hours are two keys that go together.

"Parts of the bars" on the Personalization page moves, adds and removes the parts of each bar (`toml_file::change_parts`); a part
keeps its own options and comments when it moves.

`cargo test live_zohara -- --ignored` with `ZOHARA_SESSION` and `ZOHARA_SHELL` set to the desktop's two programs gives every value
of every row to them. It needs no screen.

### Screens

| Desktop | Read and changed with | "Keep these settings?" |
| --- | --- | --- |
| Cinnamon | `org.cinnamon.Muffin.DisplayConfig` | Cinnamon asks |
| Xfce | `xrandr`, then Xfce's `displays` channel, so it is there after the next sign-in | this app asks |
| Zohara | `[screens."NAME"]` in `compositor.toml` | this app asks |

When a screen gets another size, the ones beside it move along.

### What is not the same everywhere

* **Zohara**: the kernel lists sizes and no refresh rates, so only the size can be chosen. No screen is "main".
* **Xfce**: windows can be scaled to 100% or 200%, for all screens together. There is no night light and no proxy setting.
  Notifications, the power manager and the lock screen are packages of their own, and a section says so when one is missing.
* **Voice typing** and **web apps that start in the background** use Plasma's shortcuts and window rules: Plasma only.
* **Notifications for each app**, **the file index** and **KDE's usage data** are Plasma's and do not show elsewhere.

## Standing in for Cinnamon's and Xfce's settings programs

Their packages stay whole. Cinnamon and Xfce need some of them to start, and an update would put changed files back. This app's
package adds three things (`data/desktop-settings/`):

1. `/etc/profile.d/zohara-desktop-settings.sh` runs at sign-in. In Cinnamon and Xfce only, it puts one folder first in `PATH`
   and one first in `XDG_DATA_DIRS`.
2. `/usr/lib/zohara/settings-bin/` has a command with the name of each settings program (`commands.txt`). It asks
   `zohara-settings --settings-app NAME ARGUMENTS` which page does the same (`src/backend/settings_apps.rs`) and opens that. When
   there is none, the original in `/usr/bin` opens. So "Change desktop background" on Cinnamon's desktop, or the power
   icon's menu in Xfce, lead here too.
3. `/usr/share/zohara/desktop-settings/{cinnamon,xfce}/applications/` has menu entries with the names of theirs (`menu.txt`): the
   main one opens this app, the single ones do not show.

What only their programs can do (panels, applets, desklets, extensions, commands of your own on a key) opens from
Personalization, under "Cinnamon itself" or "Xfce itself".

### The way back

* For one person: Personalization, "Use this app for Cinnamon's settings", off. That makes the file
  `~/.config/zohara/keep-desktop-settings`. Their programs open again at once, their menu entries are back at the next sign-in. On
  again takes the file away.
* For the computer: remove the package. Nothing of Cinnamon or Xfce was changed, so there is nothing to repair.

The commands also open the originals on any other desktop, and when this app cannot start.

A shell that does not read `/etc/profile.d` at sign-in (fish) does not get the folders: their programs then stay as they are.

## Tests

`.github/workflows/tests.yml` runs on every branch but `main`, `beta` and `stable`:

* the code's tests: detection, the tables, the spelling of every kind of value, editing the two files, a compositor that refuses;
* `tests/desktop-settings-test.sh`: which program opens where, and the way back;
* `live_every_row_is_known_to_the_real_desktop`: with Arch's own Cinnamon and Xfce packages, each value of each row is written, read
  back and put back;
* `tests/native-pictures.sh`: starts both desktops on a screen that nobody sees, opens this app through their own commands and keeps
  pictures of the pages. For Zohara's desktop only its files are there, not the desktop itself.
