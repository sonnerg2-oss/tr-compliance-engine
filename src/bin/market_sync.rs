use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT_LANGUAGE};
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::time::Duration;
use tr_compliance_engine::{MacroIndicator, MarketHistoryPoint, MarketQuote, MarketSnapshot};

const TROY_OUNCE_GRAMS: f64 = 31.1034768;
const TCMB_TODAY_URL: &str = "https://www.tcmb.gov.tr/kurlar/today.xml";
const FRANKFURTER_URL: &str = "https://api.frankfurter.app/latest?from=USD&to=TRY,EUR,GBP";
const GOLD_API_XAU_URL: &str = "https://api.gold-api.com/price/XAU";
const GOLD_API_XAG_URL: &str = "https://api.gold-api.com/price/XAG";
const SNAPSHOT_PATH: &str = "data/market_snapshot.json";
const HISTORY_PATH: &str = "data/market_history.json";
const MAX_HISTORY_DAYS: usize = 365;
const MAX_DAILY_DRIFT_PCT: f64 = 25.0;
const HTTP_RETRY_ATTEMPTS: u32 = 2;

#[derive(Debug, Clone, PartialEq)]
struct TcmbCurrencyRate {
    buy: Option<f64>,
    sell: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct TcmbParsedData {
    tcmb_date: String,
    rates: HashMap<String, TcmbCurrencyRate>,
}

struct ExistingQuote {
    buy: Option<f64>,
    sell: f64,
    change_pct: Option<f64>,
    source: String,
}

struct ResolvedRate {
    buy: Option<f64>,
    sell: f64,
    source: String,
    fallback_change_pct: Option<f64>,
}

fn round2(val: f64) -> f64 {
    if !val.is_finite() {
        return 0.0;
    }
    (val * 100.0).round() / 100.0
}

fn round4(val: f64) -> f64 {
    if !val.is_finite() {
        return 0.0;
    }
    (val * 10000.0).round() / 10000.0
}

fn compute_gram_try(ounce_usd: f64, usd_sell: f64) -> f64 {
    round2((ounce_usd / TROY_OUNCE_GRAMS) * usd_sell)
}

fn compute_change_pct(new_val: f64, prev_val: Option<f64>) -> Option<f64> {
    let prev = prev_val?;
    if !prev.is_finite() || !new_val.is_finite() || prev <= 0.0 {
        return None;
    }
    Some(round2(((new_val - prev) / prev) * 100.0))
}

fn is_anomalous_change(new_val: f64, prev_val: Option<f64>) -> bool {
    if !new_val.is_finite() || new_val <= 0.0 {
        return true;
    }
    if let Some(prev) = prev_val {
        if prev.is_finite() && prev > 0.0 {
            let drift_pct = ((new_val - prev).abs() / prev) * 100.0;
            return drift_pct > MAX_DAILY_DRIFT_PCT;
        }
    }
    false
}

async fn get_with_retry(client: &Client, url: &str, label: &str) -> Option<reqwest::Response> {
    for attempt in 1..=HTTP_RETRY_ATTEMPTS {
        match client.get(url).send().await {
            Ok(r) if r.status().is_success() => return Some(r),
            Ok(r) => {
                eprintln!(
                    "[UYARI] {} HTTP {} (deneme {}/{})",
                    label,
                    r.status().as_u16(),
                    attempt,
                    HTTP_RETRY_ATTEMPTS
                );
            }
            Err(e) => {
                eprintln!(
                    "[UYARI] {} bağlantı hatası (deneme {}/{}): {}",
                    label, attempt, HTTP_RETRY_ATTEMPTS, e
                );
            }
        }
        if attempt < HTTP_RETRY_ATTEMPTS {
            tokio::time::sleep(Duration::from_millis(600 * attempt as u64)).await;
        }
    }
    None
}

fn extract_xml_attr(tag_header: &str, attr_name: &str) -> Option<String> {
    let bytes = tag_header.as_bytes();
    let mut search_from = 0;

    while search_from < tag_header.len() {
        let rel = tag_header[search_from..].find(attr_name)?;
        let start = search_from + rel;
        let after_name = start + attr_name.len();

        let prev_ok = start == 0 || bytes[start - 1].is_ascii_whitespace();
        if !prev_ok {
            search_from = after_name;
            continue;
        }

        let mut idx = after_name;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() || bytes[idx] != b'=' {
            search_from = after_name;
            continue;
        }
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() || (bytes[idx] != b'"' && bytes[idx] != b'\'') {
            search_from = after_name;
            continue;
        }
        let quote = bytes[idx] as char;
        let val_start = idx + 1;
        let rel_end = tag_header[val_start..].find(quote)?;
        let val_end = val_start + rel_end;
        return Some(tag_header[val_start..val_end].trim().to_string());
    }

    None
}

fn extract_inner_tag_text(block: &str, tag_name: &str) -> Option<String> {
    let open_prefix = format!("<{}", tag_name);
    let close_tag = format!("</{}>", tag_name);
    let bytes = block.as_bytes();
    let mut search_from = 0;

    while search_from < block.len() {
        let rel = block[search_from..].find(&open_prefix)?;
        let start = search_from + rel;
        let after_name = start + open_prefix.len();

        let next_b = bytes.get(after_name).copied();
        let boundary_ok = matches!(next_b, Some(b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n'));
        if !boundary_ok {
            search_from = after_name;
            continue;
        }

        let rel_gt = block[after_name..].find('>')?;
        let gt_idx = after_name + rel_gt;
        if gt_idx > after_name && bytes[gt_idx - 1] == b'/' {
            search_from = gt_idx + 1;
            continue;
        }

        let content_start = gt_idx + 1;
        let rel_close = block[content_start..].find(&close_tag)?;
        let content_end = content_start + rel_close;
        return Some(block[content_start..content_end].trim().to_string());
    }

    None
}

fn parse_positive_f64(raw: Option<String>) -> Option<f64> {
    let text = raw?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.replace(',', ".");
    let val = normalized.parse::<f64>().ok()?;
    if val.is_finite() && val > 0.0 {
        Some(val)
    } else {
        None
    }
}

fn parse_tcmb_xml(xml: &str) -> Option<TcmbParsedData> {
    let mut tcmb_date = String::new();
    if let Some(td_start) = xml.find("<Tarih_Date") {
        if let Some(rel_gt) = xml[td_start..].find('>') {
            let td_header = &xml[td_start..td_start + rel_gt];
            if let Some(tarih) =
                extract_xml_attr(td_header, "Tarih").or_else(|| extract_xml_attr(td_header, "Date"))
            {
                tcmb_date = tarih;
            }
        }
    }

    let mut rates = HashMap::new();
    let bytes = xml.as_bytes();
    let mut pos = 0;

    while pos < xml.len() {
        let Some(rel_start) = xml[pos..].find("<Currency") else {
            break;
        };
        let start = pos + rel_start;
        let after_tag = start + "<Currency".len();
        let next_b = bytes.get(after_tag).copied();
        if !matches!(next_b, Some(b'>' | b' ' | b'\t' | b'\r' | b'\n')) {
            pos = after_tag;
            continue;
        }

        let Some(rel_gt) = xml[after_tag..].find('>') else {
            break;
        };
        let gt_idx = after_tag + rel_gt;
        if gt_idx > after_tag && bytes[gt_idx - 1] == b'/' {
            pos = gt_idx + 1;
            continue;
        }

        let open_header = &xml[start..gt_idx];
        let body_start = gt_idx + 1;
        let Some(rel_close) = xml[body_start..].find("</Currency>") else {
            break;
        };
        let body_end = body_start + rel_close;
        let block = &xml[body_start..body_end];
        pos = body_end + "</Currency>".len();

        let Some(code) = extract_xml_attr(open_header, "CurrencyCode")
            .or_else(|| extract_xml_attr(open_header, "Kod"))
        else {
            continue;
        };

        let unit = parse_positive_f64(extract_inner_tag_text(block, "Unit")).unwrap_or(1.0);
        let buy = parse_positive_f64(extract_inner_tag_text(block, "ForexBuying"))
            .map(|v| round4(v / unit));
        let Some(sell) = parse_positive_f64(extract_inner_tag_text(block, "ForexSelling"))
            .map(|v| round4(v / unit))
        else {
            continue;
        };

        rates.insert(code, TcmbCurrencyRate { buy, sell });
    }

    if rates.is_empty() {
        None
    } else {
        Some(TcmbParsedData { tcmb_date, rates })
    }
}

async fn fetch_tcmb(client: &Client) -> Option<TcmbParsedData> {
    let resp = get_with_retry(client, TCMB_TODAY_URL, "TCMB").await?;

    let Ok(xml) = resp.text().await else {
        eprintln!("[UYARI] TCMB yanıtı okunamadı");
        return None;
    };

    let parsed = parse_tcmb_xml(&xml);
    if parsed.is_none() {
        eprintln!("[UYARI] TCMB XML ayrıştırılamadı");
    }
    parsed
}

async fn fetch_frankfurter(client: &Client) -> Option<(String, HashMap<String, f64>)> {
    let resp = get_with_retry(client, FRANKFURTER_URL, "Frankfurter").await?;

    let Ok(body) = resp.text().await else {
        eprintln!("[UYARI] Frankfurter yanıtı okunamadı");
        return None;
    };

    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        eprintln!("[UYARI] Frankfurter JSON geçersiz");
        return None;
    };

    let date_str = json
        .get("date")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let rates_obj = json.get("rates")?;
    let try_per_usd = rates_obj
        .get("TRY")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)?;

    let mut out = HashMap::new();
    out.insert("USD".to_string(), round4(try_per_usd));

    if let Some(eur_per_usd) = rates_obj
        .get("EUR")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        out.insert("EUR".to_string(), round4(try_per_usd / eur_per_usd));
    }
    if let Some(gbp_per_usd) = rates_obj
        .get("GBP")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        out.insert("GBP".to_string(), round4(try_per_usd / gbp_per_usd));
    }

    Some((date_str, out))
}

async fn fetch_metal_price(client: &Client, url: &str, symbol: &str) -> Option<f64> {
    let resp = get_with_retry(client, url, symbol).await?;

    let Ok(body) = resp.text().await else {
        eprintln!("[UYARI] {} yanıtı okunamadı", symbol);
        return None;
    };

    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        eprintln!("[UYARI] {} JSON geçersiz", symbol);
        return None;
    };

    json.get("price")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn resolve_currency(
    code: &str,
    tcmb: Option<&TcmbParsedData>,
    frankfurter: Option<&HashMap<String, f64>>,
    prev: &HashMap<String, ExistingQuote>,
) -> Option<ResolvedRate> {
    let prev_sell = prev.get(code).map(|old| old.sell);
    if let Some(rate) = tcmb.and_then(|t| t.rates.get(code)) {
        if !is_anomalous_change(rate.sell, prev_sell) {
            return Some(ResolvedRate {
                buy: rate.buy,
                sell: rate.sell,
                source: "TCMB".to_string(),
                fallback_change_pct: None,
            });
        }
        eprintln!(
            "[ANOMALİ KALKANI] {} için TCMB değeri ({}) önceki değere ({:?}) göre >%{} sapma gösterdi; reddedildi.",
            code, rate.sell, prev_sell, MAX_DAILY_DRIFT_PCT
        );
    }
    if let Some(sell) = frankfurter.and_then(|f| f.get(code)).copied() {
        if !is_anomalous_change(sell, prev_sell) {
            return Some(ResolvedRate {
                buy: None,
                sell,
                source: "Frankfurter (ECB Yedek)".to_string(),
                fallback_change_pct: None,
            });
        }
        eprintln!(
            "[ANOMALİ KALKANI] {} için Frankfurter değeri ({}) reddedildi.",
            code, sell
        );
    }
    prev.get(code).map(|old| ResolvedRate {
        buy: old.buy,
        sell: old.sell,
        source: old.source.clone(),
        fallback_change_pct: old.change_pct,
    })
}

fn build_http_client() -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT_LANGUAGE,
        HeaderValue::from_static("tr-TR,tr;q=0.9,en;q=0.5"),
    );

    Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 TR-Compliance-Engine-MarketSync/1.0")
        .default_headers(headers)
        .build()
        .expect("HTTP istemcisi oluşturulamadı")
}

#[tokio::main]
async fn main() {
    let existing_snapshot: Option<MarketSnapshot> = fs::read_to_string(SNAPSHOT_PATH)
        .ok()
        .and_then(|raw| serde_json::from_str::<MarketSnapshot>(&raw).ok());

    let (prev_tcmb_date, prev_currencies, prev_commodities, preserved_macro_indicators) =
        match existing_snapshot {
            Some(snap) => {
                let mut cur_map = HashMap::new();
                for q in snap.currencies {
                    cur_map.insert(
                        q.code,
                        ExistingQuote {
                            buy: q.buy,
                            sell: q.sell,
                            change_pct: q.change_pct,
                            source: q.source,
                        },
                    );
                }
                let mut com_map = HashMap::new();
                for q in snap.commodities {
                    com_map.insert(
                        q.code,
                        ExistingQuote {
                            buy: q.buy,
                            sell: q.sell,
                            change_pct: q.change_pct,
                            source: q.source,
                        },
                    );
                }
                (snap.tcmb_date, cur_map, com_map, snap.macro_indicators)
            }
            None => (
                String::new(),
                HashMap::new(),
                HashMap::new(),
                Vec::<MacroIndicator>::new(),
            ),
        };

    let mut history: Vec<MarketHistoryPoint> = fs::read_to_string(HISTORY_PATH)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<MarketHistoryPoint>>(&raw).ok())
        .unwrap_or_default();

    let now_utc = Utc::now();
    let today_str = now_utc.format("%Y-%m-%d").to_string();
    let updated_at = now_utc.to_rfc3339();

    let client = build_http_client();
    let tcmb_data = fetch_tcmb(&client).await;

    let need_frankfurter = match &tcmb_data {
        None => true,
        Some(t) => {
            !t.rates.contains_key("USD")
                || !t.rates.contains_key("EUR")
                || !t.rates.contains_key("GBP")
        }
    };
    let frankfurter_data = if need_frankfurter {
        fetch_frankfurter(&client).await
    } else {
        None
    };

    let frankfurter_rates = frankfurter_data.as_ref().map(|(_, r)| r);
    let usd = resolve_currency("USD", tcmb_data.as_ref(), frankfurter_rates, &prev_currencies);
    let eur = resolve_currency("EUR", tcmb_data.as_ref(), frankfurter_rates, &prev_currencies);
    let gbp = resolve_currency("GBP", tcmb_data.as_ref(), frankfurter_rates, &prev_currencies);

    let tcmb_date = tcmb_data
        .as_ref()
        .map(|t| t.tcmb_date.clone())
        .filter(|d| !d.is_empty())
        .or_else(|| frankfurter_data.as_ref().map(|(d, _)| d.clone()).filter(|d| !d.is_empty()))
        .or_else(|| {
            if prev_tcmb_date.is_empty() {
                None
            } else {
                Some(prev_tcmb_date)
            }
        })
        .unwrap_or_else(|| now_utc.format("%d.%m.%Y").to_string());

    let (xau_live, xag_live) = tokio::join!(
        fetch_metal_price(&client, GOLD_API_XAU_URL, "XAU"),
        fetch_metal_price(&client, GOLD_API_XAG_URL, "XAG")
    );

    let prev_day_point = history
        .iter()
        .filter(|p| p.date.as_str() < today_str.as_str())
        .max_by(|a, b| a.date.cmp(&b.date));

    let prev_xau_sell = prev_commodities
        .get("XAU_USD")
        .or_else(|| prev_commodities.get("XAU"))
        .map(|q| q.sell);
    let xau_resolved = match xau_live.filter(|&p| !is_anomalous_change(p, prev_xau_sell)) {
        Some(price) => Some((round2(price), "Gold-API".to_string(), None)),
        None => {
            if let Some(bad) = xau_live {
                eprintln!(
                    "[ANOMALİ KALKANI] XAU_USD canlı değeri ({}) reddedildi; son sağlıklı değer korunuyor.",
                    bad
                );
            }
            prev_commodities
                .get("XAU_USD")
                .or_else(|| prev_commodities.get("XAU"))
                .map(|old| (old.sell, old.source.clone(), old.change_pct))
                .or_else(|| {
                    history
                        .last()
                        .filter(|h| h.xau_usd > 0.0)
                        .map(|h| (h.xau_usd, "Tarihsel Yedek".to_string(), None))
                })
        }
    };

    let prev_xag_sell = prev_commodities
        .get("XAG_USD")
        .or_else(|| prev_commodities.get("XAG"))
        .map(|q| q.sell);
    let xag_resolved = match xag_live.filter(|&p| !is_anomalous_change(p, prev_xag_sell)) {
        Some(price) => Some((round2(price), "Gold-API".to_string(), None)),
        None => {
            if let Some(bad) = xag_live {
                eprintln!(
                    "[ANOMALİ KALKANI] XAG_USD canlı değeri ({}) reddedildi; son sağlıklı değer korunuyor.",
                    bad
                );
            }
            prev_commodities
                .get("XAG_USD")
                .or_else(|| prev_commodities.get("XAG"))
                .map(|old| (old.sell, old.source.clone(), old.change_pct))
                .or_else(|| {
                    history.last().and_then(|h| {
                        if h.gram_silver_try > 0.0 && h.usd_try > 0.0 {
                            Some((
                                round2((h.gram_silver_try / h.usd_try) * TROY_OUNCE_GRAMS),
                                "Tarihsel Yedek".to_string(),
                                None,
                            ))
                        } else {
                            None
                        }
                    })
                })
        }
    };

    let mut currencies = Vec::new();
    for (code, name, resolved) in [
        ("USD", "Amerikan Doları", &usd),
        ("EUR", "Euro", &eur),
        ("GBP", "İngiliz Sterlini", &gbp),
    ] {
        if let Some(r) = resolved {
            let prev_val = prev_day_point.as_ref().map(|p| match code {
                "USD" => p.usd_try,
                "EUR" => p.eur_try,
                _ => p.gbp_try,
            });
            let change_pct = compute_change_pct(r.sell, prev_val).or(r.fallback_change_pct);
            currencies.push(MarketQuote {
                code: code.to_string(),
                name: name.to_string(),
                unit: "TL".to_string(),
                buy: r.buy,
                sell: r.sell,
                change_pct,
                source: r.source.clone(),
            });
        }
    }

    let usd_sell_opt = usd.as_ref().map(|u| u.sell);
    let gram_gold_try_opt = match (xau_resolved.as_ref(), usd_sell_opt) {
        (Some((xau_usd, _, _)), Some(usd_sell)) => Some(compute_gram_try(*xau_usd, usd_sell)),
        _ => prev_commodities.get("GRAM_ALTIN").map(|q| q.sell),
    };
    let gram_silver_try_opt = match (xag_resolved.as_ref(), usd_sell_opt) {
        (Some((xag_usd, _, _)), Some(usd_sell)) => Some(compute_gram_try(*xag_usd, usd_sell)),
        _ => prev_commodities.get("GRAM_GUMUS").map(|q| q.sell),
    };

    let mut commodities = Vec::new();
    if let Some((xau_usd, xau_src, xau_fb_pct)) = &xau_resolved {
        let change_pct =
            compute_change_pct(*xau_usd, prev_day_point.as_ref().map(|p| p.xau_usd))
                .or(*xau_fb_pct);
        commodities.push(MarketQuote {
            code: "XAU_USD".to_string(),
            name: "Ons Altın".to_string(),
            unit: "USD/Ons".to_string(),
            buy: None,
            sell: *xau_usd,
            change_pct,
            source: xau_src.clone(),
        });
    }
    if let Some((xag_usd, xag_src, xag_fb_pct)) = &xag_resolved {
        let prev_xag_usd = prev_day_point.as_ref().and_then(|p| {
            if p.gram_silver_try > 0.0 && p.usd_try > 0.0 {
                Some((p.gram_silver_try / p.usd_try) * TROY_OUNCE_GRAMS)
            } else {
                None
            }
        });
        let change_pct = compute_change_pct(*xag_usd, prev_xag_usd).or(*xag_fb_pct);
        commodities.push(MarketQuote {
            code: "XAG_USD".to_string(),
            name: "Ons Gümüş".to_string(),
            unit: "USD/Ons".to_string(),
            buy: None,
            sell: *xag_usd,
            change_pct,
            source: xag_src.clone(),
        });
    }
    if let Some(gram_gold_try) = gram_gold_try_opt {
        let prev_gold = prev_day_point.as_ref().map(|p| p.gram_gold_try);
        let fb_pct = prev_commodities
            .get("GRAM_ALTIN")
            .and_then(|q| q.change_pct);
        let change_pct = compute_change_pct(gram_gold_try, prev_gold).or(fb_pct);
        let source = match (&xau_resolved, &usd) {
            (Some((_, xau_src, _)), Some(u)) => format!("{} + {}", xau_src, u.source),
            _ => prev_commodities
                .get("GRAM_ALTIN")
                .map(|q| q.source.clone())
                .unwrap_or_else(|| "TCMB + Gold-API".to_string()),
        };
        commodities.push(MarketQuote {
            code: "GRAM_ALTIN".to_string(),
            name: "Gram Altın".to_string(),
            unit: "TL".to_string(),
            buy: None,
            sell: gram_gold_try,
            change_pct,
            source,
        });
    }
    if let Some(gram_silver_try) = gram_silver_try_opt {
        let prev_silver = prev_day_point.as_ref().map(|p| p.gram_silver_try);
        let fb_pct = prev_commodities
            .get("GRAM_GUMUS")
            .and_then(|q| q.change_pct);
        let change_pct = compute_change_pct(gram_silver_try, prev_silver).or(fb_pct);
        let source = match (&xag_resolved, &usd) {
            (Some((_, xag_src, _)), Some(u)) => format!("{} + {}", xag_src, u.source),
            _ => prev_commodities
                .get("GRAM_GUMUS")
                .map(|q| q.source.clone())
                .unwrap_or_else(|| "TCMB + Gold-API".to_string()),
        };
        commodities.push(MarketQuote {
            code: "GRAM_GUMUS".to_string(),
            name: "Gram Gümüş".to_string(),
            unit: "TL".to_string(),
            buy: None,
            sell: gram_silver_try,
            change_pct,
            source,
        });
    }

    if currencies.is_empty() && commodities.is_empty() {
        eprintln!("[HATA] Hiçbir piyasa verisi alınamadı ve yedek snapshot bulunamadı.");
        std::process::exit(1);
    }

    if let Err(e) = fs::create_dir_all("data") {
        eprintln!("[HATA] data dizini oluşturulamadı: {}", e);
        std::process::exit(1);
    }

    let mut macro_indicators = preserved_macro_indicators;
    for ind in &mut macro_indicators {
        if ind.id == "takvim-kapsam" {
            ind.updated_at = today_str.clone();
        }
    }

    let snapshot = MarketSnapshot {
        updated_at,
        tcmb_date,
        currencies,
        commodities,
        macro_indicators,
    };

    let snapshot_json = serde_json::to_string_pretty(&snapshot).expect("Snapshot JSON hatası");
    fs::write(SNAPSHOT_PATH, snapshot_json).expect("market_snapshot.json yazılamadı");

    if let (
        Some(u),
        Some(e),
        Some(g),
        Some((xau_usd, _, _)),
        Some(gram_gold_try),
        Some(gram_silver_try),
    ) = (
        usd.as_ref(),
        eur.as_ref(),
        gbp.as_ref(),
        xau_resolved.as_ref(),
        gram_gold_try_opt,
        gram_silver_try_opt,
    ) {
        let point = MarketHistoryPoint {
            date: today_str.clone(),
            usd_try: u.sell,
            eur_try: e.sell,
            gbp_try: g.sell,
            xau_usd: *xau_usd,
            gram_gold_try,
            gram_silver_try,
        };

        if let Some(existing) = history.iter_mut().find(|p| p.date == today_str) {
            *existing = point;
        } else {
            history.push(point);
        }

        history.sort_by(|a, b| a.date.cmp(&b.date));
        if history.len() > MAX_HISTORY_DAYS {
            let excess = history.len() - MAX_HISTORY_DAYS;
            history.drain(0..excess);
        }

        let history_json = serde_json::to_string_pretty(&history).expect("History JSON hatası");
        fs::write(HISTORY_PATH, history_json).expect("market_history.json yazılamadı");
    }

    println!(
        "Piyasa senkronizasyonu tamamlandı: {} döviz, {} emtia, {} geçmiş gün kaydı.",
        snapshot.currencies.len(),
        snapshot.commodities.len(),
        history.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tcmb_xml() {
        let sample_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Tarih_Date Tarih="04.12.2026" Date="12/04/2026" Bulten_No="2026/234">
    <Currency CrossOrder="0" Kod="USD" CurrencyCode="USD">
        <Unit>1</Unit>
        <Isim>ABD DOLARI</Isim>
        <CurrencyName>US DOLLAR</CurrencyName>
        <ForexBuying>34.5123</ForexBuying>
        <ForexSelling>34.5745</ForexSelling>
    </Currency>
    <Currency CrossOrder="9" Kod="EUR" CurrencyCode="EUR">
        <Unit>1</Unit>
        <Isim>EURO</Isim>
        <CurrencyName>EURO</CurrencyName>
        <ForexBuying>36.4100</ForexBuying>
        <ForexSelling>36.4755</ForexSelling>
    </Currency>
    <Currency CrossOrder="10" Kod="GBP" CurrencyCode="GBP">
        <Unit>1</Unit>
        <Isim>İNGİLİZ STERLİNİ</Isim>
        <CurrencyName>POUND STERLING</CurrencyName>
        <ForexBuying>43.8200</ForexBuying>
        <ForexSelling>44.0500</ForexSelling>
    </Currency>
    <Currency CrossOrder="11" Kod="JPY" CurrencyCode="JPY">
        <Unit>100</Unit>
        <Isim>JAPON YENİ</Isim>
        <ForexBuying>22.5000</ForexBuying>
        <ForexSelling>22.6500</ForexSelling>
    </Currency>
</Tarih_Date>"#;

        let parsed = parse_tcmb_xml(sample_xml).expect("TCMB XML ayrıştırılmalıydı");
        assert_eq!(parsed.tcmb_date, "04.12.2026");

        let usd = parsed.rates.get("USD").expect("USD bulunmalı");
        assert_eq!(usd.buy, Some(34.5123));
        assert_eq!(usd.sell, 34.5745);

        let eur = parsed.rates.get("EUR").expect("EUR bulunmalı");
        assert_eq!(eur.buy, Some(36.41));
        assert_eq!(eur.sell, 36.4755);

        let gbp = parsed.rates.get("GBP").expect("GBP bulunmalı");
        assert_eq!(gbp.buy, Some(43.82));
        assert_eq!(gbp.sell, 44.05);

        let jpy = parsed.rates.get("JPY").expect("JPY bulunmalı");
        assert_eq!(jpy.buy, Some(0.225));
        assert_eq!(jpy.sell, 0.2265);
    }

    #[test]
    fn test_compute_gram_and_change_pct() {
        // XAU = 2650.0 USD/oz, USD = 34.5745 -> (2650 / 31.1034768) * 34.5745 = 2945.729... -> 2945.73
        let gram_gold = compute_gram_try(2650.0, 34.5745);
        assert_eq!(gram_gold, 2945.73);

        // XAG = 31.1034768 USD/oz, USD = 34.50 -> exact 34.50
        let gram_silver = compute_gram_try(TROY_OUNCE_GRAMS, 34.50);
        assert_eq!(gram_silver, 34.50);

        assert_eq!(compute_change_pct(105.0, Some(100.0)), Some(5.0));
        assert_eq!(compute_change_pct(98.75, Some(100.0)), Some(-1.25));
        assert_eq!(compute_change_pct(100.0, Some(0.0)), None);
        assert_eq!(compute_change_pct(100.0, None), None);
    }

    #[test]
    fn test_anomaly_shield_rejects_extreme_drift() {
        assert!(!is_anomalous_change(52.0, Some(50.0))); // %4 normal
        assert!(is_anomalous_change(75.0, Some(50.0)));  // %50 anomali
        assert!(is_anomalous_change(20.0, Some(50.0)));  // -%60 anomali
        assert!(is_anomalous_change(0.0, Some(50.0)));
        assert!(is_anomalous_change(-1.0, None));
        assert!(!is_anomalous_change(50.0, None));
    }
}
