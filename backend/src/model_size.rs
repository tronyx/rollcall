//! How big a model file is: the width, depth and height of its largest
//! part, in mm, for which printers it fits on.

use crate::connect::threemf;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek};
use std::path::Path;

/// The largest a size can be, in mm: anything bigger is a file in other
/// units, or broken.
const MAX_MM: f64 = 100_000.0;

/// Width and depth (the longer side first) and height, in mm. A model of
/// several parts gives the largest of each, so a printer it fits holds
/// every part.
pub type Size = [f64; 3];

/// How big a model file is, or None for a format without a mesh (STEP) or
/// a file that can't be read.
pub fn size_of(path: &Path, format: &str) -> Option<Size> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let parts = match format {
        "stl" => vec![stl(BufReader::new(file), len)?],
        "obj" => vec![obj(BufReader::new(file))?],
        "3mf" => three_mf(BufReader::new(file))?,
        _ => return None,
    };
    largest(&parts)
}

/// A box around points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
}

impl Bounds {
    const EMPTY: Bounds = Bounds {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };

    fn add(&mut self, p: [f64; 3]) {
        if p.iter().all(|v| v.is_finite()) {
            for i in 0..3 {
                self.min[i] = self.min[i].min(p[i]);
                self.max[i] = self.max[i].max(p[i]);
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.min[0] > self.max[0]
    }

    fn union(&mut self, other: &Bounds) {
        if !other.is_empty() {
            self.add(other.min);
            self.add(other.max);
        }
    }

    /// The box around this one's corners moved by a 3MF transform.
    fn transformed(&self, m: &[f64; 12]) -> Bounds {
        let mut out = Bounds::EMPTY;
        if self.is_empty() {
            return out;
        }
        for i in 0..8 {
            let p = [
                if i & 1 == 0 { self.min[0] } else { self.max[0] },
                if i & 2 == 0 { self.min[1] } else { self.max[1] },
                if i & 4 == 0 { self.min[2] } else { self.max[2] },
            ];
            out.add(apply(m, p));
        }
        out
    }

    fn scaled(&self, by: f64) -> Bounds {
        if self.is_empty() {
            return *self;
        }
        Bounds {
            min: self.min.map(|v| v * by),
            max: self.max.map(|v| v * by),
        }
    }

    fn size(&self) -> Option<Size> {
        if self.is_empty() {
            return None;
        }
        let d = [0, 1, 2].map(|i| self.max[i] - self.min[i]);
        (d.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= MAX_MM)).then_some(d)
    }
}

/// A 3MF transform (`m00 m01 m02 m10 m11 m12 m20 m21 m22 m30 m31 m32`) on a point.
fn apply(m: &[f64; 12], p: [f64; 3]) -> [f64; 3] {
    [
        p[0] * m[0] + p[1] * m[3] + p[2] * m[6] + m[9],
        p[0] * m[1] + p[1] * m[4] + p[2] * m[7] + m[10],
        p[0] * m[2] + p[1] * m[5] + p[2] * m[8] + m[11],
    ]
}

fn transform(text: Option<&str>) -> Option<[f64; 12]> {
    let v: Vec<f64> = text?
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    v.try_into().ok()
}

/// The largest of each side of these parts, the longer of width and depth
/// first.
fn largest(parts: &[Bounds]) -> Option<Size> {
    let sizes: Vec<Size> = parts.iter().filter_map(Bounds::size).collect();
    if sizes.is_empty() {
        return None;
    }
    let mut out = [0.0f64; 3];
    for s in sizes {
        out[0] = out[0].max(s[0].max(s[1]));
        out[1] = out[1].max(s[0].min(s[1]));
        out[2] = out[2].max(s[2]);
    }
    Some(out.map(|v| (v * 10.0).round() / 10.0))
}

fn stl(mut r: impl Read, len: u64) -> Option<Bounds> {
    let mut head = [0u8; 84];
    r.read_exact(&mut head).ok()?;
    let count = u32::from_le_bytes([head[80], head[81], head[82], head[83]]) as u64;
    let mut b = Bounds::EMPTY;
    if len == 84 + count * 50 {
        let mut tri = [0u8; 50];
        for _ in 0..count {
            r.read_exact(&mut tri).ok()?;
            for v in 0..3 {
                let at = 12 + v * 12;
                let f = |i: usize| {
                    f32::from_le_bytes(tri[at + i * 4..at + i * 4 + 4].try_into().unwrap()) as f64
                };
                b.add([f(0), f(1), f(2)]);
            }
        }
    } else {
        // Text: `vertex x y z` lines.
        let rest = BufReader::new(std::io::Cursor::new(head).chain(r));
        for line in rest.lines() {
            let line = line.ok()?;
            if let Some(p) = line.trim().strip_prefix("vertex").and_then(point) {
                b.add(p);
            }
        }
    }
    (!b.is_empty()).then_some(b)
}

fn obj(r: impl BufRead) -> Option<Bounds> {
    let mut b = Bounds::EMPTY;
    for line in r.lines() {
        let line = line.ok()?;
        if let Some(p) = line.strip_prefix("v ").and_then(point) {
            b.add(p);
        }
    }
    (!b.is_empty()).then_some(b)
}

fn point(text: &str) -> Option<[f64; 3]> {
    let mut it = text.split_whitespace().map(|v| v.parse::<f64>().ok());
    Some([it.next()??, it.next()??, it.next()??])
}

/// The value of attribute `name` in an XML tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        let after = &tag[at + name.len()..];
        let before = tag[..at].chars().last();
        if matches!(before, Some(c) if c.is_whitespace()) && after.starts_with("=\"") {
            let v = &after[2..];
            return v.find('"').map(|end| &v[..end]);
        }
        from = at + name.len();
    }
    None
}

/// One object of a 3MF: its own mesh, and the objects it's made of.
#[derive(Default)]
struct Object {
    mesh: Option<Bounds>,
    parts: Vec<(String, String, Option<[f64; 12]>)>,
}

/// Each part a 3MF builds, as placed.
fn three_mf<R: Read + Seek>(file: R) -> Option<Vec<Bounds>> {
    let mut zip = threemf::Archive::open(file)?;
    let models: Vec<String> = zip
        .names()
        .into_iter()
        .filter(|n| n.to_ascii_lowercase().ends_with(".model"))
        .collect();
    let mut objects: HashMap<(String, String), Object> = HashMap::new();
    let mut items: Vec<(String, String, Option<[f64; 12]>)> = Vec::new();
    for name in &models {
        let mut current: Option<(String, Object)> = None;
        let mut unit = 1.0;
        zip.tags(name, |tag| {
            let tag = tag.trim_start();
            if tag.starts_with("<vertex") {
                if let Some((_, o)) = current.as_mut() {
                    let v = |k| attr(tag, k).and_then(|v: &str| v.parse::<f64>().ok());
                    if let (Some(x), Some(y), Some(z)) = (v("x"), v("y"), v("z")) {
                        o.mesh.get_or_insert(Bounds::EMPTY).add([x, y, z]);
                    }
                }
            } else if tag.starts_with("<component") && !tag.starts_with("<components") {
                if let (Some((_, o)), Some(id)) = (current.as_mut(), attr(tag, "objectid")) {
                    let path = attr(tag, "p:path").map_or(name.clone(), clean_path);
                    o.parts
                        .push((path, id.to_string(), transform(attr(tag, "transform"))));
                }
            } else if tag.starts_with("<object") {
                if let Some(id) = attr(tag, "id") {
                    current = Some((id.to_string(), Object::default()));
                }
            } else if tag.starts_with("</object") {
                if let Some((id, o)) = current.take() {
                    let o = Object {
                        mesh: o.mesh.map(|m| m.scaled(unit)),
                        parts: o.parts,
                    };
                    objects.insert((name.clone(), id), o);
                }
            } else if tag.starts_with("<item") {
                if let Some(id) = attr(tag, "objectid") {
                    let path = attr(tag, "p:path").map_or(name.clone(), clean_path);
                    items.push((path, id.to_string(), transform(attr(tag, "transform"))));
                }
            } else if tag.starts_with("<model") {
                unit = match attr(tag, "unit").unwrap_or("millimeter") {
                    "micron" => 0.001,
                    "centimeter" => 10.0,
                    "inch" => 25.4,
                    "foot" => 304.8,
                    "meter" => 1000.0,
                    _ => 1.0,
                };
            }
        })?;
    }
    let parts: Vec<Bounds> = items
        .iter()
        .filter_map(|(path, id, m)| {
            let b = resolve(&objects, path, id, 0)?;
            Some(match m {
                Some(m) => b.transformed(m),
                None => b,
            })
        })
        .collect();
    (!parts.is_empty()).then_some(parts)
}

fn clean_path(p: &str) -> String {
    p.trim_start_matches('/').to_string()
}

/// The box around an object and the objects it's made of.
fn resolve(
    objects: &HashMap<(String, String), Object>,
    path: &str,
    id: &str,
    depth: u8,
) -> Option<Bounds> {
    if depth > 8 {
        return None;
    }
    let o = objects.get(&(path.to_string(), id.to_string()))?;
    let mut b = o.mesh.unwrap_or(Bounds::EMPTY);
    for (p, i, m) in &o.parts {
        if let Some(part) = resolve(objects, p, i, depth + 1) {
            b.union(&match m {
                Some(m) => part.transformed(m),
                None => part,
            });
        }
    }
    (!b.is_empty()).then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn sized(bytes: &[u8], format: &str) -> Option<Size> {
        let dir = std::env::temp_dir().join(format!("rollcall-size-{}", uuid::Uuid::now_v7()));
        std::fs::write(&dir, bytes).unwrap();
        let out = size_of(&dir, format);
        std::fs::remove_file(&dir).ok();
        out
    }

    /// A binary STL of one triangle per pair of corners given.
    fn binary_stl(points: &[[f32; 3]]) -> Vec<u8> {
        let tris: Vec<&[[f32; 3]]> = points.chunks(3).collect();
        let mut out = vec![0u8; 80];
        out.extend((tris.len() as u32).to_le_bytes());
        for t in tris {
            out.extend([0u8; 12]);
            for p in t {
                for v in p {
                    out.extend(v.to_le_bytes());
                }
            }
            out.extend([0u8; 2]);
        }
        out
    }

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut out);
        for (name, text) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        out.into_inner()
    }

    #[test]
    fn measures_stl_and_obj() {
        // 20 deep, 50 wide, 30 tall: the longer side comes first.
        let stl = binary_stl(&[[0.0, 0.0, 0.0], [20.0, 50.0, 0.0], [10.0, 10.0, 30.0]]);
        assert_eq!(sized(&stl, "stl"), Some([50.0, 20.0, 30.0]));
        let text = "solid x\n facet normal 0 0 1\n  outer loop\n   vertex -5 -5 0\n   \
                    vertex 5 5 0\n   vertex 0 0 12.25\n  endloop\n endfacet\nendsolid x\n";
        assert_eq!(sized(text.as_bytes(), "stl"), Some([10.0, 10.0, 12.3]));
        let obj = "# a box\nv 0 0 0\nv 100 40 0\nvn 0 0 1\nv 0 0 7\nf 1 2 3\n";
        assert_eq!(sized(obj.as_bytes(), "obj"), Some([100.0, 40.0, 7.0]));
        assert_eq!(sized(b"solid nothing\nendsolid\n", "stl"), None);
        assert_eq!(sized(b"ISO-10303-21;", "step"), None);
    }

    #[test]
    fn measures_each_part_of_a_3mf_as_placed() {
        // Bambu Studio's layout: the root model's objects are made of
        // objects in another file, each placed by a transform.
        let root = r#"<?xml version="1.0"?><model unit="millimeter" xmlns:p="x">
            <resources>
              <object id="2" type="model"><components>
                <component p:path="/3D/Objects/part.model" objectid="1"
                           transform="2 0 0 0 2 0 0 0 1 0 0 0"/>
              </components></object>
              <object id="3" type="model"><mesh><vertices>
                <vertex x="0" y="0" z="0"/><vertex x="10" y="10" z="80"/>
              </vertices></mesh></object>
            </resources>
            <build>
              <item objectid="2" transform="1 0 0 0 1 0 0 0 1 128 128 0"/>
              <item objectid="3" transform="0 1 0 -1 0 0 0 0 1 300 0 0"/>
            </build></model>"#;
        let part = r#"<model unit="millimeter"><resources><object id="1" type="model">
            <mesh><vertices><vertex x="-10" y="-5" z="0"/><vertex x="10" y="5" z="20"/>
            </vertices></mesh></object></resources></model>"#;
        let file = zip(&[("3D/3dmodel.model", root), ("3D/Objects/part.model", part)]);
        // Part one is 40 x 20 x 20 (scaled twice in x and y), part two
        // 10 x 10 x 80: the largest of each.
        assert_eq!(sized(&file, "3mf"), Some([40.0, 20.0, 80.0]));

        // Inches.
        let inch = r#"<model unit="inch"><resources><object id="1"><mesh><vertices>
            <vertex x="0" y="0" z="0"/><vertex x="1" y="2" z="0.5"/></vertices></mesh></object>
            </resources><build><item objectid="1"/></build></model>"#;
        assert_eq!(
            sized(&zip(&[("3D/3dmodel.model", inch)]), "3mf"),
            Some([50.8, 25.4, 12.7])
        );

        // Nothing built, or not a 3MF.
        let empty = r#"<model><resources/><build/></model>"#;
        assert_eq!(sized(&zip(&[("3D/3dmodel.model", empty)]), "3mf"), None);
        assert_eq!(sized(b"not a zip", "3mf"), None);
    }

    #[test]
    fn reads_attributes() {
        assert_eq!(attr(r#"<vertex x="1" y="2.5" z="3"/>"#, "y"), Some("2.5"));
        assert_eq!(attr(r#"<item objectid="4" id="9"/>"#, "id"), Some("9"));
        assert_eq!(
            attr(r#"<component p:path="/a.model"/>"#, "p:path"),
            Some("/a.model")
        );
        assert_eq!(attr(r#"<vertex x="1"/>"#, "z"), None);
    }
}
