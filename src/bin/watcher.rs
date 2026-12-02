use chrono::Utc;
use reqwest::Client;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, time::Duration};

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

fn extract_clean_lines(raw_body: &str, is_rss: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let doc = if is_rss {
        Html::parse_fragment(raw_body)
    } else {
        Html::parse_document(raw_body)
    };

    let selector_str = if is_rss {
        "title, description"
    } else {
        "a, h1, h2, h3, h4, li, td"
    };

    if let Ok(selector) = Selector::parse(selector_str) {
        for el in doc.select(&selector) {
            let text: String = el.text().collect::<Vec<_>>().join(" ");
            let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized.len() >= 15 && normalized.len() <= 320 {
                lines.push(normalized);
            }
        }
    }
    lines
}

fn to_tr_lowercase(s: &str) -> String {
    s.replace('İ', "i").replace('I', "ı").to_lowercase()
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
    let response = match client.get(&target_url).send().await {
        Ok(resp) if resp.status().is_success() => Some(resp),
        _ => {
            if let Some(ref fb) = source.fallback_url {
                target_url = fb.clone();
                client.get(fb).send().await.ok()
            } else {
                None
            }
        }
    };

    let Some(resp) = response else {
        eprintln!("[UYARI] Kaynağa erişilemedi: {} ({})", source.name, target_url);
        return SourceAuditResult {
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            source_url: target_url,
            status: "Erişim Başarısız".to_string(),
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

    let is_rss = source.source_type == "rss";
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
                tier_badge, s.source_name, s.source_url, s.category, s.matched_keyword, s.snippet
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
            a.source_name, a.source_url, a.source_url, a.status, a.total_lines_read, sample
        ));
    }

    md
}

#[tokio::main]
async fn main() {
    let config_raw = fs::read_to_string("data/sources.json").expect("data/sources.json okunamadı");
    let config: SourcesConfig = serde_json::from_str(&config_raw).expect("sources.json format hatası");

    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("TR-Compliance-Engine-Watcher/1.0")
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
    println!(
        "\nTarama ve Denetim Tamamlandı: {} kaynak kontrol edildi, {} sinyal bulundu.",
        report.audit_results.len(),
        report.total_signals
    );
}
