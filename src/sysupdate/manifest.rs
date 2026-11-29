//! The signed update manifest: which Arch snapshot date Zohara users follow.
//!
//! Zohara users never track live Arch. `manifest.json` (in the
//! `Zohaib8090/zohara-pipeline` repo) names an `approved_date`; the official
//! package mirrors are read from the Arch Linux Archive as they were on that
//! day. Approving an update means moving the date forward.
//!
//! The manifest is signed with minisign. The public key ships in the OS
//! (built into this program from `data/manifest.pub`); the private key never leaves the
//! maintainer. Anything that fails verification is discarded, so a hacked
//! repository, a captured connection or a replayed old manifest cannot move
//! users onto packages nobody approved.
//!
//! Everything here is pure (no GTK, no root), so it is unit-tested on its own.

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use std::cmp::Ordering;
use std::path::Path;
use std::process::Command;

pub const MANIFEST_URL: &str = "https://raw.githubusercontent.com/Zohaib8090/zohara-pipeline/main/manifest.json";
pub const SIGNATURE_URL: &str = "https://raw.githubusercontent.com/Zohaib8090/zohara-pipeline/main/manifest.json.minisig";
/// The second list: days that need a Settings which knows how to move people there safely (the first one is Plasma 6.8, which
/// removes the X11 session). Settings older than this one only reads the first list, so it stays on the old day, keeps getting
/// Zohara's own updates, and moves on once it has updated itself. While the second list does not exist, the first one is used.
pub const MANIFEST_V2_URL: &str = "https://raw.githubusercontent.com/Zohaib8090/zohara-pipeline/main/manifest-v2.json";
pub const SIGNATURE_V2_URL: &str = "https://raw.githubusercontent.com/Zohaib8090/zohara-pipeline/main/manifest-v2.json.minisig";
/// The public key that checks the approval list. It is part of this program (built in from `data/manifest.pub`), so it
/// can never be missing, and Settings and the Store do not have to agree on a shared file.
pub const PUBLIC_KEY: &str = include_str!("../../data/manifest.pub");
pub const MIRRORLIST: &str = "/etc/pacman.d/mirrorlist";
pub const DEFAULT_MIRROR: &str = "https://archive.archlinux.org/repos";
/// Marks the pinned date inside the mirrorlist, so it can be read back.
const DATE_MARK: &str = "# zohara-approved-date:";

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Manifest {
    /// `YYYY/MM/DD`: the Arch Linux Archive day users are pinned to.
    pub approved_date: String,
    /// Packages that must stay at the version already installed.
    #[serde(default)]
    pub held_packages: Vec<String>,
    /// Oldest Zohara Settings that may act on this manifest.
    pub min_updater_version: String,
    /// Where the dated snapshots live. Defaults to the Arch Linux Archive.
    #[serde(default)]
    pub mirror: Option<String>,
}

// ── Verifying ──────────────────────────────────────────────────────────────

/// Checks `signature` over `manifest` with `public_key` (both minisign text
/// formats), then parses and validates the manifest.
pub fn verify(manifest: &[u8], signature: &str, public_key: &str) -> Result<Manifest, String> {
    let pk = PublicKey::decode(public_key).map_err(|e| format!("The built-in update key is unreadable ({e})"))?;
    let sig = Signature::decode(signature).map_err(|_| "The update list's signature is unreadable".to_string())?;
    pk.verify(manifest, &sig, false).map_err(|_| "The update list didn't pass its signature check, so it was ignored".to_string())?;
    let m: Manifest = serde_json::from_slice(manifest).map_err(|e| format!("The update list is malformed ({e})"))?;
    validate(&m)?;
    Ok(m)
}

fn validate(m: &Manifest) -> Result<(), String> {
    if !valid_date(&m.approved_date) {
        return Err(format!("The update list has an invalid date ({:?})", m.approved_date));
    }
    if parse_version(&m.min_updater_version).is_none() {
        return Err("The update list has an invalid version requirement".into());
    }
    if m.held_packages.iter().any(|p| !valid_pkg_name(p)) {
        return Err("The update list names a package that doesn't look valid".into());
    }
    if let Some(mirror) = &m.mirror {
        if !valid_mirror(mirror) {
            return Err("The update list names a mirror that doesn't look valid".into());
        }
    }
    Ok(())
}

/// A real calendar date in `YYYY/MM/DD` form. Strict, because it ends up in a URL.
pub fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'/' || b[7] != b'/' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s.get(r).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<u32>().ok());
    let (Some(y), Some(mo), Some(d)) = (num(0..4), num(5..7), num(8..10)) else { return false };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match mo {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => return false,
    };
    y >= 2013 && (1..=days).contains(&d)
}

fn valid_pkg_name(s: &str) -> bool {
    !s.is_empty() && s.len() < 100 && !s.starts_with(['-', '.']) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._+-".contains(&b))
}

/// An https URL with nothing that could break out of a mirrorlist line.
fn valid_mirror(s: &str) -> bool {
    s.starts_with("https://") && s.len() < 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~:/".contains(&b))
}

// ── Download routes ────────────────────────────────────────────────────────
//
// The pinned day lives on one server, the Arch Linux Archive. When a person's network cannot reach it, more routes help:
// pacman tries the `Server` lines of the mirrorlist in order and skips a server that keeps failing, so extra lines ARE the
// failover. Packages and databases are signed by Arch, so an extra route cannot hand out forged packages; routes are
// written only by root (through Settings) after the same checks as the built-in one.

/// Extra routes kept in /etc/zohara/update-routes.conf.
pub const ROUTES_FILE: &str = "/etc/zohara/update-routes.conf";
/// At most this many of each kind (a long list only slows a failing update down).
pub const MAX_ROUTES: usize = 4;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Routes {
    /// Other servers that keep daily snapshots (`https://host/repos`, then `/YYYY/MM/DD/...`): the same packages as the archive.
    pub dated: Vec<String>,
    /// Live Arch mirrors (`https://host/archlinux`): NOT the approved day. Only tried when every dated route failed, and only
    /// if the person asked for it, because they can hold newer packages than Zohara has tested.
    pub live: Vec<String>,
}

/// Lines are `dated URL` or `live URL`; anything else (comments, bad URLs, a repeat) is dropped.
pub fn parse_routes(text: &str) -> Routes {
    let mut r = Routes::default();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        let (Some(kind), Some(url), None) = (w.next(), w.next(), w.next()) else { continue };
        let url = url.trim_end_matches('/').to_string();
        if !valid_mirror(&url) || url.contains("..") {
            continue;
        }
        let list = match kind {
            "dated" => &mut r.dated,
            "live" => &mut r.live,
            _ => continue,
        };
        if list.len() < MAX_ROUTES && !list.contains(&url) {
            list.push(url);
        }
    }
    r
}

pub fn routes_text(r: &Routes) -> String {
    let mut out = String::from("# Extra download routes for system updates (written by Zohara Settings)\n");
    for u in &r.dated {
        out.push_str(&format!("dated {u}\n"));
    }
    for u in &r.live {
        out.push_str(&format!("live {u}\n"));
    }
    out
}

pub fn read_routes() -> Routes {
    parse_routes(&std::fs::read_to_string(ROUTES_FILE).unwrap_or_default())
}

/// The mirrorlist for one pinned day with extra routes after the first server. `$repo` and `$arch` stay literal.
pub fn mirrorlist_with(date: &str, base: &str, routes: &Routes) -> String {
    let base = base.trim_end_matches('/');
    let mut out = format!(
        "# Written by Zohara Settings. Official packages as they were on {date}.\n# Zohara only offers updates that were tested, so this date moves forward when they are approved.\n{mark} {date}\nServer = {base}/{date}/$repo/os/$arch\n",
        mark = DATE_MARK,
    );
    for u in &routes.dated {
        out.push_str(&format!("Server = {u}/{date}/$repo/os/$arch\n"));
    }
    if !routes.live.is_empty() {
        out.push_str("# Live Arch mirrors, tried only when every route above failed (they are not the approved day):\n");
        for u in &routes.live {
            out.push_str(&format!("Server = {u}/$repo/os/$arch\n"));
        }
    }
    out
}

/// Runs as root (`zohara-settings --apply-routes`): rewrites the mirrorlist for the CURRENT pinned day with the routes in the
/// routes file. Does nothing when the mirrorlist is not one Zohara wrote.
pub fn root_apply_routes() -> Result<String, String> {
    let date = current_pinned_date().ok_or_else(|| "The package mirror is not set up by Zohara yet; run a system update once.".to_string())?;
    let routes = read_routes();
    let tmp = format!("{MIRRORLIST}.zohara-new");
    std::fs::write(&tmp, mirrorlist_with(&date, DEFAULT_MIRROR, &routes)).map_err(|e| format!("can't write mirrorlist: {e}"))?;
    std::fs::rename(&tmp, MIRRORLIST).map_err(|e| format!("can't replace mirrorlist: {e}"))?;
    Ok(format!("{} dated and {} live extra routes for {date}", routes.dated.len(), routes.live.len()))
}

// ── Versions ───────────────────────────────────────────────────────────────

fn parse_version(v: &str) -> Option<Vec<u64>> {
    let parts: Option<Vec<u64>> = v.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

/// Whether `current` (this program) is at least `required`.
pub fn version_at_least(current: &str, required: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(current), parse_version(required)) else { return false };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a.cmp(&b) != Ordering::Less
}

// ── Turning the manifest into pacman configuration ─────────────────────────

/// The mirrorlist for one pinned day. `$repo` and `$arch` stay literal: pacman fills them in.
pub fn mirrorlist(m: &Manifest) -> String {
    mirrorlist_with(&m.approved_date, m.mirror.as_deref().unwrap_or(DEFAULT_MIRROR), &Routes::default())
}

/// The pinned date recorded in a mirrorlist, if it was written by Zohara.
pub fn pinned_date(mirrorlist_text: &str) -> Option<String> {
    mirrorlist_text
        .lines()
        .find_map(|l| l.strip_prefix(DATE_MARK))
        .map(|d| d.trim().to_string())
        .filter(|d| valid_date(d))
}

/// `pacman.conf` with the mirrorlist include pointed at `mirrorlist_path`, so
/// checking for updates can use the approved date without touching the system.
pub fn conf_with_mirrorlist(conf: &str, mirrorlist_path: &str) -> String {
    conf.lines()
        .map(|l| {
            let t = l.trim();
            if t.starts_with("Include") && t.ends_with(MIRRORLIST) {
                format!("Include = {mirrorlist_path}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// `-y` (refresh the package lists) is only safe together with `-u`: a
/// refreshed list without a full upgrade is a partial upgrade, which is how
/// Arch systems break. `pinned` says the lists come from a fixed day, where a
/// refresh changes nothing in the official repositories.
pub fn sync_args_safe(args: &[&str], pinned: bool) -> bool {
    let short: Vec<&&str> = args.iter().filter(|a| a.starts_with('-') && !a.starts_with("--")).collect();
    let has = |c: char| short.iter().any(|a| a.contains(c)) || args.iter().any(|a| *a == format!("--{}", if c == 'y' { "refresh" } else { "sysupgrade" }));
    let sync = short.iter().any(|a| a.contains('S')) || args.contains(&"--sync");
    !(sync && has('y') && !has('u') && !pinned)
}

// ── Deciding what to do with a fetched manifest ────────────────────────────

#[derive(Debug, PartialEq)]
pub enum Decision {
    /// Already on the approved date.
    UpToDate,
    /// Move to the approved date.
    Move { from: Option<String>, to: String },
}

/// Refuses to move backwards: a captured old (but genuinely signed) manifest
/// must not be able to roll systems back to an older, possibly vulnerable date.
pub fn decide(current: Option<&str>, m: &Manifest, this_version: &str) -> Result<Decision, String> {
    if !version_at_least(this_version, &m.min_updater_version) {
        return Err("This version of Zohara Settings is too old for the latest updates. Update Zohara Settings first.".into());
    }
    match current {
        Some(c) if c == m.approved_date => Ok(Decision::UpToDate),
        Some(c) if c > m.approved_date.as_str() => Err("The update list is older than what this computer already has, so it was ignored".into()),
        _ => Ok(Decision::Move { from: current.map(str::to_string), to: m.approved_date.clone() }),
    }
}

// ── Getting the manifest ───────────────────────────────────────────────────

/// Why a file could not be downloaded.
#[derive(Debug, Clone, PartialEq)]
pub enum FetchError {
    /// The server answered that there is no such file.
    Missing,
    Failed(String),
}

/// Downloads the approval list and its signature and verifies them against the key in the OS: the second list when it is
/// published, otherwise the first. Slow (network): call off the UI thread.
pub fn fetch_verified() -> Result<Signed, String> {
    let get = |url: &str| -> Result<Vec<u8>, FetchError> {
        let o = Command::new("curl")
            .args(["--fail", "--silent", "--location", "--max-time", "20", "--proto", "=https", "--write-out", "%{stderr}%{http_code}", url])
            .output()
            .map_err(|_| FetchError::Failed("Couldn't reach the update list (curl is missing)".to_string()))?;
        match o.status.code() {
            Some(0) => Ok(o.stdout),
            // curl's code for an HTTP error answer (--fail). Only "not found" means there is no such file: a busy or
            // broken server (429, 500) must not be read as "no second list".
            Some(22) if String::from_utf8_lossy(&o.stderr).trim() == "404" => Err(FetchError::Missing),
            _ => Err(FetchError::Failed("Couldn't reach the update list. Are you online?".into())),
        }
    };
    fetch_with(get, PUBLIC_KEY)
}

/// `fetch_verified` with the downloading passed in, so the choice between the lists can be tested.
pub fn fetch_with(get: impl Fn(&str) -> Result<Vec<u8>, FetchError>, key: &str) -> Result<Signed, String> {
    let said = |e: FetchError| match e {
        FetchError::Missing => "Couldn't reach the update list. Are you online?".to_string(),
        FetchError::Failed(why) => why,
    };
    // Only "there is no second list" falls back. A second list that fails to download or to verify is an error, so that
    // nobody can quietly hold a computer back on the first one by damaging it.
    let (body, sig_url) = match get(MANIFEST_V2_URL) {
        Ok(body) => (body, SIGNATURE_V2_URL),
        Err(FetchError::Missing) => (get(MANIFEST_URL).map_err(said)?, SIGNATURE_URL),
        Err(e) => return Err(said(e)),
    };
    let sig = String::from_utf8_lossy(&get(sig_url).map_err(said)?).into_owned();
    let manifest = verify(&body, &sig, key)?;
    Ok(Signed { body, sig, manifest })
}

/// A manifest that passed verification, with the exact bytes that were signed
/// (the root helper verifies them again itself).
#[derive(Debug, Clone)]
pub struct Signed {
    pub body: Vec<u8>,
    pub sig: String,
    pub manifest: Manifest,
}

/// The date this computer is pinned to now.
pub fn current_pinned_date() -> Option<String> {
    pinned_date(&std::fs::read_to_string(MIRRORLIST).ok()?)
}

/// Whether this system uses signed approvals. Always: the key is built in.
pub fn enabled() -> bool {
    true
}

// ── Root helper: `zohara-settings --pin-date MANIFEST SIG` ────────────────────

/// Runs as root (through pkexec). Re-verifies the manifest itself instead of
/// trusting the caller, refuses to go backwards, and rewrites the mirrorlist.
pub fn root_pin(manifest_path: &str, sig_path: &str, this_version: &str) -> Result<String, String> {
    let key = PUBLIC_KEY;
    let body = std::fs::read(manifest_path).map_err(|e| format!("can't read manifest: {e}"))?;
    let sig = std::fs::read_to_string(sig_path).map_err(|e| format!("can't read signature: {e}"))?;
    let m = verify(&body, &sig, key)?;
    let current = current_pinned_date();
    match decide(current.as_deref(), &m, this_version)? {
        Decision::UpToDate => Ok(format!("Already on {}", m.approved_date)),
        Decision::Move { .. } => {
            let tmp = format!("{MIRRORLIST}.zohara-new");
            std::fs::write(&tmp, mirrorlist_with(&m.approved_date, m.mirror.as_deref().unwrap_or(DEFAULT_MIRROR), &read_routes())).map_err(|e| format!("can't write mirrorlist: {e}"))?;
            std::fs::rename(&tmp, MIRRORLIST).map_err(|e| format!("can't replace mirrorlist: {e}"))?;
            Ok(format!("Now following {}", m.approved_date))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A throwaway key pair made only for these tests (`minisign -G -W`).
    // The private half was discarded; it protects nothing.
    const TEST_PUB: &str = include_str!("../../tests/test.pub");
    const GOOD_MANIFEST: &[u8] = include_bytes!("../../tests/manifest.json");
    const GOOD_SIG: &str = include_str!("../../tests/manifest.json.minisig");

    fn lists(v2: Result<&'static [u8], FetchError>) -> (Result<Signed, String>, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let r = fetch_with(
            |url| {
                asked.borrow_mut().push(url.to_string());
                match url {
                    MANIFEST_V2_URL => v2.clone().map(<[u8]>::to_vec),
                    MANIFEST_URL => Ok(GOOD_MANIFEST.to_vec()),
                    _ => Ok(GOOD_SIG.as_bytes().to_vec()),
                }
            },
            TEST_PUB,
        );
        (r, asked.into_inner())
    }

    #[test]
    fn without_a_second_list_the_first_one_is_used() {
        let (r, asked) = lists(Err(FetchError::Missing));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(asked, [MANIFEST_V2_URL, MANIFEST_URL, SIGNATURE_URL]);
    }

    #[test]
    fn the_second_list_wins_and_has_its_own_signature() {
        let (r, asked) = lists(Ok(GOOD_MANIFEST));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(asked, [MANIFEST_V2_URL, SIGNATURE_V2_URL]);
    }

    #[test]
    fn a_damaged_or_unreachable_second_list_does_not_fall_back() {
        let (r, asked) = lists(Ok(b"{}"));
        assert!(r.is_err());
        assert!(!asked.iter().any(|u| u == MANIFEST_URL));
        let (r, asked) = lists(Err(FetchError::Failed("offline".into())));
        assert_eq!(r.unwrap_err(), "offline");
        assert_eq!(asked.len(), 1);
    }

    #[test]
    fn routes_are_read_strictly_and_written_back() {
        let r = parse_routes("# c\ndated https://a.example/repos/\ndated https://a.example/repos\ndated http://insecure.example/repos\nlive https://geo.example/archlinux\nlive https://x.example/a b\nfoo https://z.example\ndated https://evil.example/../x\ndated\n");
        assert_eq!(r.dated, vec!["https://a.example/repos".to_string()], "a repeat, http and .. are dropped");
        assert_eq!(r.live, vec!["https://geo.example/archlinux".to_string()]);
        assert_eq!(parse_routes(&routes_text(&r)), r);
        let many: String = (0..9).map(|i| format!("dated https://m{i}.example/repos\n")).collect();
        assert_eq!(parse_routes(&many).dated.len(), MAX_ROUTES);
    }

    #[test]
    fn extra_routes_become_extra_server_lines_after_the_archive() {
        let r = Routes { dated: vec!["https://a.example/repos".into()], live: vec!["https://geo.example/archlinux".into()] };
        let t = mirrorlist_with("2026/10/13", DEFAULT_MIRROR, &r);
        let servers: Vec<&str> = t.lines().filter(|l| l.starts_with("Server")).collect();
        assert_eq!(servers, vec![
            "Server = https://archive.archlinux.org/repos/2026/10/13/$repo/os/$arch",
            "Server = https://a.example/repos/2026/10/13/$repo/os/$arch",
            "Server = https://geo.example/archlinux/$repo/os/$arch",
        ], "the archive first, other dated routes next, live mirrors last");
        assert_eq!(pinned_date(&t).as_deref(), Some("2026/10/13"));
        assert_eq!(mirrorlist_with("2026/10/13", DEFAULT_MIRROR, &Routes::default()).lines().filter(|l| l.starts_with("Server")).count(), 1);
    }

    #[test]
    fn genuine_manifest_is_accepted() {
        let m = verify(GOOD_MANIFEST, GOOD_SIG, TEST_PUB).expect("genuine manifest should verify");
        assert_eq!(m.approved_date, "2026/09/20");
        assert_eq!(m.held_packages, vec!["mesa".to_string()]);
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let mut bad = GOOD_MANIFEST.to_vec();
        let s = String::from_utf8(bad.clone()).unwrap().replace("2026/09/20", "2026/09/27");
        bad = s.into_bytes();
        let e = verify(&bad, GOOD_SIG, TEST_PUB).unwrap_err();
        assert!(e.contains("signature"), "{e}");
    }

    #[test]
    fn wrong_key_is_rejected() {
        // Same shape, different key id: the built-in key must match the signer.
        let other = "untrusted comment: minisign public key: 0000000000000000\nRWQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
        assert!(verify(GOOD_MANIFEST, GOOD_SIG, other).is_err());
    }

    #[test]
    fn garbage_signature_is_rejected() {
        assert!(verify(GOOD_MANIFEST, "not a signature", TEST_PUB).is_err());
        assert!(verify(GOOD_MANIFEST, "", TEST_PUB).is_err());
    }

    #[test]
    fn dates_are_strict() {
        assert!(valid_date("2026/09/20"));
        assert!(valid_date("2024/02/29"));
        assert!(!valid_date("2025/02/29"));
        assert!(!valid_date("2026/13/01"));
        assert!(!valid_date("2026-09-20"));
        assert!(!valid_date("2026/9/20"));
        assert!(!valid_date("2026/09/20/../x"));
        assert!(!valid_date("2026/09/2\n"));
        assert!(!valid_date("2012/12/31"));
    }

    #[test]
    fn versions_compare() {
        assert!(version_at_least("0.1.0", "0.1.0"));
        assert!(version_at_least("0.2.0", "0.1.9"));
        assert!(version_at_least("1.0", "0.9.9"));
        assert!(version_at_least("0.1.0.202609261200", "0.1.0"));
        assert!(!version_at_least("0.1.0", "0.2.0"));
        assert!(!version_at_least("garbage", "0.1.0"));
    }

    #[test]
    fn mirrorlist_pins_the_date() {
        let m = Manifest { approved_date: "2026/09/20".into(), held_packages: vec![], min_updater_version: "0.1.0".into(), mirror: None };
        let text = mirrorlist(&m);
        assert!(text.contains("Server = https://archive.archlinux.org/repos/2026/09/20/$repo/os/$arch\n"));
        assert_eq!(pinned_date(&text).as_deref(), Some("2026/09/20"));
        assert_eq!(pinned_date("Server = https://x/$repo"), None);
    }

    #[test]
    fn hostile_manifest_fields_are_refused() {
        let mk = |mirror: Option<&str>, pkg: &str| Manifest {
            approved_date: "2026/09/20".into(),
            held_packages: vec![pkg.into()],
            min_updater_version: "0.1.0".into(),
            mirror: mirror.map(str::to_string),
        };
        assert!(validate(&mk(None, "mesa")).is_ok());
        assert!(validate(&mk(Some("https://mirror.example.org/arch"), "mesa")).is_ok());
        assert!(validate(&mk(Some("http://mirror.example.org"), "mesa")).is_err());
        assert!(validate(&mk(Some("https://x.org/\nServer = https://evil.example"), "mesa")).is_err());
        assert!(validate(&mk(None, "mesa; rm -rf /")).is_err());
        assert!(validate(&mk(None, "--overwrite")).is_err());
    }

    #[test]
    fn check_uses_the_pinned_mirrorlist() {
        let conf = "[core]\nInclude = /etc/pacman.d/mirrorlist\n\n[zohara-stable]\nServer = https://example/stable\n";
        let out = conf_with_mirrorlist(conf, "/tmp/x/mirrorlist");
        assert!(out.contains("[core]\nInclude = /tmp/x/mirrorlist\n"));
        assert!(out.contains("Server = https://example/stable"));
        assert!(!out.contains("/etc/pacman.d/mirrorlist"));
    }

    #[test]
    fn refresh_without_full_upgrade_is_refused() {
        assert!(!sync_args_safe(&["-Sy"], false));
        assert!(!sync_args_safe(&["-Sy", "--noconfirm", "archlinux-keyring"], false));
        assert!(!sync_args_safe(&["--sync", "--refresh"], false));
        assert!(sync_args_safe(&["-Syu", "--noconfirm"], false));
        assert!(sync_args_safe(&["-Su"], false));
        assert!(sync_args_safe(&["-S", "--needed", "foo"], false));
        assert!(sync_args_safe(&["-Sy", "foo"], true)); // dated mirror: refresh changes nothing official
    }

    #[test]
    fn never_moves_backwards() {
        let m = |d: &str| Manifest { approved_date: d.into(), held_packages: vec![], min_updater_version: "0.1.0".into(), mirror: None };
        assert_eq!(decide(Some("2026/09/20"), &m("2026/09/20"), "0.1.0"), Ok(Decision::UpToDate));
        assert_eq!(decide(Some("2026/09/20"), &m("2026/09/22"), "0.1.0"), Ok(Decision::Move { from: Some("2026/09/20".into()), to: "2026/09/22".into() }));
        assert_eq!(decide(None, &m("2026/09/22"), "0.1.0"), Ok(Decision::Move { from: None, to: "2026/09/22".into() }));
        assert!(decide(Some("2026/09/22"), &m("2026/09/20"), "0.1.0").is_err());
    }

    #[test]
    fn old_store_is_told_to_update() {
        let m = Manifest { approved_date: "2026/09/20".into(), held_packages: vec![], min_updater_version: "0.3.0".into(), mirror: None };
        assert!(decide(None, &m, "0.1.0").unwrap_err().contains("too old"));
    }
}
