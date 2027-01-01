//! The makers' product pages: the Rollcall Filament Database's `links.json`,
//! which names the page of a catalog color by its id, and which of them is a
//! filament's.
//!
//! A page that shows another color is worse than none, so a filament has to
//! have a record's whole name (brand, material, product line and color), and
//! a link to the color itself is used only while it's fresh: a shop opens
//! its first color when one it had is gone.

use super::{
    Entry, Loaded, Source,
    cache::{Content, read_json},
    names::{match_key, ofd_keys, product_line, product_name, spoolmandb_keys},
};
use anyhow::Result;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc, time::SystemTime};
use url::Url;

/// How long after it was last seen in the shop a link still opens the color.
const COLOR_DAYS: i64 = 30;

/// A filament's page on its maker's own site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct MakerPage {
    pub url: String,
    /// Whether the page opens on this color. If not, it's chosen there.
    pub this_color: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct Link {
    page: String,
    color_url: Option<String>,
    /// The day the shop was read.
    checked: NaiveDate,
}

#[derive(Deserialize)]
struct LinksFile {
    links: HashMap<String, serde_json::Value>,
}

/// The pages by the id of a catalog color.
pub(super) type Links = HashMap<String, Link>;

pub(super) struct LoadedLinks {
    links: Links,
    fetched: SystemTime,
}

/// The feed of `links.json`.
#[derive(Clone, Copy)]
pub(super) struct MakerPages;

impl Content for MakerPages {
    type File = Links;
    type Loaded = LoadedLinks;

    fn label(self) -> &'static str {
        "product pages"
    }

    /// A link that can't be read, or isn't to a website, is left out.
    fn read(self, bytes: &[u8]) -> Result<Links> {
        let file: LinksFile = read_json(bytes)?;
        let web = |u: &String| Url::parse(u).is_ok_and(|u| u.scheme() == "https" && u.has_host());
        Ok(file
            .links
            .into_iter()
            .filter_map(|(id, v)| Some((id, serde_json::from_value::<Link>(v).ok()?)))
            .filter(|(_, l)| web(&l.page) && l.color_url.as_ref().is_none_or(web))
            .collect())
    }

    fn count(links: &Links) -> String {
        format!("{} product pages", links.len())
    }

    fn keep(links: Links, fetched: SystemTime) -> LoadedLinks {
        LoadedLinks { links, fetched }
    }

    fn fetched(loaded: &LoadedLinks) -> SystemTime {
        loaded.fetched
    }
}

/// What a filament is called.
pub struct Named<'a> {
    pub brand: &'a str,
    pub material: &'a str,
    pub product: Option<&'a str>,
    pub color: &'a str,
}

impl Named<'_> {
    /// The keys with everything in the name, the product line included:
    /// "PLA Matte" in Black is never a PLA in Black.
    fn keys(&self) -> Vec<String> {
        let product = product_name(self.brand, self.product.unwrap_or_default());
        if product_line(&product, self.brand, self.material).is_empty() {
            // As SpoolmanDB names colors, where "Matte Black" is the line too.
            let written = if product.is_empty() {
                self.material
            } else {
                &product
            };
            spoolmandb_keys(self.brand, self.material, written, self.color)
        } else {
            ofd_keys(self.brand, self.material, &product, self.color)
                .pop()
                .into_iter()
                .collect()
        }
    }
}

/// Whether a record has one of these whole names. Its material counts as the
/// source writes it and as the code a filament added from it gets.
fn is_named(e: &Entry, keys: &[String]) -> bool {
    let whole = |material: &str| match e.source {
        Source::SpoolmanDb => {
            spoolmandb_keys(&e.brand_name, material, &e.product_name, &e.color_name)
        }
        Source::Ofd | Source::Rollcall => {
            ofd_keys(&e.brand_name, material, &e.product_name, &e.color_name)
                .pop()
                .into_iter()
                .collect()
        }
    };
    // And as it's called once added from the catalog.
    let added = Named {
        brand: &e.brand_name,
        material: &e.material_code,
        product: Some(&e.product_name),
        color: &e.color_name,
    };
    whole(&e.key_material)
        .iter()
        .chain(&whole(&e.material_code))
        .chain(&added.keys())
        .any(|k| keys.contains(k))
}

/// The page of a filament: its record's in the first source that has one.
/// `entries` are the sources' in order, as corrected, and `from` what they
/// were made from.
pub(super) fn page_of(
    links: &LoadedLinks,
    entries: &[Arc<Vec<Entry>>],
    from: &[Arc<Loaded>],
    filament: &Named,
    today: NaiveDate,
) -> Option<MakerPage> {
    let keys = filament.keys();
    let brand = match_key(filament.brand, "", "");
    let brand = brand.trim_end_matches('|');
    // A renamed record's link was found by its old name.
    let renamed = |id: &str| from.iter().any(|c| c.corrections.identity.contains_key(id));
    entries.iter().find_map(|list| {
        let found: Vec<&Link> = list
            .iter()
            .filter(|e| e.keys.iter().any(|k| k.split('|').next() == Some(brand)))
            .filter(|e| links.links.contains_key(&e.id))
            .filter(|e| is_named(e, &keys) && !renamed(&e.id))
            .filter_map(|e| links.links.get(&e.id))
            .collect();
        let first = *found.first()?;
        let same = |f: fn(&Link) -> Option<&String>| found.iter().all(|l| f(l) == f(first));
        // Two records of one name that disagree don't say which it is.
        if !same(|l| Some(&l.page)) {
            return Some(None);
        }
        let fresh = found
            .iter()
            .all(|l| (today - l.checked).num_days() <= COLOR_DAYS);
        let color = first
            .color_url
            .as_ref()
            .filter(|_| fresh && same(|l| l.color_url.as_ref()));
        Some(Some(MakerPage {
            url: color.unwrap_or(&first.page).clone(),
            this_color: color.is_some(),
        }))
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::Catalog, config::CatalogConfig};
    use std::path::PathBuf;

    const OFD: &str = r#"{
  "brands": [{ "id": "b", "name": "Acme" }],
  "materials": [{ "id": "m", "material": "PLA" }],
  "filaments": [
    { "id": "f-pla", "brand_id": "b", "material_id": "m", "name": "PLA" },
    { "id": "f-matte", "brand_id": "b", "material_id": "m", "name": "Matte PLA" },
    { "id": "f-matte2", "brand_id": "b", "material_id": "m", "name": "PLA Matte" }
  ],
  "variants": [
    { "id": "v-blue", "filament_id": "f-pla", "name": "Blue" },
    { "id": "v-red", "filament_id": "f-pla", "name": "Red" },
    { "id": "v-old", "filament_id": "f-pla", "name": "Old" },
    { "id": "v-matte-black", "filament_id": "f-matte", "name": "Black" },
    { "id": "v-matte-two", "filament_id": "f-matte", "name": "Two" },
    { "id": "v-matte2-two", "filament_id": "f-matte2", "name": "Two" },
    { "id": "v-matte-apart", "filament_id": "f-matte", "name": "Apart" },
    { "id": "v-matte2-apart", "filament_id": "f-matte2", "name": "Apart" },
    { "id": "v-bad", "filament_id": "f-pla", "name": "Bad" },
    { "id": "v-wrong", "filament_id": "f-pla", "name": "Wrong" }
  ]
}"#;
    const SPOOLMANDB: &str = r#"[
  {"id": "acme_pla_matteblack_1000_175_n", "manufacturer": "Acme", "name": "Matte Black", "material": "PLA", "weight": 1000, "diameter": 1.75},
  {"id": "acme_pet-gf15_red_1000_175_n", "manufacturer": "Acme", "name": "Red", "material": "PET-GF15", "weight": 1000, "diameter": 1.75},
  {"id": "acme_pla_silkgold_1000_175_n", "manufacturer": "Acme", "name": "Silk Gold", "material": "PLA", "weight": 1000, "diameter": 1.75}
]"#;
    const ROLLCALLDB: &str = r#"{"additions": [], "corrections": [
  {"upstream_id": "v-wrong", "fields": {"color": "Right"}, "identity": true}
]}"#;

    fn links(checked: &str) -> String {
        let link = |page: &str, color: Option<&str>| {
            serde_json::json!({
                "page": format!("https://acme.test/{page}"),
                "color_url": color.map(|c| format!("https://acme.test/{page}?variant={c}")),
                "checked": checked,
            })
        };
        serde_json::json!({ "generated_at": null, "links": {
            "v-blue": link("pla", Some("1")),
            "v-red": link("pla", None),
            "v-matte-black": link("matte", Some("2")),
            "v-matte-two": link("matte", Some("3")),
            "v-matte2-two": link("matte", Some("4")),
            "v-matte-apart": link("matte", Some("5")),
            "v-matte2-apart": link("other", Some("6")),
            "v-wrong": link("pla", Some("7")),
            "v-bad": { "page": "javascript:alert(1)", "checked": checked },
            "v-old": { "page": "https://acme.test/old" },
            "spoolmandb:acme_pla_silkgold": link("silk", Some("8")),
            "spoolmandb:acme_pet-gf15_red": link("gf", Some("9")),
        }})
        .to_string()
    }

    async fn catalog(name: &str, checked: &str) -> (Catalog, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rc-links-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: &str| {
            let at = dir.join(name);
            std::fs::write(&at, text).unwrap();
            vec![at.display().to_string()]
        };
        let catalog = Catalog::new(CatalogConfig {
            urls: file("ofd-in.json", OFD),
            cache: dir.join("catalog.json"),
            spoolmandb_urls: file("spoolmandb-in.json", SPOOLMANDB),
            spoolmandb_cache: dir.join("spoolmandb.json"),
            rollcalldb_urls: file("rollcalldb-in.json", ROLLCALLDB),
            rollcalldb_cache: dir.join("rollcalldb.json"),
            links_urls: file("links-in.json", &links(checked)),
            links_cache: dir.join("links.json"),
            share_url: None,
        })
        .unwrap();
        catalog.search("acme", 1).await.unwrap();
        catalog.load_links().await;
        (catalog, dir)
    }

    async fn page(c: &Catalog, product: Option<&str>, color: &str) -> Option<(String, bool)> {
        c.maker_page(&Named {
            brand: "ACME",
            material: "PLA",
            product,
            color,
        })
        .await
        .map(|p| (p.url, p.this_color))
    }

    fn today() -> String {
        chrono::Utc::now().date_naive().to_string()
    }

    #[tokio::test]
    async fn a_filament_gets_its_own_page() {
        let (c, dir) = catalog("own", &today()).await;
        let at = |p: &str, this: bool| Some((format!("https://acme.test/{p}"), this));
        assert_eq!(
            page(&c, Some("PLA"), "Blue").await,
            at("pla?variant=1", true)
        );
        assert_eq!(page(&c, None, "blue").await, at("pla?variant=1", true));
        assert_eq!(page(&c, Some("PLA"), "Red").await, at("pla", false));
        // The line in the product, or in the color as SpoolmanDB has it.
        let matte = at("matte?variant=2", true);
        assert_eq!(page(&c, Some("PLA Matte"), "Black").await, matte);
        assert_eq!(page(&c, Some("Acme Matte PLA"), "Black").await, matte);
        assert_eq!(page(&c, Some("PLA"), "Matte Black").await, matte);
        assert_eq!(
            page(&c, Some("PLA Silk"), "Gold").await,
            at("silk?variant=8", true)
        );
        // Added from the catalog, its material is Rollcall's code for it.
        let added = c.search("acme gf15", 1).await.unwrap().results.remove(0);
        assert_eq!(added.material_code, "PET");
        let found = c
            .maker_page(&Named {
                brand: &added.brand_name,
                material: &added.material_code,
                product: Some(&added.product_name),
                color: &added.color_name,
            })
            .await;
        assert_eq!(found.unwrap().url, "https://acme.test/gf?variant=9");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn an_unclear_name_gets_no_page() {
        let (c, dir) = catalog("unclear", &today()).await;
        // The only Black is a matte one, and the only Gold a silk.
        assert_eq!(page(&c, Some("PLA"), "Black").await, None);
        assert_eq!(page(&c, None, "Gold").await, None);
        assert_eq!(page(&c, Some("PLA Silk"), "Blue").await, None);
        assert_eq!(page(&c, Some("PLA+"), "Blue").await, None);
        assert_eq!(page(&c, Some("PLA"), "Dark Blue").await, None);
        // Two records of one name: two colors of a page, and two pages.
        assert_eq!(
            page(&c, Some("PLA Matte"), "Two").await,
            Some(("https://acme.test/matte".into(), false))
        );
        assert_eq!(page(&c, Some("PLA Matte"), "Apart").await, None);
        // Renamed by a correction: the link was found by the old name.
        assert_eq!(page(&c, Some("PLA"), "Right").await, None);
        assert_eq!(page(&c, Some("PLA"), "Wrong").await, None);
        // Links that can't be used.
        assert_eq!(page(&c, Some("PLA"), "Bad").await, None);
        assert_eq!(page(&c, Some("PLA"), "Old").await, None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn an_old_color_link_opens_the_page_only() {
        let (c, dir) = catalog("old", "2026-01-01").await;
        assert_eq!(
            page(&c, Some("PLA"), "Blue").await,
            Some(("https://acme.test/pla".into(), false))
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
