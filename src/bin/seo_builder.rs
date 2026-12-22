use chrono::{Datelike, Duration, Utc};
use std::fs;
use tr_compliance_engine::{
    escape_html, escape_ics, is_safe_https_url, CenturyHolidayEngine, CompanyType,
    ComplianceRule, MarketHistoryPoint, MarketSnapshot, OverridesConfig, SectorInfo,
    TimelineEvent,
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
    ":root{--bg:#f1f5f9;--surface:#ffffff;--surface-subtle:#f8fafc;--border:#e2e8f0;--text:#0f172a;--text-soft:#334155;--muted:#64748b;--navy-top:#0b132b;--navy-bot:#0f172a;--cobalt:#1d4ed8;--cobalt-dark:#1e40af}*{box-sizing:border-box}html{-webkit-text-size-adjust:100%}body{margin:0;font-family:system-ui,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;background:var(--bg);color:var(--text);line-height:1.6;-webkit-tap-highlight-color:transparent}.portal-topbar{background:linear-gradient(135deg,var(--navy-top) 0%,var(--navy-bot) 60%,#172554 100%);color:#f8fafc;border-bottom:1px solid rgba(148,163,184,.18);box-shadow:0 4px 20px rgba(11,19,43,.16)}.topbar-inner{max-width:1040px;margin:0 auto;padding:14px 16px;display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap}.brand{display:inline-flex;align-items:center;gap:11px;text-decoration:none;color:#f8fafc}.brand-badge{display:inline-flex;align-items:center;justify-content:center;padding:6px 11px;border-radius:10px;background:linear-gradient(135deg,#2563eb 0%,#1d4ed8 55%,#1e40af 100%);color:#fff;font-weight:800;font-size:13px;letter-spacing:.04em;box-shadow:0 2px 10px rgba(37,99,235,.35),inset 0 1px 0 rgba(255,255,255,.22)}.brand-text{display:flex;flex-direction:column;line-height:1.25}.brand-title{font-size:14px;font-weight:700;color:#f8fafc}.brand-sub{font-size:11.5px;color:#94a3b8}.topbar-cta{display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:38px;padding:8px 14px;border-radius:10px;background:rgba(255,255,255,.1);border:1px solid rgba(148,163,184,.28);color:#f8fafc;text-decoration:none;font-size:13px;font-weight:600;transition:background .15s ease,border-color .15s ease}.topbar-cta:hover{background:rgba(59,130,246,.28);border-color:rgba(147,197,253,.55)}.wrap{max-width:1040px;margin:0 auto;padding:22px 16px 52px}.nav{font-size:13.5px;color:var(--muted);margin:0 0 16px;display:flex;flex-wrap:wrap;align-items:center;gap:6px}.nav a{color:var(--cobalt);font-weight:600;text-decoration:none}.nav a:hover{text-decoration:underline}.card{background:var(--surface);border:1px solid var(--border);border-radius:16px;padding:24px;margin-bottom:18px;box-shadow:0 1px 2px rgba(15,23,42,.04),0 8px 24px -12px rgba(15,23,42,.08)}.hero-card{border-top:3px solid var(--cobalt)}h1{font-size:27px;font-weight:800;line-height:1.25;letter-spacing:-.015em;color:var(--text);margin:0 0 10px}h2{font-size:18px;font-weight:700;margin:0 0 14px;color:var(--text)}.lead{font-size:15.5px;color:var(--text-soft);margin:0 0 14px}.meta{display:flex;flex-wrap:wrap;gap:8px;margin:0 0 12px;align-items:center}.actions-row{display:flex;flex-wrap:wrap;gap:10px;margin-top:18px}.badge{display:inline-flex;align-items:center;padding:4px 11px;border-radius:999px;font-size:12px;font-weight:600;letter-spacing:.01em}.badge-inst{background:#eff6ff;color:#1e40af;border:1px solid #bfdbfe}.badge-freq{background:#f1f5f9;color:#334155;border:1px solid #cbd5e1}.badge-normal{background:#ecfdf5;color:#047857;border:1px solid #a7f3d0}.badge-shift{background:#fffbeb;color:#b45309;border:1px solid #fde68a}.badge-override{background:#f3e8ff;color:#6b21a8;border:1px solid #d8b4fe}.btn{display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:40px;padding:9px 16px;border-radius:10px;font-size:14px;font-weight:600;text-decoration:none;transition:all .15s ease}.btn-primary{background:linear-gradient(135deg,#2563eb 0%,#1d4ed8 100%);color:#fff;border:1px solid #1d4ed8;box-shadow:0 2px 6px rgba(29,78,216,.22)}.btn-primary:hover{background:linear-gradient(135deg,#1d4ed8 0%,#1e40af 100%)}.btn-secondary{background:#f8fafc;color:var(--text);border:1px solid #cbd5e1}.btn-secondary:hover{background:#e2e8f0;border-color:#94a3b8}.info-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px;margin-top:14px}.info-box{background:var(--surface-subtle);border:1px solid var(--border);border-radius:12px;padding:13px 15px}.info-label{display:block;font-size:11.5px;font-weight:700;text-transform:uppercase;letter-spacing:.04em;color:var(--muted);margin-bottom:4px}.info-val{font-size:14px;color:var(--text);margin:0}.alert-warn{grid-column:1 / -1;background:#fef2f2;border:1px solid #fecaca;border-left:4px solid #dc2626;color:#991b1b;padding:13px 15px;border-radius:12px;font-size:14px}.table-wrap{width:100%;overflow-x:auto;-webkit-overflow-scrolling:touch;border:1px solid var(--border);border-radius:12px}table{width:100%;border-collapse:collapse;font-size:14px;font-variant-numeric:tabular-nums;min-width:520px}th,td{text-align:left;padding:11px 14px;border-bottom:1px solid var(--border);vertical-align:top}th{background:#f8fafc;color:#475569;font-size:12.5px;font-weight:700;text-transform:uppercase;letter-spacing:.03em}tbody tr:last-child td{border-bottom:none}tbody tr:hover{background:#f8fafc}.num-cell{font-variant-numeric:tabular-nums;white-space:nowrap}.chips{display:flex;flex-wrap:wrap;gap:8px}.chip{display:inline-flex;align-items:center;gap:6px;min-height:38px;padding:6px 12px;border-radius:10px;background:#f8fafc;color:#1e293b;text-decoration:none;font-size:13px;font-weight:600;border:1px solid var(--border);transition:all .15s ease}.chip:hover{background:#e2e8f0;border-color:#cbd5e1}.chip-ics{background:#eff6ff;color:#1e40af;border-color:#bfdbfe}.chip-ics:hover{background:#dbeafe;border-color:#93c5fd}.muted{color:var(--muted);font-size:12.5px;display:block;margin-top:3px}.rule-list{list-style:none;padding:0;margin:0;display:flex;flex-direction:column;gap:12px}.rule-item{background:var(--surface);border:1px solid var(--border);border-radius:14px;padding:18px 20px;display:flex;justify-content:space-between;align-items:flex-start;gap:16px;box-shadow:0 1px 2px rgba(15,23,42,.03);transition:border-color .15s ease,box-shadow .15s ease}.rule-item:hover{border-color:#bfdbfe;box-shadow:0 6px 18px -10px rgba(30,64,175,.2)}.rule-main{flex:1;min-width:0}.rule-title{display:block;font-size:16px;font-weight:700;color:var(--text);margin:6px 0 4px;line-height:1.35}.rule-deadline{font-size:13.5px;color:var(--text-soft);font-variant-numeric:tabular-nums;margin:0}.rule-actions{display:flex;flex-wrap:wrap;gap:8px;align-items:center;flex-shrink:0}.faq-list{display:flex;flex-direction:column;gap:10px}.faq-item{background:var(--surface-subtle);border:1px solid var(--border);border-radius:12px;padding:12px 16px}.faq-q{cursor:pointer;font-weight:700;font-size:15px;color:var(--text);list-style:none;display:flex;justify-content:space-between;align-items:center;gap:10px}.faq-q::-webkit-details-marker{display:none}.faq-q::after{content:'+';font-size:18px;font-weight:600;color:var(--cobalt);flex-shrink:0}.faq-item[open] .faq-q::after{content:'\u{2212}'}.faq-a{margin-top:8px;padding-top:8px;border-top:1px solid var(--border);font-size:14px;color:var(--text-soft)}.faq-a p{margin:0}.section-sub{font-size:13px;color:var(--muted);margin:-6px 0 12px}.site-footer{max-width:1040px;margin:0 auto;padding:8px 16px 32px;font-size:12.5px;color:var(--muted);text-align:center}@media (max-width:640px){.topbar-inner{padding:11px 14px;gap:10px}.brand-sub{display:none}.topbar-cta{width:100%;min-height:42px;font-size:13.5px}.wrap{padding:16px 12px 40px}.card{padding:16px;border-radius:14px;margin-bottom:14px}h1{font-size:21px}h2{font-size:16.5px}.info-grid{grid-template-columns:1fr}.btn,.chip{min-height:42px;padding:9px 14px}.actions-row{flex-direction:column;align-items:stretch}.actions-row .btn{width:100%}.rule-item{flex-direction:column;padding:16px;gap:12px}.rule-actions{width:100%}.rule-actions .btn{flex:1;min-height:42px}th,td{padding:9px 11px;font-size:13px}}"
}

fn render_portal_topbar(root_rel: &str, cta_label: &str) -> String {
    let safe_root = escape_html(root_rel);
    format!(
        "<header class=\"portal-topbar\"><div class=\"topbar-inner\"><a class=\"brand\" href=\"{root}\"><span class=\"brand-badge\">TR-UYUM</span><span class=\"brand-text\"><span class=\"brand-title\">TR Mevzuat &amp; Resmi Evrak Takvimi</span><span class=\"brand-sub\">14 Resmi Kaynak • 99 Yıllık Takvim Motoru</span></span></a><a class=\"topbar-cta\" href=\"{root}\">{cta}</a></div></header>",
        root = safe_root,
        cta = cta_label
    )
}

fn inject_embedded_data(
    template: &str,
    rules: &[ComplianceRule],
    sectors: &[SectorInfo],
    overrides: &OverridesConfig,
    timeline: &[TimelineEvent],
    market: &MarketSnapshot,
    market_history: &[MarketHistoryPoint],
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
    let timeline_json = escape_script_json(
        &serde_json::to_string(timeline).expect("timeline JSON serialize hatasi"),
    );
    let market_json = escape_script_json(
        &serde_json::to_string(market).expect("market JSON serialize hatasi"),
    );
    let market_history_json = escape_script_json(
        &serde_json::to_string(market_history).expect("market_history JSON serialize hatasi"),
    );

    template
        .replace("/*__EMBEDDED_RULES_JSON__*/[]", &rules_json)
        .replace("/*__EMBEDDED_SECTORS_JSON__*/[]", &sectors_json)
        .replace("/*__EMBEDDED_OVERRIDES_JSON__*/{}", &overrides_json)
        .replace("/*__EMBEDDED_TIMELINE_JSON__*/[]", &timeline_json)
        .replace("/*__EMBEDDED_MARKET_JSON__*/{}", &market_json)
        .replace("/*__EMBEDDED_MARKET_HISTORY_JSON__*/[]", &market_history_json)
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
                "<tr><td><strong>{} {}</strong></td><td class=\"num-cell\">{}</td><td class=\"num-cell\"><strong>{}</strong></td><td>{}<span class=\"muted\">{}</span></td></tr>\n",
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

    let topbar = render_portal_topbar("../../", "&larr; İnteraktif Panele Dön");

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><meta name=\"theme-color\" content=\"#0f172a\"><title>{safe_title} ({ref_year}) — {safe_institution} Takvimi</title><meta name=\"description\" content=\"{safe_title} ({safe_institution}) {ref_year} son gün tarihleri, tatil kaydırma kuralları, yasal dayanak ve canlı ICS takvim akışı.\"><link rel=\"canonical\" href=\"https://mevzuattakvimi.sodonetwork.com/yukumluluk/{safe_id}/\"><style>{css}</style><script type=\"application/ld+json\">{safe_faq_json}</script></head><body>{topbar}<main class=\"wrap\"><nav class=\"nav\" aria-label=\"Breadcrumb\"><a href=\"../../\">Ana Panel</a> &rsaquo; <span>Yükümlülük Detayı</span></nav><header class=\"card hero-card\"><div class=\"meta\"><span class=\"badge badge-inst\">{safe_institution}</span><span class=\"badge badge-freq\">{safe_freq}</span></div><h1>{safe_title}</h1><p class=\"lead\">{safe_desc}</p><div class=\"info-grid\"><div class=\"info-box\"><span class=\"info-label\">Yasal Dayanak</span><p class=\"info-val\">{safe_legal}</p></div><div class=\"info-box\"><span class=\"info-label\">Kapsam</span><p class=\"info-val\">{safe_scope}</p></div><div class=\"alert-warn\"><strong>Ceza Riski:</strong> {safe_penalty}</div></div><div class=\"actions-row\">{portal_btn}<a class=\"btn btn-secondary\" href=\"../../\">&larr; İnteraktif Panelde Aç</a></div></header><section class=\"card\"><h2>{ref_year} Yılı Resmi Son Gün Tablosu</h2><p class=\"section-sub\">Hafta sonu, resmi tatil ve idari süre uzatımı kararları otomatik işlenmiştir.</p><div class=\"table-wrap\"><table><thead><tr><th>Dönem (Ay)</th><th>Asıl Son Gün</th><th>Resmi Son Gün</th><th>Durum</th></tr></thead><tbody>{table_rows}</tbody></table></div></section><section class=\"card\"><h2>Sıkça Sorulan Sorular</h2><div class=\"faq-list\"><details class=\"faq-item\" open><summary class=\"faq-q\">{sq1}</summary><div class=\"faq-a\"><p>{sa1}</p></div></details><details class=\"faq-item\" open><summary class=\"faq-q\">{sq2}</summary><div class=\"faq-a\"><p>{sa2}</p></div></details><details class=\"faq-item\" open><summary class=\"faq-q\">{sq3}</summary><div class=\"faq-a\"><p>{sa3}</p></div></details></div></section><section class=\"card\"><h2>İlgili Sektörler ve Canlı Takvim (.ics) Abonelikleri</h2><p class=\"section-sub\">Sektörünüze özel kontrol listesine gidin veya takvim uygulamanıza canlı abonelik ekleyin.</p><div class=\"chips\" style=\"margin-bottom:12px\">{sector_links}</div><div class=\"chips\">{feed_links}</div></section></main><footer class=\"site-footer\">TR Mevzuat &amp; Resmi Evrak Takvimi · Bilgilendirme amaçlıdır, resmi tebligat yerine geçmez.</footer></body></html>",
        safe_title = safe_title,
        ref_year = ref_year,
        safe_institution = safe_institution,
        safe_id = safe_id,
        css = render_shared_css(),
        topbar = topbar,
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
    let safe_sector_icon = escape_html(&sector.icon);

    let relevant: Vec<&ComplianceRule> = rules
        .iter()
        .filter(|r| rule_matches_sector(r, &sector.slug))
        .collect();
    let rule_count = relevant.len();

    let mut list_html = String::new();
    for r in relevant {
        let safe_title = escape_html(&r.title);
        let safe_institution = escape_html(&r.institution);
        let safe_freq = escape_html(frequency_label(&r.frequency));
        let safe_rule_id = escape_html(&r.id);
        let deadline_text = escape_html(&format_deadline_text(r, engine, ref_year));
        let detail_link = format!(
            "<a class=\"btn btn-secondary\" href=\"../../yukumluluk/{}/\">Detay ve Takvim &rarr;</a>",
            safe_rule_id
        );
        let portal_link = if is_safe_https_url(&r.portal_url) {
            format!(
                "<a class=\"btn btn-primary\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">Resmi Portal &rarr;</a>",
                escape_html(&r.portal_url)
            )
        } else {
            String::new()
        };

        list_html.push_str(&format!(
            "<li class=\"rule-item\"><div class=\"rule-main\"><div class=\"meta\" style=\"margin-bottom:4px\"><span class=\"badge badge-inst\">{}</span><span class=\"badge badge-freq\">{}</span></div><strong class=\"rule-title\">{}</strong><p class=\"rule-deadline\">Son Gün: {}</p></div><div class=\"rule-actions\">{}{}</div></li>\n",
            safe_institution, safe_freq, safe_title, deadline_text, detail_link, portal_link
        ));
    }

    let topbar = render_portal_topbar("../../", "&larr; İnteraktif Takvim Paneline Dön");

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><meta name=\"theme-color\" content=\"#0f172a\"><title>{name} Resmi Evrak ve Mevzuat Takvimi</title><meta name=\"description\" content=\"{name} için aylık, üç aylık ve yıllık resmi beyanname ve bakanlık yükümlülükleri.\"><style>{css}</style></head><body>{topbar}<main class=\"wrap\"><nav class=\"nav\" aria-label=\"Breadcrumb\"><a href=\"../../\">Ana Panel</a> &rsaquo; <span>{name}</span></nav><header class=\"card hero-card\"><div class=\"meta\"><span class=\"badge badge-inst\">{icon} Sektörel Kontrol Listesi</span><span class=\"badge badge-normal\">{rule_count} Aktif Yükümlülük</span></div><h1>{name} Resmi Yükümlülükler Kontrol Listesi</h1><p class=\"lead\">{name} sektöründeki işletmeler için aylık, üç aylık ve yıllık resmi beyanname, bildirim ve bakanlık yükümlülükleri takvimi.</p><div class=\"chips\" style=\"margin-top:14px\"><a class=\"chip chip-ics\" href=\"../../feeds/ltd-{slug}.ics\">📅 Canlı Takvime Abone Ol (.ics · Limited)</a><a class=\"chip chip-ics\" href=\"../../feeds/sahis-{slug}.ics\">📅 Şahıs (.ics)</a><a class=\"chip chip-ics\" href=\"../../feeds/as-{slug}.ics\">📅 A.Ş. (.ics)</a></div></header><section class=\"card\"><h2>Sektöre Özel Yükümlülükler</h2><ul class=\"rule-list\">{list}</ul></section></main><footer class=\"site-footer\">TR Mevzuat &amp; Resmi Evrak Takvimi · Bilgilendirme amaçlıdır, resmi tebligat yerine geçmez.</footer></body></html>",
        name = safe_sector_name,
        slug = safe_sector_slug,
        icon = safe_sector_icon,
        rule_count = rule_count,
        css = render_shared_css(),
        topbar = topbar,
        list = list_html,
    )
}

fn category_label(category: &str) -> String {
    match category.trim().to_ascii_lowercase().as_str() {
        "vergi" => "Vergi".to_string(),
        "merkez_bankasi" => "Merkez Bankası".to_string(),
        "calisma_sgk" => "Çalışma & SGK".to_string(),
        "piyasa_makro" => "Piyasa & Makro".to_string(),
        "sektorel" => "Sektörel".to_string(),
        _ => escape_html(category),
    }
}

fn impact_badge(impact: &str) -> (&'static str, String) {
    match impact.trim().to_ascii_lowercase().as_str() {
        "maliyet_artisi" => ("badge-override", "Maliyet Artışı".to_string()),
        "kolaylik_tesvik" => ("badge-normal", "Kolaylık / Teşvik".to_string()),
        "sure_uzatimi" => ("badge-shift", "Süre Uzatımı".to_string()),
        "bilgilendirme" => ("badge-inst", "Bilgilendirme".to_string()),
        "high" | "yuksek" | "yüksek" => ("badge-override", "Yüksek Etki".to_string()),
        "medium" | "orta" => ("badge-shift", "Orta Etki".to_string()),
        "low" | "dusuk" | "düşük" => ("badge-normal", "Düşük Etki".to_string()),
        _ => ("badge-freq", escape_html(impact)),
    }
}

fn render_affected_badges(who_is_affected: &[String]) -> String {
    if who_is_affected.is_empty() {
        return "<span class=\"badge badge-freq\">Tüm Mükellefler</span>".to_string();
    }
    who_is_affected
        .iter()
        .map(|item| format!("<span class=\"badge badge-inst\">{}</span>", escape_html(item)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_macro_context_section(ev: &TimelineEvent) -> String {
    let Some(ref ctx) = ev.macro_context else {
        return String::new();
    };
    if ctx.usd_try.is_none() && ctx.gram_gold_try.is_none() && ctx.policy_rate.is_none() {
        return String::new();
    }

    let mut boxes = String::new();
    if let Some(usd) = ctx.usd_try {
        boxes.push_str(&format!(
            "<div class=\"info-box\"><span class=\"info-label\">USD/TRY (Karar Günü)</span><p class=\"info-val num-cell\"><strong>{:.4} ₺</strong></p></div>",
            usd
        ));
    }
    if let Some(gold) = ctx.gram_gold_try {
        boxes.push_str(&format!(
            "<div class=\"info-box\"><span class=\"info-label\">Gram Altın (Karar Günü)</span><p class=\"info-val num-cell\"><strong>{:.2} ₺</strong></p></div>",
            gold
        ));
    }
    if let Some(ref rate) = ctx.policy_rate {
        boxes.push_str(&format!(
            "<div class=\"info-box\"><span class=\"info-label\">Politika Faizi</span><p class=\"info-val\"><strong>{}</strong></p></div>",
            escape_html(rate)
        ));
    }

    format!(
        "<section class=\"card\"><h2>Karar Günündeki Piyasa Bağlamı</h2><p class=\"section-sub\">Kararın açıklandığı tarihteki TCMB/piyasa referans göstergeleri.</p><div class=\"info-grid\">{}</div></section>",
        boxes
    )
}

fn render_memory_archive_page(timeline: &[TimelineEvent], market: &MarketSnapshot) -> String {
    let topbar = render_portal_topbar("../", "&larr; İnteraktif Panele Dön");
    let safe_updated = escape_html(&market.updated_at);
    let safe_tcmb_date = escape_html(&market.tcmb_date);

    let mut market_cards = String::new();
    for q in market.currencies.iter().chain(market.commodities.iter()) {
        let safe_name = escape_html(&q.name);
        let safe_code = escape_html(&q.code);
        let safe_unit = escape_html(&q.unit);
        let safe_source = escape_html(&q.source);
        let change_html = match q.change_pct {
            Some(pct) => {
                let cls = if pct >= 0.0 { "badge-normal" } else { "badge-override" };
                format!("<span class=\"badge {}\">{:+.2}%</span>", cls, pct)
            }
            None => String::new(),
        };
        market_cards.push_str(&format!(
            "<div class=\"info-box\"><span class=\"info-label\">{code} · {name}</span><p class=\"info-val num-cell\"><strong>{sell:.2} {unit}</strong> {change}</p><span class=\"muted\">Kaynak: {source}</span></div>",
            code = safe_code,
            name = safe_name,
            sell = q.sell,
            unit = safe_unit,
            change = change_html,
            source = safe_source
        ));
    }

    let mut macro_rows = String::new();
    for ind in &market.macro_indicators {
        macro_rows.push_str(&format!(
            "<div class=\"info-box\"><span class=\"info-label\">{label}</span><p class=\"info-val\"><strong>{value}</strong></p><span class=\"muted\">{note} ({source})</span></div>",
            label = escape_html(&ind.label),
            value = escape_html(&ind.value),
            note = escape_html(&ind.plain_note),
            source = escape_html(&ind.source)
        ));
    }

    let market_section = if market_cards.is_empty() && macro_rows.is_empty() {
        String::new()
    } else {
        format!(
            "<section class=\"card\"><h2>Anlık Piyasa ve Makro Göstergeler</h2><p class=\"section-sub\">TCMB Tarih: {tcmb_date} · Son Güncelleme: {updated}</p><div class=\"info-grid\">{quotes}{macros}</div></section>",
            tcmb_date = safe_tcmb_date,
            updated = safe_updated,
            quotes = market_cards,
            macros = macro_rows
        )
    };

    let mut sorted: Vec<&TimelineEvent> = timeline.iter().collect();
    sorted.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.date.cmp(&a.date))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut cards_html = String::new();
    for ev in &sorted {
        let safe_id = escape_html(&ev.id);
        let safe_date = escape_html(&ev.date);
        let safe_category = category_label(&ev.category);
        let safe_headline = escape_html(&ev.headline);
        let safe_summary = escape_html(&ev.plain_summary);
        let safe_source = escape_html(&ev.official_source);
        let (impact_cls, impact_label) = impact_badge(&ev.impact);
        let pinned_badge = if ev.pinned {
            "<span class=\"badge badge-override\">Sabitlendi</span>"
        } else {
            ""
        };
        let affected_html = render_affected_badges(&ev.who_is_affected);

        cards_html.push_str(&format!(
            "<li class=\"rule-item\"><div class=\"rule-main\"><div class=\"meta\" style=\"margin-bottom:6px\">{pinned}<span class=\"badge badge-inst\">{date}</span><span class=\"badge badge-freq\">{category}</span><span class=\"badge {impact_cls}\">{impact_label}</span></div><strong class=\"rule-title\">{headline}</strong><p class=\"lead\" style=\"font-size:14px;margin:6px 0 10px\">{summary}</p><div class=\"chips\" style=\"margin-bottom:6px\">{affected}</div><span class=\"muted\">Resmi Kaynak: {source}</span></div><div class=\"rule-actions\"><a class=\"btn btn-secondary\" href=\"../karar/{id}/\">Karar Detayı &rarr;</a></div></li>\n",
            pinned = pinned_badge,
            date = safe_date,
            category = safe_category,
            impact_cls = impact_cls,
            impact_label = impact_label,
            headline = safe_headline,
            summary = safe_summary,
            affected = affected_html,
            source = safe_source,
            id = safe_id
        ));
    }
    if cards_html.is_empty() {
        cards_html.push_str("<li class=\"rule-item\"><div class=\"rule-main\"><p class=\"rule-deadline\">Henüz kayıtlı karar bulunmamaktadır.</p></div></li>\n");
    }

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><meta name=\"theme-color\" content=\"#0f172a\"><title>Ekonomi &amp; Karar Hafızası — Sade Türkçe Mevzuat Arşivi</title><meta name=\"description\" content=\"Türkiye vergi, SGK, TCMB ve resmi mevzuat kararlarının sade Türkçe arşivi, etki analizi ve piyasa bağlamı.\"><link rel=\"canonical\" href=\"https://mevzuattakvimi.sodonetwork.com/hafiza/\"><style>{css}</style></head><body>{topbar}<main class=\"wrap\"><nav class=\"nav\" aria-label=\"Breadcrumb\"><a href=\"../\">Ana Portal</a> &rsaquo; <span>Ekonomi &amp; Karar Hafızası</span></nav><header class=\"card hero-card\"><div class=\"meta\"><span class=\"badge badge-inst\">Ekonomi &amp; Karar Hafızası</span><span class=\"badge badge-normal\">{count} Kayıtlı Karar</span></div><h1>Ekonomi &amp; Mevzuat Karar Hafızası</h1><p class=\"lead\">Resmi Gazete, TCMB, GİB ve bakanlık kararlarının işletmeler ve vatandaşlar için sade Türkçe özeti, etki kapsamı ve karar günündeki piyasa bağlamı.</p><div class=\"actions-row\"><a class=\"btn btn-primary\" href=\"../\">&larr; İnteraktif Mevzuat Paneline Dön</a></div></header>{market_section}<section class=\"card\"><h2>Resmi Karar Arşivi</h2><p class=\"section-sub\">Karar detayına tıklayarak sade Türkçe açıklamayı, etkilenen kesimleri ve resmi kaynağı inceleyebilirsiniz.</p><ul class=\"rule-list\">{cards}</ul></section></main><footer class=\"site-footer\">TR Mevzuat &amp; Resmi Evrak Takvimi · Bilgilendirme amaçlıdır, resmi tebligat yerine geçmez.</footer></body></html>",
        css = render_shared_css(),
        topbar = topbar,
        count = timeline.len(),
        market_section = market_section,
        cards = cards_html
    )
}

fn render_decision_page(ev: &TimelineEvent) -> String {
    let safe_id = escape_html(&ev.id);
    let safe_date = escape_html(&ev.date);
    let safe_category = category_label(&ev.category);
    let safe_headline = escape_html(&ev.headline);
    let safe_summary = escape_html(&ev.plain_summary);
    let safe_source = escape_html(&ev.official_source);
    let (impact_cls, impact_label) = impact_badge(&ev.impact);
    let pinned_badge = if ev.pinned {
        "<span class=\"badge badge-override\">Sabitlendi</span>"
    } else {
        ""
    };
    let affected_badges = render_affected_badges(&ev.who_is_affected);
    let macro_section = render_macro_context_section(ev);

    let source_btn = if is_safe_https_url(&ev.source_url) {
        format!(
            "<a class=\"btn btn-primary\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">Resmi Kaynak ({}) &rarr;</a>",
            escape_html(&ev.source_url),
            safe_source
        )
    } else {
        String::new()
    };

    let mut article_json = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "NewsArticle",
        "headline": ev.headline,
        "description": ev.plain_summary,
        "datePublished": ev.date,
        "articleSection": ev.category,
        "mainEntityOfPage": {
            "@type": "WebPage",
            "@id": format!("https://mevzuattakvimi.sodonetwork.com/karar/{}/", ev.id)
        },
        "author": {
            "@type": "Organization",
            "name": ev.official_source
        },
        "publisher": {
            "@type": "Organization",
            "name": "TR Mevzuat & Resmi Evrak Takvimi"
        }
    });
    if is_safe_https_url(&ev.source_url) {
        article_json["isBasedOn"] = serde_json::Value::String(ev.source_url.clone());
    }
    let safe_article_json = escape_script_json(
        &serde_json::to_string(&article_json).expect("NewsArticle JSON serialize hatasi"),
    );

    let topbar = render_portal_topbar("../../", "&larr; İnteraktif Panele Dön");

    format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><meta name=\"theme-color\" content=\"#0f172a\"><title>{headline} ({date}) — Ekonomi &amp; Karar Hafızası</title><meta name=\"description\" content=\"{summary}\"><link rel=\"canonical\" href=\"https://mevzuattakvimi.sodonetwork.com/karar/{id}/\"><style>{css}</style><script type=\"application/ld+json\">{article_json}</script></head><body>{topbar}<main class=\"wrap\"><nav class=\"nav\" aria-label=\"Breadcrumb\"><a href=\"../../\">Ana Portal</a> &rsaquo; <a href=\"../../hafiza/\">Ekonomi &amp; Karar Hafızası</a> &rsaquo; <span>{headline}</span></nav><header class=\"card hero-card\"><div class=\"meta\">{pinned}<span class=\"badge badge-inst\">{date}</span><span class=\"badge badge-freq\">{category}</span><span class=\"badge {impact_cls}\">{impact_label}</span></div><h1>{headline}</h1><div class=\"actions-row\">{source_btn}<a class=\"btn btn-secondary\" href=\"../../hafiza/\">&larr; Karar Hafızasına Dön</a></div></header><section class=\"card\"><h2>Ne Oldu?</h2><p class=\"lead\">{summary}</p><div class=\"info-grid\"><div class=\"info-box\"><span class=\"info-label\">Resmi Kaynak</span><p class=\"info-val\">{source}</p></div><div class=\"info-box\"><span class=\"info-label\">Karar Tarihi</span><p class=\"info-val num-cell\">{date}</p></div></div></section><section class=\"card\"><h2>Kimi Etkiler?</h2><p class=\"section-sub\">Bu düzenleme veya karardan doğrudan etkilenen mükellef ve sektör grupları.</p><div class=\"chips\">{affected}</div></section>{macro_section}</main><footer class=\"site-footer\">TR Mevzuat &amp; Resmi Evrak Takvimi · Bilgilendirme amaçlıdır, resmi tebligat yerine geçmez.</footer></body></html>",
        headline = safe_headline,
        date = safe_date,
        summary = safe_summary,
        id = safe_id,
        css = render_shared_css(),
        article_json = safe_article_json,
        topbar = topbar,
        pinned = pinned_badge,
        category = safe_category,
        impact_cls = impact_cls,
        impact_label = impact_label,
        source_btn = source_btn,
        source = safe_source,
        affected = affected_badges,
        macro_section = macro_section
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

    let timeline_raw =
        fs::read_to_string("data/timeline.json").expect("data/timeline.json okunamadi");
    let timeline: Vec<TimelineEvent> =
        serde_json::from_str(&timeline_raw).expect("data/timeline.json parse hatasi");

    let market_raw =
        fs::read_to_string("data/market_snapshot.json").expect("data/market_snapshot.json okunamadi");
    let market: MarketSnapshot =
        serde_json::from_str(&market_raw).expect("data/market_snapshot.json parse hatasi");

    let market_history_raw =
        fs::read_to_string("data/market_history.json").expect("data/market_history.json okunamadi");
    let market_history: Vec<MarketHistoryPoint> =
        serde_json::from_str(&market_history_raw).expect("data/market_history.json parse hatasi");

    fs::create_dir_all("public/sektor").expect("public/sektor dizini olusturulamadi");
    fs::create_dir_all("public/yukumluluk").expect("public/yukumluluk dizini olusturulamadi");
    fs::create_dir_all("public/hafiza").expect("public/hafiza dizini olusturulamadi");
    fs::create_dir_all("public/karar").expect("public/karar dizini olusturulamadi");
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
    fs::copy("data/timeline.json", "public/data/timeline.json")
        .expect("data/timeline.json public/data/ altina kopyalanamadi");
    fs::copy("data/market_snapshot.json", "public/data/market_snapshot.json")
        .expect("data/market_snapshot.json public/data/ altina kopyalanamadi");
    fs::copy("data/market_history.json", "public/data/market_history.json")
        .expect("data/market_history.json public/data/ altina kopyalanamadi");
    if std::path::Path::new("data/system_health.json").exists() {
        fs::copy("data/system_health.json", "public/data/system_health.json")
            .expect("data/system_health.json public/data/ altina kopyalanamadi");
    }
    println!("99 Yillik Tatil Verisi ve JSON veri setleri public/data/ altina uretildi.");

    // 2. Build public/index.html with embedded rules, sectors, overrides, timeline & market JSON
    let site_template = fs::read_to_string("site/index.html")
        .expect("site/index.html bulunamadi veya okunamadi; SEO derlemesi icin kaynak sablon gereklidir");
    let index_html = inject_embedded_data(
        &site_template,
        &rules,
        &sectors,
        &overrides,
        &timeline,
        &market,
        &market_history,
    );
    fs::write("public/index.html", index_html).expect("public/index.html yazilamadi");

    // 3. Build static SEO pages per sector, rule detail pages, memory archive, decision pages, live .ics feeds and sitemap/robots
    let now = Utc::now();
    let ref_year = now.year().max(2026);
    let dtstamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    let mut sitemap = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    sitemap.push_str(
        "  <url><loc>https://mevzuattakvimi.sodonetwork.com/</loc><priority>1.0</priority></url>\n",
    );
    sitemap.push_str(
        "  <url><loc>https://mevzuattakvimi.sodonetwork.com/hafiza/</loc><priority>0.9</priority></url>\n",
    );

    let archive_html = render_memory_archive_page(&timeline, &market);
    fs::write("public/hafiza/index.html", archive_html)
        .expect("public/hafiza/index.html yazilamadi");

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

    for ev in &timeline {
        assert!(
            is_valid_slug(&ev.id, false),
            "Gecersiz karar id slug: {}",
            ev.id
        );
        let decision_dir = format!("public/karar/{}", ev.id);
        fs::create_dir_all(&decision_dir).expect("karar dizini olusturulamadi");

        let decision_html = render_decision_page(ev);
        fs::write(format!("{}/index.html", decision_dir), decision_html)
            .expect("karar index.html yazilamadi");

        sitemap.push_str(&format!(
            "  <url><loc>https://mevzuattakvimi.sodonetwork.com/karar/{}/</loc><priority>0.7</priority></url>\n",
            escape_html(&ev.id)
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
        "SEO sektor/kural/karar sayfalari ({} karar), {} adet .ics takvim akisi, public/index.html ve sitemap.xml basariyla uretildi.",
        timeline.len(),
        sectors.len() * company_types.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tr_compliance_engine::{
        DeadlineOverride, MacroContext, MacroIndicator, MarketQuote, RuleFilter,
    };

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

    fn sample_timeline_event(headline: &str, summary: &str, source_url: &str) -> TimelineEvent {
        TimelineEvent {
            id: "karar-test-2026".to_string(),
            date: "2026-04-15".to_string(),
            category: "Vergi".to_string(),
            headline: headline.to_string(),
            plain_summary: summary.to_string(),
            who_is_affected: vec![
                "Limited Şirketler".to_string(),
                "E-Ticaret İşletmeleri".to_string(),
            ],
            impact: "high".to_string(),
            pinned: true,
            macro_context: Some(MacroContext {
                usd_try: Some(38.4521),
                gram_gold_try: Some(3945.5),
                policy_rate: Some("%46.00".to_string()),
            }),
            official_source: "T.C. Resmi Gazete".to_string(),
            source_url: source_url.to_string(),
        }
    }

    fn sample_market_snapshot(note: &str) -> MarketSnapshot {
        MarketSnapshot {
            updated_at: "2026-04-15T12:00:00Z".to_string(),
            tcmb_date: "2026-04-15".to_string(),
            currencies: vec![MarketQuote {
                code: "USD/TRY".to_string(),
                name: "ABD Doları".to_string(),
                unit: "₺".to_string(),
                buy: Some(38.4),
                sell: 38.45,
                change_pct: Some(0.25),
                source: "TCMB".to_string(),
            }],
            commodities: vec![MarketQuote {
                code: "GAU".to_string(),
                name: "Gram Altın".to_string(),
                unit: "₺".to_string(),
                buy: None,
                sell: 3945.5,
                change_pct: Some(-0.15),
                source: "Piyasa".to_string(),
            }],
            macro_indicators: vec![MacroIndicator {
                id: "policy-rate".to_string(),
                label: "Politika Faizi".to_string(),
                value: "%46.00".to_string(),
                plain_note: note.to_string(),
                updated_at: "2026-04-15".to_string(),
                source: "TCMB".to_string(),
            }],
        }
    }

    #[test]
    fn test_inject_embedded_data_escapes_script_breakout() {
        let template = "<script>const R = /*__EMBEDDED_RULES_JSON__*/[]; const S = /*__EMBEDDED_SECTORS_JSON__*/[]; const O = /*__EMBEDDED_OVERRIDES_JSON__*/{}; const T = /*__EMBEDDED_TIMELINE_JSON__*/[]; const M = /*__EMBEDDED_MARKET_JSON__*/{}; const H = /*__EMBEDDED_MARKET_HISTORY_JSON__*/[];</script>";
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
        let timeline = vec![sample_timeline_event(
            "Karar </script><script>alert(9)</script>",
            "Özet <!-- yorum </script>",
            "https://www.resmigazete.gov.tr",
        )];
        let market = sample_market_snapshot("Makro </script><!--not");
        let market_history = vec![MarketHistoryPoint {
            date: "2026-04-15</script>".to_string(),
            usd_try: 38.45,
            eur_try: 41.2,
            gbp_try: 48.1,
            xau_usd: 3180.0,
            gram_gold_try: 3945.5,
            gram_silver_try: 42.3,
        }];

        let output = inject_embedded_data(
            template,
            &rules,
            &sectors,
            &overrides,
            &timeline,
            &market,
            &market_history,
        );
        assert!(!output.contains("/*__EMBEDDED_RULES_JSON__*/[]"));
        assert!(!output.contains("/*__EMBEDDED_SECTORS_JSON__*/[]"));
        assert!(!output.contains("/*__EMBEDDED_OVERRIDES_JSON__*/{}"));
        assert!(!output.contains("/*__EMBEDDED_TIMELINE_JSON__*/[]"));
        assert!(!output.contains("/*__EMBEDDED_MARKET_JSON__*/{}"));
        assert!(!output.contains("/*__EMBEDDED_MARKET_HISTORY_JSON__*/[]"));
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

    #[test]
    fn test_render_decision_page_escapes_xss_and_has_jsonld() {
        let mut ev = sample_timeline_event(
            "TCMB'den Yeni Karar </script><script>alert(1)</script>",
            "Sade Türkçe 'özet' <img src=x onerror=alert(2)> </script>",
            "javascript:alert(1)",
        );
        ev.who_is_affected = vec!["KOBİ'ler <script>alert(3)</script>".to_string()];
        ev.official_source = "TCMB <script>alert(4)</script>".to_string();

        let html = render_decision_page(&ev);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("<script>alert(3)</script>"));
        assert!(!html.contains("<script>alert(4)</script>"));
        assert!(!html.contains("javascript:alert(1)"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("TCMB&#39;den Yeni Karar"));
        assert!(html.contains("Sade Türkçe &#39;özet&#39;"));
        assert!(html.contains("KOBİ&#39;ler"));
        assert!(html.contains("href=\"../../\""));
        assert!(html.contains("href=\"../../hafiza/\""));
        assert!(html.contains("Ne Oldu?"));
        assert!(html.contains("Kimi Etkiler?"));
        assert!(html.contains("38.4521"));
        assert!(html.contains("3945.50"));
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
        assert_eq!(ld_value["@type"], "NewsArticle");
        assert_eq!(ld_value["headline"], ev.headline);
        assert_eq!(ld_value["datePublished"], "2026-04-15");
        assert!(ld_value.get("isBasedOn").is_none());

        // Safe HTTPS URL should appear as link and isBasedOn
        let safe_ev = sample_timeline_event(
            "Güvenli Karar",
            "Normal özet",
            "https://www.resmigazete.gov.tr",
        );
        let safe_html = render_decision_page(&safe_ev);
        assert!(safe_html.contains("href=\"https://www.resmigazete.gov.tr\""));
    }

    #[test]
    fn test_render_memory_archive_page_escapes_xss_and_links() {
        let timeline = vec![sample_timeline_event(
            "Arşiv Kararı'1 <script>alert(1)</script>",
            "Arşiv özeti <!-- test",
            "https://www.resmigazete.gov.tr",
        )];
        let market = sample_market_snapshot("Not <script>alert(2)</script>");

        let html = render_memory_archive_page(&timeline, &market);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("<script>alert(2)</script>"));
        assert!(html.contains("Arşiv Kararı&#39;1"));
        assert!(html.contains("href=\"../\""));
        assert!(html.contains("href=\"../karar/karar-test-2026/\""));
        assert!(html.contains("USD/TRY"));
    }
}

