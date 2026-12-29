# Zohara Extensions

The extensions themselves, the program that runs them and the API are in the repository `zohara-extensions`. This app has the switches.

- **Apps > Extensions**: the main switch, off by default, then each installed extension with its own switch and permissions.
  Turning one on that asks for permissions says first what it wants.
- **Privacy & security > Extension permissions**: every permission there is, and under each the extensions that ask for it.

| | |
| --- | --- |
| Code | `src/backend/extensions.rs`, `src/pages/extensions.rs` |
| Written | `~/.config/zohara/extensions.json`, and `~/.config/autostart/zohara-extensions.desktop` while it is on |
| Read | `/usr/share/zohara/extensions/*/extension.json`, `/usr/share/zohara/extensions-api.json`, `$XDG_RUNTIME_DIR/zohara-extensions/status.json` |

**Off means off.** The switch writes `"enabled": false` and removes the autostart entry. The program sees the change and ends itself with every
extension; the switch waits for that, and says so if it did not happen. While it is off nothing of it runs, so nothing answers a call.

**On for the first time** installs the package `zohara-extensions`. Until a channel has that package, the switch goes back and says so.

The texts of the permissions come from the API's own list, so a new one shows up here without a change to this app.

The Store reads the same file: its Extensions button is there while the main switch is on.
