use chrono::Utc;
use reqwest::{
    header::{HeaderMap, HeaderValue, ACCEPT_LANGUAGE},
    Client,
};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    time::Duration,
};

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
}

#[derive(Debug, Serialize)]
struct AlertReport {
    generated_at: String,
    total_signals: usize,
    official_action_required: bool,
    signals: Vec<DetectedSignal>,
    audit_results: Vec<SourceAuditResult>,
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
        };
    }

    let mut target_url = source.url.clone();
    let mut err_detail = String::new();
    let response = match client.get(&target_url).send().await {
        Ok(resp) if resp.status().is_success() => Some(resp),
        Ok(resp) => {
            err_detail = format!("HTTP {}", resp.status().as_u16());
            None
        }
        Err(err) => {
            err_detail = describe_reqwest_error(&err);
            None
        }
    };

    let response = if response.is_some() {
        response
    } else if let Some(ref fb) = source.fallback_url {
        let primary_err = err_detail.clone();
        target_url = fb.clone();
        match client.get(fb).send().await {
            Ok(resp) if resp.status().is_success() => Some(resp),
            Ok(resp) => {
                err_detail = format!("birincil: {}, yedek: HTTP {}", primary_err, resp.status().as_u16());
                None
            }
            Err(err) => {
                err_detail = format!("birincil: {}, yedek: {}", primary_err, describe_reqwest_error(&err));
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

    let official_action_required = all_signals.iter().any(|s| s.can_modify_deadlines);
    let report = AlertReport {
        generated_at: Utc::now().to_rfc3339(),
        total_signals: all_signals.len(),
        official_action_required,
        signals: all_signals,
        audit_results,
    };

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
        }
    }

    println!(
        "\nTarama ve Denetim Tamamlandı: {} kaynak kontrol edildi, {} sinyal bulundu.",
        report.audit_results.len(),
        report.total_signals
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
}
