use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What an account may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Everything, including accounts, backups and the server's settings.
    Admin,
    /// Its own inventory and what others share with it.
    Member,
    /// Sees what a member would, and changes nothing.
    Viewer,
}

crate::text_enum!(Role { Admin => "admin", Member => "member", Viewer => "viewer" });

/// What an API token may do. It never does more than its account's role
/// allows: a viewer's token only reads, whatever its scope.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TokenScope {
    /// Looks, changes nothing.
    Read,
    /// What a member can do, and nothing that needs an admin.
    Write,
    /// Whatever its account can do.
    Full,
}

crate::text_enum!(TokenScope { Read => "read", Write => "write", Full => "full" });

/// An account. Each has its own inventory, and sees what others share
/// with it; its role says what it may do.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub role: Role,
    /// Whether the role is `admin`: what older API clients read.
    pub is_admin: bool,
    pub created_at: DateTime<Utc>,
}

impl User {
    /// The account as `role`, for a request that may do less than the
    /// account can.
    pub fn acting_as(mut self, role: Role) -> Self {
        self.role = role;
        self.is_admin = role == Role::Admin;
        self
    }
}

/// What the login page needs before anyone is signed in.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AuthStatus {
    /// No accounts yet: the next registration creates the admin.
    pub setup_needed: bool,
    /// Creating the first account asks for the setup code Rollcall wrote
    /// to its log when it started.
    pub setup_code_needed: bool,
    pub registration_enabled: bool,
    /// The signed-in account, if any.
    pub user: Option<User>,
    /// Whether this Rollcall is hosted (`ROLLCALL_HOSTED`), so the pages
    /// leave out what a hosted one can't do. None unless an account is
    /// signed in: nobody else is told.
    pub hosted: Option<bool>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

/// `POST /api/auth/register`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct Registration {
    pub username: String,
    pub password: String,
    /// For the first account: the setup code from Rollcall's log.
    #[serde(default)]
    pub setup_code: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ChangePassword {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SetPassword {
    pub password: String,
}

/// `POST /api/users`: an account an admin adds. A member unless `role`
/// says otherwise.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct NewUser {
    pub username: String,
    pub password: String,
    pub role: Option<Role>,
}

/// `PUT /api/users/{id}`: the account's role. Older clients send
/// `is_admin` instead: true makes an admin, false takes admin away (and
/// leaves a viewer a viewer).
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateUser {
    pub role: Option<Role>,
    pub is_admin: Option<bool>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AdminSettings {
    pub registration_enabled: bool,
    /// Whether non-admins may point notifications and printer connections
    /// at local network addresses. Admins always can.
    pub local_network_for_all: bool,
    /// Whether a shop can send a customer a link to look at their quote and
    /// accept it, without signing in.
    pub customer_links: bool,
    /// The megabytes of photos and model files each account may upload.
    /// Null means no limit.
    pub storage_quota_mb: Option<i32>,
}

/// `GET /api/storage`: what your uploads take, and the limit if there is one.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct StorageUse {
    pub used_bytes: i64,
    pub quota_bytes: Option<i64>,
}

/// `PUT /api/admin/settings`: the settings to change; the rest stay.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateAdminSettings {
    pub registration_enabled: Option<bool>,
    pub local_network_for_all: Option<bool>,
    pub customer_links: Option<bool>,
    /// Left out, it stays; null takes the limit away.
    #[serde(default, deserialize_with = "super::print::present")]
    pub storage_quota_mb: Option<Option<i32>>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    pub scope: TokenScope,
    pub created_at: DateTime<Utc>,
    /// To the nearest few minutes.
    pub last_used_at: Option<DateTime<Utc>>,
    /// When it stops working. Null means never.
    pub expires_at: Option<DateTime<Utc>>,
    /// Past `expires_at`: it is refused until it is replaced.
    #[sqlx(skip)]
    pub expired: bool,
}

/// A new token, with its secret. The secret is only ever returned here.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct NewApiToken {
    #[serde(flatten)]
    pub token: ApiToken,
    pub secret: String,
}

/// A token for the Spoolman-compatible API (`/spoolman/<secret>/api/v1`),
/// which Moonraker, the Snapmaker U1 Extended Firmware and apps such as
/// SpoolPainter and SpoolSense call. It reads the account's spools, reports the filament they use and links NFC tags, and
/// works nowhere else.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct SpoolmanToken {
    pub id: Uuid,
    pub name: String,
    /// The printer or app the address was made for, which decides the
    /// setup steps shown. Null for addresses made before it was asked.
    pub client: Option<SpoolmanClient>,
    pub created_at: DateTime<Utc>,
    /// To the nearest few minutes.
    pub last_used_at: Option<DateTime<Utc>>,
    /// When it stops working. Null means never.
    pub expires_at: Option<DateTime<Utc>>,
    /// Past `expires_at`: it is refused until it is replaced.
    #[sqlx(skip)]
    pub expired: bool,
}

/// A new Spoolman token, with its secret, which is part of the address
/// the printer is given. The secret is only ever returned here.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct NewSpoolmanToken {
    #[serde(flatten)]
    pub token: SpoolmanToken,
    pub secret: String,
}

/// The printer or app a Spoolman address is for. They all speak the same
/// API; this only decides which setup steps are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpoolmanClient {
    /// Klipper, through Moonraker (and so Mainsail and Fluidd).
    Klipper,
    /// The Snapmaker U1 with the Extended Firmware.
    SnapmakerU1,
    /// The SpoolPainter Android app.
    Spoolpainter,
    /// SpoolSense: its iPhone app, scanner and middleware.
    Spoolsense,
    Other,
}

crate::text_enum!(SpoolmanClient {
    Klipper => "klipper",
    SnapmakerU1 => "snapmaker_u1",
    Spoolpainter => "spoolpainter",
    Spoolsense => "spoolsense",
    Other => "other",
});

/// `POST /api/account/spoolman-tokens`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateSpoolmanToken {
    pub name: String,
    /// The printer or app it's for. Left out, it says nothing.
    pub client: Option<SpoolmanClient>,
    /// How many days the address works for. Left out, it doesn't expire.
    pub expires_in_days: Option<i64>,
}

/// `POST /api/account/tokens`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateApiToken {
    pub name: String,
    /// `write` when left out.
    pub scope: Option<TokenScope>,
    /// How many days the token works for. Left out, it doesn't expire.
    pub expires_in_days: Option<i64>,
}

/// `PUT /api/locations/shares`: share every location you own with an
/// account at once.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ShareAllLocations {
    pub username: String,
    /// `view` when left out.
    pub access: Option<super::ShareAccess>,
}

/// What sharing every location changed.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SharedAll {
    /// How many of your locations the account can now see.
    pub locations: i64,
}
