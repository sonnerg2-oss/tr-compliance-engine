use chrono::{Datelike, Utc};
use std::fs;
use tr_compliance_engine::{
    escape_html, is_safe_https_url, CenturyHolidayEngine, ComplianceRule, SectorInfo,
};

fn escape_script_json(json: &str) -> String {
    json.replace("</", "<\\/").replace("<!--", "\\u003c!--")
}

fn inject_embedded_data(
    template: &str,
    rules: &[ComplianceRule],
    sectors: &[SectorInfo],
) -> String {
    let rules_json = escape_script_json(
        &serde_json::to_string(rules).expect("rules JSON serialize hatasi"),
    );
    let sectors_json = escape_script_json(
        &serde_json::to_string(sectors).expect("sectors JSON serialize hatasi"),
    );

    template
        .replace("/*__EMBEDDED_RULES_JSON__*/[]", &rules_json)
        .replace("/*__EMBEDDED_SECTORS_JSON__*/[]", &sectors_json)
}

fn format_deadline_text(
    rule: &ComplianceRule,
    engine: &CenturyHolidayEngine,
    ref_year: i32,
) -> String {
    let base = if rule.deadline_day >= 29 {
        "Ayın son günü (Şubat'ta 28/29)".to_string()
    } else {
        format!("Her ilgili ayın {}. günü", rule.deadline_day)
    };

    let sample_due = rule
        .target_months
        .iter()
        .find_map(|&m| rule.due_date_for(ref_year, m, engine))
        .map(|(_orig, due)| format!(" — {} örnek resmi son gün: {}", ref_year, due.format("%d.%m.%Y")))
        .unwrap_or_default();

    format!("{}{}", base, sample_due)
}

fn render_sector_page(
    sector: &SectorInfo,
    rules: &[ComplianceRule],
    engine: &CenturyHolidayEngine,
    ref_year: i32,
) -> String {
    let safe_sector_name = escape_html(&sector.name);

    let relevant: Vec<&ComplianceRule> = rules
        .iter()
        .filter(|r| match &r.filters.sectors {
            None => true,
            Some(s) => s.iter().any(|x| x == &sector.slug),
        })
        .collect();

    let mut list_html = String::new();
    for r in relevant {
        let safe_title = escape_html(&r.title);
        let safe_institution = escape_html(&r.institution);
        let deadline_text = escape_html(&format_deadline_text(r, engine, ref_year));
        let portal_link = if is_safe_https_url(&r.portal_url) {
            format!(
                " - <a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">Resmi Portal</a>",
                escape_html(&r.portal_url)
            )
        } else {
            String::new()
        };

        list_html.push_str(&format!(
            "<li><strong>{}</strong> - {} (Son Gün: {}){}</li>\n",
            safe_title, safe_institution, deadline_text, portal_link
        ));
    }

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><title>{} Resmi Evrak ve Mevzuat Takvimi</title><meta name=\"description\" content=\"{} için aylık, üç aylık ve yıllık resmi beyanname ve bakanlık yükümlülükleri.\"></head><body><h1>{} Resmi Yükümlülükler Kontrol Listesi</h1><p><a href=\"../../\">&larr; İnteraktif Takvim Paneline Dön</a></p><ul>{}</ul></body></html>",
        safe_sector_name, safe_sector_name, safe_sector_name, list_html
    )
}

fn main() {
    let rules_raw = fs::read_to_string("data/rules.json").expect("data/rules.json okunamadi");
    let rules: Vec<ComplianceRule> =
        serde_json::from_str(&rules_raw).expect("data/rules.json parse hatasi");

    let sectors_raw =
        fs::read_to_string("data/sectors.json").expect("data/sectors.json okunamadi");
    let sectors: Vec<SectorInfo> =
        serde_json::from_str(&sectors_raw).expect("data/sectors.json parse hatasi");

    fs::create_dir_all("public/sektor").expect("public/sektor dizini olusturulamadi");
    fs::create_dir_all("public/data").expect("public/data dizini olusturulamadi");

    // 1. Generate holidays.json (2026-2125) and copy JSON datasets into public/data/
    let engine = CenturyHolidayEngine::from_overrides_file("data/overrides.json");
    let all_holidays = engine.get_all_holidays_in_range(2026, 2125);
    let holidays_json =
        serde_json::to_string_pretty(&all_holidays).expect("holidays JSON serialize hatasi");
    fs::write("public/data/holidays.json", holidays_json).expect("public/data/holidays.json yazilamadi");
    fs::copy("data/rules.json", "public/data/rules.json")
        .expect("data/rules.json public/data/ altina kopyalanamadi");
    fs::copy("data/sectors.json", "public/data/sectors.json")
        .expect("data/sectors.json public/data/ altina kopyalanamadi");
    fs::copy("data/overrides.json", "public/data/overrides.json")
        .expect("data/overrides.json public/data/ altina kopyalanamadi");
    println!("99 Yillik Tatil Verisi ve JSON veri setleri public/data/ altina uretildi.");

    // 2. Build public/index.html with embedded rules & sectors JSON
    let site_template = fs::read_to_string("site/index.html")
        .expect("site/index.html bulunamadi veya okunamadi; SEO derlemesi icin kaynak sablon gereklidir");
    let index_html = inject_embedded_data(&site_template, &rules, &sectors);
    fs::write("public/index.html", index_html).expect("public/index.html yazilamadi");

    // 3. Build static SEO pages per sector and sitemap/robots
    let ref_year = Utc::now().year().max(2026);
    let mut sitemap = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    sitemap.push_str(
        "  <url><loc>https://mevzuattakvimi.sodonetwork.com/</loc><priority>1.0</priority></url>\n",
    );

    for sector in &sectors {
        assert!(
            !sector.slug.is_empty()
                && sector
                    .slug
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'),
            "Gecersiz sektor slug: {}",
            sector.slug
        );
        let sector_dir = format!("public/sektor/{}", sector.slug);
        fs::create_dir_all(&sector_dir).expect("sektor dizini olusturulamadi");

        let page_html = render_sector_page(sector, &rules, &engine, ref_year);
        fs::write(format!("{}/index.html", sector_dir), page_html)
            .expect("sektor index.html yazilamadi");

        sitemap.push_str(&format!(
            "  <url><loc>https://mevzuattakvimi.sodonetwork.com/sektor/{}/</loc><priority>0.8</priority></url>\n",
            escape_html(&sector.slug)
        ));
    }

    sitemap.push_str("</urlset>\n");
    fs::write("public/sitemap.xml", sitemap).expect("public/sitemap.xml yazilamadi");
    fs::write(
        "public/robots.txt",
        "User-agent: *\nAllow: /\nSitemap: https://mevzuattakvimi.sodonetwork.com/sitemap.xml\n",
    )
    .expect("public/robots.txt yazilamadi");
    println!("SEO sayfalari, public/index.html ve sitemap.xml basariyla uretildi.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use tr_compliance_engine::{CompanyType, RuleFilter};

    fn sample_rule(title: &str, institution: &str, portal_url: &str, deadline_day: u32) -> ComplianceRule {
        ComplianceRule {
            id: "test-rule".to_string(),
            title: title.to_string(),
            institution: institution.to_string(),
            portal_url: portal_url.to_string(),
            legal_basis: None,
            description: None,
            penalty_risk: None,
            frequency: "monthly".to_string(),
            target_months: vec![2, 3],
            deadline_day,
            shift_on_holiday: true,
            filters: RuleFilter {
                company_types: vec![CompanyType::Ltd],
                sectors: Some(vec!["eticaret".to_string()]),
                min_employees: None,
                requires_vehicle: None,
            },
        }
    }

    #[test]
    fn test_inject_embedded_data_escapes_script_breakout() {
        let template = "<script>const R = /*__EMBEDDED_RULES_JSON__*/[]; const S = /*__EMBEDDED_SECTORS_JSON__*/[];</script>";
        let rules = vec![sample_rule(
            "Test </script><script>alert(1)</script>",
            "GİB",
            "https://dijital.gib.gov.tr",
            28,
        )];
        let sectors = vec![SectorInfo {
            slug: "eticaret".to_string(),
            name: "E-Ticaret </script> Sektörü".to_string(),
            label: "E-Ticaret".to_string(),
            icon: "🛒".to_string(),
        }];

        let output = inject_embedded_data(template, &rules, &sectors);
        assert!(!output.contains("/*__EMBEDDED_RULES_JSON__*/[]"));
        assert!(!output.contains("/*__EMBEDDED_SECTORS_JSON__*/[]"));
        assert_eq!(output.matches("</script>").count(), 1);
        assert!(output.contains("<\\/script>"));
    }

    #[test]
    fn test_render_sector_page_escapes_xss_and_checks_urls() {
        let engine = CenturyHolidayEngine::new(vec![]);
        let sector = SectorInfo {
            slug: "eticaret".to_string(),
            name: "E-Ticaret <script>alert(1)</script>".to_string(),
            label: "E-Ticaret".to_string(),
            icon: "🛒".to_string(),
        };
        let rules = vec![
            sample_rule(
                "KDV <script>alert(1)</script>",
                "Kurum <img src=x onerror=alert(1)>",
                "javascript:alert(1)",
                30,
            ),
            sample_rule(
                "Güvenli Kural",
                "GİB",
                "https://dijital.gib.gov.tr",
                26,
            ),
        ];

        let html = render_sector_page(&sector, &rules, &engine, 2026);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("javascript:alert(1)"));
        assert!(html.contains("href=\"https://dijital.gib.gov.tr\""));
        assert!(html.contains("Ayın son günü (Şubat&#39;ta 28/29)"));
        assert!(!html.contains("30. günü"));
    }
}

