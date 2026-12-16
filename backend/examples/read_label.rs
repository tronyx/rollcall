//! Debug helper: read label photos with the built-in OCR and print the text
//! and the fields the label parser finds, to check a photo that reads badly.
//!
//! `OCR_TEST_MODELS=<folder with the two model files> cargo run --release
//! --example read_label -- [--catalog | --brands A,B] <photo.jpg>...`
//!
//! Brands come from the fixed list, plus the names `--brands` gives, or
//! with `--catalog` from the filament catalog itself (downloaded, or the
//! copy kept in the temp folder from an earlier run).

use rollcall::{
    catalog::Catalog,
    config::{CatalogConfig, OcrConfig},
    scraper::{brands::BrandIndex, label, label_text, ocr},
};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let mut photos = Vec::new();
    let mut extra: Vec<String> = Vec::new();
    let mut use_catalog = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--catalog" => use_catalog = true,
            "--brands" => extra.extend(
                args.next()
                    .unwrap_or_default()
                    .split(',')
                    .map(|b| b.trim().to_string()),
            ),
            _ => photos.push(arg),
        }
    }
    let Ok(dir) = std::env::var("OCR_TEST_MODELS") else {
        eprintln!("set OCR_TEST_MODELS to the folder with the two OCR model files");
        std::process::exit(2);
    };
    if photos.is_empty() {
        eprintln!("usage: read_label [--catalog | --brands A,B] <photo.jpg>...");
        std::process::exit(2);
    }

    let brands = if use_catalog {
        let tmp = std::env::temp_dir().join("rollcall-read-label");
        let defaults = CatalogConfig::default();
        let catalog = Catalog::new(CatalogConfig {
            cache: tmp.join("catalog.json.gz"),
            spoolmandb_cache: tmp.join("spoolmandb.json"),
            rollcalldb_cache: tmp.join("rollcalldb.json"),
            ..defaults
        })
        .expect("catalog");
        // A search loads every source.
        if let Err(e) = catalog.search("pla", 1).await {
            eprintln!("the catalog didn't load ({e:#}); using the fixed list");
        }
        catalog.brands().await
    } else {
        Arc::new(BrandIndex::new(extra.iter().map(String::as_str)))
    };
    eprintln!("{} brand names", brands.len());

    // The models are copied from that folder into one of their own.
    let models = ocr::OcrModels::new(
        OcrConfig {
            models_url: dir,
            models_dir: std::env::temp_dir().join("rollcall-read-label-models"),
        },
        ocr::client().expect("client"),
    );
    for path in photos {
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let photo = label::Checked {
            media_type: "image/jpeg",
            bytes: Arc::new(bytes),
        };
        let started = std::time::Instant::now();
        let text = models.read_text(&[photo]).await.expect("read the text");
        println!(
            "===== {path} ({:?})\n{text}\n----- parsed:",
            started.elapsed()
        );
        let (draft, lot) = label_text::parse(&text, &brands);
        let mut fields = serde_json::to_value(&draft).expect("json");
        if let Some(map) = fields.as_object_mut() {
            map.retain(|_, v| !v.is_null());
            if let Some(lot) = lot {
                map.insert("lot_number".into(), lot.into());
            }
        }
        println!("{}", serde_json::to_string_pretty(&fields).expect("json"));
    }
}
