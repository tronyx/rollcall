use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpoolStatus {
    Sealed,
    Active,
    Drying,
    Empty,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeightEventKind {
    Initial,
    Print,
    QuickAdjust,
    WeighIn,
    Correction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    DryBox,
    AmsSlot,
    Printer,
    Dryer,
    Shelf,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecSource {
    #[default]
    Manual,
    Scraped,
    Llm,
}

/// How a spool (or a piece of equipment) was acquired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionKind {
    #[default]
    Bought,
    Gift,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentCategory {
    Equipment,
    Accessory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintSlotStatus {
    Pending,
    Logged,
    Skipped,
}

/// How a print went. A failed print still used its filament.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintOutcome {
    Success,
    Failed,
}

/// What another account may do in a shared location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareAccess {
    View,
    Edit,
}

/// The type of a custom field's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Boolean,
    Choice,
    Date,
}

/// What the signed-in account may do with a spool or location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
crate::text_enum!(AcquisitionKind { Bought => "bought", Gift => "gift", Other => "other" });
crate::text_enum!(EquipmentCategory { Equipment => "equipment", Accessory => "accessory" });
crate::text_enum!(PrintSlotStatus { Pending => "pending", Logged => "logged", Skipped => "skipped" });
crate::text_enum!(PrintOutcome { Success => "success", Failed => "failed" });
crate::text_enum!(ShareAccess { View => "view", Edit => "edit" });
crate::text_enum!(FieldKind { Text => "text", Number => "number", Boolean => "boolean", Choice => "choice", Date => "date" });
crate::text_enum!(Access { View => "view", Edit => "edit", Owner => "owner" });
