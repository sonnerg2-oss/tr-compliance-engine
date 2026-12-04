use chrono::{Datelike, Duration, NaiveDate, Weekday};
use icu_calendar::{islamic::IslamicCivil, Date};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SectorInfo {
    pub slug: String,
    pub name: String,
    pub label: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MacroContext {
    pub usd_try: Option<f64>,
    pub gram_gold_try: Option<f64>,
    pub policy_rate: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineEvent {
    pub id: String,
    pub date: String,
    pub category: String,
    pub headline: String,
    pub plain_summary: String,
    pub who_is_affected: Vec<String>,
    pub impact: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub macro_context: Option<MacroContext>,
    pub official_source: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketQuote {
    pub code: String,
    pub name: String,
    pub unit: String,
    pub buy: Option<f64>,
    pub sell: f64,
    pub change_pct: Option<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroIndicator {
    pub id: String,
    pub label: String,
    pub value: String,
    pub plain_note: String,
    pub updated_at: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketSnapshot {
    pub updated_at: String,
    pub tcmb_date: String,
    pub currencies: Vec<MarketQuote>,
    pub commodities: Vec<MarketQuote>,
    pub macro_indicators: Vec<MacroIndicator>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketHistoryPoint {
    pub date: String,
    pub usd_try: f64,
    pub eur_try: f64,
    pub gbp_try: f64,
    pub xau_usd: f64,
    pub gram_gold_try: f64,
    pub gram_silver_try: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeadlineOverride {
    pub rule_id: String,
    pub year: i32,
    pub month: u32,
    pub new_due_date: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OverridesConfig {
    #[serde(default)]
    pub administrative_holidays: Vec<String>,
    #[serde(default)]
    pub excluded_holidays: Vec<String>,
    #[serde(default)]
    pub deadline_overrides: Vec<DeadlineOverride>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CompanyType {
    Sahis,
    Ltd,
    As,
}

impl CompanyType {
    pub fn slug(&self) -> &'static str {
        match self {
            CompanyType::Sahis => "sahis",
            CompanyType::Ltd => "ltd",
            CompanyType::As => "as",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CompanyType::Sahis => "Şahıs Şirketi",
            CompanyType::Ltd => "Limited Şirket (Ltd.)",
            CompanyType::As => "Anonim Şirket (A.Ş.)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleFilter {
    pub company_types: Vec<CompanyType>,
    pub sectors: Option<Vec<String>>,
    pub min_employees: Option<u32>,
    pub requires_vehicle: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplianceRule {
    pub id: String,
    pub title: String,
    pub institution: String,
    pub portal_url: String,
    pub legal_basis: Option<String>,
    pub description: Option<String>,
    pub penalty_risk: Option<String>,
    pub frequency: String,
    pub target_months: Vec<u32>,
    pub deadline_day: u32,
    pub shift_on_holiday: bool,
    pub filters: RuleFilter,
}

impl ComplianceRule {
    pub fn due_date_for(&self, year: i32, month: u32, engine: &CenturyHolidayEngine) -> Option<(NaiveDate, NaiveDate)> {
        let last_day = days_in_month(year, month)?;
        let day = std::cmp::min(self.deadline_day, last_day);
        let orig = NaiveDate::from_ymd_opt(year, month, day)?;
        if let Some((ov_date, _)) = engine.get_deadline_override(&self.id, year, month) {
            return Some((orig, ov_date));
        }
        let due = if self.shift_on_holiday {
            engine.next_business_day(orig)
        } else {
            orig
        };
        Some((orig, due))
    }
}

pub fn escape_ics(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                escaped.push_str("\\n");
            }
            '\n' => escaped.push_str("\\n"),
            ';' => escaped.push_str("\\;"),
            ',' => escaped.push_str("\\,"),
            _ => escaped.push(c),
        }
    }
    escaped
}

pub fn escape_html(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => encoded.push_str("&amp;"),
            '<' => encoded.push_str("&lt;"),
            '>' => encoded.push_str("&gt;"),
            '"' => encoded.push_str("&quot;"),
            '\'' => encoded.push_str("&#39;"),
            _ => encoded.push(c),
        }
    }
    encoded
}

pub fn is_safe_https_url(url: &str) -> bool {
    if !url.starts_with("https://") {
        return false;
    }
    !url.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
}

pub fn days_in_month(year: i32, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                Some(29)
            } else {
                Some(28)
            }
        }
        _ => None,
    }
}

pub struct CenturyHolidayEngine {
    pub manual_overrides: HashSet<NaiveDate>,
    pub excluded_holidays: HashSet<NaiveDate>,
    pub deadline_overrides: HashMap<(String, i32, u32), (NaiveDate, Option<String>)>,
}

impl CenturyHolidayEngine {
    pub fn new(manual_overrides: Vec<NaiveDate>) -> Self {
        Self::with_all_overrides(manual_overrides, Vec::new(), Vec::new())
    }

    pub fn with_exclusions(manual_overrides: Vec<NaiveDate>, excluded_holidays: Vec<NaiveDate>) -> Self {
        Self::with_all_overrides(manual_overrides, excluded_holidays, Vec::new())
    }

    pub fn with_all_overrides(
        manual_overrides: Vec<NaiveDate>,
        excluded_holidays: Vec<NaiveDate>,
        deadline_overrides: Vec<DeadlineOverride>,
    ) -> Self {
        let mut override_map = HashMap::new();
        for ov in deadline_overrides {
            if (1..=12).contains(&ov.month) {
                if let Ok(d) = NaiveDate::parse_from_str(&ov.new_due_date, "%Y-%m-%d") {
                    override_map.insert((ov.rule_id, ov.year, ov.month), (d, ov.reason));
                }
            }
        }
        Self {
            manual_overrides: manual_overrides.into_iter().collect(),
            excluded_holidays: excluded_holidays.into_iter().collect(),
            deadline_overrides: override_map,
        }
    }

    pub fn from_overrides_file(path: &str) -> Self {
        let mut manual = Vec::new();
        let mut excluded = Vec::new();
        let mut deadline_ovs = Vec::new();
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(cfg) = serde_json::from_str::<OverridesConfig>(&raw) {
                for s in cfg.administrative_holidays {
                    if let Ok(d) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
                        manual.push(d);
                    }
                }
                for s in cfg.excluded_holidays {
                    if let Ok(d) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
                        excluded.push(d);
                    }
                }
                deadline_ovs = cfg.deadline_overrides;
            }
        }
        Self::with_all_overrides(manual, excluded, deadline_ovs)
    }

    pub fn get_deadline_override(
        &self,
        rule_id: &str,
        year: i32,
        month: u32,
    ) -> Option<(NaiveDate, Option<&str>)> {
        self.deadline_overrides
            .get(&(rule_id.to_string(), year, month))
            .map(|(d, r)| (*d, r.as_deref()))
    }

    pub fn get_holidays_for_year(&self, year: i32) -> HashSet<NaiveDate> {
        let mut holidays = HashSet::new();

        let fixed_dates = [
            (1, 1),
            (4, 23),
            (5, 1),
            (5, 19),
            (7, 15),
            (8, 30),
            (10, 29),
        ];

        for (month, day) in fixed_dates {
            if let Some(d) = NaiveDate::from_ymd_opt(year, month, day) {
                holidays.insert(d);
            }
        }

        let approx_hijri_year = ((year - 622) as f64 * 1.030684) as i32;

        for h_year in (approx_hijri_year - 1)..=(approx_hijri_year + 1) {
            for day in 1..=3 {
                if let Some(g_date) = self.hijri_to_gregorian(h_year, 10, day) {
                    if g_date.year() == year {
                        holidays.insert(g_date);
                    }
                }
            }
            for day in 10..=13 {
                if let Some(g_date) = self.hijri_to_gregorian(h_year, 12, day) {
                    if g_date.year() == year {
                        holidays.insert(g_date);
                    }
                }
            }
        }

        for &ov in &self.manual_overrides {
            if ov.year() == year {
                holidays.insert(ov);
            }
        }

        for &ex in &self.excluded_holidays {
            holidays.remove(&ex);
        }

        holidays
    }

    fn hijri_to_gregorian(&self, h_year: i32, h_month: u8, h_day: u8) -> Option<NaiveDate> {
        let hijri_date = Date::try_new_islamic_civil_date_with_calendar(
            h_year,
            h_month,
            h_day,
            IslamicCivil::new(),
        )
        .ok()?;

        let iso = hijri_date.to_iso();
        NaiveDate::from_ymd_opt(
            iso.year().number,
            iso.month().ordinal as u32,
            iso.day_of_month().0 as u32,
        )
    }

    pub fn next_business_day(&self, mut date: NaiveDate) -> NaiveDate {
        let mut year_cache = date.year();
        let mut holidays = self.get_holidays_for_year(year_cache);

        while date.weekday() == Weekday::Sat
            || date.weekday() == Weekday::Sun
            || holidays.contains(&date)
        {
            date += Duration::days(1);
            if date.year() != year_cache {
                year_cache = date.year();
                holidays = self.get_holidays_for_year(year_cache);
            }
        }
        date
    }

    pub fn get_all_holidays_in_range(&self, start_year: i32, end_year: i32) -> Vec<String> {
        let mut all_dates = Vec::new();
        for y in start_year..=end_year {
            let set = self.get_holidays_for_year(y);
            let mut dates: Vec<_> = set.into_iter().collect();
            dates.sort();
            for d in dates {
                all_dates.push(d.format("%Y-%m-%d").to_string());
            }
        }
        all_dates
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_century_holiday_engine_99_years() {
        let engine = CenturyHolidayEngine::new(vec![]);
        for year in 2026..=2125 {
            let holidays = engine.get_holidays_for_year(year);
            assert!(
                holidays.len() >= 12,
                "Yil {} icin eksik tatil sayisi: {}",
                year,
                holidays.len()
            );
        }

        let all = engine.get_all_holidays_in_range(2026, 2125);
        assert!(!all.is_empty());
    }

    #[test]
    fn test_from_overrides_file() {
        let engine = CenturyHolidayEngine::from_overrides_file("data/overrides.json");
        let _holidays = engine.get_holidays_for_year(2026);
    }

    #[test]
    fn test_excluded_holidays_override() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let engine = CenturyHolidayEngine::with_exclusions(vec![], vec![d]);
        let holidays = engine.get_holidays_for_year(2026);
        assert!(!holidays.contains(&d));
    }

    #[test]
    fn test_next_business_day_weekend_holiday_and_year_rollover() {
        // 2026-01-01 is Thursday (New Year). Next business day is Friday 2026-01-02.
        let engine = CenturyHolidayEngine::new(vec![]);
        let new_year = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert_eq!(
            engine.next_business_day(new_year),
            NaiveDate::from_ymd_opt(2026, 1, 2).unwrap()
        );

        // Weekend rollover: Saturday 2026-01-03 -> Monday 2026-01-05.
        let saturday = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
        assert_eq!(
            engine.next_business_day(saturday),
            NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
        );

        // Year rollover: manual override on Thu 2026-12-31 + Fri 2027-01-01 (New Year)
        // + Sat 2027-01-02 + Sun 2027-01-03 -> Mon 2027-01-04.
        let dec_31 = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let engine_with_ov = CenturyHolidayEngine::new(vec![dec_31]);
        assert_eq!(
            engine_with_ov.next_business_day(dec_31),
            NaiveDate::from_ymd_opt(2027, 1, 4).unwrap()
        );
    }

    #[test]
    fn test_due_date_for_february_leap_and_non_leap() {
        let engine = CenturyHolidayEngine::new(vec![]);
        let rule = ComplianceRule {
            id: "test".into(),
            title: "Test".into(),
            institution: "GIB".into(),
            portal_url: "https://dijital.gib.gov.tr".into(),
            legal_basis: None,
            description: None,
            penalty_risk: None,
            frequency: "monthly".into(),
            target_months: vec![2],
            deadline_day: 31,
            shift_on_holiday: false,
            filters: RuleFilter {
                company_types: vec![CompanyType::Ltd],
                sectors: None,
                min_employees: None,
                requires_vehicle: None,
            },
        };

        // 2024 is leap year, feb has 29 days
        let (_, due_2024) = rule.due_date_for(2024, 2, &engine).unwrap();
        assert_eq!(due_2024, NaiveDate::from_ymd_opt(2024, 2, 29).unwrap());

        // 2025 is non-leap year, feb has 28 days
        let (_, due_2025) = rule.due_date_for(2025, 2, &engine).unwrap();
        assert_eq!(due_2025, NaiveDate::from_ymd_opt(2025, 2, 28).unwrap());
    }

    #[test]
    fn test_deadline_override_takes_precedence() {
        let ov = DeadlineOverride {
            rule_id: "kdv-1-beyannamesi".into(),
            year: 2026,
            month: 3,
            new_due_date: "2026-04-06".into(),
            reason: Some("Resmi sure uzatimi".into()),
        };
        let engine = CenturyHolidayEngine::with_all_overrides(vec![], vec![], vec![ov]);
        let rule = ComplianceRule {
            id: "kdv-1-beyannamesi".into(),
            title: "KDV 1".into(),
            institution: "GIB".into(),
            portal_url: "https://dijital.gib.gov.tr".into(),
            legal_basis: None,
            description: None,
            penalty_risk: None,
            frequency: "monthly".into(),
            target_months: vec![2, 3],
            deadline_day: 28,
            shift_on_holiday: true,
            filters: RuleFilter {
                company_types: vec![CompanyType::Ltd],
                sectors: None,
                min_employees: None,
                requires_vehicle: None,
            },
        };

        // Override applies to March 2026
        let (orig_mar, due_mar) = rule.due_date_for(2026, 3, &engine).unwrap();
        assert_eq!(orig_mar, NaiveDate::from_ymd_opt(2026, 3, 28).unwrap());
        assert_eq!(due_mar, NaiveDate::from_ymd_opt(2026, 4, 6).unwrap());
        assert_eq!(
            engine.get_deadline_override("kdv-1-beyannamesi", 2026, 3),
            Some((
                NaiveDate::from_ymd_opt(2026, 4, 6).unwrap(),
                Some("Resmi sure uzatimi")
            ))
        );

        // No override for February 2026 -> 2026-02-28 (Saturday) shifts to Monday 2026-03-02
        let (orig_feb, due_feb) = rule.due_date_for(2026, 2, &engine).unwrap();
        assert_eq!(orig_feb, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
        assert_eq!(due_feb, NaiveDate::from_ymd_opt(2026, 3, 2).unwrap());
    }

    #[test]
    fn test_escape_ics_rfc5545() {
        let raw = "Vergi; SGK, Beyan\\Ödeme\r\nSatir2\rSatir3\nSatir4";
        assert_eq!(
            escape_ics(raw),
            "Vergi\\; SGK\\, Beyan\\\\Ödeme\\nSatir2\\nSatir3\\nSatir4"
        );
    }

    #[test]
    fn test_escape_html_and_safe_url() {
        let esc = escape_html("<script>&\"'</script>");
        assert_eq!(esc, "&lt;script&gt;&amp;&quot;&#39;&lt;/script&gt;");

        assert!(is_safe_https_url("https://dijital.gib.gov.tr"));
        assert!(!is_safe_https_url("http://dijital.gib.gov.tr"));
        assert!(!is_safe_https_url("https://example.com/a b"));
    }

    #[test]
    fn test_rules_sectors_sources_overrides_integrity() {
        let rules_raw = fs::read_to_string("data/rules.json").unwrap();
        let rules: Vec<ComplianceRule> = serde_json::from_str(&rules_raw).unwrap();
        assert!(
            rules.len() >= 30,
            "Beklenen en az 30 kural, mevcut: {}",
            rules.len()
        );

        let sectors_raw = fs::read_to_string("data/sectors.json").unwrap();
        let sectors: Vec<SectorInfo> = serde_json::from_str(&sectors_raw).unwrap();
        let sector_slugs: HashSet<String> = sectors.into_iter().map(|s| s.slug).collect();

        let mut rule_ids = HashSet::new();
        for r in rules {
            assert!(
                !r.id.is_empty()
                    && r.id
                        .bytes()
                        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')),
                "Invalid rule id format: {}",
                r.id
            );
            assert!(rule_ids.insert(r.id.clone()), "Duplicate rule id: {}", r.id);
            assert!(is_safe_https_url(&r.portal_url), "Unsafe URL: {}", r.portal_url);
            assert!(r.deadline_day >= 1 && r.deadline_day <= 31);
            for m in r.target_months {
                assert!(m >= 1 && m <= 12);
            }
            if let Some(secs) = r.filters.sectors {
                for sec in secs {
                    assert!(sector_slugs.contains(&sec), "Unknown sector slug: {}", sec);
                }
            }
        }

        // Validate data/overrides.json
        let overrides_raw = fs::read_to_string("data/overrides.json").unwrap();
        let overrides_cfg: OverridesConfig = serde_json::from_str(&overrides_raw).unwrap();
        for d in overrides_cfg
            .administrative_holidays
            .iter()
            .chain(overrides_cfg.excluded_holidays.iter())
        {
            assert!(
                NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok(),
                "Invalid override date: {}",
                d
            );
        }
        for ov in &overrides_cfg.deadline_overrides {
            assert!(
                rule_ids.contains(&ov.rule_id),
                "Unknown deadline_override rule_id: {}",
                ov.rule_id
            );
            assert!(
                (1..=12).contains(&ov.month),
                "Invalid deadline_override month: {}",
                ov.month
            );
            assert!(
                NaiveDate::parse_from_str(&ov.new_due_date, "%Y-%m-%d").is_ok(),
                "Invalid deadline_override date: {}",
                ov.new_due_date
            );
        }

        // Validate data/sources.json
        let sources_raw = fs::read_to_string("data/sources.json").unwrap();
        let sources_val: serde_json::Value = serde_json::from_str(&sources_raw).unwrap();
        let sources_arr = sources_val
            .get("sources")
            .and_then(|v| v.as_array())
            .expect("sources.json icinde sources dizisi yok");
        assert!(!sources_arr.is_empty());
        let mut source_ids = HashSet::new();
        for src in sources_arr {
            let id = src.get("id").and_then(|v| v.as_str()).expect("source id eksik");
            let url = src.get("url").and_then(|v| v.as_str()).expect("source url eksik");
            assert!(source_ids.insert(id.to_string()), "Duplicate source id: {}", id);
            assert!(
                is_safe_https_url(url) || url.starts_with("crate://"),
                "Unsafe source URL: {}",
                url
            );
            if let Some(fb) = src.get("fallback_url").and_then(|v| v.as_str()) {
                assert!(
                    is_safe_https_url(fb),
                    "Unsafe source fallback_url: {}",
                    fb
                );
            }
        }
    }

    #[test]
    fn test_timeline_and_market_json_integrity() {
        let timeline_raw = fs::read_to_string("data/timeline.json").unwrap();
        let events: Vec<TimelineEvent> = serde_json::from_str(&timeline_raw).unwrap();
        assert!(!events.is_empty(), "timeline.json bos olmamali");

        let valid_categories = [
            "vergi",
            "merkez_bankasi",
            "calisma_sgk",
            "piyasa_makro",
            "sektorel",
        ];
        let valid_impacts = [
            "maliyet_artisi",
            "kolaylik_tesvik",
            "sure_uzatimi",
            "bilgilendirme",
        ];

        let mut event_ids = HashSet::new();
        for ev in &events {
            assert!(
                !ev.id.is_empty()
                    && ev
                        .id
                        .bytes()
                        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')),
                "Gecersiz timeline id formati: {}",
                ev.id
            );
            assert!(
                event_ids.insert(ev.id.clone()),
                "Tekrarlanan timeline id: {}",
                ev.id
            );
            assert!(
                NaiveDate::parse_from_str(&ev.date, "%Y-%m-%d").is_ok(),
                "Gecersiz timeline tarihi: {}",
                ev.date
            );
            assert!(
                valid_categories.contains(&ev.category.as_str()),
                "Gecersiz timeline kategorisi: {}",
                ev.category
            );
            assert!(
                valid_impacts.contains(&ev.impact.as_str()),
                "Gecersiz timeline impact degeri: {}",
                ev.impact
            );
            assert!(
                !ev.headline.trim().is_empty()
                    && !ev.plain_summary.trim().is_empty()
                    && !ev.official_source.trim().is_empty()
                    && !ev.who_is_affected.is_empty(),
                "Eksik timeline metin alani: {}",
                ev.id
            );
            assert!(
                is_safe_https_url(&ev.source_url),
                "Guvenli olmayan timeline URL: {}",
                ev.source_url
            );
        }

        let snapshot_raw = fs::read_to_string("data/market_snapshot.json").unwrap();
        let snapshot: MarketSnapshot = serde_json::from_str(&snapshot_raw).unwrap();
        assert!(!snapshot.updated_at.trim().is_empty());
        assert!(!snapshot.tcmb_date.trim().is_empty());
        assert!(snapshot.currencies.len() >= 3);
        assert!(snapshot.commodities.len() >= 4);
        assert!(snapshot.macro_indicators.len() >= 4);

        for quote in snapshot.currencies.iter().chain(snapshot.commodities.iter()) {
            assert!(quote.sell > 0.0, "Pozitif sell bekleniyor: {}", quote.code);
            if let Some(buy) = quote.buy {
                assert!(buy > 0.0, "Pozitif buy bekleniyor: {}", quote.code);
            }
        }

        let history_raw = fs::read_to_string("data/market_history.json").unwrap();
        let history: Vec<MarketHistoryPoint> = serde_json::from_str(&history_raw).unwrap();
        assert!(!history.is_empty(), "market_history.json bos olmamali");
        for pt in &history {
            assert!(
                NaiveDate::parse_from_str(&pt.date, "%Y-%m-%d").is_ok(),
                "Gecersiz gecmis tarihi: {}",
                pt.date
            );
            assert!(
                pt.usd_try > 0.0
                    && pt.eur_try > 0.0
                    && pt.gbp_try > 0.0
                    && pt.xau_usd > 0.0
                    && pt.gram_gold_try > 0.0
                    && pt.gram_silver_try > 0.0,
                "Pozitif piyasa gecmis degeri bekleniyor: {}",
                pt.date
            );
        }
    }
}
