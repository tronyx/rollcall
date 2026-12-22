//! The model library's files on disk: what counts as a model file, unpacking
//! a ZIP of parts, the picture inside a 3MF, and walking the library folder.
//!
//! Everything here is blocking file work; callers run it on
//! `spawn_blocking`.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

/// The file formats the library keeps.
pub const FORMATS: &[&str] = &["stl", "3mf", "obj", "step", "stp"];

/// The formats a browser can show in 3D.
pub const PREVIEWABLE: &[&str] = &["stl", "3mf", "obj"];

/// Unpacking stops at this much, so a ZIP bomb can't fill the disk.
pub const MAX_UNPACKED_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// And at this many files.
pub const MAX_ZIP_FILES: usize = 2000;
/// A ZIP with more entries than this, of any kind, isn't opened: each one
/// costs time to look at, model file or not.
pub const MAX_ZIP_ENTRIES: usize = 100_000;
/// A picture bigger than this isn't kept as a thumbnail.
const MAX_THUMBNAIL_BYTES: u64 = 8 * 1024 * 1024;

/// The library format of a file name, from its extension.
pub fn format_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    FORMATS.iter().copied().find(|f| *f == ext)
}

pub fn is_zip(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| e.eq_ignore_ascii_case("zip"))
}

/// The last part of a path a browser or ZIP gave, with either slash.
pub fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// A model name from a file or folder name: `Benchy_v2.stl` is `Benchy v2`.
pub fn model_name(name: &str) -> String {
    let base = base_name(name);
    let stem = match base.rsplit_once('.') {
        Some((s, e)) if format_of(base).is_some() || e.eq_ignore_ascii_case("zip") => s,
        _ => base,
    };
    // Bambu Studio saves sliced projects as `Name.gcode.3mf`.
    let stem = match stem.len().checked_sub(6) {
        Some(i) if stem.is_char_boundary(i) && stem[i..].eq_ignore_ascii_case(".gcode") => {
            &stem[..i]
        }
        _ => stem,
    };
    let spaced = stem.replace('_', " ");
    let t = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { "Model".into() } else { t }
}

/// Size and SHA-256 (hex) of a file.
pub fn hash_file(path: &Path) -> Result<(u64, String)> {
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok((size, hex(&hasher.finalize())))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a file starts like a ZIP archive (a 3MF is one).
pub fn looks_like_zip(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == *b"PK\x03\x04"
}

/// A file unpacked from a ZIP into the models folder.
#[derive(Debug)]
pub struct Unpacked {
    /// Its new name in the models folder: `<uuid>.<format>`.
    pub file_name: String,
    /// Its path inside the ZIP.
    pub original_name: String,
    pub format: &'static str,
    pub size: u64,
    pub sha256: String,
}

/// What a ZIP of parts held.
#[derive(Debug, Default)]
pub struct UnpackedZip {
    pub files: Vec<Unpacked>,
    /// The first picture in it, for the thumbnail.
    pub image: Option<Vec<u8>>,
}

/// A ZIP that unpacks to more than the account has room for.
#[derive(Debug)]
pub struct NoRoom;

impl std::fmt::Display for NoRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("that ZIP unpacks to more than the storage left")
    }
}

impl std::error::Error for NoRoom {}

/// Unpacks the model files in the ZIP at `zip_path` into `dir`, skipping
/// everything else. Undoes itself on error. `room` is the most its model
/// files may come to, for an account with a storage limit: past it, it
/// stops with [`NoRoom`] as soon as that many bytes have come out.
pub fn unpack_zip(zip_path: &Path, dir: &Path, room: Option<u64>) -> Result<UnpackedZip> {
    let file = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(file).context("that ZIP file can't be opened")?;
    if zip.len() > MAX_ZIP_ENTRIES {
        bail!("that ZIP has more than {MAX_ZIP_ENTRIES} files in it");
    }
    let mut out = UnpackedZip::default();
    let result = unpack_into(&mut zip, dir, room, &mut out);
    if result.is_err() {
        for f in &out.files {
            let _ = std::fs::remove_file(dir.join(&f.file_name));
        }
    }
    result.map(|()| out)
}

fn unpack_into(
    zip: &mut zip::ZipArchive<std::fs::File>,
    dir: &Path,
    room: Option<u64>,
    out: &mut UnpackedZip,
) -> Result<()> {
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if !entry.is_file() {
            continue;
        }
        let Ok(name) = entry.name().map(|n| n.to_string()) else {
            continue;
        };
        // macOS adds resource forks; hidden files aren't parts.
        if name.starts_with("__MACOSX/") || base_name(&name).starts_with('.') {
            continue;
        }
        let Some(format) = format_of(&name) else {
            if out.image.is_none() && entry.size() <= MAX_THUMBNAIL_BYTES && is_picture(&name) {
                // The size is what the ZIP says; what unpacks is counted.
                let mut bytes = Vec::new();
                (&mut entry)
                    .take(MAX_THUMBNAIL_BYTES + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() as u64 <= MAX_THUMBNAIL_BYTES
                    && crate::models::sniff_image(&bytes).is_some()
                {
                    out.image = Some(bytes);
                }
            }
            continue;
        };
        if out.files.len() >= MAX_ZIP_FILES {
            bail!("that ZIP has more than {MAX_ZIP_FILES} model files");
        }
        let file_name = format!("{}.{format}", Uuid::now_v7());
        let target = dir.join(&file_name);
        let mut w = std::fs::File::create(&target)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0; 1 << 16];
        let mut size = 0u64;
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            total += n as u64;
            if total > MAX_UNPACKED_BYTES || room.is_some_and(|r| total > r) {
                drop(w);
                let _ = std::fs::remove_file(&target);
                if total > MAX_UNPACKED_BYTES {
                    bail!("that ZIP unpacks to more than 8 GB");
                }
                return Err(NoRoom.into());
            }
            hasher.update(&buf[..n]);
            w.write_all(&buf[..n])?;
        }
        w.flush()?;
        out.files.push(Unpacked {
            file_name,
            original_name: name,
            format,
            size,
            sha256: hex(&hasher.finalize()),
        });
    }
    Ok(())
}

fn is_picture(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"]
        .iter()
        .any(|e| lower.ends_with(e))
}

/// The picture a slicer saved inside a 3MF, if there is one.
pub fn threemf_thumbnail(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.into_owned())
        .collect();
    let rank = |n: &str| -> Option<u8> {
        let lower = n.to_ascii_lowercase();
        if !is_picture(&lower) || lower.contains("_small") || lower.contains("pick_") {
            return None;
        }
        Some(match lower.as_str() {
            "metadata/thumbnail.png" => 0,
            "metadata/plate_1.png" => 1,
            _ if lower.contains("thumbnail") => 2,
            _ if lower.starts_with("metadata/plate_") => 3,
            _ if lower.starts_with("metadata/") => 4,
            _ => return None,
        })
    };
    let best = names
        .iter()
        .filter_map(|n| rank(n).map(|r| (r, n)))
        .min_by_key(|(r, n)| (*r, n.len()))?
        .1
        .clone();
    read_picture(&mut zip, &best)
}

/// The picture a slicer saved of one plate of a 3MF
/// (`Metadata/plate_N.png`), if there is one.
pub fn threemf_plate_picture(path: &Path, plate: u32) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let want = format!("metadata/plate_{plate}.png");
    let name = zip
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.to_ascii_lowercase() == want)?
        .into_owned();
    read_picture(&mut zip, &name)
}

/// The plates a 3MF with these entries has a picture of.
fn plate_pictures(names: &[String]) -> std::collections::BTreeSet<u32> {
    names
        .iter()
        .filter_map(|n| {
            let lower = n.to_ascii_lowercase();
            lower
                .strip_prefix("metadata/plate_")?
                .strip_suffix(".png")?
                .parse()
                .ok()
        })
        .collect()
}

/// One picture from a ZIP, if it's no larger than a thumbnail may be and
/// is a picture.
fn read_picture(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<Vec<u8>> {
    let entry = zip.by_name(name).ok()?;
    if entry.size() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    entry
        .take(MAX_THUMBNAIL_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_THUMBNAIL_BYTES {
        return None;
    }
    crate::models::sniff_image(&bytes).map(|_| bytes)
}

/// The largest 3MF read for what it takes to print.
const MAX_SLICED_BYTES: u64 = 256 * 1024 * 1024;

/// What a sliced 3MF (from Bambu Studio or OrcaSlicer) says each plate
/// takes, or for a project never sliced, the filaments each plate is set
/// to print with. Empty for any other 3MF.
pub fn sliced_plates(path: &Path) -> Vec<crate::models::SlicedPlate> {
    use crate::connect::threemf;
    use crate::models::{SlicedFilament, SlicedPlate};
    use regex::Regex;
    use std::sync::LazyLock;
    static PLATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^Metadata/plate_(\d+)\.gcode$").unwrap());
    let Ok(meta) = std::fs::metadata(path) else {
        return Vec::new();
    };
    if meta.len() > MAX_SLICED_BYTES {
        return Vec::new();
    }
    // Read from the disk as it goes, with one limit on what's unpacked for
    // all the plates together.
    let Some(mut zip) = std::fs::File::open(path)
        .ok()
        .and_then(|f| threemf::Archive::open(std::io::BufReader::new(f)))
    else {
        return Vec::new();
    };
    let pictures = plate_pictures(&zip.names());
    let mut numbers: Vec<u32> = zip
        .names()
        .iter()
        .filter_map(|n| PLATE.captures(n)?.get(1)?.as_str().parse().ok())
        .collect();
    numbers.extend(zip.listed_plates());
    numbers.sort_unstable();
    numbers.dedup();
    numbers.truncate(threemf::MAX_PLATES);
    let plates: Vec<Option<u32>> = if numbers.is_empty() {
        vec![None]
    } else {
        numbers.into_iter().map(Some).collect()
    };
    let sliced: Vec<SlicedPlate> = plates
        .into_iter()
        .filter_map(|p| {
            let sliced = zip.plate(p)?;
            Some(SlicedPlate {
                plate: p.unwrap_or(1),
                sliced: true,
                grams: sliced
                    .slots
                    .iter()
                    .map(|s| s.grams)
                    .sum::<rust_decimal::Decimal>()
                    .round_dp(1),
                seconds: sliced.duration_s,
                filaments: sliced
                    .slots
                    .into_iter()
                    .map(|s| SlicedFilament {
                        filament_type: s.filament_type,
                        color_hex: s.color_hex,
                        grams: s.grams.round_dp(1),
                    })
                    .collect(),
                picture: pictures.contains(&p.unwrap_or(1)),
                objects: sliced.objects,
            })
        })
        .collect();
    if !sliced.is_empty() {
        return sliced;
    }
    // Never sliced: the filaments each plate is set to print with.
    zip.project_plates()
        .into_iter()
        .map(|(plate, filaments)| SlicedPlate {
            plate,
            sliced: false,
            grams: rust_decimal::Decimal::ZERO,
            seconds: None,
            filaments: filaments
                .into_iter()
                .map(|f| SlicedFilament {
                    filament_type: f.filament_type,
                    color_hex: f.color_hex,
                    grams: rust_decimal::Decimal::ZERO,
                })
                .collect(),
            picture: pictures.contains(&plate),
            objects: None,
        })
        .collect()
}

/// A path inside the library folder, as stored: relative, with `/`.
/// `None` for anything that could step outside it.
pub fn safe_relative(rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    if rel.is_empty() {
        return None;
    }
    p.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| p.to_path_buf())
}

/// The real path of a library file, checked to be inside `root` even after
/// following links.
pub fn library_path(root: &Path, rel: &str) -> Option<PathBuf> {
    let full = root.join(safe_relative(rel)?);
    let real = full.canonicalize().ok()?;
    let root = root.canonicalize().ok()?;
    real.starts_with(&root).then_some(real)
}

/// A model found in the library folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The folder (or single file) it is, relative to the library folder.
    pub path: String,
    pub name: String,
    /// Its files, relative to the library folder.
    pub files: Vec<String>,
}

/// Folder names that hold a model's parts rather than other models.
const PART_FOLDERS: &[&str] = &[
    "stl",
    "stls",
    "3mf",
    "3mfs",
    "obj",
    "step",
    "files",
    "parts",
    "models",
    "print files",
    "print-files",
    "print_files",
    "printfiles",
    "cad",
    "source",
    "plates",
    "supported",
    "unsupported",
    "presupported",
    "pre-supported",
    "pre_supported",
];

const MAX_DEPTH: usize = 12;
const MAX_FILES: usize = 200_000;

/// The models in the library folder. A model file at the top is a model of
/// its own. A folder with model files in it is one model holding every
/// model file under it; a folder without is a shelf, and each folder in it
/// is looked at the same way. Folders called `STL`, `Files`, `Parts` and
/// so on are always parts of the model above them.
pub fn walk_library(root: &Path) -> Result<Vec<Found>> {
    let mut out = Vec::new();
    let entries = read_sorted(root)?;
    let dirs: Vec<PathBuf> = entries
        .iter()
        .filter(|(_, is_dir)| *is_dir)
        .map(|(p, _)| p.clone())
        .collect();
    for (path, is_dir) in entries {
        if !is_dir
            && let Some(rel) = relative(root, &path)
            && format_of(&rel).is_some()
        {
            out.push(Found {
                name: model_name(&rel),
                files: vec![rel.clone()],
                path: rel,
            });
        }
    }
    for d in dirs {
        visit(root, &d, 1, &mut out)?;
    }
    Ok(out)
}

fn visit(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Found>) -> Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let entries = read_sorted(dir)?;
    let has_direct = entries
        .iter()
        .any(|(p, is_dir)| !is_dir && format_of(&p.to_string_lossy()).is_some());
    let subdirs: Vec<&PathBuf> = entries
        .iter()
        .filter(|(_, is_dir)| *is_dir)
        .map(|(p, _)| p)
        .collect();
    let all_parts = !subdirs.is_empty()
        && subdirs.iter().all(|d| {
            let name = d
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            PART_FOLDERS.contains(&name.as_str())
        });
    if has_direct || all_parts {
        let mut files = Vec::new();
        collect(root, dir, depth, &mut files)?;
        if !files.is_empty()
            && let Some(rel) = relative(root, dir)
        {
            files.sort();
            out.push(Found {
                name: model_name(&rel),
                path: rel,
                files,
            });
        }
        return Ok(());
    }
    for d in subdirs {
        visit(root, d, depth + 1, out)?;
    }
    Ok(())
}

fn collect(root: &Path, dir: &Path, depth: usize, files: &mut Vec<String>) -> Result<()> {
    if depth > MAX_DEPTH || files.len() >= MAX_FILES {
        return Ok(());
    }
    for (path, is_dir) in read_sorted(dir)? {
        if is_dir {
            collect(root, &path, depth + 1, files)?;
        } else if format_of(&path.to_string_lossy()).is_some()
            && let Some(rel) = relative(root, &path)
        {
            files.push(rel);
        }
    }
    Ok(())
}

/// A folder's entries, sorted, without hidden ones or links to folders
/// (which could loop).
fn read_sorted(dir: &Path) -> Result<Vec<(PathBuf, bool)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            out.push((entry.path(), true));
        } else if kind.is_file() || (kind.is_symlink() && entry.path().is_file()) {
            out.push((entry.path(), false));
        }
    }
    out.sort();
    Ok(out)
}

/// `path` relative to `root`, with `/`, if it's valid text.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP that unpacks to more than the account has room for stops as
    /// soon as it passes it, leaving nothing behind, rather than unpacking
    /// up to 8 GB first and being turned away after.
    #[test]
    fn a_zip_stops_unpacking_at_the_room_left() {
        let dir = std::env::temp_dir().join(format!("rollcall-zip-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("parts.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        // Four parts of 1 MiB each, which compress to almost nothing.
        for n in 0..4 {
            zip.start_file(format!("part{n}.stl"), deflate).unwrap();
            zip.write_all(&vec![b'a'; 1 << 20]).unwrap();
        }
        zip.finish().unwrap();
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        let err = unpack_zip(&path, &out, Some(2_500_000)).unwrap_err();
        assert!(err.is::<NoRoom>(), "{err:#}");
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0, "left nothing");
        // With room, or no limit, it all unpacks.
        assert_eq!(
            unpack_zip(&path, &out, Some(4 << 20)).unwrap().files.len(),
            4
        );
        assert_eq!(unpack_zip(&path, &out, None).unwrap().files.len(), 4);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_and_formats() {
        assert_eq!(format_of("Benchy.STL"), Some("stl"));
        assert_eq!(format_of("a.3mf"), Some("3mf"));
        assert_eq!(format_of("a.zip"), None);
        assert_eq!(format_of("stl"), None);
        assert_eq!(model_name("dir/Benchy_v2.stl"), "Benchy v2");
        assert_eq!(model_name("Cable clips"), "Cable clips");
        assert_eq!(model_name("Pack.zip"), "Pack");
        assert_eq!(model_name("Gear_v2.gcode.3mf"), "Gear v2");
        assert!(safe_relative("a/b.stl").is_some());
        assert!(safe_relative("../a.stl").is_none());
        assert!(safe_relative("/etc/passwd").is_none());
        assert!(safe_relative("a/./b").is_some());
    }

    #[test]
    fn walks_a_library() {
        let root = std::env::temp_dir().join(format!("rollcall-walk-{}", Uuid::now_v7()));
        let mk = |p: &str| {
            let path = root.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"solid x").unwrap();
        };
        mk("Loose.stl");
        mk("readme.txt");
        mk("Benchy/benchy.3mf");
        mk("Benchy/extra/hull.stl");
        mk("Designer A/Vase/STLs/vase.stl");
        mk("Designer A/Vase/Files/vase.3mf");
        mk("Designer A/Clip/clip.obj");
        mk(".hidden/x.stl");
        let found = walk_library(&root).unwrap();
        let summary: Vec<(&str, &str, usize)> = found
            .iter()
            .map(|f| (f.path.as_str(), f.name.as_str(), f.files.len()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Loose.stl", "Loose", 1),
                ("Benchy", "Benchy", 2),
                ("Designer A/Clip", "Clip", 1),
                ("Designer A/Vase", "Vase", 2),
            ]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
