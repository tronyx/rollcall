//! The database layer. Rollcall runs on PostgreSQL, SQLite, or MySQL/MariaDB,
//! picked by the scheme of `DATABASE_URL`.
//!
//! Queries are plain SQL that all three understand, written once with
//! PostgreSQL-style `$1` placeholders. SQLite reads those as they are; for
//! MySQL they are rewritten to `?` with the values reordered to match. Values
//! are collected as [`Arg`]s and bound with each driver's own types, and rows
//! decode through `sqlx::FromRow`, so one struct serves all three.
//!
//! Each database has its own migrations in `migrations/<backend>/`.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDate, SubsecRound, Utc};
use rust_decimal::{Decimal, prelude::FromPrimitive};
use sqlx::{
    Arguments, AssertSqlSafe, Database, Decode, FromRow, MySql, MySqlPool, PgPool, Postgres,
    Sqlite, SqlitePool, Type, TypeInfo, ValueRef,
    error::BoxDynError,
    mysql::{MySqlArguments, MySqlConnectOptions, MySqlPoolOptions, MySqlRow},
    postgres::{PgArguments, PgPoolOptions, PgRow},
    sqlite::{
        SqliteArguments, SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow,
        SqliteSynchronous,
    },
    types::Json,
};
use std::{borrow::Cow, str::FromStr, time::Duration};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Postgres,
    Sqlite,
    MySql,
}

impl Backend {
    pub fn from_url(url: &str) -> Result<Self> {
        let scheme = url.split_once(':').map(|(s, _)| s).unwrap_or_default();
        Ok(match scheme.to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" => Self::Postgres,
            "sqlite" => Self::Sqlite,
            "mysql" | "mariadb" => Self::MySql,
            _ => bail!(
                "DATABASE_URL must start with postgres://, mysql://, mariadb:// or sqlite:// \
                 (got {scheme:?})"
            ),
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::Sqlite => "SQLite",
            Self::MySql => "MySQL/MariaDB",
        }
    }
}

/// A connection pool for whichever database `DATABASE_URL` names.
#[derive(Clone, Debug)]
pub enum Db {
    Pg(PgPool),
    Sqlite(SqlitePool),
    MySql(MySqlPool),
}

pub async fn connect(database_url: &str) -> Result<Db> {
    connect_sized(database_url, None).await
}

/// How many connections a pool keeps open at most, unless
/// `DATABASE_MAX_CONNECTIONS` says otherwise. SQLite has one writer at a
/// time whatever this is, so it keeps fewer.
pub fn default_max_connections(backend: Backend) -> u32 {
    match backend {
        Backend::Sqlite => 5,
        Backend::Postgres | Backend::MySql => 10,
    }
}

/// [`connect`] with a pool of at most `max_connections`
/// ([`default_max_connections`] when None).
pub async fn connect_sized(database_url: &str, max_connections: Option<u32>) -> Result<Db> {
    let backend = Backend::from_url(database_url)?;
    let ctx = || format!("connecting to {}", backend.name());
    let max = max_connections.unwrap_or_else(|| default_max_connections(backend));
    Ok(match backend {
        Backend::Postgres => Db::Pg(
            PgPoolOptions::new()
                .max_connections(max)
                .acquire_timeout(Duration::from_secs(5))
                .connect(database_url)
                .await
                .with_context(ctx)?,
        ),
        Backend::Sqlite => {
            let opts = SqliteConnectOptions::from_str(database_url)
                .with_context(ctx)?
                .create_if_missing(true)
                .foreign_keys(true)
                .journal_mode(SqliteJournalMode::Wal)
                .synchronous(SqliteSynchronous::Normal)
                .busy_timeout(Duration::from_secs(10))
                .with_regexp();
            Db::Sqlite(
                SqlitePoolOptions::new()
                    .max_connections(max)
                    .acquire_timeout(Duration::from_secs(10))
                    .connect_with(opts)
                    .await
                    .with_context(ctx)?,
            )
        }
        Backend::MySql => {
            let url = match database_url.strip_prefix("mariadb:") {
                Some(rest) => Cow::Owned(format!("mysql:{rest}")),
                None => Cow::Borrowed(database_url),
            };
            let opts = MySqlConnectOptions::from_str(&url)
                .with_context(ctx)?
                .charset("utf8mb4")
                // Named, so text sent in a query compares the way it always
                // has here. Left out, sqlx 0.9 lets the server pick, and
                // MySQL 8 and MariaDB each pick another one.
                .collation("utf8mb4_unicode_ci")
                .timezone(Some("+00:00".into()));
            Db::MySql(
                MySqlPoolOptions::new()
                    .max_connections(max)
                    .acquire_timeout(Duration::from_secs(5))
                    .connect_with(opts)
                    .await
                    .with_context(ctx)?,
            )
        }
    })
}

/// Applies the SQL files in `migrations/<backend>`, embedded at compile time.
pub async fn migrate(db: &Db) -> Result<()> {
    let res = match db {
        Db::Pg(p) => {
            ensure_uuidv7(p).await?;
            sqlx::migrate!("./migrations/postgres").run(p).await
        }
        Db::Sqlite(p) => sqlx::migrate!("./migrations/sqlite").run(p).await,
        Db::MySql(p) => sqlx::migrate!("./migrations/mysql").run(p).await,
    };
    res.context("running database migrations")
}

/// The first PostgreSQL migrations give id columns a `uuidv7()` default,
/// which only PostgreSQL 18 has. Rollcall makes every id itself
/// ([`new_id`]) and never uses that default, so on an older server a
/// function of the same name stands in for it and the migrations run as
/// they are. Left alone where the server (or an earlier start) has one.
async fn ensure_uuidv7(pool: &PgPool) -> Result<()> {
    sqlx::query(
        r#"
        DO $do$
        BEGIN
            IF to_regprocedure('uuidv7()') IS NULL THEN
                CREATE FUNCTION uuidv7() RETURNS uuid LANGUAGE sql VOLATILE AS $fn$
                    SELECT encode(
                        set_bit(
                            set_bit(
                                overlay(
                                    uuid_send(gen_random_uuid())
                                    PLACING substring(
                                        int8send((extract(epoch FROM clock_timestamp()) * 1000)::bigint)
                                        FROM 3)
                                    FROM 1 FOR 6),
                                52, 1),
                            53, 1),
                        'hex')::uuid
                $fn$;
            END IF;
        EXCEPTION
            -- Another Rollcall starting on the same database made it first.
            WHEN duplicate_function OR unique_violation THEN NULL;
        END
        $do$
        "#,
    )
    .execute(pool)
    .await
    .context("adding uuidv7() for PostgreSQL older than 18")?;
    Ok(())
}

/// Whether the database undid a statement because another one ran into it
/// at the same moment: a deadlock (MySQL and MariaDB 1213, PostgreSQL
/// 40P01) or a serialization failure (40001). The same statement tried
/// again sees what the other one did.
pub fn lost_a_race(e: &sqlx::Error) -> bool {
    let sqlx::Error::Database(db) = e else {
        return false;
    };
    if let Some(my) = db.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>() {
        return my.number() == 1213;
    }
    matches!(db.code().as_deref(), Some("40001" | "40P01"))
}

/// The current time, at the microsecond precision all three databases keep.
pub fn now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(6)
}

/// A new primary key. Time-ordered, like PostgreSQL's `uuidv7()`.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

// -----------------------------------------------------------------------------
// Queries and their values
// -----------------------------------------------------------------------------

/// One bound value. `None` binds SQL NULL of that type.
#[derive(Debug, Clone)]
pub enum Arg {
    Uuid(Option<Uuid>),
    Text(Option<String>),
    Bool(Option<bool>),
    I16(Option<i16>),
    I32(Option<i32>),
    I64(Option<i64>),
    Dec(Option<Decimal>),
    Time(Option<DateTime<Utc>>),
    Date(Option<NaiveDate>),
    Json(Option<serde_json::Value>),
    Bytes(Option<Vec<u8>>),
}

macro_rules! arg_from {
    ($($t:ty => $v:ident),* $(,)?) => {$(
        impl From<$t> for Arg {
            fn from(v: $t) -> Self { Arg::$v(Some(v.into())) }
        }
        impl From<Option<$t>> for Arg {
            fn from(v: Option<$t>) -> Self { Arg::$v(v.map(Into::into)) }
        }
        impl From<&Option<$t>> for Arg {
            fn from(v: &Option<$t>) -> Self { Arg::$v(v.clone().map(Into::into)) }
        }
    )*};
}
arg_from! {
    Uuid => Uuid,
    String => Text,
    bool => Bool,
    i16 => I16,
    i32 => I32,
    i64 => I64,
    Decimal => Dec,
    DateTime<Utc> => Time,
    NaiveDate => Date,
    serde_json::Value => Json,
    Vec<u8> => Bytes,
}

impl From<&str> for Arg {
    fn from(v: &str) -> Self {
        Arg::Text(Some(v.to_string()))
    }
}
impl From<Option<&str>> for Arg {
    fn from(v: Option<&str>) -> Self {
        Arg::Text(v.map(str::to_string))
    }
}
impl From<&String> for Arg {
    fn from(v: &String) -> Self {
        Arg::Text(Some(v.clone()))
    }
}
impl From<&[u8]> for Arg {
    fn from(v: &[u8]) -> Self {
        Arg::Bytes(Some(v.to_vec()))
    }
}

/// A column's type, for reading rows column by column ([`Db::rows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Uuid,
    Text,
    Bool,
    I16,
    I32,
    I64,
    Dec,
    Time,
    Date,
    Json,
    Bytes,
}

/// Reads a row's columns into [`Arg`]s, one per kind.
trait ReadArgs {
    fn read_args(&self, kinds: &[Kind]) -> Result<Vec<Arg>, sqlx::Error>;
}

fn int<T: TryFrom<i64>>(i: usize, v: Option<i64>) -> Result<Option<T>, sqlx::Error> {
    v.map(|v| {
        T::try_from(v).map_err(|_| sqlx::Error::ColumnDecode {
            index: i.to_string(),
            source: format!("{v} is out of range").into(),
        })
    })
    .transpose()
}

fn json_text(i: usize, v: Option<String>) -> Result<Option<serde_json::Value>, sqlx::Error> {
    v.map(|t| {
        serde_json::from_str(&t).map_err(|e| sqlx::Error::ColumnDecode {
            index: i.to_string(),
            source: Box::new(e),
        })
    })
    .transpose()
}

impl ReadArgs for PgRow {
    fn read_args(&self, kinds: &[Kind]) -> Result<Vec<Arg>, sqlx::Error> {
        use sqlx::Row as _;
        kinds
            .iter()
            .enumerate()
            .map(|(i, k)| {
                Ok(match k {
                    Kind::Uuid => Arg::Uuid(self.try_get(i)?),
                    Kind::Text => Arg::Text(self.try_get(i)?),
                    Kind::Bool => Arg::Bool(self.try_get(i)?),
                    Kind::I16 => Arg::I16(self.try_get(i)?),
                    Kind::I32 => Arg::I32(self.try_get(i)?),
                    Kind::I64 => Arg::I64(self.try_get(i)?),
                    Kind::Dec => Arg::Dec(self.try_get(i)?),
                    Kind::Time => Arg::Time(self.try_get(i)?),
                    Kind::Date => Arg::Date(self.try_get(i)?),
                    Kind::Json => Arg::Json(
                        self.try_get::<Option<Json<serde_json::Value>>, _>(i)?
                            .map(|j| j.0),
                    ),
                    Kind::Bytes => Arg::Bytes(self.try_get(i)?),
                })
            })
            .collect()
    }
}

impl ReadArgs for SqliteRow {
    fn read_args(&self, kinds: &[Kind]) -> Result<Vec<Arg>, sqlx::Error> {
        use sqlx::Row as _;
        kinds
            .iter()
            .enumerate()
            .map(|(i, k)| {
                Ok(match k {
                    Kind::Uuid => Arg::Uuid(self.try_get(i)?),
                    Kind::Text => Arg::Text(self.try_get(i)?),
                    Kind::Bool => Arg::Bool(self.try_get(i)?),
                    Kind::I16 => Arg::I16(int(i, self.try_get(i)?)?),
                    Kind::I32 => Arg::I32(int(i, self.try_get(i)?)?),
                    Kind::I64 => Arg::I64(self.try_get(i)?),
                    Kind::Dec => Arg::Dec(self.try_get::<OptDec, _>(i)?.0),
                    Kind::Time => Arg::Time(self.try_get(i)?),
                    Kind::Date => Arg::Date(self.try_get(i)?),
                    Kind::Json => Arg::Json(json_text(i, self.try_get(i)?)?),
                    Kind::Bytes => Arg::Bytes(self.try_get(i)?),
                })
            })
            .collect()
    }
}

impl ReadArgs for MySqlRow {
    fn read_args(&self, kinds: &[Kind]) -> Result<Vec<Arg>, sqlx::Error> {
        use sqlx::Row as _;
        kinds
            .iter()
            .enumerate()
            .map(|(i, k)| {
                Ok(match k {
                    Kind::Uuid => Arg::Uuid(self.try_get(i)?),
                    Kind::Text => Arg::Text(self.try_get(i)?),
                    Kind::Bool => Arg::Bool(self.try_get(i)?),
                    Kind::I16 => Arg::I16(int(i, self.try_get(i)?)?),
                    Kind::I32 => Arg::I32(int(i, self.try_get(i)?)?),
                    Kind::I64 => Arg::I64(self.try_get(i)?),
                    Kind::Dec => Arg::Dec(self.try_get(i)?),
                    Kind::Time => Arg::Time(self.try_get(i)?),
                    Kind::Date => Arg::Date(self.try_get(i)?),
                    Kind::Json => Arg::Json(
                        self.try_get::<Option<Json<serde_json::Value>>, _>(i)?
                            .map(|j| j.0),
                    ),
                    Kind::Bytes => Arg::Bytes(self.try_get(i)?),
                })
            })
            .collect()
    }
}

/// SQL plus its values. Build with [`q`] and [`Query::bind`].
#[derive(Debug, Clone)]
pub struct Query {
    sql: Cow<'static, str>,
    args: Vec<Arg>,
}

/// A query's text as sqlx takes it. sqlx accepts a string built at run time
/// only with this assertion that nothing a person typed is part of it. That
/// is the rule for every query here: the text is put together from
/// constants (column lists, placeholders, each database's spelling), and
/// every value goes through [`Query::bind`].
type Sql = AssertSqlSafe<Cow<'static, str>>;

pub fn q(sql: impl Into<Cow<'static, str>>) -> Query {
    Query {
        sql: sql.into(),
        args: Vec::new(),
    }
}

impl Query {
    /// Binds the next placeholder (`$1`, then `$2`, ...).
    pub fn bind(mut self, v: impl Into<Arg>) -> Self {
        self.args.push(v.into());
        self
    }

    fn pg(self) -> Result<(Sql, PgArguments), sqlx::Error> {
        let mut out = PgArguments::default();
        for a in self.args {
            let r = match a {
                Arg::Uuid(v) => out.add(v),
                Arg::Text(v) => out.add(v),
                Arg::Bool(v) => out.add(v),
                Arg::I16(v) => out.add(v),
                Arg::I32(v) => out.add(v),
                Arg::I64(v) => out.add(v),
                Arg::Dec(v) => out.add(v),
                Arg::Time(v) => out.add(v),
                Arg::Date(v) => out.add(v),
                Arg::Json(v) => out.add(v.map(Json)),
                Arg::Bytes(v) => out.add(v),
            };
            r.map_err(sqlx::Error::Encode)?;
        }
        Ok((AssertSqlSafe(self.sql), out))
    }

    fn sqlite(self) -> Result<(Sql, SqliteArguments), sqlx::Error> {
        let mut out = SqliteArguments::default();
        for a in self.args {
            let r = match a {
                Arg::Uuid(v) => out.add(v),
                Arg::Text(v) => out.add(v),
                Arg::Bool(v) => out.add(v),
                Arg::I16(v) => out.add(v),
                Arg::I32(v) => out.add(v),
                Arg::I64(v) => out.add(v),
                // SQLite has no decimal type; NUMERIC columns keep REAL values.
                // A number that can't be one is refused, never written as 0.
                Arg::Dec(v) => match v.map(f64::try_from).transpose() {
                    Ok(v) => out.add(v),
                    Err(e) => Err(format!("a decimal SQLite can't keep: {e}").into()),
                },
                Arg::Time(v) => out.add(v),
                Arg::Date(v) => out.add(v),
                Arg::Json(v) => out.add(v.map(Json)),
                Arg::Bytes(v) => out.add(v),
            };
            r.map_err(sqlx::Error::Encode)?;
        }
        Ok((AssertSqlSafe(self.sql), out))
    }

    /// MySQL only knows `?`: each `$N` becomes `?` and its value is bound in
    /// that position, repeated as often as the placeholder is.
    fn mysql(self) -> Result<(Sql, MySqlArguments), sqlx::Error> {
        let (sql, order) = mysql_placeholders(&self.sql);
        let mut out = MySqlArguments::default();
        for n in order {
            let a = self
                .args
                .get(n.wrapping_sub(1))
                .ok_or_else(|| sqlx::Error::Protocol(format!("no value bound for ${n}")))?;
            let r = match a.clone() {
                Arg::Uuid(v) => out.add(v),
                Arg::Text(v) => out.add(v),
                Arg::Bool(v) => out.add(v),
                Arg::I16(v) => out.add(v),
                Arg::I32(v) => out.add(v),
                Arg::I64(v) => out.add(v),
                Arg::Dec(v) => out.add(v),
                Arg::Time(v) => out.add(v),
                Arg::Date(v) => out.add(v),
                Arg::Json(v) => out.add(v.map(Json)),
                Arg::Bytes(v) => out.add(v),
            };
            r.map_err(sqlx::Error::Encode)?;
        }
        Ok((AssertSqlSafe(Cow::Owned(sql)), out))
    }
}

/// `sql` with each `$N` turned into `?`, and the `N`s in the order they
/// came. A `$1` inside a quoted string, a quoted name or a comment is text,
/// not a placeholder, and stays as it is. Strings follow MySQL's rules: a
/// quote is written twice or after a backslash.
fn mysql_placeholders(sql: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(sql.len());
    let mut order = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' | '`' => {
                out.push(c);
                while let Some(d) = chars.next() {
                    out.push(d);
                    if d == '\\' && c != '`' {
                        out.extend(chars.next());
                    } else if d == c {
                        // Written twice, it's the quote itself.
                        if chars.peek() == Some(&c) {
                            out.extend(chars.next());
                        } else {
                            break;
                        }
                    }
                }
            }
            '-' if chars.peek() == Some(&'-') => {
                out.push(c);
                for d in chars.by_ref() {
                    out.push(d);
                    if d == '\n' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                out.push(c);
                out.extend(chars.next());
                let mut prev = ' ';
                for d in chars.by_ref() {
                    out.push(d);
                    if prev == '*' && d == '/' {
                        break;
                    }
                    prev = d;
                }
            }
            '$' if chars.peek().is_some_and(char::is_ascii_digit) => {
                let mut n = 0usize;
                while let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                    n = n.saturating_mul(10).saturating_add(d as usize);
                    chars.next();
                }
                order.push(n);
                out.push('?');
            }
            _ => out.push(c),
        }
    }
    (out, order)
}

/// A row type every backend can decode.
pub trait Row:
    Send
    + Unpin
    + for<'r> FromRow<'r, PgRow>
    + for<'r> FromRow<'r, SqliteRow>
    + for<'r> FromRow<'r, MySqlRow>
{
}
impl<T> Row for T where
    T: Send
        + Unpin
        + for<'r> FromRow<'r, PgRow>
        + for<'r> FromRow<'r, SqliteRow>
        + for<'r> FromRow<'r, MySqlRow>
{
}

/// A single value every backend can decode.
pub trait Scalar:
    Send
    + Unpin
    + Type<Postgres>
    + Type<Sqlite>
    + Type<MySql>
    + for<'r> Decode<'r, Postgres>
    + for<'r> Decode<'r, Sqlite>
    + for<'r> Decode<'r, MySql>
{
}
impl<T> Scalar for T where
    T: Send
        + Unpin
        + Type<Postgres>
        + Type<Sqlite>
        + Type<MySql>
        + for<'r> Decode<'r, Postgres>
        + for<'r> Decode<'r, Sqlite>
        + for<'r> Decode<'r, MySql>
{
}

/// Runs `$body` with `$ex` bound to the right executor and `$sql`/`$args`
/// prepared for that driver. The body is compiled once per backend.
macro_rules! dispatch {
    ($target:expr, $query:expr, |$ex:ident, $sql:ident, $args:ident| $body:expr) => {
        match $target {
            Target::Pg($ex) => {
                let ($sql, $args) = $query.pg()?;
                $body
            }
            Target::Sqlite($ex) => {
                let ($sql, $args) = $query.sqlite()?;
                $body
            }
            Target::MySql($ex) => {
                let ($sql, $args) = $query.mysql()?;
                $body
            }
        }
    };
}

/// Where a query runs: a pool or an open transaction.
enum Target<'a> {
    Pg(&'a mut sqlx::PgConnection),
    Sqlite(&'a mut sqlx::SqliteConnection),
    MySql(&'a mut sqlx::MySqlConnection),
}

macro_rules! query_methods {
    () => {
        /// All matching rows.
        pub async fn all<T: Row>(&mut self, query: Query) -> Result<Vec<T>, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_as_with::<_, T, _>(sql, args)
                    .fetch_all(ex)
                    .await
            })
        }

        /// Exactly one row; `RowNotFound` if there is none.
        pub async fn one<T: Row>(&mut self, query: Query) -> Result<T, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_as_with::<_, T, _>(sql, args)
                    .fetch_one(ex)
                    .await
            })
        }

        /// The first row, if any.
        pub async fn opt<T: Row>(&mut self, query: Query) -> Result<Option<T>, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_as_with::<_, T, _>(sql, args)
                    .fetch_optional(ex)
                    .await
            })
        }

        /// The first column of the one row.
        pub async fn scalar<T: Scalar>(&mut self, query: Query) -> Result<T, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_scalar_with::<_, T, _>(sql, args)
                    .fetch_one(ex)
                    .await
            })
        }

        /// The first column of the first row, if there is a row.
        pub async fn scalar_opt<T: Scalar>(
            &mut self,
            query: Query,
        ) -> Result<Option<T>, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_scalar_with::<_, T, _>(sql, args)
                    .fetch_optional(ex)
                    .await
            })
        }

        /// The first column of every row.
        pub async fn column<T: Scalar>(&mut self, query: Query) -> Result<Vec<T>, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_scalar_with::<_, T, _>(sql, args)
                    .fetch_all(ex)
                    .await
            })
        }

        /// Every row as one value per column, read as `kinds` says. For
        /// copying tables whole, as backups do.
        pub async fn rows(
            &mut self,
            query: Query,
            kinds: &[Kind],
        ) -> Result<Vec<Vec<Arg>>, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                let rows = sqlx::query_with(sql, args).fetch_all(ex).await?;
                rows.iter().map(|r| ReadArgs::read_args(r, kinds)).collect()
            })
        }

        /// Runs a statement and returns how many rows it changed.
        pub async fn run(&mut self, query: Query) -> Result<u64, sqlx::Error> {
            let mut conn = self.target().await?;
            dispatch!(conn.get(), query, |ex, sql, args| {
                sqlx::query_with(sql, args)
                    .execute(ex)
                    .await
                    .map(|r| r.rows_affected())
            })
        }
    };
}

/// A connection checked out of a pool for one query, or borrowed from a
/// transaction.
enum Conn<'a> {
    Pg(sqlx::pool::PoolConnection<Postgres>),
    Sqlite(sqlx::pool::PoolConnection<Sqlite>),
    MySql(sqlx::pool::PoolConnection<MySql>),
    Borrowed(Target<'a>),
}

impl<'a> Conn<'a> {
    fn get(&mut self) -> Target<'_> {
        match self {
            Conn::Pg(c) => Target::Pg(c),
            Conn::Sqlite(c) => Target::Sqlite(c),
            Conn::MySql(c) => Target::MySql(c),
            Conn::Borrowed(Target::Pg(c)) => Target::Pg(c),
            Conn::Borrowed(Target::Sqlite(c)) => Target::Sqlite(c),
            Conn::Borrowed(Target::MySql(c)) => Target::MySql(c),
        }
    }
}

/// `&Db` runs each query on a pooled connection.
pub struct PoolRef<'a>(&'a Db);

impl PoolRef<'_> {
    async fn target(&mut self) -> Result<Conn<'static>, sqlx::Error> {
        Ok(match self.0 {
            Db::Pg(p) => Conn::Pg(p.acquire().await?),
            Db::Sqlite(p) => Conn::Sqlite(p.acquire().await?),
            Db::MySql(p) => Conn::MySql(p.acquire().await?),
        })
    }
    query_methods!();
}

impl Db {
    pub fn backend(&self) -> Backend {
        match self {
            Db::Pg(_) => Backend::Postgres,
            Db::Sqlite(_) => Backend::Sqlite,
            Db::MySql(_) => Backend::MySql,
        }
    }

    /// The pool's connections now: open, idle among those, and the most
    /// it opens. For the metrics.
    pub fn pool_stats(&self) -> (u32, usize, u32) {
        match self {
            Db::Pg(p) => (p.size(), p.num_idle(), p.options().get_max_connections()),
            Db::Sqlite(p) => (p.size(), p.num_idle(), p.options().get_max_connections()),
            Db::MySql(p) => (p.size(), p.num_idle(), p.options().get_max_connections()),
        }
    }

    pub async fn begin(&self) -> Result<Tx, sqlx::Error> {
        Ok(match self {
            Db::Pg(p) => Tx::Pg(p.begin().await?),
            Db::Sqlite(p) => Tx::Sqlite(p.begin().await?),
            Db::MySql(p) => Tx::MySql(p.begin().await?),
        })
    }

    /// A transaction that will write after it reads, such as one that
    /// checks for a row and then inserts it. On SQLite it takes the write
    /// lock at the start (`BEGIN IMMEDIATE`), so a second one waits for the
    /// first, up to the busy timeout. A plain transaction there reads first
    /// and only then asks to write, which fails at once with "database is
    /// locked" when another has written meanwhile: waiting can't help it,
    /// since what it read is out of date. PostgreSQL and MySQL lock row by
    /// row, so this is a plain transaction there.
    pub async fn begin_write(&self) -> Result<Tx, sqlx::Error> {
        Ok(match self {
            Db::Pg(p) => Tx::Pg(p.begin().await?),
            Db::Sqlite(p) => Tx::Sqlite(p.begin_with("BEGIN IMMEDIATE").await?),
            Db::MySql(p) => Tx::MySql(p.begin().await?),
        })
    }

    /// A read-only transaction that sees every table as it was at one
    /// moment, whatever is written while it reads: for a backup, where rows
    /// in one table point at rows in another.
    pub async fn begin_snapshot(&self) -> Result<Tx, sqlx::Error> {
        Ok(match self {
            // The default level, READ COMMITTED, looks again for every
            // statement, so each table would be read at a different moment.
            Db::Pg(p) => Tx::Pg(
                p.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                    .await?,
            ),
            // A transaction here reads from its first read on as of that
            // read, until it ends: that is already one moment.
            Db::Sqlite(p) => Tx::Sqlite(p.begin().await?),
            // InnoDB at its default level, REPEATABLE READ, which this asks
            // to take its snapshot now rather than at the first read. (A
            // server set to another level ignores that part and reads each
            // statement on its own, as a plain transaction would.)
            Db::MySql(p) => Tx::MySql(
                p.begin_with("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY")
                    .await?,
            ),
        })
    }

    fn pooled(&self) -> PoolRef<'_> {
        PoolRef(self)
    }

    pub async fn all<T: Row>(&self, query: Query) -> Result<Vec<T>, sqlx::Error> {
        self.pooled().all(query).await
    }
    pub async fn one<T: Row>(&self, query: Query) -> Result<T, sqlx::Error> {
        self.pooled().one(query).await
    }
    pub async fn opt<T: Row>(&self, query: Query) -> Result<Option<T>, sqlx::Error> {
        self.pooled().opt(query).await
    }
    pub async fn scalar<T: Scalar>(&self, query: Query) -> Result<T, sqlx::Error> {
        self.pooled().scalar(query).await
    }
    pub async fn scalar_opt<T: Scalar>(&self, query: Query) -> Result<Option<T>, sqlx::Error> {
        self.pooled().scalar_opt(query).await
    }
    pub async fn column<T: Scalar>(&self, query: Query) -> Result<Vec<T>, sqlx::Error> {
        self.pooled().column(query).await
    }
    pub async fn run(&self, query: Query) -> Result<u64, sqlx::Error> {
        self.pooled().run(query).await
    }
    pub async fn rows(&self, query: Query, kinds: &[Kind]) -> Result<Vec<Vec<Arg>>, sqlx::Error> {
        self.pooled().rows(query, kinds).await
    }

    /// Closes every connection (tests, shutdown).
    pub async fn close(&self) {
        match self {
            Db::Pg(p) => p.close().await,
            Db::Sqlite(p) => p.close().await,
            Db::MySql(p) => p.close().await,
        }
    }
}

/// An open transaction. Dropped without [`Tx::commit`], it rolls back.
pub enum Tx {
    Pg(sqlx::Transaction<'static, Postgres>),
    Sqlite(sqlx::Transaction<'static, Sqlite>),
    MySql(sqlx::Transaction<'static, MySql>),
}

impl Tx {
    pub fn backend(&self) -> Backend {
        match self {
            Tx::Pg(_) => Backend::Postgres,
            Tx::Sqlite(_) => Backend::Sqlite,
            Tx::MySql(_) => Backend::MySql,
        }
    }

    async fn target(&mut self) -> Result<Conn<'_>, sqlx::Error> {
        Ok(Conn::Borrowed(match self {
            Tx::Pg(t) => Target::Pg(t),
            Tx::Sqlite(t) => Target::Sqlite(t),
            Tx::MySql(t) => Target::MySql(t),
        }))
    }

    query_methods!();

    pub async fn commit(self) -> Result<(), sqlx::Error> {
        match self {
            Tx::Pg(t) => t.commit().await,
            Tx::Sqlite(t) => t.commit().await,
            Tx::MySql(t) => t.commit().await,
        }
    }
}

// -----------------------------------------------------------------------------
// Decimal columns
// -----------------------------------------------------------------------------

/// Reads a NUMERIC column as `Decimal` on every backend. SQLite hands back
/// REAL or INTEGER values, so they are converted; PostgreSQL and MySQL return
/// exact decimals. Use on `FromRow` fields as `#[sqlx(try_from = "Dec")]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dec(pub Decimal);

/// The same for a nullable column: `#[sqlx(try_from = "OptDec")]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptDec(pub Option<Decimal>);

impl From<Dec> for Decimal {
    fn from(d: Dec) -> Self {
        d.0
    }
}
impl From<OptDec> for Option<Decimal> {
    fn from(d: OptDec) -> Self {
        d.0
    }
}

fn from_f64(v: f64) -> Result<Decimal, BoxDynError> {
    Decimal::from_f64(v)
        .map(|d| d.round_dp(6).normalize())
        .ok_or_else(|| format!("{v} is not a valid decimal").into())
}

fn sqlite_dec(v: sqlx::sqlite::SqliteValueRef<'_>) -> Result<Decimal, BoxDynError> {
    let ty = v.type_info();
    match ty.name() {
        "INTEGER" | "BOOLEAN" => Ok(Decimal::from(<i64 as Decode<Sqlite>>::decode(v)?)),
        "TEXT" => Ok(Decimal::from_str(
            <&str as Decode<Sqlite>>::decode(v)?.trim(),
        )?),
        _ => from_f64(<f64 as Decode<Sqlite>>::decode(v)?),
    }
}

fn mysql_dec(v: sqlx::mysql::MySqlValueRef<'_>) -> Result<Decimal, BoxDynError> {
    let ty = v.type_info().clone();
    if <Decimal as Type<MySql>>::compatible(&ty) {
        <Decimal as Decode<MySql>>::decode(v)
    } else if <i64 as Type<MySql>>::compatible(&ty) {
        Ok(Decimal::from(<i64 as Decode<MySql>>::decode(v)?))
    } else {
        from_f64(<f64 as Decode<MySql>>::decode(v)?)
    }
}

fn pg_dec(v: sqlx::postgres::PgValueRef<'_>) -> Result<Decimal, BoxDynError> {
    let ty = v.type_info().into_owned();
    if <Decimal as Type<Postgres>>::compatible(&ty) {
        <Decimal as Decode<Postgres>>::decode(v)
    } else if <i64 as Type<Postgres>>::compatible(&ty) {
        Ok(Decimal::from(<i64 as Decode<Postgres>>::decode(v)?))
    } else if <i32 as Type<Postgres>>::compatible(&ty) {
        Ok(Decimal::from(<i32 as Decode<Postgres>>::decode(v)?))
    } else {
        from_f64(<f64 as Decode<Postgres>>::decode(v)?)
    }
}

macro_rules! dec_type {
    ($db:ty, $decode:ident) => {
        impl Type<$db> for Dec {
            fn type_info() -> <$db as Database>::TypeInfo {
                <Decimal as Type<$db>>::type_info()
            }
            fn compatible(_: &<$db as Database>::TypeInfo) -> bool {
                true
            }
        }
        impl Type<$db> for OptDec {
            fn type_info() -> <$db as Database>::TypeInfo {
                <Decimal as Type<$db>>::type_info()
            }
            fn compatible(_: &<$db as Database>::TypeInfo) -> bool {
                true
            }
        }
        impl<'r> Decode<'r, $db> for Dec {
            fn decode(v: <$db as Database>::ValueRef<'r>) -> Result<Self, BoxDynError> {
                if v.is_null() {
                    return Err("unexpected NULL".into());
                }
                $decode(v).map(Dec)
            }
        }
        impl<'r> Decode<'r, $db> for OptDec {
            fn decode(v: <$db as Database>::ValueRef<'r>) -> Result<Self, BoxDynError> {
                if v.is_null() {
                    return Ok(OptDec(None));
                }
                $decode(v).map(|d| OptDec(Some(d)))
            }
        }
    };
}

// `Type<Sqlite>` for Decimal doesn't exist, so SQLite gets its own impls.
impl Type<Sqlite> for Dec {
    fn type_info() -> sqlx::sqlite::SqliteTypeInfo {
        <f64 as Type<Sqlite>>::type_info()
    }
    fn compatible(_: &sqlx::sqlite::SqliteTypeInfo) -> bool {
        true
    }
}
impl Type<Sqlite> for OptDec {
    fn type_info() -> sqlx::sqlite::SqliteTypeInfo {
        <f64 as Type<Sqlite>>::type_info()
    }
    fn compatible(_: &sqlx::sqlite::SqliteTypeInfo) -> bool {
        true
    }
}
impl<'r> Decode<'r, Sqlite> for Dec {
    fn decode(v: sqlx::sqlite::SqliteValueRef<'r>) -> Result<Self, BoxDynError> {
        if v.is_null() {
            return Err("unexpected NULL".into());
        }
        sqlite_dec(v).map(Dec)
    }
}
impl<'r> Decode<'r, Sqlite> for OptDec {
    fn decode(v: sqlx::sqlite::SqliteValueRef<'r>) -> Result<Self, BoxDynError> {
        if v.is_null() {
            return Ok(OptDec(None));
        }
        sqlite_dec(v).map(|d| OptDec(Some(d)))
    }
}
dec_type!(MySql, mysql_dec);
dec_type!(Postgres, pg_dec);

/// Text-backed enums: stored as their snake_case name on every backend.
#[macro_export]
macro_rules! text_enum {
    ($t:ty { $($variant:ident => $s:literal),* $(,)? }) => {
        impl $t {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $s),* }
            }
        }
        impl std::str::FromStr for $t {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, String> {
                match s {
                    $($s => Ok(Self::$variant),)*
                    other => Err(format!("unknown {} {other:?}", stringify!($t))),
                }
            }
        }
        impl From<$t> for $crate::db::Arg {
            fn from(v: $t) -> Self { $crate::db::Arg::Text(Some(v.as_str().into())) }
        }
        impl From<Option<$t>> for $crate::db::Arg {
            fn from(v: Option<$t>) -> Self { $crate::db::Arg::Text(v.map(|v| v.as_str().into())) }
        }
        impl<DB: sqlx::Database> sqlx::Type<DB> for $t where str: sqlx::Type<DB> {
            fn type_info() -> DB::TypeInfo { <str as sqlx::Type<DB>>::type_info() }
            fn compatible(ty: &DB::TypeInfo) -> bool { <str as sqlx::Type<DB>>::compatible(ty) }
        }
        impl<'r, DB: sqlx::Database> sqlx::Decode<'r, DB> for $t where &'r str: sqlx::Decode<'r, DB> {
            fn decode(v: DB::ValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
                Ok(<&'r str as sqlx::Decode<'r, DB>>::decode(v)?.parse::<$t>()?)
            }
        }
    };
}

// -----------------------------------------------------------------------------
// The few statements each database spells differently
// -----------------------------------------------------------------------------

/// What makes a `SELECT` lock the rows it reads until the transaction ends.
/// Nothing on SQLite, where a writing transaction already holds the whole
/// database.
pub fn for_update(backend: Backend) -> &'static str {
    match backend {
        Backend::Sqlite => "",
        Backend::Postgres | Backend::MySql => " FOR UPDATE",
    }
}

/// `insert` that does nothing when it would break a unique key.
pub fn insert_ignore(backend: Backend, insert: &str) -> String {
    match backend {
        Backend::MySql => insert.replacen("INSERT", "INSERT IGNORE", 1),
        Backend::Postgres | Backend::Sqlite => format!("{insert} ON CONFLICT DO NOTHING"),
    }
}

/// `insert` that updates `cols` from the new row when the unique key `keys`
/// already exists.
pub fn upsert(backend: Backend, insert: &str, keys: &str, cols: &[&str]) -> String {
    match backend {
        Backend::MySql => {
            let set: Vec<String> = cols.iter().map(|c| format!("{c} = VALUES({c})")).collect();
            format!("{insert} ON DUPLICATE KEY UPDATE {}", set.join(", "))
        }
        Backend::Postgres | Backend::Sqlite => {
            let set: Vec<String> = cols.iter().map(|c| format!("{c} = excluded.{c}")).collect();
            format!(
                "{insert} ON CONFLICT ({keys}) DO UPDATE SET {}",
                set.join(", ")
            )
        }
    }
}

/// A `LIKE` that ignores case, for a pattern from [`crate::repo::contains_pattern`].
pub fn ilike(backend: Backend, column: &str, param: &str) -> String {
    match backend {
        // SQLite's lower() and LIKE fold only A to Z, so "écru" wouldn't
        // find "ÉCRU". Its REGEXP is Rust's regex, which folds every letter.
        Backend::Sqlite => format!("{column} REGEXP {param}"),
        Backend::Postgres | Backend::MySql => format!("lower({column}) LIKE {param} ESCAPE '!'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database error with only an SQLSTATE, as PostgreSQL gives.
    #[derive(Debug)]
    struct Coded(&'static str);
    impl std::fmt::Display for Coded {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    impl std::error::Error for Coded {}
    impl sqlx::error::DatabaseError for Coded {
        fn message(&self) -> &str {
            self.0
        }
        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(self.0.into())
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }
    }

    #[test]
    fn a_deadlock_or_serialization_failure_is_a_lost_race() {
        let coded = |c| sqlx::Error::Database(Box::new(Coded(c)));
        assert!(lost_a_race(&coded("40P01")));
        assert!(lost_a_race(&coded("40001")));
        assert!(!lost_a_race(&coded("23505")));
        assert!(!lost_a_race(&sqlx::Error::RowNotFound));
    }

    #[test]
    fn mysql_gets_question_marks_in_order() {
        let (sql, order) = mysql_placeholders("SELECT a FROM t WHERE b = $2 AND c = $1 AND d = $2");
        assert_eq!(sql, "SELECT a FROM t WHERE b = ? AND c = ? AND d = ?");
        assert_eq!(order, [2, 1, 2]);
        let (sql, order) = mysql_placeholders("VALUES ($1, $10, $11)");
        assert_eq!(sql, "VALUES (?, ?, ?)");
        assert_eq!(order, [1, 10, 11]);
    }

    #[test]
    fn mysql_leaves_strings_names_and_comments_alone() {
        for same in [
            "SELECT 'costs $1' FROM t",
            "SELECT 'it''s $1' FROM t",
            r"SELECT 'it\'s $1' FROM t",
            "SELECT \"$1\" FROM t",
            "SELECT `$1` FROM t",
            "SELECT 1 -- not $1, don't\nFROM t",
            "SELECT 1 /* not $1, don't */ FROM t",
            "SELECT 1 /* a * b / $1 **/ FROM t",
        ] {
            let (sql, order) = mysql_placeholders(same);
            assert_eq!(sql, same);
            assert!(order.is_empty(), "{same}");
        }
        // What follows a string, a name or a comment still counts.
        let (sql, order) = mysql_placeholders(
            "SELECT '$9', `a$8` -- $7\n FROM t /* $6 */ WHERE a = $2 AND b LIKE '%' AND c = $1",
        );
        assert_eq!(
            sql,
            "SELECT '$9', `a$8` -- $7\n FROM t /* $6 */ WHERE a = ? AND b LIKE '%' AND c = ?"
        );
        assert_eq!(order, [2, 1]);
        // A dollar that isn't a placeholder, and a minus that isn't a comment.
        let (sql, order) = mysql_placeholders("SELECT a - b, '$' FROM t WHERE c = $1");
        assert_eq!(sql, "SELECT a - b, '$' FROM t WHERE c = ?");
        assert_eq!(order, [1]);
    }
}
