//! The pictures that come with Zohara (the `zohara-wallpapers` package), chosen with one click.

use libadwaita as adw;
use libadwaita::prelude::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const FOLDER: &str = "/usr/share/wallpapers";

pub struct Picture {
    pub name: String,
    pub folder: PathBuf,
    pub thumbnail: PathBuf,
}

/// Every `Zohara…` wallpaper folder in `folder`, by name. A link (the low-battery picture) is not a picture of its own.
pub fn pictures(folder: &Path) -> Vec<Picture> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<Picture> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("Zohara") && e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            if !e.path().join("contents/images/3840x2160.jpg").is_file() {
                return None;
            }
            let thumbnail = e.path().join("contents/screenshot.jpg");
            let name = std::fs::read_to_string(e.path().join("metadata.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|v| v["KPlugin"]["Name"].as_str().map(str::to_string))
                .unwrap_or_else(|| e.file_name().to_string_lossy().to_string());
            Some(Picture { name, folder: e.path(), thumbnail })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The grid of pictures, `None` when the package is not installed. `apply` is given the wallpaper folder of the picture
/// that was clicked: given the file inside it, Plasma's own picker would list it a second time as "3840x2160".
pub fn gallery(apply: impl Fn(PathBuf) + 'static) -> Option<adw::PreferencesGroup> {
    let pictures = pictures(Path::new(FOLDER));
    if pictures.is_empty() {
        return None;
    }
    let grid = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(4)
        .max_children_per_line(5)
        .column_spacing(8)
        .row_spacing(8)
        .build();
    let apply = Rc::new(apply);
    for p in pictures {
        let picture = gtk4::Picture::for_filename(&p.thumbnail);
        picture.set_content_fit(gtk4::ContentFit::Cover);
        picture.set_can_shrink(true);
        picture.set_size_request(-1, 96);
        let button = gtk4::Button::new();
        button.add_css_class("flat");
        button.set_child(Some(&picture));
        button.set_tooltip_text(Some(&p.name));
        button.update_property(&[gtk4::accessible::Property::Label(&p.name)]);
        let (apply, folder) = (apply.clone(), p.folder.clone());
        button.connect_clicked(move |_| apply(folder.clone()));
        grid.insert(&button, -1);
    }
    let group = adw::PreferencesGroup::new();
    group.set_title("Zohara pictures");
    group.set_description(Some("Click one to use it as your wallpaper"));
    group.add(&grid);
    Some(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_zohara_folders_with_a_picture_are_listed() {
        let dir = std::env::temp_dir().join(format!("zohara-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (folder, name) in [("ZoharaTea", Some("Tea Hills")), ("ZoharaCanyon", None), ("Next", Some("Next"))] {
            let images = dir.join(folder).join("contents/images");
            std::fs::create_dir_all(&images).unwrap();
            std::fs::write(images.join("3840x2160.jpg"), b"x").unwrap();
            if let Some(name) = name {
                std::fs::write(dir.join(folder).join("metadata.json"), format!(r#"{{"KPlugin":{{"Name":"{name}"}}}}"#)).unwrap();
            }
        }
        std::fs::create_dir_all(dir.join("ZoharaEmpty")).unwrap();
        std::os::unix::fs::symlink(dir.join("ZoharaTea"), dir.join("ZoharaResting")).unwrap();
        let names: Vec<String> = pictures(&dir).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Tea Hills", "ZoharaCanyon"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
