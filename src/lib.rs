use chrono::{Datelike, Duration, NaiveDate, Weekday};
use icu_calendar::{islamic::IslamicCivil, Date};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

pub struct CenturyHolidayEngine {
    pub manual_overrides: HashSet<NaiveDate>,
}

impl CenturyHolidayEngine {
    pub fn new(manual_overrides: Vec<NaiveDate>) -> Self {
        Self {
            manual_overrides: manual_overrides.into_iter().collect(),
        }
    }

    pub fn from_overrides_file(path: &str) -> Self {
        let mut dates = Vec::new();
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(arr) = cfg.get("administrative_holidays").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
                                dates.push(d);
                            }
                        }
                    }
                }
            }
        }
        Self::new(dates)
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
        // should parse without panicking
        let _holidays = engine.get_holidays_for_year(2026);
    }

    #[test]
    fn test_rules_json_schema_and_dates() {
        let raw = fs::read_to_string("data/rules.json").expect("rules.json bulunamadi");
        let rules: Vec<ComplianceRule> = serde_json::from_str(&raw).expect("JSON sema hatasi");
        assert!(!rules.is_empty());

        for r in rules {
            assert!(r.portal_url.starts_with("https://"), "Guvenli olmayan portal URL: {}", r.id);
            assert!(r.deadline_day >= 1 && r.deadline_day <= 31, "Gecersiz gun: {}", r.id);
            for m in r.target_months {
                assert!(m >= 1 && m <= 12, "Gecersiz ay: {}", r.id);
            }
        }
    }
}
