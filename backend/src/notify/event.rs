//! The events there are, the things they are about, and the message each is
//! told with.

use crate::repo::notifications::Channel;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Event {
    LowStock,
    Reorder,
    PrintPending,
    PrintNeedsGrams,
    DryingDue,
    PrintFinished,
    PrintFailed,
    PrinterOffline,
    PrinterOnline,
    PrinterError,
    HumidityHigh,
    SpoolEmptied,
    DryingFinished,
    MaintenanceDue,
    EquipmentLow,
    EtsyOrder,
    QuoteAccepted,
    OrderDue,
    PaymentLate,
    OrderPaid,
    OrderStatus,
    BackupFailed,
    BackupOk,
    UpdateAvailable,
    Test,
}

impl Event {
    /// Every event but the test message, for the docs and the tests.
    pub const ALL: &[Event] = &[
        Self::LowStock,
        Self::Reorder,
        Self::PrintPending,
        Self::PrintNeedsGrams,
        Self::DryingDue,
        Self::PrintFinished,
        Self::PrintFailed,
        Self::PrinterOffline,
        Self::PrinterOnline,
        Self::PrinterError,
        Self::HumidityHigh,
        Self::SpoolEmptied,
        Self::DryingFinished,
        Self::MaintenanceDue,
        Self::EquipmentLow,
        Self::EtsyOrder,
        Self::QuoteAccepted,
        Self::OrderDue,
        Self::PaymentLate,
        Self::OrderPaid,
        Self::OrderStatus,
        Self::BackupFailed,
        Self::BackupOk,
        Self::UpdateAvailable,
    ];

    /// The name a webhook gets as `event`.
    pub fn key(self) -> &'static str {
        match self {
            Self::LowStock => "low_stock",
            Self::Reorder => "reorder",
            Self::PrintPending => "print_pending",
            Self::PrintNeedsGrams => "print_needs_grams",
            Self::DryingDue => "drying_due",
            Self::PrintFinished => "print_finished",
            Self::PrintFailed => "print_failed",
            Self::PrinterOffline => "printer_offline",
            Self::PrinterOnline => "printer_online",
            Self::PrinterError => "printer_error",
            Self::HumidityHigh => "humidity_high",
            Self::SpoolEmptied => "spool_emptied",
            Self::DryingFinished => "drying_finished",
            Self::MaintenanceDue => "maintenance_due",
            Self::EquipmentLow => "equipment_low",
            Self::EtsyOrder => "etsy_order",
            Self::QuoteAccepted => "quote_accepted",
            Self::OrderDue => "order_due",
            Self::PaymentLate => "payment_late",
            Self::OrderPaid => "order_paid",
            Self::OrderStatus => "order_status",
            Self::BackupFailed => "backup_failed",
            Self::BackupOk => "backup_ok",
            Self::UpdateAvailable => "update_available",
            Self::Test => "test",
        }
    }

    pub(super) fn wanted(self, c: &Channel) -> bool {
        match self {
            // Running low covers both a spool and a filament to reorder.
            Self::LowStock | Self::Reorder => c.on_low_stock,
            // A print that waits, for a spool or for its grams.
            Self::PrintPending | Self::PrintNeedsGrams => c.on_print_pending,
            Self::DryingDue => c.on_drying_due,
            // Whoever hears a printer went offline hears it's back.
            Self::PrinterOnline => c.events.iter().any(|e| e == "printer_offline"),
            Self::Test => true,
            other => c.events.iter().any(|e| e == other.key()),
        }
    }

    /// An emoji name for ntfy.
    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::LowStock | Self::PrinterError | Self::HumidityHigh => "warning",
            Self::Reorder => "shopping_cart",
            Self::PrintPending | Self::PrintNeedsGrams => "receipt",
            Self::DryingDue => "droplet",
            Self::MaintenanceDue => "wrench",
            Self::EquipmentLow => "toolbox",
            Self::EtsyOrder => "shopping_bags",
            Self::QuoteAccepted => "handshake",
            Self::OrderDue => "calendar",
            Self::PaymentLate => "hourglass",
            Self::OrderPaid => "moneybag",
            Self::OrderStatus => "package",
            Self::PrintFinished | Self::BackupOk | Self::DryingFinished => "white_check_mark",
            Self::PrintFailed | Self::BackupFailed => "x",
            Self::PrinterOffline => "electric_plug",
            Self::PrinterOnline => "satellite",
            Self::SpoolEmptied => "wastebasket",
            Self::UpdateAvailable => "arrow_up",
            Self::Test => "wave",
        }
    }
}

/// One thing to tell: a spool, a print, a printer.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Item {
    /// What `id` is the id of: `spool`, `filament`, `print`, `printer`,
    /// `location`, `equipment`, `maintenance_task`, `order`, `backup` or
    /// `update`.
    pub kind: &'static str,
    /// None for a backup or an update.
    pub id: Option<Uuid>,
    pub name: String,
    /// "120 g left".
    pub detail: Option<String>,
}

pub(super) fn item(
    kind: &'static str,
    id: Uuid,
    name: impl Into<String>,
    detail: Option<String>,
) -> Item {
    Item {
        kind,
        id: Some(id),
        name: name.into(),
        detail,
    }
}

#[derive(Debug, Clone)]
pub struct Message {
    pub event: Event,
    pub title: String,
    pub items: Vec<Item>,
    /// The page to open, under the app, like `/prints?pending`.
    pub path: String,
}

impl Message {
    pub(super) fn body(&self) -> String {
        if self.items.is_empty() {
            return "Notifications from Rollcall reach you here.".into();
        }
        self.items
            .iter()
            .map(|i| match &i.detail {
                Some(d) => format!("{}: {d}", i.name),
                None => i.name.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The message for an event and the things it's about.
pub fn message(event: Event, items: Vec<Item>) -> Message {
    let n = items.len();
    let one = n == 1;
    let (title, path) = match event {
        Event::LowStock => (
            if one {
                "A spool is running low".to_string()
            } else {
                format!("{n} spools are running low")
            },
            "/?low_stock=1",
        ),
        Event::Reorder => (
            if one {
                "Time to reorder a filament".to_string()
            } else {
                format!("Time to reorder {n} filaments")
            },
            "/",
        ),
        Event::PrintPending => (
            if one {
                "A print needs a spool picked".to_string()
            } else {
                format!("{n} prints need a spool picked")
            },
            "/prints?pending",
        ),
        Event::PrintNeedsGrams => (
            if one {
                "A print needs its grams entered".to_string()
            } else {
                format!("{n} prints need their grams entered")
            },
            "/prints?pending",
        ),
        Event::DryingDue => (
            if one {
                "A spool is due for drying".to_string()
            } else {
                format!("{n} spools are due for drying")
            },
            "/",
        ),
        Event::PrintFinished => (
            if one {
                "A print finished".to_string()
            } else {
                format!("{n} prints finished")
            },
            "/prints",
        ),
        Event::PrintFailed => (
            if one {
                "A print failed or was stopped".to_string()
            } else {
                format!("{n} prints failed or were stopped")
            },
            "/prints",
        ),
        Event::PrinterOffline => (
            if one {
                "A printer is offline".to_string()
            } else {
                format!("{n} printers are offline")
            },
            "/equipment",
        ),
        Event::PrinterOnline => (
            if one {
                "A printer is back online".to_string()
            } else {
                format!("{n} printers are back online")
            },
            "/equipment",
        ),
        Event::PrinterError => (
            if one {
                "A printer needs attention".to_string()
            } else {
                format!("{n} printers need attention")
            },
            "/equipment",
        ),
        Event::HumidityHigh => (
            match (one, items.iter().any(|i| i.kind == "location")) {
                (true, false) => "Humidity is high for a spool".to_string(),
                (false, false) => format!("Humidity is high for {n} spools"),
                (true, true) => "Humidity is high in a location".to_string(),
                (false, true) => format!("Humidity is high in {n} places"),
            },
            "/",
        ),
        Event::SpoolEmptied => (
            if one {
                "A spool is used up".to_string()
            } else {
                format!("{n} spools are used up")
            },
            "/",
        ),
        Event::DryingFinished => (
            if one {
                "A spool has finished drying".to_string()
            } else {
                format!("{n} spools have finished drying")
            },
            "/",
        ),
        Event::MaintenanceDue => {
            let tasks = items
                .iter()
                .filter(|i| i.kind == "maintenance_task")
                .count();
            (
                match (one, tasks) {
                    (true, 0) => "An item is due for replacement".to_string(),
                    (false, 0) => format!("{n} items are due for replacement"),
                    (true, _) => "A maintenance task is due".to_string(),
                    (false, t) if t == n => format!("{n} maintenance tasks are due"),
                    (false, _) => format!("{n} things are due for maintenance"),
                },
                "/equipment",
            )
        }
        Event::EquipmentLow => (
            if one {
                "Equipment is running low".to_string()
            } else {
                format!("{n} items are running low")
            },
            "/equipment?low=1",
        ),
        Event::EtsyOrder => (
            if one {
                "A new online order came in".to_string()
            } else {
                format!("{n} new online orders came in")
            },
            "/shop/orders",
        ),
        Event::QuoteAccepted => (
            if one {
                "A quote was accepted".to_string()
            } else {
                format!("{n} quotes were accepted")
            },
            "/shop/orders?view=quotes",
        ),
        Event::OrderDue => (
            if one {
                "An order is due".to_string()
            } else {
                format!("{n} orders are due")
            },
            "/shop/orders",
        ),
        Event::PaymentLate => (
            if one {
                "A payment is late".to_string()
            } else {
                format!("{n} payments are late")
            },
            "/shop/orders?view=unpaid",
        ),
        Event::OrderPaid => (
            if one {
                "An order is paid".to_string()
            } else {
                format!("{n} orders are paid")
            },
            "/shop/orders",
        ),
        Event::OrderStatus => (
            if one {
                "An order's status changed".to_string()
            } else {
                format!("{n} orders' status changed")
            },
            "/shop/orders",
        ),
        Event::BackupFailed => (
            "The automatic backup failed".to_string(),
            "/settings#backups",
        ),
        Event::BackupOk => ("A backup was made".to_string(), "/settings#backups"),
        Event::UpdateAvailable => ("A newer Rollcall is out".to_string(), "/settings"),
        Event::Test => ("Rollcall test".to_string(), "/"),
    };
    // One spool: open it.
    let path = match (event, items.as_slice()) {
        (
            Event::LowStock
            | Event::DryingDue
            | Event::HumidityHigh
            | Event::SpoolEmptied
            | Event::DryingFinished,
            [
                Item {
                    kind: "spool",
                    id: Some(id),
                    ..
                },
            ],
        ) => format!("/spools/{id}"),
        // One location: the spools kept there.
        (
            Event::HumidityHigh,
            [
                Item {
                    kind: "location",
                    id: Some(id),
                    ..
                },
            ],
        ) => format!("/?location_id={id}"),
        // One order: open it.
        (
            _,
            [
                Item {
                    kind: "order",
                    id: Some(id),
                    ..
                },
            ],
        ) => format!("/shop/orders/{id}"),
        _ => path.to_string(),
    };
    Message {
        event,
        title,
        items,
        path,
    }
}
