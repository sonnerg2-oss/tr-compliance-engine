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

#[derive(Debug, Serialize, Deserialize, PartialEq)]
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

#[derive(Debug, Serialize)]
struct AlertReport {
    generated_at: String,
    total_signals: usize,
    official_action_required: bool,
    signals: Vec<DetectedSignal>,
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
) -> Vec<DetectedSignal> {
    if source.source_type == "rust_crate" {
        return Vec::new();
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
        eprintln!("[UYARI] Kaynaga erisilemedi: {} ({})", source.name, target_url);
        return Vec::new();
    };

    let Ok(body) = resp.text().await else {
        return Vec::new();
    };

    let is_rss = source.source_type == "rss";
    let lines = extract_clean_lines(&body, is_rss);
    let mut signals = Vec::new();

    for line in lines {
        let lower_line = to_tr_lowercase(&line);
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
    signals
}

fn build_markdown_report(report: &AlertReport) -> String {
    let mut md = String::from("## Otonom Mevzuat ve Takvim Tarama Raporu\n\n");
    md.push_str(&format!("- **Tarama Zamani (UTC):** `{}`\n", report.generated_at));
    md.push_str(&format!("- **Tespit Edilen Sinyal Sayisi:** `{}`\n\n", report.total_signals));

    if report.official_action_required {
        md.push_str("> **DIKKAT (Birincil Resmi Kaynak):** Resmi kurum duyurularinda sure veya kural degisikligi sinyali yakalandi.\n\n");
    } else {
        md.push_str("> **BILGI (Erken Uyari):** Sadece haber portallari veya meslek odalarinda sinyal tespit edildi.\n\n");
    }

    md.push_str("| Guven Katmani | Kaynak | Kategori | Anahtar Kelime | Yakalanan Baslik / Duyuru |\n");
    md.push_str("| :--- | :--- | :--- | :--- | :--- |\n");

    for s in &report.signals {
        let tier_badge = if s.can_modify_deadlines { "RESMI (Kesin)" } else { "ERKEN UYARI" };
        md.push_str(&format!(
            "| **{}** | [{}]({}) | `{}` | `{}` | {} |\n",
            tier_badge, s.source_name, s.source_url, s.category, s.matched_keyword, s.snippet
        ));
    }
    md
}

#[tokio::main]
async fn main() {
    let config_raw = fs::read_to_string("data/sources.json").expect("data/sources.json okunamadi");
    let config: SourcesConfig = serde_json::from_str(&config_raw).expect("sources.json format hatasi");

    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("TR-Compliance-Engine-Watcher/1.0")
        .build()
        .expect("HTTP istemcisi olusturulamadi");

    let mut tasks = Vec::new();
    for source in config.sources {
        let client_clone = client.clone();
        let keywords_clone = config.trigger_keywords.clone();
        tasks.push(tokio::spawn(async move {
            println!("Taraniyor: {} ...", source.name);
            scan_source(&client_clone, &source, &keywords_clone).await
        }));
    }

    let mut all_signals = Vec::new();
    for task in tasks {
        if let Ok(found) = task.await {
            all_signals.extend(found);
        }
    }

    if all_signals.is_empty() {
        println!("Yeni bir mevzuat veya sure degisikligi sinyali bulunamadi.");
        return;
    }

    let official_action_required = all_signals.iter().any(|s| s.can_modify_deadlines);
    let report = AlertReport {
        generated_at: Utc::now().to_rfc3339(),
        total_signals: all_signals.len(),
        official_action_required,
        signals: all_signals,
    };

    fs::write("data/pending_alerts.json", serde_json::to_string_pretty(&report).unwrap()).unwrap();
    fs::write("PR_REPORT.md", build_markdown_report(&report)).unwrap();
    println!("Tarama tamamlandi: {} sinyal bulundu.", report.total_signals);
}
