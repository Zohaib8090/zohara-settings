# zohara-settings

Zohara OS system settings application — GTK4 + libadwaita, talks to
NetworkManager / BlueZ / UPower over D-Bus.

There's an in-progress UI redesign + OS-level theming engine underway
across this repo, `zohara-link`, and `zohara-apps` (welcome) — see
[docs/UI-REDESIGN.md](docs/UI-REDESIGN.md) for the design language, what's
shipped, and what's left. Read that first if you're picking this up cold.

## Build

Local:
```bash
cargo build --release
sudo install -Dm755 target/release/zohara-settings /usr/bin/zohara-settings
```

As an Arch package (testing only):
```bash
makepkg -si
```

## Distribution

This repo's CI builds the binary, packages it with `makepkg` and keeps the
package as the run's artifact. It does not publish by itself:

| Channel | How a build gets there |
|---------|------------------------|
| alpha   | `publish-alpha.yml` sends every finished build on `main` |
| beta, stable | chosen on purpose on the release admin site ([zohara-updates-system](https://github.com/Zohaib8090/zohara-updates-system)) |

The packages live in
[`Zohaib8090/zohara-packages`](https://github.com/Zohaib8090/zohara-packages),
the Arch package repo that Zohara OS systems read with `pacman -Syu`.

## Layout

| Folder | What |
|---|---|
| `src/main.rs` | App entry point |
| `src/pages/` | One file per settings page |
| `src/backend/` | What the pages call: D-Bus clients, `pacman`, displays, games, Android, Zohara Link and more |
| `data/` | Desktop files, services, themes and other files the package installs |
| `docs/` | Design and feature notes |
| `PKGBUILD` | Arch package build script |
| `.github/workflows/` | Build and alpha publishing |

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Parts of it come from KDE and keep their authors' copyright.
