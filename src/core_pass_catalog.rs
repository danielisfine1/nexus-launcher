//! Official PC Game Pass catalog as evidence for a title the entitlement feed
//! omits. Microsoft's Store entitlement feed can leave out a game that the
//! subscription includes: for Microsoft Flight Simulator 2024 the public PC
//! Game Pass catalog lists its Standard Edition, while the feed lists neither
//! that edition nor its base game, and the content-license service still
//! grants the base package to the same account.
//!
//! Only an account with a current PC Game Pass or Ultimate row qualifies, and
//! only for the plan's own public catalog in the verified market. A product
//! that has any row of its own (revoked, trial, shared, malformed) keeps
//! Microsoft's explicit answer; the catalog only fills a complete absence.
//! The voucher names the one standalone PC base game, never a wrapper or its
//! add-ons. The content-license request at install and launch stays the final
//! authority. Any failure here yields no voucher, so access stays fail-closed.
use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::core_entitlements::{market_code, product_id};

/// Plans whose public catalog is the PC Game Pass "All PC Games" collection.
const CATALOG_PLANS: [&str; 2] = ["CFQ7TTC0KHS0", "CFQ7TTC0KGQ8"];
const ALL_PC_GAMES: &str = "fdd9e2a7-0fee-49f6-ad69-4354098401ff";
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_GAMES: usize = 2000;
const MAX_MISSING: usize = 60;
const CACHE_TTL: Duration = Duration::from_secs(30 * 60);

/// The current catalog plan and its latest end date, from rows that are
/// themselves current, unshared, non-trial and ordinary.
pub(crate) fn active_plan(data: &Value, now: DateTime<Utc>) -> Option<(&'static str, DateTime<Utc>)> {
    let mut found: HashMap<&'static str, DateTime<Utc>> = HashMap::new();
    for row in data["entitlements"].as_array()? {
        let Some(plan) = row["satisfiedByProductId"].as_str()
            .and_then(|parent| CATALOG_PLANS.iter().copied().find(|plan| *plan == parent)) else { continue };
        if row["status"] != "Active" || row["sharingSource"] != "None" || row["isTrial"] != false
            || row["special"] != false || row["isPositron"] == true { continue; }
        let Some(until) = row["endDate"].as_str().filter(|s| s.len() < 50)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|t| t.with_timezone(&Utc)) else { continue };
        if until <= now { continue; }
        let latest = found.entry(plan).or_insert(until);
        *latest = (*latest).max(until);
    }
    // CATALOG_PLANS lists Ultimate first: its catalog is the larger one.
    CATALOG_PLANS.iter().find_map(|plan| found.get(plan).map(|until| (*plan, *until)))
}

/// Base games vouched for by the catalog, with the plan's end date. Pure: the
/// catalog and Store metadata are supplied by the caller.
pub(crate) fn vouched_with(
    data: &Value,
    market: &str,
    now: DateTime<Utc>,
    catalog: impl FnOnce(&str, &str) -> io::Result<Vec<String>>,
    metadata: impl Fn(&[&str], &str) -> io::Result<Vec<Value>>,
) -> HashMap<String, DateTime<Utc>> {
    let mut vouched = HashMap::new();
    if !market_code(market) { return vouched; }
    let Some((plan, until)) = active_plan(data, now) else { return vouched };
    let Some(rows) = data["entitlements"].as_array() else { return vouched };
    // Any row at all, valid or not, is Microsoft's explicit answer for that ID.
    let listed: HashSet<&str> = rows.iter().filter_map(|row| row["productId"].as_str()).collect();
    let Ok(games) = catalog(market, plan) else { return vouched };
    let missing: Vec<&str> = games.iter().map(String::as_str)
        .filter(|id| product_id(id) && !listed.contains(id)).collect();
    if missing.is_empty() || missing.len() > MAX_MISSING { return vouched; }
    let Ok(offers) = metadata(&missing, market) else { return vouched };
    let mut candidates = Vec::new();
    for row in &offers {
        let Some(id) = row["productId"].as_str().filter(|id| missing.contains(id)) else { continue };
        if row["publicOffer"]["blocked"] == true { continue; }
        if crate::core_library::bundles::pc_member(row) {
            candidates.push(id.to_owned());
        } else if let Some(base) = row["singlePcBaseCandidate"].as_str().filter(|base| *base != id && product_id(base)) {
            candidates.push(base.to_owned());
        }
    }
    candidates.retain(|id| !listed.contains(id.as_str()));
    candidates.sort();
    candidates.dedup();
    if candidates.is_empty() { return vouched; }
    let ids: Vec<&str> = candidates.iter().map(String::as_str).collect();
    let Ok(bases) = metadata(&ids, market) else { return vouched };
    for base in bases {
        if let Some(id) = base["productId"].as_str().filter(|id| ids.contains(id)) {
            if crate::core_library::bundles::pc_member(&base) {
                vouched.insert(id.to_owned(), until);
            }
        }
    }
    vouched
}

/// Production entry point: public catalog over HTTPS, cached per market and
/// plan. Never sends account data.
pub(crate) fn vouched(data: &Value, market: &str, now: DateTime<Utc>) -> HashMap<String, DateTime<Utc>> {
    if cfg!(test) { return HashMap::new(); }
    vouched_with(data, market, now, cached_catalog, crate::core_library::catalog_metadata)
}

fn cached_catalog(market: &str, plan: &str) -> io::Result<Vec<String>> {
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    type Cache = HashMap<(String, String), (Instant, Vec<String>)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (market.to_owned(), plan.to_owned());
    if let Some((_, ids)) = cache.lock().map_err(|_| unavailable())?.get(&key).filter(|(at, _)| at.elapsed() < CACHE_TTL) {
        return Ok(ids.clone());
    }
    let ids = fetch_catalog(market, plan)?;
    cache.lock().map_err(|_| unavailable())?.insert(key, (Instant::now(), ids.clone()));
    Ok(ids)
}

fn fetch_catalog(market: &str, plan: &str) -> io::Result<Vec<String>> {
    if !market_code(market) || !CATALOG_PLANS.contains(&plan) { return Err(unavailable()); }
    let mut url = url::Url::parse("https://catalog.gamepass.com/sigls/v3").map_err(|_| unavailable())?;
    url.query_pairs_mut().extend_pairs([("id", ALL_PC_GAMES), ("language", "en-US"), ("market", market),
        ("platformContext", "pc"), ("subscriptionContext", &plan.to_ascii_lowercase())]);
    let agent: ureq::Agent = ureq::Agent::config_builder().https_only(true).max_redirects(0)
        .timeout_global(Some(Duration::from_secs(8))).build().into();
    let response = agent.get(url.as_str()).header("Accept", "application/json").call().map_err(|_| unavailable())?;
    if response.status().as_u16() != 200 { return Err(unavailable()); }
    let mut bytes = Vec::new();
    response.into_body().into_reader().take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| unavailable())?;
    if bytes.len() as u64 > MAX_BYTES { return Err(unavailable()); }
    parse_catalog(&serde_json::from_slice(&bytes).map_err(|_| unavailable())?).ok_or_else(unavailable)
}

fn parse_catalog(value: &Value) -> Option<Vec<String>> {
    let (header, entries) = value.as_array()?.split_first()?;
    if header["siglId"] != ALL_PC_GAMES || entries.is_empty() || entries.len() > MAX_GAMES { return None; }
    let mut seen = HashSet::new();
    entries.iter().map(|row| row["id"].as_str().filter(|id| product_id(id)).map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .map(|ids| ids.into_iter().filter(|id| seen.insert(id.clone())).collect())
}

fn unavailable() -> io::Error { io::Error::other("PC Game Pass catalog unavailable") }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OFFER: &str = "9P2VGCTBMM52";
    const BASE: &str = "9P38D19T7LRV";
    const LISTED: &str = "9PMQDM08SNK9";

    fn row(id: &str, parent: Option<&str>, status: &str, until: DateTime<Utc>) -> Value {
        json!({"productId":id,"status":status,"isTrial":false,"sharingSource":"None","special":false,
            "isPositron":false,"satisfiedByProductId":parent,"endDate":until.to_rfc3339()})
    }
    fn card(id: &str, base: Option<&str>, game: bool) -> Value {
        let mut card = json!({"productId":id,"productType":"Game","packageFormat":if game {"MSIXVC"} else {""},
            "installability":if game {"supported"} else {"unknown"},"publicOffer":{"blocked":false}});
        if let Some(base) = base { card["singlePcBaseCandidate"] = base.into(); }
        card
    }
    fn meta(ids: &[&str], _: &str) -> io::Result<Vec<Value>> {
        Ok(ids.iter().filter_map(|id| match *id {
            OFFER => Some(card(OFFER, Some(BASE), false)),
            BASE => Some(card(BASE, None, true)),
            _ => None,
        }).collect())
    }
    fn data(rows: Vec<Value>) -> Value { json!({"schema":1,"market":"CR","entitlements":rows}) }
    fn catalog(_: &str, plan: &str) -> io::Result<Vec<String>> {
        assert!(CATALOG_PLANS.contains(&plan));
        Ok(vec![OFFER.into(), LISTED.into()])
    }

    #[test]
    fn flight_sim_2024_base_is_vouched_when_the_feed_omits_edition_and_base() {
        let now = Utc::now();
        let until = now + chrono::Duration::days(30);
        let rights = data(vec![row(LISTED, Some("CFQ7TTC0KGQ8"), "Active", until)]);
        let vouched = vouched_with(&rights, "CR", now, catalog, meta);
        assert_eq!(vouched.len(), 1);
        assert_eq!(vouched[BASE], until);
    }

    #[test]
    fn no_voucher_without_a_current_catalog_plan() {
        let now = Utc::now();
        let soon = now + chrono::Duration::days(30);
        let past = now - chrono::Duration::days(1);
        for rows in [
            vec![],
            vec![row(LISTED, None, "Active", soon)],
            vec![row(LISTED, Some("CFQ7TTC0KGQ8"), "Active", past)],
            vec![row(LISTED, Some("CFQ7TTC0KGQ8"), "Revoked", soon)],
            vec![row(LISTED, Some("CFQ7TTC0P85B"), "Active", soon)],
        ] {
            assert!(vouched_with(&data(rows), "CR", now, catalog, meta).is_empty());
        }
        let mut trial = row(LISTED, Some("CFQ7TTC0KGQ8"), "Active", soon);
        trial["isTrial"] = true.into();
        assert!(vouched_with(&data(vec![trial]), "CR", now, catalog, meta).is_empty());
    }

    #[test]
    fn any_row_for_the_edition_or_base_keeps_microsofts_answer() {
        let now = Utc::now();
        let until = now + chrono::Duration::days(30);
        for (id, status) in [(BASE, "Revoked"), (OFFER, "Revoked"), (BASE, "Active")] {
            let rights = data(vec![row(LISTED, Some("CFQ7TTC0KGQ8"), "Active", until), row(id, None, status, until)]);
            assert!(vouched_with(&rights, "CR", now, catalog, meta).is_empty(), "{id} {status}");
        }
    }

    #[test]
    fn catalog_or_metadata_failure_is_fail_closed() {
        let now = Utc::now();
        let rights = data(vec![row(LISTED, Some("CFQ7TTC0KHS0"), "Active", now + chrono::Duration::days(3))]);
        assert!(vouched_with(&rights, "CR", now, |_, _| Err(unavailable()), meta).is_empty());
        assert!(vouched_with(&rights, "CR", now, catalog, |_, _| Err(unavailable())).is_empty());
        assert!(vouched_with(&rights, "cr", now, catalog, meta).is_empty());
        let unsupported_base = |ids: &[&str], m: &str| -> io::Result<Vec<Value>> {
            Ok(meta(ids, m)?.into_iter().map(|mut c| { if c["productId"] == BASE { c["installability"] = "unsupported".into(); } c }).collect())
        };
        assert!(vouched_with(&rights, "CR", now, catalog, unsupported_base).is_empty());
    }

    #[test]
    fn ultimate_is_preferred_and_catalog_is_strict() {
        let now = Utc::now();
        let a = now + chrono::Duration::days(3);
        let b = now + chrono::Duration::days(9);
        let rights = data(vec![row("9AAAAAAAAAA1", Some("CFQ7TTC0KGQ8"), "Active", b), row("9AAAAAAAAAA2", Some("CFQ7TTC0KHS0"), "Active", a)]);
        assert_eq!(active_plan(&rights, now), Some(("CFQ7TTC0KHS0", a)));
        let header = json!({"siglId": ALL_PC_GAMES});
        assert_eq!(parse_catalog(&json!([header, {"id": OFFER}, {"id": OFFER}])), Some(vec![OFFER.to_owned()]));
        assert_eq!(parse_catalog(&json!([header, {"id": "lowercase000"}])), None);
        assert_eq!(parse_catalog(&json!([{"siglId": "other"}, {"id": OFFER}])), None);
    }
}
