//! Icons, ported from the former React frontend, as embedded SVG assets (`assets/icons/*.svg`, stroke icons on a
//! 16px grid). GPUI renders an SVG as a mask, so the colour comes from the element, like
//! `currentColor` in the UI. `Assets` is the app's asset source; it also serves the three
//! paths gpui-component itself asks for (check, eye, eye-off).

use std::borrow::Cow;

use gpui::{AssetSource, Hsla, Result, SharedString, Styled, Svg, px, svg};

macro_rules! icons {
    ($($variant:ident => $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Icon { $($variant),+ }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$variant),+];

            /// Asset path, also what `svg().path()` takes.
            pub fn path(self) -> &'static str {
                match self { $(Icon::$variant => concat!("icons/", $file, ".svg")),+ }
            }

            fn source(self) -> &'static str {
                match self { $(Icon::$variant => include_str!(concat!("../assets/icons/", $file, ".svg"))),+ }
            }
        }
    };
}

icons! {
    Folder => "folder", Up => "up", Lock => "lock", Gear => "gear", Key => "key",
    ChevronDown => "chevron-down", ChevronRight => "chevron-right", Server => "server", Disk => "disk",
    Close => "close", Refresh => "refresh", Users => "users", Info => "info", Copy => "copy",
    File => "file", FileImage => "file-image", FileArchive => "file-archive", FileCode => "file-code",
    FileMedia => "file-media", FileDoc => "file-doc", Check => "check", Eye => "eye", EyeOff => "eye-off",
}

/// A tintable icon of `size` px.
pub fn icon(icon: Icon, size: f32, color: Hsla) -> Svg {
    svg().path(icon.path()).size(px(size)).flex_none().text_color(color)
}

/// File-type class of an extension (ported from the former React frontend).
pub fn file_icon(ext: &str) -> Icon {
    const KINDS: [(Icon, &[&str]); 5] = [
        (Icon::FileImage, &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "tif", "tiff", "heic"]),
        (Icon::FileArchive, &["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar", "zst"]),
        (Icon::FileCode, &["js", "ts", "tsx", "jsx", "go", "rs", "py", "java", "c", "h", "cpp", "sh", "json", "yaml", "yml", "toml", "html", "css", "sql", "xml", "env"]),
        (Icon::FileMedia, &["mp3", "wav", "flac", "ogg", "mp4", "mkv", "mov", "avi", "webm"]),
        (Icon::FileDoc, &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv", "log", "rtf"]),
    ];
    let ext = ext.trim_start_matches('.').to_lowercase();
    KINDS.iter().find(|(_, list)| list.contains(&ext.as_str())).map(|(icon, _)| *icon).unwrap_or(Icon::File)
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::ALL.iter().find(|icon| icon.path() == path).map(|icon| Cow::Borrowed(icon.source().as_bytes())))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(Icon::ALL.iter().filter(|icon| icon.path().starts_with(path)).map(|icon| SharedString::from(icon.path())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_an_existing_asset_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        for icon in Icon::ALL {
            assert!(dir.join(icon.path()).is_file(), "missing {}", icon.path());
            assert!(icon.source().starts_with("<svg"), "{:?} is not an svg", icon);
        }
    }

    #[test]
    fn every_asset_file_has_an_icon() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let files = std::fs::read_dir(dir).unwrap().count();
        assert_eq!(files, Icon::ALL.len());
    }

    #[test]
    fn asset_source_serves_paths_gpui_component_uses() {
        for path in ["icons/check.svg", "icons/eye.svg", "icons/eye-off.svg"] {
            assert!(Assets.load(path).unwrap().is_some(), "{path}");
        }
        assert!(Assets.load("icons/nope.svg").unwrap().is_none());
    }

    #[test]
    fn extensions_map_to_file_kinds() {
        assert_eq!(file_icon("PNG"), Icon::FileImage);
        assert_eq!(file_icon(".zip"), Icon::FileArchive);
        assert_eq!(file_icon("rs"), Icon::FileCode);
        assert_eq!(file_icon("mp4"), Icon::FileMedia);
        assert_eq!(file_icon("pdf"), Icon::FileDoc);
        assert_eq!(file_icon("xyz"), Icon::File);
        assert_eq!(file_icon(""), Icon::File);
    }
}
