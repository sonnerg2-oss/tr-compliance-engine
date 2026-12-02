use std::fs;
use tr_compliance_engine::{CenturyHolidayEngine, ComplianceRule};

fn main() {
    let raw = fs::read_to_string("data/rules.json").expect("rules.json okunamadi");
    let rules: Vec<ComplianceRule> = serde_json::from_str(&raw).expect("JSON parse hatasi");

    fs::create_dir_all("public/sektor").unwrap();
    fs::create_dir_all("public/data").unwrap();

    // 1. Generate holidays.json (2026–2125) with manual overrides
    let engine = CenturyHolidayEngine::from_overrides_file("data/overrides.json");
    let all_holidays = engine.get_all_holidays_in_range(2026, 2125);
    let holidays_json = serde_json::to_string_pretty(&all_holidays).unwrap();
    fs::write("public/data/holidays.json", holidays_json).expect("holidays.json yazilamadi");
    println!("99 Yillik Tatil Verisi (public/data/holidays.json) uretildi.");

    let sectors = [
        ("hizmet", "Hizmet ve Yazilim Sektoru"),
        ("eticaret", "E-Ticaret Sektoru"),
        ("uretim", "Sanayi ve Uretim Sektoru"),
        ("insaat", "Insaat ve Taahhut Sektoru"),
        ("gida", "Gida ve Tarim Sektoru"),
        ("saglik", "Saglik ve Medikal Sektoru"),
        ("lojistik", "Lojistik ve Tasimacilik Sektoru"),
        ("turizm", "Turizm ve Konaklama Sektoru"),
        ("danismanlik", "Mali Musavirlik ve Finans Sektoru"),
        ("otomotiv", "Otomotiv ve Galeri Sektoru"),
    ];

    let mut sitemap = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    sitemap.push_str("  <url><loc>https://mevzuattakvimi.sodonetwork.com/</loc><priority>1.0</priority></url>\n");

    for (slug, name) in sectors {
        let sector_dir = format!("public/sektor/{}", slug);
        fs::create_dir_all(&sector_dir).unwrap();

        let relevant: Vec<&ComplianceRule> = rules
            .iter()
            .filter(|r| match &r.filters.sectors {
                None => true,
                Some(s) => s.iter().any(|x| x == slug),
            })
            .collect();

        let mut list_html = String::new();
        for r in relevant {
            list_html.push_str(&format!(
                "<li><strong>{}</strong> - {} (Son Gun: Her ilgili ayin {}. gunu) - <a href=\"{}\">Resmi Portal</a></li>\n",
                r.title, r.institution, r.deadline_day, r.portal_url
            ));
        }

        let page_html = format!(
            "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"UTF-8\"><title>{} Resmi Evrak ve Mevzuat Takvimi</title><meta name=\"description\" content=\"{} icin aylik, uc aylik ve yillik resmi beyanname ve bakanlik yukumlulukleri.\"></head><body><h1>{} Resmi Yukumlulukler Kontrol Listesi</h1><p><a href=\"../../\">&larr; Interaktif Takvim Paneline Don</a></p><ul>{}</ul></body></html>",
            name, name, name, list_html
        );

        fs::write(format!("{}/index.html", sector_dir), page_html).unwrap();
        sitemap.push_str(&format!(
            "  <url><loc>https://mevzuattakvimi.sodonetwork.com/sektor/{}/</loc><priority>0.8</priority></url>\n",
            slug
        ));
    }

    sitemap.push_str("</urlset>\n");
    fs::write("public/sitemap.xml", sitemap).unwrap();
    fs::write("public/robots.txt", "User-agent: *\nAllow: /\nSitemap: https://mevzuattakvimi.sodonetwork.com/sitemap.xml\n").unwrap();
    println!("SEO sayfalari ve sitemap.xml basariyla uretildi.");
}
