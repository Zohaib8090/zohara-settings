//! Themes on this computer, by the name of their folder. A theme of the person's own comes with those of the system.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn data_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    vec![home.join(".local/share"), "/usr/local/share".into(), "/usr/share".into()]
}

/// Folders in `dirs` that have `part` in them.
fn with_part(dirs: &[PathBuf], part: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for entry in dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with('.') && entry.path().join(part).exists() {
            out.insert(name);
        }
    }
    out.into_iter().collect()
}

fn folders(kind: &str) -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    std::iter::once(home.join(format!(".{kind}"))).chain(data_dirs().into_iter().map(|d| d.join(kind))).collect()
}

/// For programs. GTK has Adwaita built in, so it is there without a folder.
pub fn gtk() -> Vec<String> {
    let mut out = with_part(&folders("themes"), "gtk-3.0");
    for own in ["Adwaita", "Adwaita-dark"] {
        if !out.iter().any(|n| n == own) {
            out.push(own.into());
        }
    }
    out.sort();
    out
}

pub fn cinnamon() -> Vec<String> {
    with_part(&folders("themes"), "cinnamon")
}

pub fn xfwm() -> Vec<String> {
    with_part(&folders("themes"), "xfwm4")
}

/// Icon themes say which folders they have; one with only pointers in it does not.
pub fn icons() -> Vec<String> {
    folders("icons").iter().flat_map(|d| icon_themes(d)).collect::<BTreeSet<_>>().into_iter().filter(|n| n != "hicolor" && n != "default").collect()
}

fn icon_themes(dir: &Path) -> Vec<String> {
    with_part(&[dir.to_path_buf()], "index.theme")
        .into_iter()
        .filter(|n| std::fs::read_to_string(dir.join(n).join("index.theme")).is_ok_and(|t| t.lines().any(|l| l.starts_with("Directories="))))
        .collect()
}

pub fn pointers() -> Vec<String> {
    with_part(&folders("icons"), "cursors")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_told_apart_by_what_is_in_them() {
        let dir = std::env::temp_dir().join(format!("zohara-themes-{}", std::process::id()));
        for d in ["Papirus", "Bibata/cursors", "Nordic/gtk-3.0", "Nordic/xfwm4", ".hidden/gtk-3.0"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("Papirus/index.theme"), "[Icon Theme]\nDirectories=16x16\n").unwrap();
        std::fs::write(dir.join("Bibata/index.theme"), "[Icon Theme]\nName=Bibata\n").unwrap();
        assert_eq!(icon_themes(&dir), ["Papirus"]);
        assert_eq!(with_part(&[dir.clone()], "cursors"), ["Bibata"]);
        assert_eq!(with_part(&[dir.clone()], "gtk-3.0"), ["Nordic"]);
        assert_eq!(with_part(&[dir.clone()], "xfwm4"), ["Nordic"]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(gtk().contains(&"Adwaita".to_string()));
    }
}
