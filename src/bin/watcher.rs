use chrono::{Datelike, Duration as ChronoDuration, NaiveDate, Utc};
use reqwest::{
    header::{HeaderMap, HeaderValue, ACCEPT_LANGUAGE},
    Client,
};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::Write,
    time::Duration,
};
use tr_compliance_engine::{
    days_in_month, is_safe_https_url, ComplianceRule, DeadlineOverride, OverridesConfig,
    TimelineEvent,
};

const MAX_NEW_TIMELINE_PER_RUN: usize = 3;
const MAX_TIMELINE_EVENTS: usize = 100;
const OVERRIDE_WINDOW_DAYS: i64 = 60;
const WATCHER_RETRY_ATTEMPTS: u32 = 2;
const SEEN_PATH: &str = "data/seen_announcements.json";
/// Bir duyuru sayfasinda tek seferde bundan fazla "yeni" baslik cikarsa sayfa yeniden
/// duzenlenmis sayilir: hepsi goruldu olarak kaydedilir, haber yapilmaz.
const MAX_FRESH_PER_SOURCE: usize = 5;

#[derive(Debug, Deserialize)]
struct SourcesConfig {
    sources: Vec<SourceItem>,
    trigger_keywords: HashMap<String, Vec<String>>,
}

#[derive(Debug, Deserialize, Clone)]
struct SourceItem {
    id: String,
    name: String,
    tier: String,
    #[serde(rename = "type")]
    source_type: String,
    url: String,
    fallback_url: Option<String>,
    can_modify_deadlines: bool,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
struct DetectedSignal {
    source_id: String,
    source_name: String,
    tier: String,
    can_modify_deadlines: bool,
    category: String,
    matched_keyword: String,
    snippet: String,
    source_url: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct SourceAuditResult {
    source_id: String,
    source_name: String,
    source_url: String,
    status: String,
    total_lines_read: usize,
    sample_headlines: Vec<String>,
    signals: Vec<DetectedSignal>,
    /// Resmi ve son gun degistirebilen kaynak mi (goruldu hafizasina girer)
    #[serde(default)]
    tracked: bool,
}

#[derive(Debug, Serialize)]
struct AlertReport {
    generated_at: String,
    total_signals: usize,
    official_action_required: bool,
    signals: Vec<DetectedSignal>,
    audit_results: Vec<SourceAuditResult>,
}

#[derive(Debug, Serialize)]
struct SystemHealthReport {
    generated_at: String,
    status: String,
    total_sources: usize,
    healthy_sources: usize,
    failed_sources: usize,
    failed_source_ids: Vec<String>,
    signals_detected: usize,
    timeline_added: usize,
    overrides_added: usize,
}

async fn fetch_url_with_retry(client: &Client, url: &str) -> Result<reqwest::Response, String> {
    let mut last_err = String::new();
    for attempt in 1..=WATCHER_RETRY_ATTEMPTS {
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => return Ok(resp),
            Ok(resp) => {
                last_err = format!("HTTP {}", resp.status().as_u16());
            }
            Err(err) => {
                last_err = describe_reqwest_error(&err);
            }
        }
        if attempt < WATCHER_RETRY_ATTEMPTS {
            tokio::time::sleep(Duration::from_millis(600 * attempt as u64)).await;
        }
    }
    Err(last_err)
}

fn sanitize_slug_part(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.bytes() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower as char);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn extract_tr_dates(text: &str) -> Vec<NaiveDate> {
    let bytes = text.as_bytes();
    let mut dates = Vec::new();
    if bytes.len() < 10 {
        return dates;
    }
    for i in 0..=bytes.len() - 10 {
        let slice = &bytes[i..i + 10];
        if slice[2] == b'.'
            && slice[5] == b'.'
            && slice[0].is_ascii_digit()
            && slice[1].is_ascii_digit()
            && slice[3].is_ascii_digit()
            && slice[4].is_ascii_digit()
            && slice[6].is_ascii_digit()
            && slice[7].is_ascii_digit()
            && slice[8].is_ascii_digit()
            && slice[9].is_ascii_digit()
        {
            let prev_digit = i > 0 && bytes[i - 1].is_ascii_digit();
            let next_digit = i + 10 < bytes.len() && bytes[i + 10].is_ascii_digit();
            if prev_digit || next_digit {
                continue;
            }
            if let Ok(s) = std::str::from_utf8(slice) {
                if let Ok(d) = NaiveDate::parse_from_str(s, "%d.%m.%Y") {
                    if !dates.contains(&d) {
                        dates.push(d);
                    }
                }
            }
        }
    }
    dates
}

/// "5 Ocak 2027" bicimindeki yaziyla verilmis tam tarihleri (yil zorunlu) cikarir.
/// Girdi `to_tr_lowercase` ile kucultulmus olmalidir.
fn extract_tr_text_dates(lower: &str) -> Vec<NaiveDate> {
    const MONTHS: [&str; 12] = [
        "ocak", "şubat", "mart", "nisan", "mayıs", "haziran", "temmuz", "ağustos", "eylül",
        "ekim", "kasım", "aralık",
    ];
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut dates = Vec::new();
    for w in words.windows(3) {
        let Some(month) = MONTHS.iter().position(|m| *m == w[1]) else {
            continue;
        };
        if w[0].len() > 2 || w[2].len() != 4 {
            continue;
        }
        let (Ok(day), Ok(year)) = (w[0].parse::<u32>(), w[2].parse::<i32>()) else {
            continue;
        };
        if let Some(d) = NaiveDate::from_ymd_opt(year, month as u32 + 1, day) {
            if !dates.contains(&d) {
                dates.push(d);
            }
        }
    }
    dates
}

fn infer_rule_id_from_snippet(lower_snippet: &str) -> Option<&'static str> {
    if lower_snippet.contains("muhtasar") || lower_snippet.contains("mphb") {
        Some("muhtasar-prim-hizmet")
    } else if lower_snippet.contains("geçici vergi") {
        Some("gecici-vergi-beyannamesi")
    } else if lower_snippet.contains("kurumlar vergisi") {
        Some("kurumlar-vergisi")
    } else if lower_snippet.contains("yıllık gelir vergisi") {
        Some("yillik-gelir-vergisi")
    } else if lower_snippet.contains("2 no.lu kdv") || lower_snippet.contains("kdv-2") || lower_snippet.contains("kdv 2") {
        Some("hizmet-kdv2-yurtdisi-yazilim")
    } else if lower_snippet.contains("kdv") || lower_snippet.contains("katma değer vergisi") {
        Some("kdv-1-beyannamesi")
    } else if lower_snippet.contains("sgk prim") || lower_snippet.contains("sigorta prim") {
        Some("sgk-prim-odemesi")
    } else if lower_snippet.contains("e-defter") || lower_snippet.contains("berat") {
        if lower_snippet.contains("gelir vergisi") || lower_snippet.contains("şahıs") {
            Some("e-defter-berat-gelir")
        } else {
            Some("danismanlik-e-defter-berat")
        }
    } else {
        None
    }
}

fn resolve_extended_rule_period(
    rule: &ComplianceRule,
    today: NaiveDate,
    target_date: NaiveDate,
) -> Option<(i32, u32)> {
    let mut best: Option<(NaiveDate, i32, u32)> = None;
    for year in (today.year() - 1)..=target_date.year() {
        for &month in &rule.target_months {
            let Some(last_day) = days_in_month(year, month) else {
                continue;
            };
            let day = rule.deadline_day.min(last_day);
            let Some(orig_due) = NaiveDate::from_ymd_opt(year, month, day) else {
                continue;
            };
            let extension_days = (target_date - orig_due).num_days();
            if extension_days > 0 && extension_days <= 45 {
                let replace = match best {
                    None => true,
                    Some((prev_orig, _, _)) => orig_due > prev_orig,
                };
                if replace {
                    best = Some((orig_due, year, month));
                }
            }
        }
    }
    best.map(|(_, y, m)| (y, m))
}

/// Bir sayfada daha once gorulen basliklar. Sayfada zaten duran eski duyurularin
/// "bugunun haberi" sanilmasini onler.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Clone)]
struct SeenSource {
    keywords: BTreeSet<String>,
    headlines: BTreeSet<String>,
}

/// Anahtar: gercekten okunan sayfa adresi (birincil ve yedek adres ayri izlenir).
type SeenRegistry = BTreeMap<String, SeenSource>;

fn headline_key(snippet: &str) -> String {
    to_tr_lowercase(snippet.trim())
}

/// Yalnizca ilk gorulmesinden sonra sayfaya eklenen resmi duyurulari dondurur ve
/// hafizayi gunceller. Ilk kez okunan sayfa veya ilk kez aranan anahtar kelime
/// sadece hafizaya alinir.
fn take_fresh_signals(
    registry: &mut SeenRegistry,
    audits: &[SourceAuditResult],
    keywords: &BTreeSet<String>,
) -> Vec<DetectedSignal> {
    let mut fresh = Vec::new();
    for audit in audits {
        let official: Vec<&DetectedSignal> = audit
            .signals
            .iter()
            .filter(|s| s.tier == "official" && s.can_modify_deadlines)
            .collect();
        // Bos ya da okunamayan sayfa hafizaya alinmaz; yoksa sonraki okumada her sey yeni gorunur.
        if !audit.tracked || audit.total_lines_read == 0 {
            continue;
        }
        let known = registry.entry(audit.source_url.clone()).or_default();
        let candidates: Vec<&DetectedSignal> = official
            .iter()
            .copied()
            .filter(|s| {
                known.keywords.contains(&s.matched_keyword)
                    && !known.headlines.contains(&headline_key(&s.snippet))
            })
            .collect();
        let distinct: BTreeSet<String> =
            candidates.iter().map(|s| headline_key(&s.snippet)).collect();
        // Resmi Gazete'nin ana sayfasi her gun bastan yenilenir; sinir ona uygulanmaz.
        if distinct.len() > MAX_FRESH_PER_SOURCE && audit.source_id != "resmi-gazete" {
            eprintln!(
                "[UYARI] {}: {} yeni baslik birden goruldu; sayfa degismis sayildi, haber yapilmadi.",
                audit.source_name,
                distinct.len()
            );
        } else {
            fresh.extend(candidates.into_iter().cloned());
        }
        known.keywords.extend(keywords.iter().cloned());
        known
            .headlines
            .extend(official.iter().map(|s| headline_key(&s.snippet)));
    }
    fresh
}

fn sync_official_timeline(
    existing: &mut Vec<TimelineEvent>,
    signals: &[DetectedSignal],
    today_str: &str,
) -> usize {
    let mut existing_ids: HashSet<String> = existing.iter().map(|e| e.id.clone()).collect();
    let mut existing_headlines: HashSet<String> = existing
        .iter()
        .map(|e| to_tr_lowercase(e.headline.trim()))
        .collect();

    let mut candidates: Vec<&DetectedSignal> = signals
        .iter()
        .filter(|s| {
            s.tier == "official"
                && s.can_modify_deadlines
                && is_safe_https_url(&s.source_url)
                && !s.snippet.trim().is_empty()
        })
        .collect();
    candidates.sort_by(|a, b| (&a.source_id, &a.snippet).cmp(&(&b.source_id, &b.snippet)));

    let mut added_events = Vec::new();
    for s in candidates {
        if added_events.len() >= MAX_NEW_TIMELINE_PER_RUN {
            break;
        }
        let norm_headline = to_tr_lowercase(s.snippet.trim());
        if existing_headlines.contains(&norm_headline) {
            continue;
        }

        let src_slug = sanitize_slug_part(&s.source_id);
        let base_id = format!("auto-{}-{}", today_str, src_slug);
        let mut seq = 1usize;
        let mut candidate_id = format!("{}-{}", base_id, seq);
        while existing_ids.contains(&candidate_id) {
            seq += 1;
            candidate_id = format!("{}-{}", base_id, seq);
        }

        let mapped_category = match s.source_id.as_str() {
            "sgk-duyurular" | "csgb-kvkk" => "calisma_sgk",
            "sanayi-bakanligi" | "ticaret-bakanligi" => "sektorel",
            _ => "vergi",
        };
        let mapped_impact = match s.category.as_str() {
            "deadline_extension" | "administrative_holiday" => "sure_uzatimi",
            _ => "bilgilendirme",
        };

        let event = TimelineEvent {
            id: candidate_id.clone(),
            date: today_str.to_string(),
            category: mapped_category.to_string(),
            headline: s.snippet.trim().to_string(),
            plain_summary: format!(
                "{} resmi duyurusunda '{}' başlığıyla otonom olarak tespit edilen güncelleme.",
                s.source_name, s.matched_keyword
            ),
            who_is_affected: vec!["Tüm İşletmeler".to_string()],
            impact: mapped_impact.to_string(),
            pinned: false,
            macro_context: None,
            official_source: s.source_name.clone(),
            source_url: s.source_url.clone(),
        };

        existing_ids.insert(candidate_id);
        existing_headlines.insert(norm_headline);
        added_events.push(event);
    }

    let added_count = added_events.len();
    if added_count > 0 {
        added_events.extend(existing.drain(..));
        let mut kept = Vec::with_capacity(added_events.len().min(MAX_TIMELINE_EVENTS));
        for ev in added_events {
            if kept.len() < MAX_TIMELINE_EVENTS || ev.pinned {
                kept.push(ev);
            }
        }
        *existing = kept;
    }
    added_count
}

fn sync_official_overrides(
    cfg: &mut OverridesConfig,
    rules: &[ComplianceRule],
    signals: &[DetectedSignal],
    today: NaiveDate,
) -> usize {
    let max_date = today + ChronoDuration::days(OVERRIDE_WINDOW_DAYS);
    let mut added = 0usize;
    let mut holiday_added = false;

    for s in signals {
        if s.tier != "official" || !s.can_modify_deadlines {
            continue;
        }
        let mut dates = extract_tr_dates(&s.snippet);
        let lower = to_tr_lowercase(&s.snippet);
        // Yaziyla tarih yalnizca sure uzatimlarinda kullanilir; idari izin tek basina
        // vergi surelerini uzatmadigi icin o yol bilerek genisletilmez.
        if s.category == "deadline_extension" {
            dates.extend(extract_tr_text_dates(&lower));
        }
        if dates.is_empty() {
            continue;
        }

        if s.category == "deadline_extension" {
            let Some(rule_id) = infer_rule_id_from_snippet(&lower) else {
                continue;
            };
            let Some(rule) = rules.iter().find(|r| r.id == rule_id) else {
                continue;
            };
            if let Some(&target_date) = dates
                .iter()
                // Duyuruda eski ve yeni son gun birlikte gecebilir; yeni olan en gec tarihtir.
                .filter(|&&d| d > today && d <= max_date)
                .max() {
                let Some((year, month)) = resolve_extended_rule_period(rule, today, target_date) else {
                    continue;
                };
                let exists = cfg.deadline_overrides.iter().any(|ov| {
                    ov.rule_id == rule_id && ov.year == year && ov.month == month
                });
                if !exists {
                    cfg.deadline_overrides.push(DeadlineOverride {
                        rule_id: rule_id.to_string(),
                        year,
                        month,
                        new_due_date: target_date.format("%Y-%m-%d").to_string(),
                        reason: Some(format!("Otonom resmi tespit ({})", s.source_name)),
                    });
                    added += 1;
                }
            }
        } else if s.category == "administrative_holiday"
            && s.source_id == "resmi-gazete"
            && (lower.contains("idari izin") || lower.contains("idari tatil"))
        {
            for &d in &dates {
                if d > today && d <= max_date {
                    let iso = d.format("%Y-%m-%d").to_string();
                    if !cfg.administrative_holidays.contains(&iso) {
                        cfg.administrative_holidays.push(iso);
                        added += 1;
                        holiday_added = true;
                    }
                }
            }
        }
    }

    if holiday_added {
        cfg.administrative_holidays.sort();
        cfg.administrative_holidays.dedup();
    }

    added
}

fn extract_tag_blocks(input: &str, tag_name: &str) -> Vec<String> {
    let mut results = Vec::new();
    let lower = input.to_ascii_lowercase();
    let open_prefix = format!("<{}", tag_name.to_ascii_lowercase());
    let close_tag = format!("</{}", tag_name.to_ascii_lowercase());

    let mut pos = 0;
    while pos < lower.len() {
        let Some(rel_start) = lower[pos..].find(&open_prefix) else {
            break;
        };
        let start = pos + rel_start;
        let after_name = start + open_prefix.len();

        let next_byte = lower.as_bytes().get(after_name).copied();
        let is_boundary = matches!(next_byte, Some(b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n'));
        if !is_boundary {
            pos = after_name;
            continue;
        }

        let Some(rel_gt) = lower[after_name..].find('>') else {
            break;
        };
        let open_end = after_name + rel_gt;
        if open_end > after_name && lower.as_bytes()[open_end - 1] == b'/' {
            pos = open_end + 1;
            continue;
        }

        let content_start = open_end + 1;
        let mut search_close = content_start;
        let mut found_close = None;
        while search_close < lower.len() {
            let Some(rel_c) = lower[search_close..].find(&close_tag) else {
                break;
            };
            let c_start = search_close + rel_c;
            let c_after = c_start + close_tag.len();
            if let Some(rel_cgt) = lower[c_after..].find('>') {
                let between = &lower[c_after..c_after + rel_cgt];
                if between.bytes().all(|b| b.is_ascii_whitespace()) {
                    found_close = Some((c_start, c_after + rel_cgt + 1));
                    break;
                }
            }
            search_close = c_after;
        }

        if let Some((content_end, block_end)) = found_close {
            results.push(input[content_start..content_end].to_string());
            pos = block_end;
        } else {
            pos = content_start;
        }
    }
    results
}

fn strip_cdata(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let lower = rest.to_ascii_lowercase();
        if let Some(start) = lower.find("<![cdata[") {
            result.push_str(&rest[..start]);
            let after_open = &rest[start + "<![cdata[".len()..];
            if let Some(end) = after_open.find("]]>") {
                result.push_str(&after_open[..end]);
                rest = &after_open[end + "]]>".len()..];
            } else {
                result.push_str(after_open);
                break;
            }
        } else {
            result.push_str(rest);
            break;
        }
    }
    result
}

fn extract_rss_lines(raw_body: &str) -> Vec<String> {
    let mut blocks = extract_tag_blocks(raw_body, "item");
    blocks.extend(extract_tag_blocks(raw_body, "entry"));

    let targets: Vec<&str> = if blocks.is_empty() {
        vec![raw_body]
    } else {
        blocks.iter().map(|s| s.as_str()).collect()
    };

    let mut lines = Vec::new();
    for block in targets {
        for tag in ["title", "description", "summary"] {
            for inner in extract_tag_blocks(block, tag) {
                let unwrapped = strip_cdata(&inner);
                let fragment = Html::parse_fragment(&unwrapped);
                let text: String = fragment
                    .root_element()
                    .text()
                    .collect::<Vec<_>>()
                    .join(" ");
                let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let char_len = normalized.chars().count();
                if (15..=320).contains(&char_len) {
                    lines.push(normalized);
                }
            }
        }
    }
    lines
}

fn has_js_member_access(lower: &str, prefix: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = lower[start..].find(prefix) {
        let idx = start + rel;
        let after = idx + prefix.len();
        let preceded_by_ident = idx > 0
            && lower.as_bytes()[idx - 1].is_ascii_alphanumeric();
        let followed_by_ident = lower
            .as_bytes()
            .get(after)
            .map(|b| b.is_ascii_alphabetic() || *b == b'_' || *b == b'$')
            .unwrap_or(false);
        if !preceded_by_ident && followed_by_ident {
            return true;
        }
        start = after;
    }
    false
}

fn is_css_or_code_noise(line: &str) -> bool {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with(".css-")
        || lower.starts_with("@media")
        || lower.starts_with("@keyframes")
        || lower.starts_with("function(")
        || lower.starts_with("function ")
    {
        return true;
    }
    if trimmed.contains('{') && (trimmed.contains(';') || trimmed.contains(':')) {
        return true;
    }
    if has_js_member_access(&lower, "window.")
        || has_js_member_access(&lower, "document.")
        || lower.contains("-webkit-")
    {
        return true;
    }
    false
}

fn extract_visible_element_text(el: scraper::ElementRef<'_>) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for node in el.descendants() {
        if let Some(text) = node.value().as_text() {
            let inside_ignored = node.ancestors().any(|anc| {
                anc.value()
                    .as_element()
                    .map(|e| {
                        e.name().eq_ignore_ascii_case("script")
                            || e.name().eq_ignore_ascii_case("style")
                    })
                    .unwrap_or(false)
            });
            if !inside_ignored {
                let s: &str = text;
                parts.push(s);
            }
        }
    }
    parts.join(" ")
}

fn extract_clean_lines(raw_body: &str, is_rss: bool) -> Vec<String> {
    if is_rss {
        return extract_rss_lines(raw_body);
    }

    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    let doc = Html::parse_document(raw_body);

    if let Ok(selector) = Selector::parse("a, h1, h2, h3, h4, li, td") {
        for el in doc.select(&selector) {
            let text = extract_visible_element_text(el);
            let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let char_len = normalized.chars().count();
            if (15..=320).contains(&char_len)
                && !is_css_or_code_noise(&normalized)
                && seen.insert(normalized.clone())
            {
                lines.push(normalized);
            }
        }
    }
    lines
}

fn escape_md_cell(input: &str) -> String {
    input
        .replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

fn to_tr_lowercase(s: &str) -> String {
    s.replace('İ', "i").replace('I', "ı").to_lowercase()
}

fn describe_reqwest_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "timeout".to_string()
    } else if err.is_connect() {
        "connect/TLS error".to_string()
    } else if let Some(status) = err.status() {
        format!("HTTP {}", status.as_u16())
    } else if err.is_request() {
        "connect/TLS error".to_string()
    } else if err.is_redirect() {
        "redirect error".to_string()
    } else {
        "ağ hatası".to_string()
    }
}

async fn scan_source(
    client: &Client,
    source: &SourceItem,
    keywords: &HashMap<String, Vec<String>>,
) -> SourceAuditResult {
    if source.source_type == "rust_crate" {
        return SourceAuditResult {
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            source_url: source.url.clone(),
            status: "Dahili Algoritma (ICU)".to_string(),
            total_lines_read: 0,
            sample_headlines: vec!["Dahili 99 yıllık takvim motoru aktif".to_string()],
            signals: Vec::new(),
            tracked: false,
        };
    }

    let mut target_url = source.url.clone();
    let mut err_detail = String::new();
    let response = match fetch_url_with_retry(client, &target_url).await {
        Ok(resp) => Some(resp),
        Err(err) => {
            err_detail = err;
            None
        }
    };

    let response = if response.is_some() {
        response
    } else if let Some(ref fb) = source.fallback_url {
        let primary_err = err_detail.clone();
        target_url = fb.clone();
        match fetch_url_with_retry(client, fb).await {
            Ok(resp) => Some(resp),
            Err(err) => {
                err_detail = format!("birincil: {}, yedek: {}", primary_err, err);
                None
            }
        }
    } else {
        None
    };

    let Some(resp) = response else {
        eprintln!(
            "[UYARI] Kaynağa erişilemedi: {} ({}) -> {}",
            source.name, target_url, err_detail
        );
        return SourceAuditResult {
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            source_url: target_url,
            status: format!("Erişim Başarısız ({})", err_detail),
            total_lines_read: 0,
            sample_headlines: Vec::new(),
            signals: Vec::new(),
            tracked: false,
        };
    };

    let Ok(body) = resp.text().await else {
        return SourceAuditResult {
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            source_url: target_url,
            status: "İçerik Okunamadı".to_string(),
            total_lines_read: 0,
            sample_headlines: Vec::new(),
            signals: Vec::new(),
            tracked: false,
        };
    };

    let body_lower_prefix: String = body.chars().take(512).collect::<String>().to_ascii_lowercase();
    let is_xhtml =
        body_lower_prefix.contains("<html") || body_lower_prefix.contains("<!doctype html");
    let is_rss = !is_xhtml
        && (body_lower_prefix.contains("<rss")
            || body_lower_prefix.contains("<feed")
            || (source.source_type == "rss"
                && body_lower_prefix.trim_start().starts_with("<?xml")));
    let lines = extract_clean_lines(&body, is_rss);
    let sample_headlines = lines.iter().take(3).cloned().collect();

    let mut signals = Vec::new();

    for line in &lines {
        let lower_line = to_tr_lowercase(line);
        for (category, kw_list) in keywords {
            for kw in kw_list {
                let lower_kw = to_tr_lowercase(kw);
                if lower_line.contains(&lower_kw) {
                    let signal = DetectedSignal {
                        source_id: source.id.clone(),
                        source_name: source.name.clone(),
                        tier: source.tier.clone(),
                        can_modify_deadlines: source.can_modify_deadlines,
                        category: category.clone(),
                        matched_keyword: kw.clone(),
                        snippet: line.clone(),
                        source_url: target_url.clone(),
                    };
                    if !signals.contains(&signal) {
                        signals.push(signal);
                    }
                }
            }
        }
    }

    signals.sort_by(|a, b| {
        (&a.source_id, &a.category, &a.matched_keyword, &a.snippet)
            .cmp(&(&b.source_id, &b.category, &b.matched_keyword, &b.snippet))
    });

    SourceAuditResult {
        source_id: source.id.clone(),
        source_name: source.name.clone(),
        source_url: target_url,
        status: "Başarılı (200 OK)".to_string(),
        total_lines_read: lines.len(),
        sample_headlines,
        signals,
        tracked: source.tier == "official" && source.can_modify_deadlines,
    }
}

fn build_markdown_report(report: &AlertReport) -> String {
    let mut md = String::from("## Otonom Mevzuat ve Takvim Tarama Raporu\n\n");
    md.push_str(&format!("- **Tarama Zamanı (UTC):** `{}`\n", report.generated_at));
    md.push_str(&format!("- **Tespit Edilen Sinyal Sayısı:** `{}`\n\n", report.total_signals));

    if report.official_action_required {
        md.push_str("> **DİKKAT (Birincil Resmi Kaynak):** Resmi kurum duyurularında süre veya kural değişikliği sinyali yakalandı.\n\n");
    } else {
        md.push_str("> **BİLGİ (Erken Uyarı):** Sadece haber portalları veya meslek odalarında sinyal tespit edildi.\n\n");
    }

    md.push_str("### 🚨 Yakalanan Mevzuat Sinyalleri\n\n");
    if report.signals.is_empty() {
        md.push_str("Yeni bir resmi süre uzatımı veya kural değişikliği tespiti bulunmadı.\n\n");
    } else {
        md.push_str("| Güven Katmanı | Kaynak | Kategori | Anahtar Kelime | Yakalanan Başlık / Duyuru |\n");
        md.push_str("| :--- | :--- | :--- | :--- | :--- |\n");

        for s in &report.signals {
            let tier_badge = if s.can_modify_deadlines { "RESMİ (Kesin)" } else { "ERKEN UYARI" };
            md.push_str(&format!(
                "| **{}** | [{}]({}) | `{}` | `{}` | {} |\n",
                tier_badge,
                escape_md_cell(&s.source_name),
                s.source_url,
                escape_md_cell(&s.category),
                escape_md_cell(&s.matched_keyword),
                escape_md_cell(&s.snippet)
            ));
        }
        md.push_str("\n");
    }

    md.push_str("### 🔍 Taranan İç Sayfalar ve Örnek İçerik Denetimi (Audit Log)\n\n");
    md.push_str("| Kaynak | Bağlantı (İç Sayfa URL) | Durum | Okunan Başlık Sayısı | İç Sayfadan Okunan Örnek Başlık |\n");
    md.push_str("| :--- | :--- | :--- | :--- | :--- |\n");

    for a in &report.audit_results {
        let sample = a.sample_headlines.first().cloned().unwrap_or_else(|| "-".to_string());
        md.push_str(&format!(
            "| **{}** | [{}]({}) | `{}` | `{}` | {} |\n",
            escape_md_cell(&a.source_name),
            escape_md_cell(&a.source_url),
            a.source_url,
            escape_md_cell(&a.status),
            a.total_lines_read,
            escape_md_cell(&sample)
        ));
    }

    if !report.signals.is_empty() {
        md.push_str("\n### 📝 Kalıcı Karar Hafızası (data/timeline.json) Taslak Adayları\n\n");
        let date_str = report.generated_at.split('T').next().unwrap_or("1970-01-01");

        let mut candidates: Vec<&DetectedSignal> = report
            .signals
            .iter()
            .filter(|s| {
                s.can_modify_deadlines || s.tier == "official" || s.tier == "semi_official"
            })
            .collect();
        candidates.sort_by_key(|s| (!s.can_modify_deadlines, s.tier != "official"));
        candidates.truncate(3);

        if candidates.is_empty() {
            md.push_str("Bu taramada yalnızca erken uyarı katmanında sinyal yakalandığı için resmi/yarı resmi `data/timeline.json` taslağı oluşturulmadı.\n");
        } else {
            let drafts: Vec<serde_json::Value> = candidates
                .into_iter()
                .enumerate()
                .map(|(idx, s)| {
                    let mapped_category = match s.source_id.as_str() {
                        "sgk-duyurular" | "csgb-kvkk" => "calisma_sgk",
                        "sanayi-bakanligi" | "ticaret-bakanligi" => "sektorel",
                        _ => "vergi",
                    };
                    let mapped_impact = match s.category.as_str() {
                        "deadline_extension" | "administrative_holiday" => "sure_uzatimi",
                        _ => "bilgilendirme",
                    };
                    serde_json::json!({
                        "id": format!("{}-{}-{}", date_str, s.source_id, idx + 1),
                        "date": date_str,
                        "category": mapped_category,
                        "headline": s.snippet,
                        "plain_summary": format!(
                            "{} üzerinden '{}' anahtar kelimesiyle tespit edilen resmi/yarı resmi duyuru (insan incelemesi sonrası sadeleştirilmelidir).",
                            s.source_name, s.matched_keyword
                        ),
                        "who_is_affected": ["Tüm İşletmeler"],
                        "impact": mapped_impact,
                        "pinned": false,
                        "macro_context": null,
                        "official_source": s.source_name,
                        "source_url": s.source_url
                    })
                })
                .collect();

            let json_block = serde_json::to_string_pretty(&drafts).unwrap_or_else(|_| "[]".to_string());
            md.push_str("Aşağıdaki taslak kayıtları doğrulama sonrası `data/timeline.json` dosyasına kopyalayabilirsiniz:\n\n");
            md.push_str("```json\n");
            md.push_str(&json_block);
            md.push_str("\n```\n");
        }
    }

    md
}

#[tokio::main]
async fn main() {
    let config_raw = fs::read_to_string("data/sources.json").expect("data/sources.json okunamadı");
    let config: SourcesConfig = serde_json::from_str(&config_raw).expect("sources.json format hatası");

    let mut default_headers = HeaderMap::new();
    default_headers.insert(
        ACCEPT_LANGUAGE,
        HeaderValue::from_static("tr-TR,tr;q=0.9,en;q=0.5"),
    );

    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 TR-Compliance-Engine-Watcher/2.0")
        .default_headers(default_headers)
        .build()
        .expect("HTTP istemcisi oluşturulamadı");

    let all_keywords: BTreeSet<String> =
        config.trigger_keywords.values().flatten().cloned().collect();

    let mut tasks = Vec::new();
    for source in config.sources {
        let client_clone = client.clone();
        let keywords_clone = config.trigger_keywords.clone();
        tasks.push(tokio::spawn(async move {
            scan_source(&client_clone, &source, &keywords_clone).await
        }));
    }

    let mut audit_results = Vec::new();
    let mut all_signals = Vec::new();

    for task in tasks {
        if let Ok(res) = task.await {
            println!(
                "[DENETİM] Kaynak: {} | Durum: {} | Okunan Satır: {} | Örnek: \"{}\"",
                res.source_name,
                res.status,
                res.total_lines_read,
                res.sample_headlines.first().cloned().unwrap_or_default()
            );
            all_signals.extend(res.signals.clone());
            audit_results.push(res);
        }
    }

    audit_results.sort_by(|a, b| a.source_id.cmp(&b.source_id));
    all_signals.sort_by(|a, b| {
        (&a.source_id, &a.category, &a.matched_keyword, &a.snippet)
            .cmp(&(&b.source_id, &b.category, &b.matched_keyword, &b.snippet))
    });

    let now_utc = Utc::now();
    let today = now_utc.date_naive();
    let today_str = today.format("%Y-%m-%d").to_string();

    let official_action_required = all_signals.iter().any(|s| s.can_modify_deadlines);
    let report = AlertReport {
        generated_at: now_utc.to_rfc3339(),
        total_signals: all_signals.len(),
        official_action_required,
        signals: all_signals,
        audit_results,
    };

    // Otonom timeline.json guncellemesi (yalnizca resmi kaynaklar, dedup + max 3/calisma)
    // Bozuk hafiza sessizce sifirlanmaz: isi durdurup eski kayitlari korur.
    let mut seen: SeenRegistry = match fs::read_to_string(SEEN_PATH) {
        Ok(raw) => serde_json::from_str(&raw).expect("data/seen_announcements.json format hatasi"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SeenRegistry::new(),
        Err(e) => panic!("data/seen_announcements.json okunamadi: {e}"),
    };
    let seen_before = seen.clone();
    let fresh_signals = take_fresh_signals(&mut seen, &report.audit_results, &all_keywords);
    println!("[HAFIZA] Gercekten yeni resmi sinyal: {}", fresh_signals.len());

    let mut timeline_added = 0usize;
    if let Ok(raw_tl) = fs::read_to_string("data/timeline.json") {
        if let Ok(mut timeline) = serde_json::from_str::<Vec<TimelineEvent>>(&raw_tl) {
            timeline_added = sync_official_timeline(&mut timeline, &fresh_signals, &today_str);
            if timeline_added > 0 {
                fs::write(
                    "data/timeline.json",
                    serde_json::to_string_pretty(&timeline).unwrap(),
                )
                .expect("data/timeline.json yazilamadi");
            }
        }
    }

    // Calisma basi sinira takilan yeni basliklar unutulur ki sonraki taramada yayinlansin.
    if let Ok(raw_tl) = fs::read_to_string("data/timeline.json") {
        if let Ok(timeline) = serde_json::from_str::<Vec<TimelineEvent>>(&raw_tl) {
            let published: HashSet<String> =
                timeline.iter().map(|e| headline_key(&e.headline)).collect();
            for s in &fresh_signals {
                let key = headline_key(&s.snippet);
                if !published.contains(&key) {
                    if let Some(entry) = seen.get_mut(&s.source_url) {
                        entry.headlines.remove(&key);
                    }
                }
            }
        }
    }
    if seen != seen_before {
        fs::write(SEEN_PATH, serde_json::to_string_pretty(&seen).unwrap() + "\n")
            .expect("data/seen_announcements.json yazilamadi");
    }

    // Otonom overrides.json guncellemesi (kati tarih + resmi kaynak + kural donemi dogrulamasi)
    let mut overrides_added = 0usize;
    let rules_list: Vec<ComplianceRule> = fs::read_to_string("data/rules.json")
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<ComplianceRule>>(&raw).ok())
        .unwrap_or_default();
    if let Ok(raw_ov) = fs::read_to_string("data/overrides.json") {
        if let Ok(mut ov_cfg) = serde_json::from_str::<OverridesConfig>(&raw_ov) {
            overrides_added =
                sync_official_overrides(&mut ov_cfg, &rules_list, &report.signals, today);
            if overrides_added > 0 {
                fs::write(
                    "data/overrides.json",
                    serde_json::to_string_pretty(&ov_cfg).unwrap(),
                )
                .expect("data/overrides.json yazilamadi");
            }
        }
    }

    // Canli sistem saglik telemetrisi (data/system_health.json)
    let failed_source_ids: Vec<String> = report
        .audit_results
        .iter()
        .filter(|a| a.status.starts_with("Erişim Başarısız") || a.status == "İçerik Okunamadı")
        .map(|a| a.source_id.clone())
        .collect();
    let total_sources = report.audit_results.len();
    let failed_sources = failed_source_ids.len();
    let healthy_sources = total_sources.saturating_sub(failed_sources);
    let health_status = if failed_sources == 0 {
        "healthy"
    } else if failed_sources <= 3 {
        "degraded"
    } else {
        "critical"
    };
    let health_report = SystemHealthReport {
        generated_at: report.generated_at.clone(),
        status: health_status.to_string(),
        total_sources,
        healthy_sources,
        failed_sources,
        failed_source_ids,
        signals_detected: report.total_signals,
        timeline_added,
        overrides_added,
    };
    fs::write(
        "data/system_health.json",
        serde_json::to_string_pretty(&health_report).unwrap(),
    )
    .expect("data/system_health.json yazilamadi");

    fs::write("data/audit_log.json", serde_json::to_string_pretty(&report).unwrap()).unwrap();
    fs::write("PR_REPORT.md", build_markdown_report(&report)).unwrap();

    if let Ok(gh_output_path) = std::env::var("GITHUB_OUTPUT") {
        if !gh_output_path.trim().is_empty() {
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&gh_output_path)
                .expect("GITHUB_OUTPUT dosyası açılamadı");
            let has_signals = report.total_signals > 0;
            writeln!(file, "has_signals={}", has_signals).expect("GITHUB_OUTPUT yazılamadı");
            writeln!(file, "total_signals={}", report.total_signals)
                .expect("GITHUB_OUTPUT yazılamadı");
            writeln!(
                file,
                "official_action_required={}",
                report.official_action_required
            )
            .expect("GITHUB_OUTPUT yazılamadı");
            writeln!(file, "timeline_added={}", timeline_added).expect("GITHUB_OUTPUT yazılamadı");
            writeln!(file, "overrides_added={}", overrides_added).expect("GITHUB_OUTPUT yazılamadı");
            writeln!(file, "health_status={}", health_status).expect("GITHUB_OUTPUT yazılamadı");
        }
    }

    println!(
        "\nTarama ve Denetim Tamamlandı: {} kaynak kontrol edildi ({} sağlıklı, {} hatalı), {} sinyal, +{} timeline, +{} override.",
        total_sources, healthy_sources, failed_sources, report.total_signals, timeline_added, overrides_added
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_to_tr_lowercase() {
        assert_eq!(to_tr_lowercase("İDARİ İZİN VE IĞDIR"), "idari izin ve ığdır");
        assert_eq!(to_tr_lowercase("SGK PRİM ÖDEMESİ"), "sgk prim ödemesi");
    }

    #[test]
    fn test_escape_md_cell() {
        assert_eq!(
            escape_md_cell("Satır 1\r\nSatır   2 | Sütun"),
            "Satır 1 Satır 2 \\| Sütun"
        );
        assert_eq!(escape_md_cell("  tek\n\nsatır  "), "tek satır");
    }

    #[test]
    fn test_extract_rss_lines_with_cdata_and_html() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <title>Kısa</title>
            <item>
              <title><![CDATA[<b>SGK</b> Prim Ödeme Süresi Uzatıldı]]></title>
              <description><![CDATA[<p>2026 yılı   beyanname   verilme süresi uzatılmıştır.</p>]]></description>
            </item>
            <entry>
              <summary type="html"><![CDATA[<div>Resmi Gazete   yeni düzenleme duyurusu yayımlandı.</div>]]></summary>
            </entry>
          </channel>
        </rss>"#;

        let lines = extract_rss_lines(rss);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "SGK Prim Ödeme Süresi Uzatıldı");
        assert_eq!(
            lines[1],
            "2026 yılı beyanname verilme süresi uzatılmıştır."
        );
        assert_eq!(
            lines[2],
            "Resmi Gazete yeni düzenleme duyurusu yayımlandı."
        );
    }

    #[test]
    fn test_extract_clean_lines_html() {
        let html = r#"<!DOCTYPE html><html><body>
            <h1>Kısa</h1>
            <h2>GİB Vergi Beyanname Süresi Hakkında Duyuru</h2>
            <ul><li>14 Resmi kaynak düzenli olarak taranmaktadır</li></ul>
            <a href="/x">Link</a>
        </body></html>"#;

        let lines = extract_clean_lines(html, false);
        assert!(lines.contains(&"GİB Vergi Beyanname Süresi Hakkında Duyuru".to_string()));
        assert!(lines.contains(&"14 Resmi kaynak düzenli olarak taranmaktadır".to_string()));
        assert!(!lines.contains(&"Kısa".to_string()));
        assert!(!lines.contains(&"Link".to_string()));
    }

    #[test]
    fn test_is_css_or_code_noise() {
        assert!(is_css_or_code_noise(".css-y83cx8{margin:0;font:inherit;color:#556cd6;}"));
        assert!(is_css_or_code_noise("@media (max-width: 640px) { body { color: red; } }"));
        assert!(is_css_or_code_noise("window.__NEXT_DATA__ = {};"));
        assert!(!is_css_or_code_noise("GİB 2026 yılı beyanname verilme süresi uzatıldı"));
        assert!(!is_css_or_code_noise("Ticaret Bakanlığı Single Window. Yeni duyuru yayımlandı"));
    }

    #[test]
    fn test_extract_clean_lines_strips_style_and_script_tags() {
        let html = r#"<!DOCTYPE html><html><body>
            <!-- <script> yorum ici kapanmamis etiket testi -->
            <div><style>.css-abc{margin:0;color:blue;-webkit-text-decoration:none;}</style></div>
            <li><script>window.initApp = function() { return true; };</script></li>
            <li>.css-raw{padding:10px;display:flex;}</li>
            <li>Resmi Gazete yeni vergi tebliği yayımlandı</li>
            <li>Resmi Gazete yeni vergi tebliği yayımlandı</li>
        </body></html>"#;

        let lines = extract_clean_lines(html, false);
        assert_eq!(lines, vec!["Resmi Gazete yeni vergi tebliği yayımlandı".to_string()]);
    }

    #[test]
    fn test_extract_tr_dates_and_autonomous_overrides_guardrail() {
        use tr_compliance_engine::{CompanyType, RuleFilter};

        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let mut cfg = OverridesConfig::default();
        let rules = vec![
            ComplianceRule {
                id: "kdv-1-beyannamesi".into(),
                title: "KDV 1".into(),
                institution: "GİB".into(),
                portal_url: "https://dijital.gib.gov.tr".into(),
                legal_basis: None,
                description: None,
                penalty_risk: None,
                frequency: "monthly".into(),
                target_months: (1..=12).collect(),
                deadline_day: 28,
                shift_on_holiday: true,
                filters: RuleFilter {
                    company_types: vec![CompanyType::Ltd],
                    sectors: None,
                    min_employees: None,
                    requires_vehicle: None,
                },
            },
            ComplianceRule {
                id: "gecici-vergi-beyannamesi".into(),
                title: "Geçici Vergi".into(),
                institution: "GİB".into(),
                portal_url: "https://dijital.gib.gov.tr".into(),
                legal_basis: None,
                description: None,
                penalty_risk: None,
                frequency: "quarterly".into(),
                target_months: vec![2, 5, 8, 11],
                deadline_day: 17,
                shift_on_holiday: true,
                filters: RuleFilter {
                    company_types: vec![CompanyType::Ltd],
                    sectors: None,
                    min_employees: None,
                    requires_vehicle: None,
                },
            },
        ];
        let signals = vec![
            DetectedSignal {
                source_id: "gib-vergi-takvimi".into(),
                source_name: "GİB".into(),
                tier: "official".into(),
                can_modify_deadlines: true,
                category: "deadline_extension".into(),
                matched_keyword: "süresi uzatılmıştır".into(),
                snippet: "KDV beyannamesi verilme süresi 05.01.2027 tarihine kadar uzatılmıştır.".into(),
                source_url: "https://ebelge.gib.gov.tr/duyurular.html".into(),
            },
            DetectedSignal {
                source_id: "aa-ekonomi".into(),
                source_name: "AA".into(),
                tier: "early_warning".into(),
                can_modify_deadlines: false,
                category: "deadline_extension".into(),
                matched_keyword: "süre uzatıldı".into(),
                snippet: "Muhtasar süresi 10.01.2027 tarihine kadar uzatıldı.".into(),
                source_url: "https://www.aa.com.tr".into(),
            },
            DetectedSignal {
                source_id: "gib-vergi-takvimi".into(),
                source_name: "GİB".into(),
                tier: "official".into(),
                can_modify_deadlines: true,
                category: "deadline_extension".into(),
                matched_keyword: "süresi uzatılmıştır".into(),
                snippet: "Geçici vergi süresi 15.11.2026 tarihine kadar uzatılmıştır.".into(),
                source_url: "https://ebelge.gib.gov.tr/duyurular.html".into(),
            },
        ];

        let added = sync_official_overrides(&mut cfg, &rules, &signals, today);
        assert_eq!(added, 1);
        assert_eq!(cfg.deadline_overrides.len(), 1);
        assert_eq!(cfg.deadline_overrides[0].rule_id, "kdv-1-beyannamesi");
        assert_eq!(cfg.deadline_overrides[0].year, 2026);
        assert_eq!(cfg.deadline_overrides[0].month, 12);
        assert_eq!(cfg.deadline_overrides[0].new_due_date, "2027-01-05");

        // Yaziyla tarih + eski son gun ayni duyuruda: Aralik donemi 5 Ocak'a uzamali
        let mut text_cfg = OverridesConfig::default();
        let mut text_signal = signals[0].clone();
        text_signal.snippet = "28 Aralık 2026 günü sonuna kadar verilmesi gereken KDV beyannamelerinin verilme süresi 5 Ocak 2027 Salı gününe kadar uzatılmıştır.".into();
        assert_eq!(sync_official_overrides(&mut text_cfg, &rules, &[text_signal.clone()], today), 1);
        assert_eq!(text_cfg.deadline_overrides[0].month, 12);
        assert_eq!(text_cfg.deadline_overrides[0].new_due_date, "2027-01-05");
        // Ikinci calisma tekrar eklemez
        assert_eq!(sync_official_overrides(&mut text_cfg, &rules, &[text_signal], today), 0);

        // Resmi olmayan kaynak yaziyla tarihte de yok sayilir
        let mut news = signals[1].clone();
        news.snippet = "KDV beyanname süresi 5 Ocak 2027 tarihine kadar uzatıldı.".into();
        assert_eq!(sync_official_overrides(&mut OverridesConfig::default(), &rules, &[news], today), 0);
    }

    #[test]
    fn test_only_announcements_added_after_first_scan_are_fresh() {
        let kws: BTreeSet<String> = ["tebliği".to_string()].into();
        let audit = |id: &str, heads: &[String]| SourceAuditResult {
            source_id: id.into(),
            source_name: "Kaynak".into(),
            source_url: format!("https://example.gov.tr/{id}"),
            status: "Başarılı (200 OK)".into(),
            total_lines_read: 10,
            sample_headlines: vec![],
            tracked: true,
            signals: heads
                .iter()
                .map(|h| DetectedSignal {
                    source_id: id.into(),
                    source_name: "Kaynak".into(),
                    tier: "official".into(),
                    can_modify_deadlines: true,
                    category: "regulatory_change".into(),
                    matched_keyword: "tebliği".into(),
                    snippet: h.clone(),
                    source_url: format!("https://example.gov.tr/{id}"),
                })
                .collect(),
        };
        let h = |n: usize| format!("{n} Sıra No'lu Genel Tebliği");
        let mut reg = SeenRegistry::new();

        // Bos sayfa hafizaya alinmaz
        let mut empty = audit("gib", &[]);
        empty.total_lines_read = 0;
        assert!(take_fresh_signals(&mut reg, &[empty], &kws).is_empty());
        assert!(reg.is_empty());

        // Ilk okuma: sayfada duran eski tebligler haber olmaz
        assert!(take_fresh_signals(&mut reg, &[audit("gib", &[h(397), h(463)])], &kws).is_empty());
        // Sonradan eklenen tek basina yeni sayilir, ikinci kez sayilmaz
        let second = [audit("gib", &[h(397), h(463), h(600)])];
        let fresh = take_fresh_signals(&mut reg, &second, &kws);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].snippet, h(600));
        assert!(take_fresh_signals(&mut reg, &second, &kws).is_empty());

        // Toplu degisim duyuru sayfasinda elenir, her gun yenilenen Resmi Gazete'de elenmez
        let many: Vec<String> = (700..710).map(h).collect();
        assert!(take_fresh_signals(&mut reg, &[audit("gib", &many)], &kws).is_empty());
        take_fresh_signals(&mut reg, &[audit("resmi-gazete", &[])], &kws);
        assert_eq!(take_fresh_signals(&mut reg, &[audit("resmi-gazete", &many)], &kws).len(), 10);
    }

    #[test]
    fn test_extract_tr_text_dates() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let get = |t: &str| extract_tr_text_dates(&to_tr_lowercase(t));
        assert_eq!(get("30 HAZİRAN 2026 ve 1 Kasım 2026'ya kadar"), vec![d(2026, 6, 30), d(2026, 11, 1)]);
        assert!(get("31 Haziran 2026, 5 Ocak, Ocak 2027, 105 Ocak 2027").is_empty());
    }

    #[test]
    fn test_sync_official_timeline_dedup_and_official_only() {
        let mut existing = Vec::new();
        let signals = vec![
            DetectedSignal {
                source_id: "gib-vergi-takvimi".into(),
                source_name: "GİB".into(),
                tier: "official".into(),
                can_modify_deadlines: true,
                category: "deadline_extension".into(),
                matched_keyword: "süresi uzatılmıştır".into(),
                snippet: "KDV Beyannamesi Verilme Süresi Uzatılmıştır".into(),
                source_url: "https://ebelge.gib.gov.tr/duyurular.html".into(),
            },
            DetectedSignal {
                source_id: "aa-ekonomi".into(),
                source_name: "AA".into(),
                tier: "early_warning".into(),
                can_modify_deadlines: false,
                category: "deadline_extension".into(),
                matched_keyword: "süre uzatıldı".into(),
                snippet: "Erken Uyarı Haberi Eklenmemeli".into(),
                source_url: "https://www.aa.com.tr".into(),
            },
        ];

        let first = sync_official_timeline(&mut existing, &signals, "2026-12-22");
        assert_eq!(first, 1);
        assert_eq!(existing[0].id, "auto-2026-12-22-gib-vergi-takvimi-1");

        // Second run must deduplicate
        let second = sync_official_timeline(&mut existing, &signals, "2026-12-22");
        assert_eq!(second, 0);
        assert_eq!(existing.len(), 1);
    }
}
