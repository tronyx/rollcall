use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpoolStatus {
    Sealed,
    Active,
    Drying,
    Empty,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightEventKind {
    Initial,
    Print,
    QuickAdjust,
    WeighIn,
    Correction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    DryBox,
    AmsSlot,
    Printer,
    Dryer,
    Shelf,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpecSource {
    #[default]
    Manual,
    Scraped,
    Llm,
}

/// How a filament looks once printed, which the swatch draws. A filament
/// without one (`None`) is drawn plain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    Matte,
    /// The usual shine of a basic filament.
    Glossy,
    Silk,
    /// See-through, clear ones included.
    Translucent,
    /// Glitter, galaxy and the like.
    Sparkle,
    /// Glows in the dark.
    Glow,
    Marble,
    Wood,
    /// The look of carbon fibre.
    Carbon,
}

impl Finish {
    pub const ALL: [Finish; 9] = [
        Finish::Matte,
        Finish::Glossy,
        Finish::Silk,
        Finish::Translucent,
        Finish::Sparkle,
        Finish::Glow,
        Finish::Marble,
        Finish::Wood,
        Finish::Carbon,
    ];
}

/// How a filament of several colors carries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MultiColor {
    /// Side by side along the whole strand (dual and tri-color filament).
    Coextruded,
    /// One after another along the spool (gradient and rainbow filament).
    Gradient,
}

/// How a spool (or a piece of equipment) was acquired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionKind {
    #[default]
    Bought,
    Gift,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentCategory {
    Equipment,
    Accessory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrintSlotStatus {
    Pending,
    Logged,
    Skipped,
}

/// How a print went. A failed print still used its filament.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrintOutcome {
    Success,
    Failed,
}

/// Why a print failed, picked when marking it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrintFailureReason {
    /// It came off the bed.
    Adhesion,
    /// Loose strands in the air: it lost its footing partway.
    Spaghetti,
    /// The nozzle clogged, or it under-extruded.
    Clog,
    /// The layers shifted sideways.
    LayerShift,
    /// Corners lifted, or it cracked between layers.
    Warping,
    /// The filament ran out, snapped or tangled.
    Filament,
    /// Power, the printer or the connection stopped it.
    Power,
    Other,
}

/// What another account may do in a shared location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShareAccess {
    View,
    Edit,
}

/// The type of a custom field's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Boolean,
    Choice,
    Date,
}

/// What the signed-in account may do with a spool or location.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    View,
    Edit,
    Owner,
}

impl Access {
    /// From the `access` text a query computed.
    pub fn parse(s: Option<&str>) -> Option<Self> {
        s?.parse().ok()
    }

    pub fn can_edit(self) -> bool {
        self >= Self::Edit
    }
}

crate::text_enum!(SpoolStatus { Sealed => "sealed", Active => "active", Drying => "drying", Empty => "empty", Archived => "archived" });
crate::text_enum!(WeightEventKind { Initial => "initial", Print => "print", QuickAdjust => "quick_adjust", WeighIn => "weigh_in", Correction => "correction" });
crate::text_enum!(LocationKind { DryBox => "dry_box", AmsSlot => "ams_slot", Printer => "printer", Dryer => "dryer", Shelf => "shelf", Other => "other" });
crate::text_enum!(SpecSource { Manual => "manual", Scraped => "scraped", Llm => "llm" });
crate::text_enum!(Finish { Matte => "matte", Glossy => "glossy", Silk => "silk", Translucent => "translucent", Sparkle => "sparkle", Glow => "glow", Marble => "marble", Wood => "wood", Carbon => "carbon" });
crate::text_enum!(MultiColor { Coextruded => "coextruded", Gradient => "gradient" });
crate::text_enum!(AcquisitionKind { Bought => "bought", Gift => "gift", Other => "other" });
crate::text_enum!(EquipmentCategory { Equipment => "equipment", Accessory => "accessory" });
crate::text_enum!(PrintSlotStatus { Pending => "pending", Logged => "logged", Skipped => "skipped" });
crate::text_enum!(PrintOutcome { Success => "success", Failed => "failed" });
crate::text_enum!(PrintFailureReason { Adhesion => "adhesion", Spaghetti => "spaghetti", Clog => "clog", LayerShift => "layer_shift", Warping => "warping", Filament => "filament", Power => "power", Other => "other" });
crate::text_enum!(ShareAccess { View => "view", Edit => "edit" });
crate::text_enum!(FieldKind { Text => "text", Number => "number", Boolean => "boolean", Choice => "choice", Date => "date" });
crate::text_enum!(Access { View => "view", Edit => "edit", Owner => "owner" });
