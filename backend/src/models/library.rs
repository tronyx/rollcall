use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A model in your library: one or more printable files and what you know
/// about them.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct LibraryModel {
    pub id: Uuid,
    pub name: String,
    pub designer: Option<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub notes: Option<String>,
    pub parent_id: Option<Uuid>,
    /// Where it came from in the library folder, for models a scan added.
    pub library_path: Option<String>,
    pub file_count: i64,
    pub size_bytes: i64,
    /// Prints logged for it.
    #[sqlx(skip)]
    pub print_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// `/api/models/{id}/thumbnail?v=...` when it has one.
    #[sqlx(skip)]
    pub thumbnail_url: Option<String>,
    #[sqlx(skip)]
    pub tags: Vec<String>,
    /// The file formats it has, like `["3mf", "stl"]`.
    #[sqlx(skip)]
    pub formats: Vec<String>,
}

/// One model with its files, parent and parts.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LibraryModelDetail {
    #[serde(flatten)]
    pub model: LibraryModel,
    pub parent_name: Option<String>,
    pub files: Vec<ModelFile>,
    pub children: Vec<LibraryModel>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ModelFile {
    pub id: Uuid,
    pub model_id: Uuid,
    /// `upload` or `library`.
    pub source: String,
    pub original_name: String,
    /// `stl`, `3mf`, `obj`, `step` or `stp`.
    pub format: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_at: DateTime<Utc>,
    /// What a 3MF was set up to print on, from the slicer's project
    /// settings: the printer, like `Bambu Lab X1 Carbon`.
    pub print_printer: Option<String>,
    /// The nozzle in mm, like `0.4`.
    pub print_nozzle_mm: Option<String>,
    /// The layer height in mm, like `0.2`.
    pub print_layer_mm: Option<String>,
    /// The build plate, like `Textured PEI Plate`.
    pub print_bed_type: Option<String>,
    /// How big it is, in mm: the width and depth (the longer side first)
    /// and height of its largest part. None for STEP, or a file that
    /// couldn't be measured.
    #[sqlx(try_from = "crate::db::OptDec")]
    pub size_x_mm: Option<rust_decimal::Decimal>,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub size_y_mm: Option<rust_decimal::Decimal>,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub size_z_mm: Option<rust_decimal::Decimal>,
    /// `/api/model-files/{id}/file`.
    #[sqlx(skip)]
    pub url: String,
    /// What a sliced 3MF says each plate takes; empty for the rest.
    #[sqlx(skip)]
    pub plates: Vec<SlicedPlate>,
}

fn yes() -> bool {
    true
}

/// One plate of a 3MF: what slicing it says it takes, or for one never
/// sliced, the filaments it's set to print with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SlicedPlate {
    pub plate: u32,
    /// False for a project saved without slicing: its filaments are the ones
    /// it's set to print with, with no grams.
    #[serde(default = "yes")]
    #[schema(required)]
    pub sliced: bool,
    pub grams: rust_decimal::Decimal,
    /// The slicer's estimate.
    pub seconds: Option<i64>,
    pub filaments: Vec<SlicedFilament>,
    /// Whether the 3MF has a picture of this plate, at
    /// `/api/model-files/{id}/plates/{plate}/picture`.
    #[serde(default)]
    #[schema(required)]
    pub picture: bool,
    /// How many objects the plate prints, when slicing says.
    #[serde(default)]
    pub objects: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SlicedFilament {
    pub filament_type: Option<String>,
    pub color_hex: Option<String>,
    pub grams: rust_decimal::Decimal,
}

/// `POST /api/model-files/{id}/open-link`: where a slicer can fetch the
/// file without signing in, for a few minutes.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OpenLink {
    /// `/api/open/{token}/{file name}`.
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

impl ModelFile {
    pub fn with_url(mut self) -> Self {
        self.url = format!("/api/model-files/{}/file", self.id);
        self
    }
}

/// `PUT /api/models/{id}`: everything you can change about a model.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveModel {
    pub name: String,
    #[serde(default)]
    pub designer: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// `GET /api/models`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct ModelFilter {
    pub q: Option<String>,
    pub tag: Option<String>,
    pub designer: Option<String>,
    pub license: Option<String>,
    pub format: Option<String>,
    /// Only models with a 3MF set up for this printer.
    pub printer: Option<String>,
    /// Only models with a 3MF set up for this nozzle, in mm.
    pub nozzle: Option<String>,
    /// Only the parts of this model.
    pub parent_id: Option<Uuid>,
    /// `name` (default), `newest`, `oldest` or `size`.
    pub sort: Option<String>,
}

/// The tags, designers and licenses in your library, for the filters.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ModelFacets {
    pub tags: Vec<FacetCount>,
    pub designers: Vec<FacetCount>,
    pub licenses: Vec<FacetCount>,
    /// The printers your 3MFs are set up for, by how many models.
    pub printers: Vec<FacetCount>,
    /// The nozzles your 3MFs are set up for, in mm.
    pub nozzles: Vec<FacetCount>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct FacetCount {
    pub name: String,
    pub count: i64,
}

/// Files with the same contents, in one or more models.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DuplicateFiles {
    pub sha256: String,
    pub size_bytes: i64,
    pub files: Vec<DuplicateFile>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct DuplicateFile {
    pub id: Uuid,
    pub model_id: Uuid,
    pub model_name: String,
    pub original_name: String,
    #[sqlx(skip)]
    #[serde(skip)]
    pub sha256: String,
}

/// A model of yours that an upload would repeat.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UploadDuplicate {
    pub id: Uuid,
    pub name: String,
    /// It has a file with the same contents as one uploaded.
    pub same_file: bool,
    /// It has the name the new model would get.
    pub same_name: bool,
    /// Its files with the same contents.
    pub files: Vec<String>,
    /// It has files from the library folder, which an upload can't replace.
    pub in_library_folder: bool,
}

/// The body of a `409` from `POST /api/models` with `duplicates=ask`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UploadConflict {
    pub name: String,
    /// A free name for keeping both, like `Benchy (2)`.
    pub suggested_name: String,
    pub duplicates: Vec<UploadDuplicate>,
}

/// `POST /api/models/batch`: one change to many models.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ModelBatch {
    pub ids: Vec<Uuid>,
    #[serde(default)]
    pub add_tags: Vec<String>,
    #[serde(default)]
    pub remove_tags: Vec<String>,
    /// Set (an empty string clears it); left out, unchanged.
    #[serde(default)]
    pub designer: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub delete: bool,
}

/// What a scan of the library folder found.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct LibraryScan {
    pub models_added: usize,
    pub files_added: usize,
    pub files_removed: usize,
    /// Files found again under a new name or in a renamed folder, kept
    /// with their model.
    pub files_moved: usize,
    /// Files it couldn't read, with why.
    pub problems: Vec<String>,
}
