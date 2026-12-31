# Zohara Extensions

The extensions themselves, the program that runs them and the API are in the repository `zohara-extensions`. This app has the switches.

- **Apps > Extensions**: the main switch, off by default, then each installed extension with its own switch and permissions.
  The Store asks about the permissions before it installs, and writes `allow` and `asked` (everything it asked about) into the same file, so turning one on
  here is not a second question. This page asks about what is not in `asked`: an extension that did not come through the Store's window, or an update that wants
  more. Until that is decided the extension goes on with what it had, and its row says so, with a button to decide.
- `zohara-settings --page Extensions/os.zohara.touch-controls` opens this page at one extension or keyboard theme; the Store uses it after an installation.
- **Keyboard theme**, on the same page: looks for the on-screen keyboard of Zohara's own desktop, one at a time, and the normal one. A theme is an
  extension without a program, so there is nothing to allow. The choice is its `"on"` in the same file; choosing one turns the others off. The list is there
  once a theme is installed.
- **Privacy & security > Extension permissions**: every permission there is, and under each the extensions that ask for it.

| | |
| --- | --- |
| Code | `src/backend/extensions.rs`, `src/pages/extensions.rs` |
| Written | `~/.config/zohara/extensions.json`, and `~/.config/autostart/zohara-extensions.desktop` while it is on |
| Read | `/usr/share/zohara/extensions/*/extension.json`, `/usr/share/zohara/extensions-api.json`, `$XDG_RUNTIME_DIR/zohara-extensions/status.json` |

**Off means off.** The switch writes `"enabled": false` and removes the autostart entry. The program sees the change and ends itself with every
extension; the switch waits for that, and says so if it did not happen. While it is off nothing of it runs, so nothing answers a call.

**On for the first time** installs the package `zohara-extensions`.

**Shown only where it can work.** Until the computer's channel has that package, or it is installed, neither place is there and the search does not
find them. So a build of this app can go to a channel before the package does. On each channel they appear by themselves once it has it.

The texts of the permissions come from the API's own list, so a new one shows up here without a change to this app.

The Store reads the same file: its Extensions button is there while the main switch is on.
