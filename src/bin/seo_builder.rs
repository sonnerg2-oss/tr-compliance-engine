use chrono::{Datelike, Duration, Utc};
use std::fs;
use tr_compliance_engine::{
    escape_html, escape_ics, is_safe_https_url, CenturyHolidayEngine, CompanyType,
    ComplianceRule, OverridesConfig, SectorInfo,
};

fn escape_script_json(json: &str) -> String {
    json.replace("</", "<\\/").replace("<!--", "\\u003c!--")
}

fn is_valid_slug(slug: &str, allow_underscore: bool) -> bool {
    !slug.is_empty()
        && slug.chars().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || (allow_underscore && c == '_')
        })
}

fn rule_matches_sector(rule: &ComplianceRule, sector_slug: &str) -> bool {
    match &rule.filters.sectors {
        None => true,
        Some(list) => list.iter().any(|s| s == sector_slug),
    }
}

fn turkish_month_name(month: u32) -> &'static str {
    match month {
        1 => "Ocak",
        2 => "Şubat",
        3 => "Mart",
        4 => "Nisan",
        5 => "Mayıs",
        6 => "Haziran",
        7 => "Temmuz",
        8 => "Ağustos",
        9 => "Eylül",
        10 => "Ekim",
        11 => "Kasım",
        12 => "Aralık",
        _ => "Dönem",
    }
}

fn frequency_label(frequency: &str) -> &'static str {
    match frequency {
        "monthly" => "Aylık",
        "quarterly" => "Üç Aylık",
        "biannual" => "6 Aylık",
        "annual" | "yearly" => "Yıllık",
        _ => "Dönemsel",
    }
}

fn render_shared_css() -> &'static str {
    "*{box-sizing:border-box}body{margin:0;font-family:system-ui,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;background:#f8fafc;color:#0f172a;line-height:1.6}.wrap{max-width:980px;margin:0 auto;padding:24px 16px 48px}.nav{font-size:14px;color:#475569;margin-bottom:16px}.nav a{color:#2563eb;text-decoration:none}.nav a:hover{text-decoration:underline}.card{background:#fff;border:1px solid #e2e8f0;border-radius:12px;padding:20px;margin-bottom:16px;box-shadow:0 1px 2px rgba(15,23,42,.04)}h1{font-size:26px;line-height:1.25;margin:0 0 10px}h2{font-size:18px;margin:0 0 12px;color:#1e293b}.meta{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}.badge{display:inline-block;padding:3px 10px;border-radius:999px;font-size:12px;font-weight:600}.badge-inst{background:#eff6ff;color:#1d4ed8}.badge-freq{background:#f1f5f9;color:#334155}.badge-normal{background:#ecfdf5;color:#047857}.badge-shift{background:#fffbeb;color:#b45309}.badge-override{background:#fef2f2;color:#b91c1c}.btn{display:inline-block;padding:9px 15px;border-radius:8px;font-size:14px;font-weight:600;text-decoration:none}.btn-primary{background:#2563eb;color:#fff}.btn-secondary{background:#f1f5f9;color:#0f172a;border:1px solid #cbd5e1}table{width:100%;border-collapse:collapse;font-size:14px}th,td{text-align:left;padding:10px 12px;border-bottom:1px solid #e2e8f0}th{background:#f8fafc;color:#475569;font-weight:600}.chips{display:flex;flex-wrap:wrap;gap:8px}.chip{display:inline-block;padding:6px 12px;border-radius:8px;background:#f1f5f9;color:#1e293b;text-decoration:none;font-size:13px;border:1px solid #e2e8f0}.chip:hover{background:#e2e8f0}.chip-ics{background:#eff6ff;color:#1d4ed8;border-color:#bfdbfe}.alert-warn{background:#fef2f2;border:1px solid #fecaca;color:#991b1b;padding:12px 14px;border-radius:8px;font-size:14px}.muted{color:#64748b;font-size:12px;display:block;margin-top:2px}.rule-list{list-style:none;padding:0;margin:0}.rule-list li{padding:12px 0;border-bottom:1px solid #e2e8f0}.rule-list li:last-child{border-bottom:none}.faq-item{padding:10px 0;border-bottom:1px solid #e2e8f0}.faq-item:last-child{border-bottom:none}"
}

fn inject_embedded_data(
    template: &str,
    rules: &[ComplianceRule],
    sectors: &[SectorInfo],
    overrides: &OverridesConfig,
) -> String {
    let rules_json = escape_script_json(
        &serde_json::to_string(rules).expect("rules JSON serialize hatasi"),
    );
    let sectors_json = escape_script_json(
        &serde_json::to_string(sectors).expect("sectors JSON serialize hatasi"),
    );
    let overrides_json = escape_script_json(
        &serde_json::to_string(overrides).expect("overrides JSON serialize hatasi"),
    );

    template
        .replace("/*__EMBEDDED_RULES_JSON__*/[]", &rules_json)
        .replace("/*__EMBEDDED_SECTORS_JSON__*/[]", &sectors_json)
        .replace("/*__EMBEDDED_OVERRIDES_JSON__*/{}", &overrides_json)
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

fn format_scope_summary(rule: &ComplianceRule, sectors: &[SectorInfo]) -> String {
    let companies = if rule.filters.company_types.is_empty() {
        "Tüm şirket türleri".to_string()
    } else {
        rule.filters
            .company_types
            .iter()
            .map(|c| c.display_name())
            .collect::<Vec<_>>()
            .join(", ")
    };

    let sector_text = match &rule.filters.sectors {
        None => "Tüm sektörler".to_string(),
        Some(list) => {
            let names: Vec<String> = list
                .iter()
                .map(|slug| {
                    sectors
                        .iter()
                        .find(|s| &s.slug == slug)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| slug.clone())
                })
                .collect();
            if names.is_empty() {
                "Belirli sektörler".to_string()
            } else {
                names.join(", ")
            }
        }
    };

    let mut extras = Vec::new();
    if let Some(min_emp) = rule.filters.min_employees {
        extras.push(format!("en az {} çalışan", min_emp));
    }
    if rule.filters.requires_vehicle == Some(true) {
        extras.push("ticari araç/taşıt sahibi işletmeler".to_string());
    }

    if extras.is_empty() {
        format!("Şirket türleri: {}. Sektör kapsamı: {}.", companies, sector_text)
    } else {
        format!(
            "Şirket türleri: {}. Sektör kapsamı: {}. Ek koşullar: {}.",
            companies,
            sector_text,
            extras.join(", ")
        )
    }
}

fn render_ics_feed(
    company: &CompanyType,
    sector: &SectorInfo,
    rules: &[ComplianceRule],
    engine: &CenturyHolidayEngine,
    start_year: i32,
    end_year: i32,
    dtstamp: &str,
) -> String {
    let cal_name = escape_ics(&format!(
        "{} - {} Mevzuat Takvimi",
        company.display_name(),
        sector.name
    ));
    let mut ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//TR Compliance Engine//TR\r\nCALSCALE:GREGORIAN\r\nMETHOD:PUBLISH\r\nX-WR-CALNAME:{}\r\nX-WR-TIMEZONE:Europe/Istanbul\r\n",
        cal_name
    );

    let mut events = Vec::new();
    for rule in rules {
        if !rule.filters.company_types.contains(company) || !rule_matches_sector(rule, &sector.slug) {
            continue;
        }
        for year in start_year..=end_year {
            for &month in &rule.target_months {
                if let Some((orig_due, due)) = rule.due_date_for(year, month, engine) {
                    events.push((due, orig_due, year, month, rule));
                }
            }
        }
    }

    events.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.4.id.cmp(&b.4.id)));

    for (due, orig_due, year, month, rule) in events {
        let next_day = due + Duration::days(1);
        let summary = escape_ics(&format!("{} ({})", rule.title, rule.institution));

        let mut desc_parts = vec![
            format!("Kurum: {}", rule.institution),
            format!("Dönem: {:02}/{}", month, year),
            format!(
                "Asıl Son Gün: {} | Resmi Son Gün: {}",
                orig_due.format("%d.%m.%Y"),
                due.format("%d.%m.%Y")
            ),
        ];

        if let Some((_, reason_opt)) = engine.get_deadline_override(&rule.id, year, month) {
            let reason = reason_opt.unwrap_or("İdari karar ile süre uzatımı");
            desc_parts.push(format!("Durum: Resmi Süre Uzatımı ({})", reason));
        } else if due != orig_due {
            desc_parts.push("Durum: Tatil Kaydırmalı (İlk iş günü)".to_string());
        } else {
            desc_parts.push("Durum: Normal".to_string());
        }

        if let Some(ref basis) = rule.legal_basis {
            desc_parts.push(format!("Yasal Dayanak: {}", basis));
        }
        if let Some(ref risk) = rule.penalty_risk {
            desc_parts.push(format!("Ceza Riski: {}", risk));
        }
        if is_safe_https_url(&rule.portal_url) {
            desc_parts.push(format!("Resmi Portal: {}", rule.portal_url));
        }

        let description = escape_ics(&desc_parts.join("\n"));

        ics.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:{}-{}{:02}-{}@mevzuattakvimi.sodonetwork.com\r\nDTSTAMP:{}\r\nDTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{}\r\nSUMMARY:{}\r\nDESCRIPTION:{}\r\nEND:VEVENT\r\n",
            rule.id,
            year,
            month,
            due.format("%Y%m%d"),
            dtstamp,
            due.format("%Y%m%d"),
            next_day.format("%Y%m%d"),
            summary,
            description
        ));
    }

    ics.push_str("END:VCALENDAR\r\n");
    ics
}

fn render_rule_page(
    rule: &ComplianceRule,
    sectors: &[SectorInfo],
    engine: &CenturyHolidayEngine,
    ref_year: i32,
) -> String {
    let safe_id = escape_html(&rule.id);
    let safe_title = escape_html(&rule.title);
    let safe_institution = escape_html(&rule.institution);
    let safe_freq = escape_html(frequency_label(&rule.frequency));
    let safe_desc = rule
        .description
        .as_deref()
        .map(escape_html)
        .unwrap_or_else(|| {
            "İlgili mevzuat kapsamındaki resmi beyanname ve bildirim yükümlülüğü.".to_string()
        });
    let safe_legal = rule
        .legal_basis
        .as_deref()
        .map(escape_html)
        .unwrap_or_else(|| "İlgili yürürlükteki mevzuat".to_string());
    let safe_penalty = rule
        .penalty_risk
        .as_deref()
        .map(escape_html)
        .unwrap_or_else(|| {
            "Süresinde yerine getirilmemesi halinde idari para cezası ve gecikme zammı uygulanabilir."
                .to_string()
        });

    let scope_summary = format_scope_summary(rule, sectors);
    let safe_scope = escape_html(&scope_summary);

    let portal_btn = if is_safe_https_url(&rule.portal_url) {
        format!(
            "<a class=\"btn btn-primary\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">Resmi Portal &rarr;</a>",
            escape_html(&rule.portal_url)
        )
    } else {
        String::new()
    };

    let mut table_rows = String::new();
    for &month in &rule.target_months {
        if let Some((orig_due, final_due)) = rule.due_date_for(ref_year, month, engine) {
            let (badge_html, detail_html) =
                if let Some((_, reason_opt)) = engine.get_deadline_override(&rule.id, ref_year, month) {
                    let reason_text = reason_opt
                        .map(escape_html)
                        .unwrap_or_else(|| "İdari karar ile süre uzatımı".to_string());
                    (
                        "<span class=\"badge badge-override\">Resmi Süre Uzatımı</span>",
                        reason_text,
                    )
                } else if final_due != orig_due {
                    (
                        "<span class=\"badge badge-shift\">Tatil Kaydırmalı</span>",
                        "Hafta sonu veya resmi tatil sonrası ilk iş gününe kaydırıldı.".to_string(),
                    )
                } else {
                    (
                        "<span class=\"badge badge-normal\">Normal</span>",
                        "Planlanan resmi son gün".to_string(),
                    )
                };

            table_rows.push_str(&format!(
                "<tr><td>{} {}</td><td>{}</td><td><strong>{}</strong></td><td>{}<span class=\"muted\">{}</span></td></tr>\n",
                turkish_month_name(month),
                ref_year,
                orig_due.format("%d.%m.%Y"),
                final_due.format("%d.%m.%Y"),
                badge_html,
                detail_html
            ));
        }
    }
    if table_rows.is_empty() {
        table_rows.push_str("<tr><td colspan=\"4\">Bu yıl için tanımlı dönem bulunamadı.</td></tr>\n");
    }

    let matching_sectors: Vec<&SectorInfo> = sectors
        .iter()
        .filter(|s| rule_matches_sector(rule, &s.slug))
        .collect();

    let mut sector_links = String::new();
    let mut feed_links = String::new();
    for s in &matching_sectors {
        let safe_slug = escape_html(&s.slug);
        let safe_name = escape_html(&s.name);
        let safe_label = escape_html(&s.label);
        let safe_icon = escape_html(&s.icon);
        sector_links.push_str(&format!(
            "<a class=\"chip\" href=\"../../sektor/{}/\">{} {}</a>\n",
            safe_slug, safe_icon, safe_name
        ));
        for company in &rule.filters.company_types {
            feed_links.push_str(&format!(
                "<a class=\"chip chip-ics\" href=\"../../feeds/{}-{}.ics\">{} · {} (.ics)</a>\n",
                company.slug(),
                safe_slug,
                escape_html(company.display_name()),
                safe_label
            ));
        }
    }

    let deadline_summary = format_deadline_text(rule, engine, ref_year);
    let holiday_answer = if rule.shift_on_holiday {
        "Son gün hafta sonuna veya resmi tatile denk geldiğinde, ilgili mevzuat uyarınca süre takip eden ilk resmi iş gününün mesai bitimine kadar uzar."
    } else {
        "Bu yükümlülük için otomatik tatil kaydırması uygulanmamaktadır; belirlenen resmi son gün geçerlidir."
    };
    let q1 = format!("{} ne zaman verilir?", rule.title);
    let a1 = format!(
        "{} ({}) yükümlülüğü {} periyodunda yerine getirilir: {}.",
        rule.title,
        rule.institution,
        frequency_label(&rule.frequency),
        deadline_summary
    );
    let q2 = format!("{} son günü tatile denk gelirse ne olur?", rule.title);
    let q3 = format!(
        "Hangi işletmeler {} yükümlülüğünü vermek zorundadır?",
        rule.title
    );
    let a3 = match &rule.legal_basis {
        Some(basis) => format!("{} Yasal dayanak: {}.", scope_summary, basis),
        None => scope_summary,
    };

    let faq_json = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "FAQPage",
        "mainEntity": [
            {
                "@type": "Question",
                "name": q1,
                "acceptedAnswer": { "@type": "Answer", "text": a1 }
            },
            {
                "@type": "Question",
                "name": q2,
                "acceptedAnswer": { "@type": "Answer", "text": holiday_answer }
            },
            {
                "@type": "Question",
                "name": q3,
                "acceptedAnswer": { "@type": "Answer", "text": a3 }
            }
        ]
    });
    let safe_faq_json = escape_script_json(
        &serde_json::to_string(&faq_json).expect("FAQPage JSON serialize hatasi"),
    );

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><title>{safe_title} ({ref_year}) — {safe_institution} Takvimi</title><meta name=\"description\" content=\"{safe_title} ({safe_institution}) {ref_year} son gün tarihleri, tatil kaydırma kuralları, yasal dayanak ve canlı ICS takvim akışı.\"><link rel=\"canonical\" href=\"https://mevzuattakvimi.sodonetwork.com/yukumluluk/{safe_id}/\"><style>{css}</style><script type=\"application/ld+json\">{safe_faq_json}</script></head><body><div class=\"wrap\"><nav class=\"nav\" aria-label=\"Breadcrumb\"><a href=\"../../\">Ana Panel</a> &rsaquo; <span>Yükümlülük Detayı</span></nav><header class=\"card\"><div class=\"meta\"><span class=\"badge badge-inst\">{safe_institution}</span><span class=\"badge badge-freq\">{safe_freq}</span></div><h1>{safe_title}</h1><p>{safe_desc}</p><p><strong>Yasal Dayanak:</strong> {safe_legal}</p><p><strong>Kapsam:</strong> {safe_scope}</p><div class=\"alert-warn\"><strong>Ceza Riski:</strong> {safe_penalty}</div><div class=\"meta\" style=\"margin-top:16px\">{portal_btn}<a class=\"btn btn-secondary\" href=\"../../\">&larr; Takvim Paneline Dön</a></div></header><section class=\"card\"><h2>{ref_year} Yılı Resmi Son Gün Tablosu</h2><table><thead><tr><th>Dönem (Ay)</th><th>Asıl Son Gün</th><th>Resmi Son Gün</th><th>Durum</th></tr></thead><tbody>{table_rows}</tbody></table></section><section class=\"card\"><h2>Sıkça Sorulan Sorular</h2><div class=\"faq-item\"><strong>{sq1}</strong><p>{sa1}</p></div><div class=\"faq-item\"><strong>{sq2}</strong><p>{sa2}</p></div><div class=\"faq-item\"><strong>{sq3}</strong><p>{sa3}</p></div></section><section class=\"card\"><h2>İlgili Sektörler ve Canlı Takvim (.ics) Abonelikleri</h2><div class=\"chips\" style=\"margin-bottom:12px\">{sector_links}</div><div class=\"chips\">{feed_links}</div></section></div></body></html>",
        safe_title = safe_title,
        ref_year = ref_year,
        safe_institution = safe_institution,
        safe_id = safe_id,
        css = render_shared_css(),
        safe_faq_json = safe_faq_json,
        safe_freq = safe_freq,
        safe_desc = safe_desc,
        safe_legal = safe_legal,
        safe_scope = safe_scope,
        safe_penalty = safe_penalty,
        portal_btn = portal_btn,
        table_rows = table_rows,
        sq1 = escape_html(&q1),
        sa1 = escape_html(&a1),
        sq2 = escape_html(&q2),
        sa2 = escape_html(holiday_answer),
        sq3 = escape_html(&q3),
        sa3 = escape_html(&a3),
        sector_links = sector_links,
        feed_links = feed_links,
    )
}

fn render_sector_page(
    sector: &SectorInfo,
    rules: &[ComplianceRule],
    engine: &CenturyHolidayEngine,
    ref_year: i32,
) -> String {
    let safe_sector_name = escape_html(&sector.name);
    let safe_sector_slug = escape_html(&sector.slug);

    let relevant: Vec<&ComplianceRule> = rules
        .iter()
        .filter(|r| rule_matches_sector(r, &sector.slug))
        .collect();

    let mut list_html = String::new();
    for r in relevant {
        let safe_title = escape_html(&r.title);
        let safe_institution = escape_html(&r.institution);
        let safe_rule_id = escape_html(&r.id);
        let deadline_text = escape_html(&format_deadline_text(r, engine, ref_year));
        let detail_link = format!(
            " - <a href=\"../../yukumluluk/{}/\">Detay ve Takvim</a>",
            safe_rule_id
        );
        let portal_link = if is_safe_https_url(&r.portal_url) {
            format!(
                " - <a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">Resmi Portal</a>",
                escape_html(&r.portal_url)
            )
        } else {
            String::new()
        };

        list_html.push_str(&format!(
            "<li><strong>{}</strong> - {} (Son Gün: {}){}{}</li>\n",
            safe_title, safe_institution, deadline_text, detail_link, portal_link
        ));
    }

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><title>{name} Resmi Evrak ve Mevzuat Takvimi</title><meta name=\"description\" content=\"{name} için aylık, üç aylık ve yıllık resmi beyanname ve bakanlık yükümlülükleri.\"><style>{css}</style></head><body><div class=\"wrap\"><nav class=\"nav\"><a href=\"../../\">&larr; İnteraktif Takvim Paneline Dön</a></nav><div class=\"card\"><h1>{name} Resmi Yükümlülükler Kontrol Listesi</h1><div class=\"chips\" style=\"margin-top:12px\"><a class=\"chip chip-ics\" href=\"../../feeds/ltd-{slug}.ics\">Canlı Takvime Abone Ol (.ics · Limited)</a><a class=\"chip chip-ics\" href=\"../../feeds/sahis-{slug}.ics\">Şahıs (.ics)</a><a class=\"chip chip-ics\" href=\"../../feeds/as-{slug}.ics\">A.Ş. (.ics)</a></div></div><div class=\"card\"><ul class=\"rule-list\">{list}</ul></div></div></body></html>",
        name = safe_sector_name,
        slug = safe_sector_slug,
        css = render_shared_css(),
        list = list_html,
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

    let overrides_raw =
        fs::read_to_string("data/overrides.json").expect("data/overrides.json okunamadi");
    let overrides: OverridesConfig =
        serde_json::from_str(&overrides_raw).expect("data/overrides.json parse hatasi");

    fs::create_dir_all("public/sektor").expect("public/sektor dizini olusturulamadi");
    fs::create_dir_all("public/yukumluluk").expect("public/yukumluluk dizini olusturulamadi");
    fs::create_dir_all("public/feeds").expect("public/feeds dizini olusturulamadi");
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

    // 2. Build public/index.html with embedded rules, sectors & overrides JSON
    let site_template = fs::read_to_string("site/index.html")
        .expect("site/index.html bulunamadi veya okunamadi; SEO derlemesi icin kaynak sablon gereklidir");
    let index_html = inject_embedded_data(&site_template, &rules, &sectors, &overrides);
    fs::write("public/index.html", index_html).expect("public/index.html yazilamadi");

    // 3. Build static SEO pages per sector, rule detail pages, live .ics feeds and sitemap/robots
    let now = Utc::now();
    let ref_year = now.year().max(2026);
    let dtstamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    let mut sitemap = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    sitemap.push_str(
        "  <url><loc>https://mevzuattakvimi.sodonetwork.com/</loc><priority>1.0</priority></url>\n",
    );

    let company_types = [CompanyType::Sahis, CompanyType::Ltd, CompanyType::As];

    for sector in &sectors {
        assert!(
            is_valid_slug(&sector.slug, true),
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

        for company in &company_types {
            let ics_content = render_ics_feed(
                company,
                sector,
                &rules,
                &engine,
                ref_year,
                ref_year + 2,
                &dtstamp,
            );
            let feed_path = format!("public/feeds/{}-{}.ics", company.slug(), sector.slug);
            fs::write(&feed_path, ics_content).expect("ics feed yazilamadi");
        }
    }

    for rule in &rules {
        assert!(
            is_valid_slug(&rule.id, false),
            "Gecersiz kural id slug: {}",
            rule.id
        );
        let rule_dir = format!("public/yukumluluk/{}", rule.id);
        fs::create_dir_all(&rule_dir).expect("yukumluluk dizini olusturulamadi");

        let rule_html = render_rule_page(rule, &sectors, &engine, ref_year);
        fs::write(format!("{}/index.html", rule_dir), rule_html)
            .expect("yukumluluk index.html yazilamadi");

        sitemap.push_str(&format!(
            "  <url><loc>https://mevzuattakvimi.sodonetwork.com/yukumluluk/{}/</loc><priority>0.7</priority></url>\n",
            escape_html(&rule.id)
        ));
    }

    sitemap.push_str("</urlset>\n");
    fs::write("public/sitemap.xml", sitemap).expect("public/sitemap.xml yazilamadi");
    fs::write(
        "public/robots.txt",
        "User-agent: *\nAllow: /\nSitemap: https://mevzuattakvimi.sodonetwork.com/sitemap.xml\n",
    )
    .expect("public/robots.txt yazilamadi");
    println!(
        "SEO sektor/kural sayfalari, {} adet .ics takvim akisi, public/index.html ve sitemap.xml basariyla uretildi.",
        sectors.len() * company_types.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tr_compliance_engine::{DeadlineOverride, RuleFilter};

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

    fn sample_sector(name: &str) -> SectorInfo {
        SectorInfo {
            slug: "eticaret".to_string(),
            name: name.to_string(),
            label: "E-Ticaret".to_string(),
            icon: "🛒".to_string(),
        }
    }

    #[test]
    fn test_inject_embedded_data_escapes_script_breakout() {
        let template = "<script>const R = /*__EMBEDDED_RULES_JSON__*/[]; const S = /*__EMBEDDED_SECTORS_JSON__*/[]; const O = /*__EMBEDDED_OVERRIDES_JSON__*/{};</script>";
        let rules = vec![sample_rule(
            "Test </script><script>alert(1)</script>",
            "GİB",
            "https://dijital.gib.gov.tr",
            28,
        )];
        let sectors = vec![sample_sector("E-Ticaret </script> Sektörü")];
        let overrides = OverridesConfig {
            administrative_holidays: vec![],
            excluded_holidays: vec![],
            deadline_overrides: vec![DeadlineOverride {
                rule_id: "test-rule".to_string(),
                year: 2026,
                month: 3,
                new_due_date: "2026-04-02".to_string(),
                reason: Some("<!-- yorum </script>".to_string()),
            }],
            notes: Some("</script><!--not".to_string()),
        };

        let output = inject_embedded_data(template, &rules, &sectors, &overrides);
        assert!(!output.contains("/*__EMBEDDED_RULES_JSON__*/[]"));
        assert!(!output.contains("/*__EMBEDDED_SECTORS_JSON__*/[]"));
        assert!(!output.contains("/*__EMBEDDED_OVERRIDES_JSON__*/{}"));
        assert_eq!(output.matches("</script>").count(), 1);
        assert!(output.contains("<\\/script>"));
        assert!(output.contains("\\u003c!--"));
    }

    #[test]
    fn test_render_sector_page_escapes_xss_and_checks_urls() {
        let engine = CenturyHolidayEngine::new(vec![]);
        let sector = sample_sector("E-Ticaret <script>alert(1)</script>");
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
        assert!(html.contains("href=\"../../yukumluluk/test-rule/\""));
        assert!(html.contains("href=\"../../feeds/ltd-eticaret.ics\""));
        assert!(html.contains("Ayın son günü (Şubat&#39;ta 28/29)"));
        assert!(!html.contains("30. günü"));
    }

    #[test]
    fn test_render_ics_feed_rfc5545_and_deadline_override() {
        let overrides = OverridesConfig {
            administrative_holidays: vec![],
            excluded_holidays: vec![],
            deadline_overrides: vec![DeadlineOverride {
                rule_id: "test-rule".to_string(),
                year: 2026,
                month: 3,
                new_due_date: "2026-04-02".to_string(),
                reason: Some("İdari süre uzatımı, GİB sirküleri; test".to_string()),
            }],
            notes: None,
        };
        let engine = CenturyHolidayEngine::with_all_overrides(
            vec![],
            vec![],
            overrides.deadline_overrides,
        );

        let sector = sample_sector("E-Ticaret");
        let mut rule = sample_rule(
            "KDV Beyannamesi, Aylık; Test",
            "GİB",
            "https://dijital.gib.gov.tr",
            26,
        );
        rule.target_months = vec![3];

        let ics = render_ics_feed(
            &CompanyType::Ltd,
            &sector,
            &[rule],
            &engine,
            2026,
            2026,
            "20260101T000000Z",
        );

        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert!(ics.contains("X-WR-CALNAME:"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20260402\r\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20260403\r\n"));
        assert!(!ics.contains("DTSTART;VALUE=DATE:20260326\r\n"));
        assert!(ics.contains(&escape_ics("KDV Beyannamesi, Aylık; Test (GİB)")));
        assert!(ics.contains(&escape_ics("İdari süre uzatımı, GİB sirküleri; test")));
        assert!(ics.contains("\\,"));
        assert!(ics.contains("\\;"));
    }

    #[test]
    fn test_render_rule_page_has_valid_faq_jsonld_and_escapes_xss() {
        let engine = CenturyHolidayEngine::new(vec![]);
        let sectors = vec![sample_sector("E-Ticaret")];
        let mut rule = sample_rule(
            "KDV'1 </script><script>alert(1)</script>",
            "GİB <img src=x onerror=alert(1)>",
            "javascript:alert(1)",
            28,
        );
        rule.legal_basis = Some("3065 Sayılı Kanun </script>".to_string());
        rule.description = Some("Açıklama <script>alert(2)</script>".to_string());
        rule.penalty_risk = Some("Usulsüzlük cezası 'yüksek' </script>".to_string());
        rule.filters.min_employees = Some(10);
        rule.filters.requires_vehicle = Some(true);

        let html = render_rule_page(&rule, &sectors, &engine, 2026);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("<script>alert(2)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("KDV&#39;1"));
        assert!(!html.contains("javascript:alert(1)"));
        assert_eq!(html.matches("</script>").count(), 1);

        let ld_start = html
            .find("<script type=\"application/ld+json\">")
            .expect("JSON-LD script etiketi bulunamadi")
            + "<script type=\"application/ld+json\">".len();
        let ld_end = html[ld_start..]
            .find("</script>")
            .expect("JSON-LD kapanis etiketi bulunamadi")
            + ld_start;
        let ld_value: serde_json::Value =
            serde_json::from_str(&html[ld_start..ld_end]).expect("JSON-LD gecerli JSON olmali");
        assert_eq!(ld_value["@type"], "FAQPage");
        assert_eq!(
            ld_value["mainEntity"].as_array().map(|a| a.len()),
            Some(3)
        );
    }
}

