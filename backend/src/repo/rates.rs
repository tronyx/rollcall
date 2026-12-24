//! Exchange rates, for the whole server: what 1 EUR buys in each currency.
//!
//! Rollcall fetches the European Central Bank's rates once a day from
//! Frankfurter (a free service with no account or key), unless an admin
//! turns that off. An admin can also type a rate for a currency, which wins
//! over the fetched one. A total made of amounts in several currencies is
//! added up in the account's own currency, going through EUR. Stored prices
//! are never changed.

use crate::{
    db::{Db, Dec, now, q, upsert},
    error::{AppError, AppResult},
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::str::FromStr;
use uuid::Uuid;

/// The currency every rate is against.
pub const BASE: &str = "EUR";
/// Where the daily rates come from unless `EXCHANGE_RATES_URL` says
/// otherwise: the European Central Bank's, through Frankfurter
/// (frankfurter.dev). Its v1 answer is `{"amount", "base", "date", "rates"}`.
pub const DEFAULT_URL: &str = "https://api.frankfurter.dev/v1/latest";
/// The highest rate that can be typed.
const MAX_RATE: Decimal = Decimal::from_parts(1_000_000_000, 0, 0, false, 0);
/// The lowest, so every database keeps it alike: 0.000001. Typed rates are
/// rounded to six places.
const MIN_RATE: Decimal = Decimal::from_parts(1, 0, 0, false, 6);
/// The most of an answer that is read. A real one is under 2 KB.
const MAX_BODY: usize = 64 * 1024;
/// How often the rates are fetched, and how long after start-up they first are.
const EVERY: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
const FIRST: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How soon a failed round is tried again.
const RETRY: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Where a rate comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Fetched from the European Central Bank's daily rates.
    Ecb,
    /// Typed by an admin; it wins over a fetched one.
    Manual,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Ecb => "ecb",
            Source::Manual => "manual",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "ecb" => Some(Source::Ecb),
            "manual" => Some(Source::Manual),
            _ => None,
        }
    }
}

/// One stored rate: what 1 EUR buys in `currency`, and the day it is for.
#[derive(Debug, Clone)]
pub struct Stored {
    pub currency: String,
    pub source: Source,
    pub rate: Decimal,
    pub date: NaiveDate,
}

/// The rates in use: a typed rate where there is one, else the fetched one.
#[derive(Debug, Clone, Default)]
pub struct Rates {
    per_eur: HashMap<String, (Decimal, NaiveDate)>,
}

/// Amounts in several currencies, with what could be converted added into
/// one currency.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folded {
    /// The total in the home currency, and each amount that had no rate in
    /// its own currency.
    pub amounts: BTreeMap<String, Decimal>,
    /// The currencies converted into the home one, A to Z.
    pub converted: Vec<String>,
    /// The day of the oldest rate used; None when nothing was converted.
    pub date: Option<NaiveDate>,
}

impl Rates {
    /// The rates from what is stored: a typed rate wins over a fetched one.
    pub fn new(stored: impl IntoIterator<Item = Stored>) -> Self {
        let mut per_eur = HashMap::new();
        let mut typed = BTreeSet::new();
        for s in stored {
            let currency = s.currency.trim().to_string();
            if s.rate <= Decimal::ZERO || currency == BASE {
                continue;
            }
            match s.source {
                Source::Manual => {
                    typed.insert(currency.clone());
                    per_eur.insert(currency, (s.rate, s.date));
                }
                Source::Ecb if !typed.contains(&currency) => {
                    per_eur.insert(currency, (s.rate, s.date));
                }
                Source::Ecb => {}
            }
        }
        Self { per_eur }
    }

    /// What 1 EUR buys in `currency`, and the day of that rate; EUR itself
    /// needs no rate, so it has no day.
    fn per_eur(&self, currency: &str) -> Option<(Decimal, Option<NaiveDate>)> {
        if currency == BASE {
            return Some((Decimal::ONE, None));
        }
        self.per_eur.get(currency).map(|(r, d)| (*r, Some(*d)))
    }

    /// `amount` in `from`, in `to`; None without a rate for one of them.
    pub fn convert(&self, amount: Decimal, from: &str, to: &str) -> Option<Decimal> {
        if from == to {
            return Some(amount);
        }
        let (f, _) = self.per_eur(from)?;
        let (t, _) = self.per_eur(to)?;
        amount.checked_mul(t)?.checked_div(f).map(|v| v.normalize())
    }

    /// The day of the older of the rates a conversion from `from` to `to`
    /// uses; None when it uses none.
    pub fn date(&self, from: &str, to: &str) -> Option<NaiveDate> {
        if from == to {
            return None;
        }
        let f = self.per_eur(from).and_then(|(_, d)| d);
        let t = self.per_eur(to).and_then(|(_, d)| d);
        f.into_iter().chain(t).min()
    }

    /// Adds `amounts` up in `home` where there are rates; amounts without
    /// one stay in their own currency.
    pub fn fold(&self, amounts: &BTreeMap<String, Decimal>, home: &str) -> Folded {
        let mut out = Folded::default();
        for (currency, amount) in amounts {
            match self.convert(*amount, currency, home) {
                Some(v) => {
                    *out.amounts.entry(home.to_string()).or_default() += v;
                    if currency != home {
                        out.converted.push(currency.clone());
                        out.date = out.date.into_iter().chain(self.date(currency, home)).min();
                    }
                }
                None => *out.amounts.entry(currency.clone()).or_default() += *amount,
            }
        }
        out
    }
}

/// What a Frankfurter answer says: the day its rates are for, and what
/// 1 EUR buys in each currency. Anything else is refused.
pub fn parse(body: &str) -> Result<(NaiveDate, Vec<(String, Decimal)>), String> {
    #[derive(Deserialize)]
    struct Answer {
        base: String,
        date: String,
        rates: BTreeMap<String, serde_json::Number>,
    }
    let a: Answer =
        serde_json::from_str(body).map_err(|e| format!("not the expected answer: {e}"))?;
    if a.base != BASE {
        return Err(format!("the rates are against {}, not {BASE}", a.base));
    }
    let date = NaiveDate::parse_from_str(&a.date, "%Y-%m-%d")
        .map_err(|_| format!("the rates' date isn't a date ({})", a.date))?;
    let rates: Vec<(String, Decimal)> = a
        .rates
        .into_iter()
        .filter(|(c, _)| is_currency(c) && c != BASE)
        .filter_map(|(c, n)| {
            let text = n.to_string();
            let rate = Decimal::from_str(&text)
                .or_else(|_| Decimal::from_scientific(&text))
                .ok()?;
            (rate > Decimal::ZERO && rate <= MAX_RATE).then_some((c, rate))
        })
        .collect();
    if rates.is_empty() {
        return Err("the answer has no rates".into());
    }
    Ok((date, rates))
}

/// Three capital letters, like USD.
fn is_currency(c: &str) -> bool {
    c.len() == 3 && c.chars().all(|ch| ch.is_ascii_uppercase())
}

#[derive(sqlx::FromRow)]
struct Row {
    currency: String,
    source: String,
    #[sqlx(try_from = "Dec")]
    rate: Decimal,
    rate_date: NaiveDate,
}

async fn stored(pool: &Db) -> AppResult<Vec<Stored>> {
    let rows: Vec<Row> = pool
        .all(q(
            "SELECT currency, source, rate, rate_date FROM exchange_rates ORDER BY currency",
        ))
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            Some(Stored {
                currency: r.currency.trim().to_string(),
                source: Source::parse(&r.source)?,
                rate: r.rate,
                date: r.rate_date,
            })
        })
        .collect())
}

/// The rates in use now.
pub async fn load(pool: &Db) -> AppResult<Rates> {
    Ok(Rates::new(stored(pool).await?))
}

/// What Settings › Exchange rates shows.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ExchangeRates {
    /// Whether Rollcall fetches the European Central Bank's rates once a
    /// day. On unless an admin turns it off.
    pub fetch: bool,
    /// When the bank's rates were last stored; null before the first time.
    pub fetched_at: Option<DateTime<Utc>>,
    /// Your own currency (Settings › Default currency): totals in several
    /// currencies are added up in it.
    pub home: String,
    /// The currencies spools, orders and accounts on this server use, A to
    /// Z. Admins only: empty for everyone else.
    pub in_use: Vec<String>,
    /// Every currency with a rate, A to Z. EUR needs none.
    pub rates: Vec<ExchangeRate>,
}

/// One currency's rate: what 1 EUR buys in it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ExchangeRate {
    pub currency: String,
    /// The rate in use: the typed one when there is one, else the bank's.
    pub rate: Decimal,
    /// `manual` when the typed rate is in use, else `ecb`.
    pub source: String,
    /// The day the rate in use is for.
    pub date: NaiveDate,
    /// The bank's rate, when one was fetched. With the fetch off, the last
    /// one fetched stays in use until a rate is typed.
    pub fetched: Option<Decimal>,
    /// The day the bank's rate is for.
    #[schema(value_type = Option<String>, format = Date)]
    pub fetched_date: Option<NaiveDate>,
    /// The rate an admin typed, when there is one.
    pub manual: Option<Decimal>,
}

/// A change to Settings › Exchange rates.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateExchangeRates {
    /// Left out, it stays.
    pub fetch: Option<bool>,
    /// Typed rates by currency, as what 1 EUR buys: a number sets one, and
    /// null takes it away so the bank's rate is used again. Currencies left
    /// out stay as they are.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, Option<f64>>)]
    pub manual: BTreeMap<String, Option<Decimal>>,
}

/// Whether the daily fetch is on.
pub async fn fetch_on(pool: &Db) -> AppResult<bool> {
    Ok(pool
        .scalar(q("SELECT exchange_rates_fetch FROM app_settings"))
        .await?)
}

/// Whether any of the bank's rates are stored.
pub async fn has_bank_rates(pool: &Db) -> AppResult<bool> {
    Ok(pool
        .scalar(q(
            "SELECT EXISTS (SELECT 1 FROM exchange_rates WHERE source = 'ecb')",
        ))
        .await?)
}

/// What Settings › Exchange rates shows to `me`; `admin` adds the
/// currencies in use on the server.
pub async fn overview(pool: &Db, me: Uuid, admin: bool) -> AppResult<ExchangeRates> {
    let home: Option<String> = pool
        .scalar_opt(q("SELECT default_currency FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    let in_use: Vec<(String,)> = if admin {
        pool.all(q("SELECT currency FROM spools \
                    UNION SELECT currency FROM orders \
                    UNION SELECT default_currency FROM user_settings"))
            .await?
    } else {
        Vec::new()
    };
    let in_use: BTreeSet<String> = in_use
        .into_iter()
        .map(|(c,)| c.trim().to_string())
        .filter(|c| is_currency(c))
        .collect();
    let fetched_at: Option<(DateTime<Utc>,)> = pool
        .opt(q(
            "SELECT updated_at FROM exchange_rates WHERE source = 'ecb' \
             ORDER BY updated_at DESC LIMIT 1",
        ))
        .await?;
    let mut by: BTreeMap<String, (Option<Stored>, Option<Stored>)> = BTreeMap::new();
    for s in stored(pool).await? {
        let entry = by.entry(s.currency.clone()).or_default();
        match s.source {
            Source::Ecb => entry.0 = Some(s),
            Source::Manual => entry.1 = Some(s),
        }
    }
    let rates = by
        .into_iter()
        .filter_map(|(currency, (fetched, manual))| {
            let used = manual.as_ref().or(fetched.as_ref())?;
            Some(ExchangeRate {
                currency,
                rate: used.rate,
                source: used.source.as_str().to_string(),
                date: used.date,
                fetched: fetched.as_ref().map(|s| s.rate),
                fetched_date: fetched.as_ref().map(|s| s.date),
                manual: manual.as_ref().map(|s| s.rate),
            })
        })
        .collect();
    Ok(ExchangeRates {
        fetch: fetch_on(pool).await?,
        fetched_at: fetched_at.map(|(t,)| t),
        home: home
            .map(|h| h.trim().to_string())
            .unwrap_or_else(|| "USD".into()),
        in_use: in_use.into_iter().collect(),
        rates,
    })
}

/// Applies an admin's change: the switch, and typed rates. True when it
/// turned the fetch on.
pub async fn update(pool: &Db, change: UpdateExchangeRates) -> AppResult<bool> {
    let mut typed = Vec::new();
    for (currency, rate) in change.manual {
        let c = currency.trim().to_uppercase();
        if !is_currency(&c) {
            return Err(AppError::BadRequest(format!(
                "{currency:?} isn't a currency: use three letters, such as USD"
            )));
        }
        if c == BASE {
            return Err(AppError::BadRequest(format!(
                "rates are what 1 {BASE} buys, so {BASE} can't have one"
            )));
        }
        let rate = rate.map(|r| r.round_dp(6).normalize());
        if let Some(r) = rate
            && (r < MIN_RATE || r > MAX_RATE)
        {
            return Err(AppError::BadRequest(format!(
                "a rate for {c} must be at least {MIN_RATE} and at most {MAX_RATE}"
            )));
        }
        typed.push((c, rate));
    }
    let was_on = fetch_on(pool).await?;
    let at = now();
    let mut tx = pool.begin().await?;
    if let Some(on) = change.fetch {
        tx.run(
            q("UPDATE app_settings SET exchange_rates_fetch = $1, updated_at = $2")
                .bind(on)
                .bind(at),
        )
        .await?;
    }
    let sql = upsert(
        pool.backend(),
        "INSERT INTO exchange_rates (currency, source, rate, rate_date, updated_at) \
         VALUES ($1, 'manual', $2, $3, $4)",
        "currency, source",
        &["rate", "rate_date", "updated_at"],
    );
    for (c, rate) in typed {
        match rate {
            Some(r) => {
                tx.run(
                    q(sql.clone())
                        .bind(c)
                        .bind(r)
                        .bind(at.date_naive())
                        .bind(at),
                )
                .await?;
            }
            None => {
                tx.run(
                    q("DELETE FROM exchange_rates WHERE currency = $1 AND source = 'manual'")
                        .bind(c),
                )
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(change.fetch == Some(true) && !was_on)
}

/// Stores the bank's rates for `date`. Rates it doesn't name stay as they were.
pub async fn store(pool: &Db, date: NaiveDate, rates: &[(String, Decimal)]) -> AppResult<()> {
    let sql = upsert(
        pool.backend(),
        "INSERT INTO exchange_rates (currency, source, rate, rate_date, updated_at) \
         VALUES ($1, 'ecb', $2, $3, $4)",
        "currency, source",
        &["rate", "rate_date", "updated_at"],
    );
    let at = now();
    let mut tx = pool.begin().await?;
    for (c, rate) in rates {
        tx.run(q(sql.clone()).bind(c).bind(*rate).bind(date).bind(at))
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// What one daily round did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetched {
    /// The fetch is turned off: nothing was asked.
    Off,
    /// This many rates were stored.
    Stored(usize),
}

/// The client the fetch uses: it says only that it is Rollcall, and which
/// version.
pub fn client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30))
        .build()
}

/// One daily round: unless the fetch is off, asks `url` for the latest
/// rates with a plain GET and stores them. On a failure the old rates stay.
pub async fn fetch(pool: &Db, http: &reqwest::Client, url: &str) -> anyhow::Result<Fetched> {
    if !fetch_on(pool).await? {
        return Ok(Fetched::Off);
    }
    let mut answer = http.get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BODY {
            anyhow::bail!("the answer is too large to be exchange rates");
        }
    }
    let body = String::from_utf8(body)?;
    let (date, rates) = parse(&body).map_err(anyhow::Error::msg)?;
    store(pool, date, &rates).await?;
    Ok(Fetched::Stored(rates.len()))
}

/// How long to wait after a round: a day, or an hour after a failure.
pub fn next_wait(round: &anyhow::Result<Fetched>) -> std::time::Duration {
    match round {
        Ok(_) => EVERY,
        Err(_) => RETRY,
    }
}

/// The daily fetch: where it fetches from, and a way to wake it early.
pub struct Fetcher {
    url: String,
    wake: tokio::sync::Notify,
}

impl Fetcher {
    pub fn new(url: impl Into<String>) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            url: url.into(),
            wake: tokio::sync::Notify::new(),
        })
    }

    /// Asks the daily task for a round now, without waiting for its time.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// One round now, as the daily task does it.
    pub async fn fetch(&self, pool: &Db) -> anyhow::Result<Fetched> {
        fetch(pool, &client()?, &self.url).await
    }

    /// Starts the daily task: a few minutes after start-up, then once a day.
    pub fn spawn(self: &std::sync::Arc<Self>, pool: Db, events: &crate::events::Events) {
        events.spawn(self.clone().run(pool, FIRST));
    }

    /// The daily task, its first round after `first`. Each round looks at
    /// the switch first, so turning it off stops the next one. A failed
    /// round is tried again within the hour, and [`Self::wake`] starts one
    /// at once.
    pub async fn run(self: std::sync::Arc<Self>, pool: Db, first: std::time::Duration) {
        let mut wait = first;
        loop {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = self.wake.notified() => {}
            }
            let round = self.fetch(&pool).await;
            match &round {
                Ok(Fetched::Off) => {}
                Ok(Fetched::Stored(n)) => {
                    crate::metrics::task("exchange_rates", true);
                    tracing::info!("exchange rates: stored {n} rates");
                }
                Err(e) => {
                    crate::metrics::task("exchange_rates", false);
                    tracing::warn!(
                        "exchange rates: the fetch failed, so the old rates stay; trying again in an hour: {e:#}"
                    );
                }
            }
            wait = next_wait(&round);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn rate(currency: &str, source: Source, rate: Decimal, date: NaiveDate) -> Stored {
        Stored {
            currency: currency.into(),
            source,
            rate,
            date,
        }
    }

    /// 1 EUR buys 1.04 USD and 0.83 GBP.
    fn rates() -> Rates {
        Rates::new([
            rate("USD", Source::Ecb, dec!(1.04), day(23)),
            rate("GBP", Source::Ecb, dec!(0.83), day(22)),
        ])
    }

    #[test]
    fn converts_from_and_to_eur() {
        let r = rates();
        assert_eq!(r.convert(dec!(10), "EUR", "USD"), Some(dec!(10.4)));
        assert_eq!(r.convert(dec!(10.4), "USD", "EUR"), Some(dec!(10)));
        assert_eq!(r.convert(dec!(5), "EUR", "EUR"), Some(dec!(5)));
        assert_eq!(r.date("EUR", "USD"), Some(day(23)));
        assert_eq!(r.date("EUR", "EUR"), None);
    }

    #[test]
    fn converts_between_two_other_currencies_through_eur() {
        let r = rates();
        // 10.40 USD is 10 EUR, which is 8.30 GBP.
        assert_eq!(r.convert(dec!(10.4), "USD", "GBP"), Some(dec!(8.3)));
        // The older of the two rates' days.
        assert_eq!(r.date("USD", "GBP"), Some(day(22)));
    }

    #[test]
    fn a_typed_rate_wins_over_a_fetched_one() {
        // Either way round.
        for stored in [
            vec![
                rate("USD", Source::Ecb, dec!(1.04), day(23)),
                rate("USD", Source::Manual, dec!(1.25), day(20)),
            ],
            vec![
                rate("USD", Source::Manual, dec!(1.25), day(20)),
                rate("USD", Source::Ecb, dec!(1.04), day(23)),
            ],
        ] {
            let r = Rates::new(stored);
            assert_eq!(r.convert(dec!(4), "EUR", "USD"), Some(dec!(5)));
            assert_eq!(r.date("EUR", "USD"), Some(day(20)));
        }
    }

    #[test]
    fn no_rate_no_conversion() {
        let r = rates();
        assert_eq!(r.convert(dec!(10), "JPY", "USD"), None);
        assert_eq!(r.convert(dec!(10), "USD", "JPY"), None);
        assert_eq!(Rates::default().convert(dec!(1), "USD", "EUR"), None);
        // The same currency needs no rate.
        assert_eq!(
            Rates::default().convert(dec!(1), "JPY", "JPY"),
            Some(dec!(1))
        );
    }

    #[test]
    fn folds_what_it_can_into_the_home_currency() {
        let r = rates();
        let amounts = BTreeMap::from([
            ("USD".to_string(), dec!(5)),
            ("EUR".to_string(), dec!(10)),
            ("JPY".to_string(), dec!(300)),
        ]);
        let f = r.fold(&amounts, "USD");
        assert_eq!(
            f.amounts,
            BTreeMap::from([
                ("USD".to_string(), dec!(15.4)),
                ("JPY".to_string(), dec!(300))
            ])
        );
        assert_eq!(f.converted, vec!["EUR".to_string()]);
        assert_eq!(f.date, Some(day(23)));

        // Only the home currency: nothing converted.
        let only = BTreeMap::from([("USD".to_string(), dec!(5))]);
        assert_eq!(
            r.fold(&only, "USD"),
            Folded {
                amounts: only.clone(),
                converted: vec![],
                date: None
            }
        );
    }

    #[test]
    fn reads_a_frankfurter_answer() {
        let (date, rates) = parse(
            r#"{"amount":1.0,"base":"EUR","date":"2026-12-23","rates":{"USD":1.04,"GBP":0.8301,"JPY":163.5}}"#,
        )
        .unwrap();
        assert_eq!(date, day(23));
        assert_eq!(
            rates,
            vec![
                ("GBP".to_string(), dec!(0.8301)),
                ("JPY".to_string(), dec!(163.5)),
                ("USD".to_string(), dec!(1.04)),
            ]
        );
    }

    #[test]
    fn refuses_an_answer_it_cant_use() {
        for body in [
            "not json",
            r#"{"amount":1.0,"base":"USD","date":"2026-12-23","rates":{"EUR":0.96}}"#,
            r#"{"amount":1.0,"base":"EUR","date":"soon","rates":{"USD":1.04}}"#,
            r#"{"amount":1.0,"base":"EUR","date":"2026-12-23","rates":{}}"#,
        ] {
            assert!(parse(body).is_err(), "{body}");
        }
        // A rate that isn't one is left out, not the whole answer.
        let (_, rates) = parse(
            r#"{"amount":1.0,"base":"EUR","date":"2026-12-23","rates":{"USD":1.04,"usd":2,"XXX":0,"ABCD":1}}"#,
        )
        .unwrap();
        assert_eq!(rates, vec![("USD".to_string(), dec!(1.04))]);
    }

    #[test]
    fn a_failed_round_tries_again_within_the_hour() {
        assert_eq!(next_wait(&Ok(Fetched::Stored(3))), EVERY);
        assert_eq!(next_wait(&Ok(Fetched::Off)), EVERY);
        assert_eq!(next_wait(&Err(anyhow::anyhow!("down"))), RETRY);
        assert!(RETRY <= std::time::Duration::from_secs(3600));
    }
}
