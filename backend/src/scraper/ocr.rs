//! Reading the text on a spool's label (OCR) with `ocrs`.
//!
//! `ocrs` needs two model files, one that finds text and one that reads it.
//! They aren't built in: the first read downloads them from
//! `OCR_MODELS_URL` (a dated folder on the Rollcall Filament Database's
//! site, or a local folder) into `OCR_MODELS_DIR`, checks each against the
//! SHA-256 hash pinned here, and keeps them, so later starts need no
//! network. Once loaded, the engine stays in memory for the life of the
//! process. A failed download or load is the answer for every read in the
//! next 30 seconds, those waiting on it included; the first read after
//! that tries again.
//!
//! [`OcrModels::read_text`] turns the photos into plain text, line by line,
//! for the label parser.

use crate::{config::OcrConfig, scraper::label};
use base64::Engine as _;
use image::{DynamicImage, ImageDecoder, ImageError, ImageReader, Limits, RgbImage};
use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{OnceCell, Semaphore};

/// The two model files, by name, with the SHA-256 hash each must have:
/// text detection first, then text recognition.
pub const MODELS: [(&str, &str); 2] = [
    (
        "text-detection.onnx",
        "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
    ),
    (
        "text-recognition.onnx",
        "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
    ),
];

/// More than either model file needs (2.5 and 9.7 MB): a bigger download
/// is cut off rather than read into memory.
const MAX_MODEL_BYTES: usize = 64 * 1024 * 1024;

/// The longest side a photo is read at. A phone photo (4000 px or more) is
/// scaled down to it first: label text stays legible, and reading takes a
/// fraction of the time.
const MAX_SIDE: u32 = 1568;

/// The largest photo decoded, a side and in memory. A photo is at most
/// 5 MB as sent, but a picture of one colour compresses to almost nothing
/// whatever its size, so the size it declares is checked before decoding.
/// A 12000 px side is more than any phone takes; 256 MiB holds a 48 MP
/// photo as RGB (144 MB) but not a grey 20000 × 20000 one.
const MAX_PHOTO_SIDE: u32 = 12_000;
const MAX_PHOTO_ALLOC: u64 = 256 * 1024 * 1024;

/// What a photo that can't be decoded reads as. The decoder's own words go
/// to the log.
const NOT_A_PICTURE: &str = "the photo couldn't be opened as a picture";

/// The most one file's download may take, so a server that stops sending
/// can't hold every read up behind it.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// How long a failure to download or load the files is the answer for
/// every read, before one tries again. Reads that arrive while the files
/// are being had wait for that attempt, and if it fails they all get its
/// error, rather than each trying again in turn.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// How many reads decode photos or run the engine at once. Decoding a
/// photo can take up to [`MAX_PHOTO_ALLOC`], so many reads at once wait
/// their turn rather than each holding that much.
const READS_AT_ONCE: usize = 2;

/// What a user sees when the files can't be had. Anyone may read a label,
/// so the server's paths and addresses go to the log, for the admin.
const SEE_THE_LOG: &str = "An admin can find the details in the server log.";

#[derive(Debug, Clone, thiserror::Error)]
pub enum OcrError {
    /// The files couldn't be downloaded or saved. A short message for the
    /// user; from where, and the folder to copy them into by hand, are in
    /// the log.
    #[error("{0}")]
    Download(String),
    /// A downloaded file isn't the one expected. It isn't kept. Which file,
    /// and where correct copies go, are in the log.
    #[error(
        "A downloaded file for reading label text wasn't the one expected, so it wasn't kept. \
         An admin can find the details in the server log."
    )]
    Hash { file: String },
    /// The files are there but the engine couldn't be made from them. A
    /// short message for the user; which file and why are in the log.
    #[error(
        "The files for reading label text couldn't be loaded. \
         An admin can find the details in the server log."
    )]
    Load(String),
    /// A photo can't be decoded or is too big: the sender's to fix.
    #[error("The photo couldn't be read: {0}")]
    Photo(String),
    /// The engine failed on a photo it could open, or stopped.
    #[error("The text on the photo couldn't be read: {0}")]
    Engine(String),
}

/// The client the model files are downloaded with. Each file's download
/// has its own time limit ([`DOWNLOAD_TIMEOUT`]).
pub fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .build()
}

/// The model files and, once loaded, the engine made from them.
pub struct OcrModels {
    cfg: OcrConfig,
    client: reqwest::Client,
    /// (file name, SHA-256 in lowercase hex): [`MODELS`] outside tests.
    models: [(String, String); 2],
    /// The checked files, once both are in `models_dir`. Concurrent first
    /// calls share one download; an error leaves it empty.
    files: OnceCell<[PathBuf; 2]>,
    engine: OnceCell<Arc<OcrEngine>>,
    /// [`DOWNLOAD_TIMEOUT`] outside tests.
    download_timeout: Duration,
    /// [`READS_AT_ONCE`] permits, one held by each read while it decodes
    /// photos or runs the engine.
    reads: Arc<Semaphore>,
    /// The last failure to make the engine, and when: the answer until
    /// `retry_after` has passed.
    failed: std::sync::Mutex<Option<(Instant, OcrError)>>,
    /// [`RETRY_AFTER`] outside tests.
    retry_after: Duration,
}

impl OcrModels {
    pub fn new(cfg: OcrConfig, client: reqwest::Client) -> Self {
        Self::with_models(
            cfg,
            client,
            MODELS.map(|(n, h)| (n.to_string(), h.to_string())),
            DOWNLOAD_TIMEOUT,
        )
    }

    fn with_models(
        cfg: OcrConfig,
        client: reqwest::Client,
        models: [(String, String); 2],
        download_timeout: Duration,
    ) -> Self {
        Self {
            cfg,
            client,
            models,
            files: OnceCell::new(),
            engine: OnceCell::new(),
            download_timeout,
            reads: Arc::new(Semaphore::new(READS_AT_ONCE)),
            failed: std::sync::Mutex::new(None),
            retry_after: RETRY_AFTER,
        }
    }

    /// The engine, loading the model files (and downloading them first if
    /// they aren't in `models_dir` yet) on the first call. A failure is
    /// the answer for [`RETRY_AFTER`], to the reads waiting on it too.
    pub async fn engine(&self) -> Result<Arc<OcrEngine>, OcrError> {
        self.engine
            .get_or_try_init(|| async {
                // Reads that waited on a failed attempt take their turn
                // here one by one: they get its error instead of trying again.
                if let Some(e) = self.recent_failure() {
                    return Err(e);
                }
                let made = async {
                    let [detection, recognition] = self.ensure_files().await?;
                    tokio::task::spawn_blocking(move || load(&detection, &recognition))
                        .await
                        .map_err(|e| load_failed(e.to_string()))?
                        .map(Arc::new)
                }
                .await;
                if let Err(e) = &made {
                    *self.failed.lock().expect("failure lock") = Some((Instant::now(), e.clone()));
                }
                made
            })
            .await
            .cloned()
    }

    /// The last failure to make the engine, if it was less than
    /// `retry_after` ago.
    fn recent_failure(&self) -> Option<OcrError> {
        self.failed
            .lock()
            .expect("failure lock")
            .as_ref()
            .filter(|(at, _)| at.elapsed() < self.retry_after)
            .map(|(_, e)| e.clone())
    }

    /// The two files' paths in `models_dir`, each with the right hash:
    /// the ones there already, or ones downloaded from `models_url`.
    async fn ensure_files(&self) -> Result<[PathBuf; 2], OcrError> {
        self.files
            .get_or_try_init(|| async {
                let [a, b] = &self.models;
                Ok([self.ensure_file(a).await?, self.ensure_file(b).await?])
            })
            .await
            .cloned()
    }

    /// One file in `models_dir`, downloaded unless it's there with the
    /// right hash. A download is written next to it as
    /// `<name>.<pid>.<n>.part`, then renamed, so a file at the final name is
    /// always whole.
    async fn ensure_file(&self, (name, hash): &(String, String)) -> Result<PathBuf, OcrError> {
        let path = self.cfg.models_dir.join(name);
        let existing = path.clone();
        let present = tokio::task::spawn_blocking(move || {
            std::fs::read(&existing).ok().map(|b| sha256_hex(&b))
        })
        .await
        .ok()
        .flatten();
        if present.as_ref() == Some(hash) {
            return Ok(path);
        }

        let source = self.source(name);
        let fetched = tokio::time::timeout(self.download_timeout, self.fetch(&source))
            .await
            .unwrap_or_else(|_| {
                Err(anyhow::anyhow!(
                    "no answer within {} seconds",
                    self.download_timeout.as_secs_f32()
                ))
            });
        let bytes = fetched.map_err(|e| {
            tracing::warn!(
                "The OCR model file {name} couldn't be downloaded from {source}: {e:#}. \
                 Without a connection, copy {} from {} into {} (OCR_MODELS_DIR) by hand.",
                self.names(),
                self.cfg.models_url,
                self.cfg.models_dir.display(),
            );
            OcrError::Download(format!(
                "The files for reading label text couldn't be downloaded. {SEE_THE_LOG}"
            ))
        })?;
        let (bytes, got) = tokio::task::spawn_blocking(move || {
            let got = sha256_hex(&bytes);
            (bytes, got)
        })
        .await
        .map_err(|e| {
            tracing::warn!("Checking the OCR model file {name} stopped: {e}");
            OcrError::Download(format!(
                "The files for reading label text couldn't be downloaded. {SEE_THE_LOG}"
            ))
        })?;
        if &got != hash {
            tracing::warn!(
                "The OCR model file {name} from {source} has SHA-256 {got}, but this version \
                 of Rollcall expects {hash}, so it wasn't kept. Check OCR_MODELS_URL, or copy \
                 the right {name} into {} (OCR_MODELS_DIR) by hand.",
                self.cfg.models_dir.display(),
            );
            return Err(OcrError::Hash { file: name.clone() });
        }
        self.save(&path, &bytes).await.map_err(|e| {
            tracing::warn!(
                "The OCR model file {name} couldn't be saved in {} (OCR_MODELS_DIR): {e}",
                self.cfg.models_dir.display(),
            );
            OcrError::Download(format!(
                "The files for reading label text couldn't be saved. {SEE_THE_LOG}"
            ))
        })?;
        tracing::info!("Downloaded the OCR model file {name} from {source}");
        Ok(path)
    }

    /// Where `name` is read from: in the folder `models_url` names, an
    /// address or a local folder's path.
    fn source(&self, name: &str) -> String {
        let base = self.cfg.models_url.trim();
        if is_http(base) {
            format!("{}/{name}", base.trim_end_matches('/'))
        } else {
            Path::new(base).join(name).display().to_string()
        }
    }

    /// The bytes at `source`, an address or a local file.
    async fn fetch(&self, source: &str) -> anyhow::Result<Vec<u8>> {
        if !is_http(source) {
            return Ok(tokio::fs::read(source).await?);
        }
        let mut res = self.client.get(source).send().await?.error_for_status()?;
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            body.extend_from_slice(&chunk);
            anyhow::ensure!(
                body.len() <= MAX_MODEL_BYTES,
                "larger than {} MB",
                MAX_MODEL_BYTES / 1024 / 1024
            );
        }
        Ok(body)
    }

    /// Writes `bytes` to a temporary file of this process's own
    /// (`<name>.<pid>.<n>.part`, so two Rollcalls sharing the folder don't
    /// write into one), flushes it to the disk, and renames it to `path`.
    async fn save(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        use std::sync::atomic::{AtomicU64, Ordering};
        use tokio::io::AsyncWriteExt;
        static N: AtomicU64 = AtomicU64::new(0);

        tokio::fs::create_dir_all(&self.cfg.models_dir).await?;
        let mut part = path.as_os_str().to_owned();
        part.push(format!(
            ".{}.{}.part",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let part = PathBuf::from(part);
        let written = async {
            let mut file = tokio::fs::File::create(&part).await?;
            file.write_all(bytes).await?;
            file.sync_all().await?;
            drop(file);
            tokio::fs::rename(&part, path).await
        }
        .await;
        if written.is_err() {
            tokio::fs::remove_file(&part).await.ok();
        }
        written
    }

    /// The text on `photos`: each photo's lines in reading order, one per
    /// line, and a blank line between photos. Empty when nothing was read.
    /// The photos are decoded before the engine is loaded, so a photo that
    /// can't be read fails without downloading anything. Decoding and
    /// reading each wait for one of [`READS_AT_ONCE`] turns; the turn goes
    /// with the blocking task, so a read given up on keeps it until its
    /// work is done.
    pub async fn read_text(&self, photos: &[label::Checked]) -> Result<String, OcrError> {
        if photos.is_empty() {
            return Ok(String::new());
        }
        let photos = photos.to_vec();
        let turn = self.turn().await?;
        let images = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            photos.iter().map(decode).collect::<Result<Vec<_>, _>>()
        })
        .await
        .map_err(stopped)??;
        let engine = self.engine().await?;
        let turn = self.turn().await?;
        tokio::task::spawn_blocking(move || {
            let _turn = turn;
            let mut texts = Vec::new();
            for image in &images {
                let text = read_lines(&engine, image)?;
                if !text.is_empty() {
                    texts.push(text);
                }
            }
            Ok(texts.join("\n\n"))
        })
        .await
        .map_err(stopped)?
    }

    /// A turn to decode or read, waiting for one if [`READS_AT_ONCE`] are
    /// taken.
    async fn turn(&self) -> Result<tokio::sync::OwnedSemaphorePermit, OcrError> {
        Arc::clone(&self.reads)
            .acquire_owned()
            .await
            .map_err(|_| OcrError::Engine("reading it stopped unexpectedly".into()))
    }

    /// The files' names, for the log.
    fn names(&self) -> String {
        let [(a, _), (b, _)] = &self.models;
        format!("{a} and {b}")
    }
}

fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn sha256_hex(bytes: &[u8]) -> String {
    crate::secrets::hex(&Sha256::digest(bytes))
}

/// A blocking task for a read that didn't finish (it panicked).
fn stopped(e: tokio::task::JoinError) -> OcrError {
    tracing::warn!("Reading a photo's text stopped: {e}");
    OcrError::Engine("reading it stopped unexpectedly".into())
}

/// A photo as RGB pixels, turned the way its EXIF orientation says and
/// scaled down so its longer side is at most [`MAX_SIDE`]. Slow for a big
/// photo: run off the async runtime.
fn decode(photo: &label::Checked) -> Result<RgbImage, OcrError> {
    let not_a_picture = |e: &dyn std::fmt::Display| {
        tracing::warn!("A {} photo couldn't be decoded: {e}", photo.media_type);
        OcrError::Photo(NOT_A_PICTURE.into())
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(photo.data.as_bytes())
        .map_err(|e| not_a_picture(&e))?;
    let image = decode_limited(&bytes).map_err(|e| match e {
        ImageError::Limits(_) => {
            tracing::warn!("A {} photo is too big to decode: {e}", photo.media_type);
            OcrError::Photo("the picture is too big to read".into())
        }
        e => not_a_picture(&e),
    })?;
    Ok(image.into_rgb8())
}

/// The picture in `bytes`, refused before decoding if it declares more
/// than [`MAX_PHOTO_SIDE`] a side or [`MAX_PHOTO_ALLOC`] of pixels;
/// scaled down (in its own colour type, no larger copy) and then turned
/// upright.
fn decode_limited(bytes: &[u8]) -> Result<DynamicImage, ImageError> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PHOTO_SIDE);
    limits.max_image_height = Some(MAX_PHOTO_SIDE);
    limits.max_alloc = Some(MAX_PHOTO_ALLOC);
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder()?;
    limits.reserve(decoder.total_bytes())?;
    // Broken EXIF isn't worth refusing the photo for: read it as it is.
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    if image.width().max(image.height()) > MAX_SIDE {
        // Fits it within MAX_SIDE × MAX_SIDE, keeping the shape.
        image = image.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    // After scaling, so a quarter turn copies the small picture.
    image.apply_orientation(orientation);
    Ok(image)
}

/// The lines of text on one photo, in reading order, trimmed, without
/// empty ones.
fn read_lines(engine: &OcrEngine, image: &RgbImage) -> Result<String, OcrError> {
    let failed = |e: &dyn std::fmt::Display| {
        tracing::warn!("ocrs couldn't read a photo: {e}");
        OcrError::Engine("the text-reading engine failed on it".into())
    };
    let source =
        ImageSource::from_bytes(image.as_raw(), image.dimensions()).map_err(|e| failed(&e))?;
    let input = engine.prepare_input(source).map_err(|e| failed(&e))?;
    let words = engine.detect_words(&input).map_err(|e| failed(&e))?;
    let lines = engine.find_text_lines(&input, &words);
    let lines = engine
        .recognize_text(&input, &lines)
        .map_err(|e| failed(&e))?;
    Ok(lines
        .iter()
        .flatten()
        .map(|line| line.to_string().trim().to_string())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

/// The engine made from the two files. Slow (parsing ~12 MB of model):
/// run off the async runtime.
fn load(detection: &Path, recognition: &Path) -> Result<OcrEngine, OcrError> {
    let model = |path: &Path| {
        rten::Model::load_file(path).map_err(|e| load_failed(format!("{}: {e}", path.display())))
    };
    OcrEngine::new(OcrEngineParams {
        detection_model: Some(model(detection)?),
        recognition_model: Some(model(recognition)?),
        ..Default::default()
    })
    .map_err(|e| load_failed(e.to_string()))
}

/// A [`OcrError::Load`], with the detail (which may name a file under
/// `OCR_MODELS_DIR`) in the log rather than in what the user sees.
fn load_failed(detail: String) -> OcrError {
    tracing::warn!(
        "couldn't load the files for reading label text: {detail}. \
         Deleting them from OCR_MODELS_DIR makes Rollcall download them again"
    );
    OcrError::Load(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, extract::State, http::StatusCode, http::Uri};
    use std::{collections::HashMap, sync::Mutex};

    const DETECTION: &[u8] = b"pretend text detection model";
    const RECOGNITION: &[u8] = b"pretend text recognition model";

    fn sha(bytes: &[u8]) -> String {
        sha256_hex(bytes)
    }

    /// The fixture files' names and hashes.
    fn fixture_models() -> [(String, String); 2] {
        [
            ("text-detection.onnx".into(), sha(DETECTION)),
            ("text-recognition.onnx".into(), sha(RECOGNITION)),
        ]
    }

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rc-ocr-{name}-{}", uuid::Uuid::now_v7()))
    }

    /// Files a test server serves (changeable while it runs) and the number
    /// of requests for each.
    #[derive(Clone, Default)]
    struct Served {
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        hits: Arc<Mutex<HashMap<String, usize>>>,
    }

    impl Served {
        fn set(&self, name: &str, bytes: &[u8]) {
            self.files
                .lock()
                .unwrap()
                .insert(name.into(), bytes.to_vec());
        }
        fn hits(&self, name: &str) -> usize {
            self.hits.lock().unwrap().get(name).copied().unwrap_or(0)
        }
    }

    /// A local server under `/ocr/2026-12-15/` serving the fixture files.
    /// Each answer waits a little, so overlapping first calls overlap.
    async fn serve() -> (String, Served) {
        let served = Served::default();
        served.set("text-detection.onnx", DETECTION);
        served.set("text-recognition.onnx", RECOGNITION);
        async fn file(State(s): State<Served>, uri: Uri) -> Result<Vec<u8>, StatusCode> {
            let name = uri
                .path()
                .strip_prefix("/ocr/2026-12-15/")
                .ok_or(StatusCode::NOT_FOUND)?
                .to_string();
            *s.hits.lock().unwrap().entry(name.clone()).or_default() += 1;
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let bytes = s.files.lock().unwrap().get(&name).cloned();
            bytes.ok_or(StatusCode::NOT_FOUND)
        }
        let app = Router::new().fallback(file).with_state(served.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}/ocr/2026-12-15/"), served)
    }

    fn models(url: &str, dir: &Path) -> OcrModels {
        models_timing_out(url, dir, DOWNLOAD_TIMEOUT)
    }

    fn models_timing_out(url: &str, dir: &Path, timeout: Duration) -> OcrModels {
        OcrModels::with_models(
            OcrConfig {
                models_url: url.into(),
                models_dir: dir.to_path_buf(),
            },
            reqwest::Client::new(),
            fixture_models(),
            timeout,
        )
    }

    /// The names in `dir` ending in `.part` (none if `dir` doesn't exist).
    fn part_files(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".part"))
            .collect()
    }

    /// A server that sends the headers and a few bytes, then nothing more.
    #[tokio::test]
    async fn a_download_that_stalls_times_out_and_isnt_remembered() {
        async fn stall() -> Body {
            let start = futures_util::stream::once(async {
                Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"pre"))
            });
            Body::from_stream(futures_util::StreamExt::chain(
                start,
                futures_util::stream::pending(),
            ))
        }
        let app = Router::new().fallback(stall);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let url = format!("http://{addr}/ocr/");
        let dir = temp_dir("stall");
        let m = models_timing_out(&url, &dir, Duration::from_millis(200));

        for _ in 0..2 {
            let e = tokio::time::timeout(Duration::from_secs(5), m.ensure_files())
                .await
                .expect("the download should give up by itself")
                .unwrap_err();
            assert!(matches!(e, OcrError::Download(_)), "{e:?}");
            assert_short_user_message(&e.to_string(), &url, &dir);
        }
        let e = tokio::time::timeout(Duration::from_secs(5), m.engine())
            .await
            .expect("the download should give up by itself")
            .err()
            .unwrap();
        assert!(matches!(e, OcrError::Download(_)), "{e:?}");
        assert!(part_files(&dir).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn downloads_both_files_once_and_keeps_them() {
        let (url, served) = serve().await;
        let dir = temp_dir("download");
        let m = models(&url, &dir);

        let [det, rec] = m.ensure_files().await.unwrap();
        assert_eq!(det, dir.join("text-detection.onnx"));
        assert_eq!(rec, dir.join("text-recognition.onnx"));
        assert_eq!(std::fs::read(&det).unwrap(), DETECTION);
        assert_eq!(std::fs::read(&rec).unwrap(), RECOGNITION);

        m.ensure_files().await.unwrap();
        assert_eq!(served.hits("text-detection.onnx"), 1);
        assert_eq!(served.hits("text-recognition.onnx"), 1);
        // No leftovers from the download.
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["text-detection.onnx", "text-recognition.onnx"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_url_without_a_trailing_slash_is_a_folder() {
        let (url, served) = serve().await;
        let dir = temp_dir("slash");
        models(url.trim_end_matches('/'), &dir)
            .ensure_files()
            .await
            .unwrap();
        assert_eq!(served.hits("text-detection.onnx"), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_wrong_hash_keeps_nothing_and_isnt_remembered() {
        let (url, served) = serve().await;
        served.set("text-detection.onnx", b"something else");
        let dir = temp_dir("hash");
        let m = models(&url, &dir);

        let e = m.ensure_files().await.unwrap_err();
        assert!(
            matches!(&e, OcrError::Hash { file } if file == "text-detection.onnx"),
            "{e:?}"
        );
        assert!(!dir.join("text-detection.onnx").exists());
        assert_eq!(part_files(&dir), Vec::<String>::new());
        assert_short_user_message(&e.to_string(), &url, &dir);

        // Fixed upstream: the next call tries again.
        served.set("text-detection.onnx", DETECTION);
        m.ensure_files().await.unwrap();
        assert_eq!(
            std::fs::read(dir.join("text-detection.onnx")).unwrap(),
            DETECTION
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn concurrent_first_calls_download_once() {
        let (url, served) = serve().await;
        let dir = temp_dir("concurrent");
        let m = models(&url, &dir);

        let (a, b) = tokio::join!(m.ensure_files(), m.ensure_files());
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(served.hits("text-detection.onnx"), 1);
        assert_eq!(served.hits("text-recognition.onnx"), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_local_folder_works_as_the_url() {
        let from = temp_dir("from");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("text-detection.onnx"), DETECTION).unwrap();
        std::fs::write(from.join("text-recognition.onnx"), RECOGNITION).unwrap();
        let dir = temp_dir("local");

        let [det, rec] = models(from.to_str().unwrap(), &dir)
            .ensure_files()
            .await
            .unwrap();
        assert_eq!(std::fs::read(det).unwrap(), DETECTION);
        assert_eq!(std::fs::read(rec).unwrap(), RECOGNITION);
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&from).ok();
    }

    #[tokio::test]
    async fn files_already_there_are_used_without_a_request() {
        let (url, served) = serve().await;
        let dir = temp_dir("present");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("text-detection.onnx"), DETECTION).unwrap();
        std::fs::write(dir.join("text-recognition.onnx"), RECOGNITION).unwrap();

        models(&url, &dir).ensure_files().await.unwrap();
        assert_eq!(served.hits("text-detection.onnx"), 0);
        assert_eq!(served.hits("text-recognition.onnx"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_file_there_with_the_wrong_hash_is_replaced() {
        let (url, served) = serve().await;
        let dir = temp_dir("stale");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("text-detection.onnx"), b"half a download").unwrap();
        std::fs::write(dir.join("text-recognition.onnx"), RECOGNITION).unwrap();

        models(&url, &dir).ensure_files().await.unwrap();
        assert_eq!(
            std::fs::read(dir.join("text-detection.onnx")).unwrap(),
            DETECTION
        );
        assert_eq!(served.hits("text-detection.onnx"), 1);
        assert_eq!(served.hits("text-recognition.onnx"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A message any user may see: plain, pointing to the log, and without
    /// the server's address for the files or its folder.
    fn assert_short_user_message(text: &str, url: &str, dir: &Path) {
        assert!(text.ends_with(SEE_THE_LOG), "{text}");
        assert!(!text.contains("OCR_MODELS"), "{text}");
        assert!(!text.contains(url.trim_end_matches('/')), "{text}");
        assert!(!text.contains(&dir.display().to_string()), "{text}");
        assert!(!text.contains(".onnx"), "{text}");
    }

    #[tokio::test]
    async fn a_failed_download_tells_the_user_to_ask_an_admin() {
        // Nothing listens on this port once the listener is dropped.
        let port = {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap().port()
        };
        let url = format!("http://127.0.0.1:{port}/ocr/");
        let dir = temp_dir("offline");
        let e = models(&url, &dir).ensure_files().await.unwrap_err();
        assert!(matches!(e, OcrError::Download(_)), "{e:?}");
        assert_short_user_message(&e.to_string(), &url, &dir);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_missing_file_upstream_is_a_download_error() {
        let (url, served) = serve().await;
        served.files.lock().unwrap().remove("text-recognition.onnx");
        let dir = temp_dir("missing");
        let e = models(&url, &dir).ensure_files().await.unwrap_err();
        assert!(matches!(e, OcrError::Download(_)), "{e:?}");
        assert_short_user_message(&e.to_string(), &url, &dir);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Reads waiting on a download that fails all get that failure, rather
    /// than each trying the download again in turn; a read after
    /// `retry_after` tries again.
    #[tokio::test]
    async fn reads_waiting_on_a_failed_download_share_the_failure() {
        let (url, served) = serve().await;
        served.files.lock().unwrap().remove("text-recognition.onnx");
        let dir = temp_dir("shared-failure");
        let mut m = models(&url, &dir);
        m.retry_after = Duration::from_secs(1);

        let results = futures_util::future::join_all((0..4).map(|_| m.engine())).await;
        let first = results[0].as_ref().err().unwrap().to_string();
        for r in &results {
            let e = r.as_ref().err().unwrap();
            assert!(matches!(e, OcrError::Download(_)), "{e:?}");
            assert_eq!(e.to_string(), first);
        }
        assert_short_user_message(&first, &url, &dir);
        assert_eq!(served.hits("text-recognition.onnx"), 1, "downloaded once");
        // Straight after, the failure is still the answer.
        assert!(m.engine().await.is_err());
        assert_eq!(served.hits("text-recognition.onnx"), 1);

        // Later, it tries again.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        served.set("text-recognition.onnx", RECOGNITION);
        let e = m.engine().await.err().unwrap();
        assert!(matches!(e, OcrError::Load(_)), "{e:?}");
        assert_eq!(served.hits("text-recognition.onnx"), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failure_is_shared_for_30_seconds() {
        assert_eq!(RETRY_AFTER, Duration::from_secs(30));
        let m = models("http://127.0.0.1:9/nothing/", &temp_dir("retry"));
        assert_eq!(m.retry_after, RETRY_AFTER);
    }

    #[tokio::test]
    async fn files_that_arent_models_dont_load() {
        let (url, _served) = serve().await;
        let dir = temp_dir("bad-model");
        let m = models(&url, &dir);
        let e = m.engine().await.err().unwrap();
        assert!(matches!(e, OcrError::Load(_)), "{e:?}");
        assert_short_user_message(&e.to_string(), &url, &dir);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The real model files, copied from the folder `OCR_TEST_MODELS` names
    /// into a new folder (returned too, to remove after). `None`, and the
    /// test skipped, when it's unset.
    fn real_models(name: &str) -> Option<(OcrModels, PathBuf)> {
        let Ok(from) = std::env::var("OCR_TEST_MODELS") else {
            eprintln!("{name}: skipped, OCR_TEST_MODELS isn't set");
            return None;
        };
        let dir = temp_dir(name);
        let m = OcrModels::new(
            OcrConfig {
                models_url: from,
                models_dir: dir.clone(),
            },
            reqwest::Client::new(),
        );
        Some((m, dir))
    }

    /// The real model files match [`MODELS`], load, and the engine is kept.
    #[tokio::test]
    async fn the_real_models_load_once() {
        let Some((m, dir)) = real_models("real") else {
            return;
        };
        let a = m.engine().await.unwrap();
        let b = m.engine().await.unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        std::fs::remove_dir_all(&dir).ok();
    }

    const LABEL_PNG: &[u8] = include_bytes!("../../tests/fixtures/ocr-label.png");

    fn photo(media_type: &'static str, bytes: &[u8]) -> label::Checked {
        use base64::Engine as _;
        label::Checked {
            media_type,
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    }

    /// The label fixture drawn 4000 px wide in the middle of a white
    /// 4000×3000 picture, as a JPEG: the size of a phone photo.
    fn big_jpeg() -> Vec<u8> {
        let label = image::load_from_memory(LABEL_PNG).unwrap().to_rgb8();
        let label = image::imageops::resize(
            &label,
            4000,
            4000 * label.height() / label.width(),
            image::imageops::FilterType::Triangle,
        );
        let mut big = image::RgbImage::from_pixel(4000, 3000, image::Rgb([255, 255, 255]));
        image::imageops::overlay(&mut big, &label, 0, i64::from((3000 - label.height()) / 2));
        jpeg_of(&big)
    }

    #[test]
    fn a_big_photo_is_scaled_down_to_1568_px() {
        let rgb = decode(&photo("image/jpeg", &big_jpeg())).unwrap();
        assert_eq!(rgb.dimensions(), (1568, 1176));
    }

    #[test]
    fn a_small_photo_keeps_its_size() {
        let rgb = decode(&photo("image/png", LABEL_PNG)).unwrap();
        assert_eq!(rgb.dimensions(), (1200, 400));
    }

    /// Fails before the models are needed, so it runs without them.
    #[tokio::test]
    async fn a_photo_that_cant_be_decoded_is_a_read_error() {
        let dir = temp_dir("undecodable");
        let m = models("http://127.0.0.1:9/nothing/", &dir);
        // A PNG's first bytes, then nothing a PNG decoder can use.
        let mut bytes = LABEL_PNG[..16].to_vec();
        bytes.extend_from_slice(b"not the rest of a picture");
        for p in [
            photo("image/png", &bytes),
            label::Checked {
                media_type: "image/png",
                data: "not base64!".into(),
            },
        ] {
            let e = m.read_text(&[p]).await.unwrap_err();
            assert!(
                matches!(&e, OcrError::Photo(m) if m == NOT_A_PICTURE),
                "{e:?}"
            );
        }
        assert!(!dir.exists(), "nothing should have been downloaded");
    }

    /// CRC-32 (as in PNG chunks), for building a PNG by hand.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// A PNG of a few dozen bytes that declares `w` × `h` pixels, 8-bit
    /// grey or (`rgba16`) 16-bit RGBA, 8 bytes a pixel.
    fn png_declaring(w: u32, h: u32, rgba16: bool) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let body = [kind, data].concat();
            png.extend_from_slice(&body);
            png.extend_from_slice(&crc32(&body).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        let (depth, colour) = if rgba16 { (16, 6) } else { (8, 0) };
        ihdr.extend_from_slice(&[depth, colour, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]);
        chunk(b"IEND", &[]);
        png
    }

    #[test]
    fn the_hand_built_png_is_a_png() {
        // So the next test is refused for its size, not for being broken.
        let mut reader =
            ImageReader::new(std::io::Cursor::new(png_declaring(20_000, 20_000, false)))
                .with_guessed_format()
                .unwrap();
        reader.no_limits();
        assert_eq!(reader.into_dimensions().unwrap(), (20_000, 20_000));
    }

    /// Refused from its header: nothing that size is allocated, and the
    /// models aren't needed.
    #[tokio::test]
    async fn a_photo_declaring_huge_dimensions_is_refused_quickly() {
        let dir = temp_dir("huge");
        let m = models("http://127.0.0.1:9/nothing/", &dir);
        // Too wide or high; within the sides but over the memory limit.
        for (w, h, rgba16) in [
            (20_000, 20_000, false),
            (12_001, 10, false),
            (10, 12_001, false),
            (6_000, 6_000, true),
        ] {
            let start = std::time::Instant::now();
            let e = m
                .read_text(&[photo("image/png", &png_declaring(w, h, rgba16))])
                .await
                .unwrap_err();
            assert!(
                matches!(&e, OcrError::Photo(m) if m.contains("too big")),
                "{w}×{h}: {e:?}"
            );
            assert!(start.elapsed() < Duration::from_secs(1), "{w}×{h}");
        }
        assert!(!dir.exists(), "nothing should have been downloaded");
    }

    /// `jpeg` with an EXIF block saying how to turn it (1 to 8), after
    /// its first two bytes (SOI).
    fn with_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08".to_vec();
        exif.extend_from_slice(&[0, 1]); // one entry:
        exif.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
        exif.extend_from_slice(&[0, 0, 0, 0]); // no next IFD
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(&exif);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn jpeg_of(image: &RgbImage) -> Vec<u8> {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(image)
            .unwrap();
        out
    }

    #[test]
    fn a_photo_is_turned_the_way_its_exif_says() {
        // 200 × 100: the left half black, the right half white.
        let side = RgbImage::from_fn(200, 100, |x, _| {
            image::Rgb(if x < 100 { [0; 3] } else { [255; 3] })
        });
        let plain = decode(&photo("image/jpeg", &jpeg_of(&side))).unwrap();
        assert_eq!(plain.dimensions(), (200, 100));

        // 6: turn 90° clockwise to view, so the left half ends up on top.
        let turned = decode(&photo("image/jpeg", &with_orientation(&jpeg_of(&side), 6))).unwrap();
        assert_eq!(turned.dimensions(), (100, 200));
        assert!(turned.get_pixel(50, 20).0[0] < 50, "top should be black");
        assert!(
            turned.get_pixel(50, 180).0[0] > 200,
            "bottom should be white"
        );
    }

    /// The fixture stored turned a quarter anticlockwise, with EXIF saying
    /// to turn it back, reads like the upright one.
    #[tokio::test]
    async fn reads_a_label_photographed_sideways() {
        let Some((m, dir)) = real_models("sideways") else {
            return;
        };
        let label = image::load_from_memory(LABEL_PNG).unwrap().to_rgb8();
        let stored = image::imageops::rotate270(&label);
        // Quality 100: at 90, JPEG ringing around this small, sharp-edged
        // text made ocrs read "PILA+".
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode_image(&stored)
            .unwrap();
        let jpeg = with_orientation(&jpeg, 6);
        let text = m.read_text(&[photo("image/jpeg", &jpeg)]).await.unwrap();
        eprintln!("read sideways: {text:?}");
        for want in ["eSUN", "PLA+", "1.75"] {
            assert!(text.contains(want), "{want} not in {text:?}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reads_take_turns_two_at_a_time() {
        let m = models("http://127.0.0.1:9/nothing/", &temp_dir("turns"));
        assert_eq!(m.reads.available_permits(), READS_AT_ONCE);
        assert_eq!(READS_AT_ONCE, 2);
    }

    /// More reads at once than there are turns all finish, and give every
    /// turn back. They fail on the photo, so the models aren't needed.
    #[tokio::test]
    async fn many_reads_at_once_all_finish() {
        let dir = temp_dir("many");
        let m = models("http://127.0.0.1:9/nothing/", &dir);
        let bad = photo("image/png", b"not a picture");
        let reads = (0..8).map(|_| m.read_text(std::slice::from_ref(&bad)));
        let results = tokio::time::timeout(
            Duration::from_secs(10),
            futures_util::future::join_all(reads),
        )
        .await
        .expect("every read should finish");
        for e in results {
            assert!(matches!(e, Err(OcrError::Photo(_))), "{e:?}");
        }
        assert_eq!(m.reads.available_permits(), READS_AT_ONCE);
        assert!(!dir.exists(), "nothing should have been downloaded");
    }

    /// The model files and their hashes are written twice: in [`MODELS`]
    /// and in the CI workflow that downloads them for the tests. They must
    /// agree, as must the dated folder they come from.
    #[test]
    fn the_ci_workflow_checks_the_same_models() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/tests.yml");
        let yml = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        for (name, hash) in MODELS {
            assert!(
                yml.contains(&format!("{hash}  {name}")),
                "{name} with {hash} isn't checked in {}",
                path.display()
            );
        }
        let url = crate::config::OCR_MODELS_URL.trim_end_matches('/');
        let folder = url.rsplit('/').next().unwrap();
        assert!(
            yml.contains(&format!("MODELS_URL: {url}\n")),
            "MODELS_URL in tests.yml isn't {url}"
        );
        assert!(
            yml.contains(&format!("key: ocr-models-{folder}\n")),
            "the OCR models' cache key in tests.yml isn't named for {folder}"
        );
    }

    #[tokio::test]
    async fn no_photos_read_as_nothing() {
        let dir = temp_dir("none");
        let m = models("http://127.0.0.1:9/nothing/", &dir);
        assert_eq!(m.read_text(&[]).await.unwrap(), "");
    }

    #[tokio::test]
    async fn reads_the_text_on_a_label() {
        let Some((m, dir)) = real_models("read") else {
            return;
        };
        let text = m.read_text(&[photo("image/png", LABEL_PNG)]).await.unwrap();
        eprintln!("read: {text:?}");
        for want in ["eSUN", "PLA+", "1.75"] {
            assert!(text.contains(want), "{want} not in {text:?}");
        }
        assert_eq!(text, text.trim());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn photos_are_separated_by_a_blank_line() {
        let Some((m, dir)) = real_models("two") else {
            return;
        };
        let one = m.read_text(&[photo("image/png", LABEL_PNG)]).await.unwrap();
        let two = m
            .read_text(&[photo("image/png", LABEL_PNG), photo("image/png", LABEL_PNG)])
            .await
            .unwrap();
        assert_eq!(two, format!("{one}\n\n{one}"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_blank_photo_reads_as_nothing() {
        let Some((m, dir)) = real_models("blank") else {
            return;
        };
        let mut png = Vec::new();
        image::RgbImage::from_pixel(800, 600, image::Rgb([255, 255, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(m.read_text(&[photo("image/png", &png)]).await.unwrap(), "");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A phone-sized photo: read, and in a release build within 10 s (a
    /// debug build's unoptimized maths is far slower, so it's only timed
    /// there for the log).
    #[tokio::test]
    async fn reads_a_phone_sized_jpeg_in_time() {
        let Some((m, dir)) = real_models("big") else {
            return;
        };
        let jpeg = photo("image/jpeg", &big_jpeg());
        m.engine().await.unwrap();
        let start = std::time::Instant::now();
        let text = m.read_text(&[jpeg]).await.unwrap();
        let took = start.elapsed();
        eprintln!("read {text:?} in {took:?}");
        for want in ["eSUN", "PLA+", "1.75"] {
            assert!(text.contains(want), "{want} not in {text:?}");
        }
        if !cfg!(debug_assertions) {
            assert!(took < Duration::from_secs(10), "took {took:?}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
