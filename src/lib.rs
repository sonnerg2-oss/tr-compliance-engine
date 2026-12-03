use chrono::{Datelike, Duration, NaiveDate, Weekday};
use icu_calendar::{islamic::IslamicCivil, Date};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SectorInfo {
    pub slug: String,
    pub name: String,
    pub label: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OverridesConfig {
    #[serde(default)]
    pub administrative_holidays: Vec<String>,
    #[serde(default)]
    pub excluded_holidays: Vec<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CompanyType {
    Sahis,
    Ltd,
    As,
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
        let due = if self.shift_on_holiday {
            engine.next_business_day(orig)
        } else {
            orig
        };
        Some((orig, due))
    }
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
}

impl CenturyHolidayEngine {
    pub fn new(manual_overrides: Vec<NaiveDate>) -> Self {
        Self {
            manual_overrides: manual_overrides.into_iter().collect(),
            excluded_holidays: HashSet::new(),
        }
    }

    pub fn with_exclusions(manual_overrides: Vec<NaiveDate>, excluded_holidays: Vec<NaiveDate>) -> Self {
        Self {
            manual_overrides: manual_overrides.into_iter().collect(),
            excluded_holidays: excluded_holidays.into_iter().collect(),
        }
    }

    pub fn from_overrides_file(path: &str) -> Self {
        let mut manual = Vec::new();
        let mut excluded = Vec::new();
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
            }
        }
        Self::with_exclusions(manual, excluded)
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

        let sectors_raw = fs::read_to_string("data/sectors.json").unwrap();
        let sectors: Vec<SectorInfo> = serde_json::from_str(&sectors_raw).unwrap();
        let sector_slugs: HashSet<String> = sectors.into_iter().map(|s| s.slug).collect();

        let mut rule_ids = HashSet::new();
        for r in rules {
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
}
