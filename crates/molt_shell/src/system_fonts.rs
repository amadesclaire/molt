//! Fonts installed on the machine, for windowed apps.
//!
//! `molt_text` only shapes with fonts registered on its
//! [`FontCollection`], and parley's own system font discovery is compiled
//! out, so layout stays deterministic in tests. A windowed app wants the
//! platform's UI font instead. [`SystemFonts`] finds it without a C
//! library: it scans the standard font directories of the platform for
//! the files of a list of well-known sans-serif families, in order of
//! preference, reads the first family it finds (all its styles) and
//! registers the bytes through [`FontCollection::register_font`], then
//! makes it the default family. Fonts already registered (the bundled
//! test fonts) stay as they are, so text still renders when nothing is
//! found.
//!
//! Matching is by file name: a file belongs to a family when its stem,
//! lowercased with `-`, `_` and spaces removed, is the family key followed
//! by a style suffix such as `regular`, `bold` or `italic`
//! (`DejaVuSans-Bold.ttf` is `dejavusans` + `bold`). Only one family is
//! read, a few megabytes at most, instead of every installed font.

use std::path::{Path, PathBuf};

use molt_text::FontCollection;

/// How deep below a font directory files are looked for.
const MAX_DEPTH: usize = 4;

/// Style suffixes a file name may carry after the family key. Includes
/// the short Windows forms (`segoeuib`, `arialbd`).
const STYLE_SUFFIXES: &[&str] = &[
    "",
    "regular",
    "bold",
    "italic",
    "oblique",
    "bolditalic",
    "boldoblique",
    "medium",
    "mediumitalic",
    "semibold",
    "semibolditalic",
    "light",
    "lightitalic",
    "b",
    "i",
    "z",
    "bd",
    "bi",
    "vf",
    "variable",
];

/// What [`SystemFonts::load_into`] registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSystemFonts {
    /// The family now used where a style names none.
    pub family: String,
    /// The files registered.
    pub files: Vec<PathBuf>,
}

/// Finds and registers the platform's UI font family.
///
/// Scans the platform's standard font directories for the files of a
/// list of well-known sans-serif families, in order of preference, and
/// registers every style of the first family found. A file belongs to a
/// family when its stem, lowercased with `-`, `_` and spaces removed, is
/// the family key followed by a style suffix such as `regular`, `bold` or
/// `italic` (`DejaVuSans-Bold.ttf` is `dejavusans` + `bold`). No C
/// library (fontconfig) is involved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemFonts {
    dirs: Vec<PathBuf>,
    families: Vec<String>,
}

impl Default for SystemFonts {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemFonts {
    /// The standard font directories and preferred families of this
    /// platform.
    pub fn new() -> Self {
        Self {
            dirs: default_dirs(),
            families: default_families().iter().map(|&f| f.to_owned()).collect(),
        }
    }

    /// Looks in `dirs` instead of the standard directories.
    pub fn with_dirs(mut self, dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        self.dirs = dirs.into_iter().collect();
        self
    }

    /// Prefers `families` instead of the platform list. Each is a family
    /// key as file names spell it, such as `"dejavusans"` or `"segoeui"`
    /// (case, `-`, `_` and spaces are ignored).
    pub fn with_families<S: AsRef<str>>(mut self, families: impl IntoIterator<Item = S>) -> Self {
        self.families = families.into_iter().map(|f| normalize(f.as_ref())).collect();
        self
    }

    /// The directories searched.
    pub fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }

    /// The files of the first preferred family found, sorted, or `None`.
    pub fn find(&self) -> Option<Vec<PathBuf>> {
        let mut files = Vec::new();
        for dir in &self.dirs {
            collect_font_files(dir, MAX_DEPTH, &mut files);
        }
        self.families.iter().find_map(|family| {
            let mut matching: Vec<PathBuf> = files
                .iter()
                .filter(|path| belongs_to(path, family))
                .cloned()
                .collect();
            matching.sort();
            matching.dedup();
            (!matching.is_empty()).then_some(matching)
        })
    }

    /// Registers the first preferred family found on `fonts` and makes it
    /// the default family. Returns `None`, changing nothing, when no
    /// family is found or none of its files can be read or parsed.
    pub fn load_into(&self, fonts: &mut FontCollection) -> Option<LoadedSystemFonts> {
        let candidates = self.find()?;
        let mut family: Option<String> = None;
        let mut registered = Vec::new();
        for path in candidates {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let names = fonts.register_font(bytes);
            if let Some(name) = names.into_iter().next() {
                family.get_or_insert(name);
                registered.push(path);
            }
        }
        let family = family?;
        fonts.set_default_family(family.clone());
        Some(LoadedSystemFonts {
            family,
            files: registered,
        })
    }
}

/// `name` lowercased without `-`, `_` and spaces.
fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `path` is a font file of the family with key `family`.
fn belongs_to(path: &Path, family: &str) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    normalize(stem)
        .strip_prefix(family)
        .is_some_and(|rest| STYLE_SUFFIXES.contains(&rest))
}

/// Whether `path` has a font file extension.
fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc"))
}

/// Appends the font files under `dir`, `depth` levels deep. Unreadable
/// directories are skipped.
fn collect_font_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Follow symlinks to files (distributions link font files around)
        // but not to directories, which could loop.
        if kind.is_dir() {
            if depth > 0 {
                collect_font_files(&path, depth - 1, out);
            }
        } else if is_font_file(&path) && path.is_file() {
            out.push(path);
        }
    }
}

/// The user's home directory, from the environment.
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// The standard font directories of this platform.
fn default_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(target_os = "windows") {
        let windir = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        dirs.push(windir.join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = home() {
            dirs.push(home.join("Library/Fonts"));
        }
    } else {
        if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(data).join("fonts"));
        }
        if let Some(home) = home() {
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join(".fonts"));
        }
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
    }
    dirs
}

/// Preferred UI families of this platform, as file name keys.
fn default_families() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &["segoeui", "arial", "tahoma"]
    } else if cfg!(target_os = "macos") {
        &["sfns", "helveticaneue", "helvetica", "arial"]
    } else {
        &[
            "notosans",
            "cantarell",
            "dejavusans",
            "ubuntu",
            "liberationsans",
            "freesans",
            "droidsans",
            "opensans",
        ]
    }
}

/// Loads the platform's UI family into `fonts` with [`SystemFonts::new`].
/// See [`SystemFonts::load_into`].
pub fn load_system_fonts(fonts: &mut FontCollection) -> Option<LoadedSystemFonts> {
    SystemFonts::new().load_into(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh empty directory under the system temporary directory.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("molt_shell_fonts_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        dir
    }

    #[test]
    fn family_matching_by_file_name() {
        let yes = [
            "DejaVuSans.ttf",
            "DejaVuSans-Bold.ttf",
            "dejavu_sans-BoldOblique.TTF",
        ];
        let no = ["DejaVuSansMono.ttf", "DejaVuSansCondensed.ttf", "DejaVuSerif.ttf"];
        for name in yes {
            assert!(belongs_to(Path::new(name), "dejavusans"), "{name}");
        }
        for name in no {
            assert!(!belongs_to(Path::new(name), "dejavusans"), "{name}");
        }
        assert!(belongs_to(Path::new("segoeuib.ttf"), "segoeui"));
        assert!(is_font_file(Path::new("a.TTC")));
        assert!(!is_font_file(Path::new("a.pcf.gz")));
    }

    #[test]
    fn loads_the_first_preferred_family_and_makes_it_default() {
        let dir = scratch("load");
        std::fs::write(
            dir.join("nested/NotoSans-Regular.ttf"),
            molt_text::test_fonts::REGULAR,
        )
        .unwrap();
        std::fs::write(dir.join("NotoSans-Bold.ttf"), molt_text::test_fonts::BOLD).unwrap();
        std::fs::write(dir.join("Other-Regular.ttf"), molt_text::test_fonts::REGULAR).unwrap();
        std::fs::write(dir.join("NotoSans-Broken.ttf"), b"not a font").unwrap();
        let loader = SystemFonts::new()
            .with_dirs([dir.clone(), dir.join("missing")])
            .with_families(["Missing Family", "Noto Sans"]);
        assert_eq!(loader.find().map(|f| f.len()), Some(2));
        let mut fonts = FontCollection::new();
        let result = loader.load_into(&mut fonts).unwrap();
        assert_eq!(result.family, molt_text::test_fonts::FAMILY);
        assert_eq!(result.files.len(), 2);
        assert_eq!(fonts.default_family(), Some(molt_text::test_fonts::FAMILY));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_found_changes_nothing() {
        let dir = scratch("empty");
        let mut fonts = FontCollection::with_test_fonts();
        let loader = SystemFonts::new().with_dirs([dir.clone()]);
        assert_eq!(loader.load_into(&mut fonts), None);
        assert_eq!(fonts.default_family(), Some(molt_text::test_fonts::FAMILY));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
