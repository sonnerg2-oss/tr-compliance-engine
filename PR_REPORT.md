## Otonom Mevzuat ve Takvim Tarama Raporu

- **Tarama Zamanı (UTC):** `2026-12-19T16:54:20.056781978+00:00`
- **Tespit Edilen Sinyal Sayısı:** `3`

> **BİLGİ (Erken Uyarı):** Sadece haber portalları veya meslek odalarında sinyal tespit edildi.

### 🚨 Yakalanan Mevzuat Sinyalleri

| Güven Katmanı | Kaynak | Kategori | Anahtar Kelime | Yakalanan Başlık / Duyuru |
| :--- | :--- | :--- | :--- | :--- |
| **ERKEN UYARI** | [İSMMMO Mevzuat](https://www.ismmmo.org.tr/Mevzuat) | `regulatory_change` | `turizm payı` | Turizm Payı Uygulama Rehberi |
| **ERKEN UYARI** | [TRT Haber Ekonomi RSS](https://www.trthaber.com/ekonomi_articles.rss) | `regulatory_change` | `yeniden değerleme oranı` | Nükleer, radyoaktif atık ve radyasyon tesislerinde mevzuata aykırı fiiller dolayısıyla 2027'de uygulanacak idari para cezaları, yeniden değerleme oranı olarak belirlenen yüzde 27,83 oranında artırıldı. |
| **ERKEN UYARI** | [TÜRMOB Mevzuat Sirküleri](https://www.turmob.org.tr/sirkuler) | `regulatory_change` | `konaklama vergisi` | Vergi / 30.11.2026/132 İndirimli Konaklama Vergisi Oranı Uygulama Süresi Uzatıldı |

### 🔍 Taranan İç Sayfalar ve Örnek İçerik Denetimi (Audit Log)

| Kaynak | Bağlantı (İç Sayfa URL) | Durum | Okunan Başlık Sayısı | İç Sayfadan Okunan Örnek Başlık |
| :--- | :--- | :--- | :--- | :--- |
| **Anadolu Ajansı Ekonomi RSS** | [https://www.aa.com.tr/tr/rss/default?cat=ekonomi](https://www.aa.com.tr/tr/rss/default?cat=ekonomi) | `Başarılı (200 OK)` | `60` | Enerji verimliliği desteklerinde 2027 yılı üst limitleri belli oldu |
| **Bloomberg HT RSS** | [https://www.bloomberght.com/rss](https://www.bloomberght.com/rss) | `Başarılı (200 OK)` | `98` | Irak ABD'li petrol şirketlerine yeni sözleşmeler sunuyor |
| **ÇSGB (İSG-KATİP) & KVKK (VERBİS)** | [https://www.kvkk.gov.tr/Icerik/4182/Duyurular](https://www.kvkk.gov.tr/Icerik/4182/Duyurular) | `Erişim Başarısız (birincil: timeout, yedek: connect/TLS error)` | `0` | - |
| **Ekonomim RSS** | [https://www.ekonomim.com/rss](https://www.ekonomim.com/rss) | `Başarılı (200 OK)` | `40` | Zelenskiy: Japonya Ukrayna'ya 3,5 milyar dolar ek mali destek verecek |
| **GİB Vergi Takvimi & e-Belge Duyurular** | [https://www.edefter.gov.tr/duyurular.html](https://www.edefter.gov.tr/duyurular.html) | `Erişim Başarısız (birincil: timeout, yedek: timeout)` | `0` | - |
| **Unicode CLDR 99 Yıllık Takvim Motoru** | [crate://icu_calendar/1.5](crate://icu_calendar/1.5) | `Dahili Algoritma (ICU)` | `0` | Dahili 99 yıllık takvim motoru aktif |
| **İSMMMO Mevzuat** | [https://www.ismmmo.org.tr/Mevzuat](https://www.ismmmo.org.tr/Mevzuat) | `Başarılı (200 OK)` | `133` | İnternet Şubesi |
| **T.C. Resmî Gazete** | [https://www.resmigazete.gov.tr](https://www.resmigazete.gov.tr) | `Başarılı (200 OK)` | `18` | T.C. CUMHURBAŞKANLIĞI RESMÎ GAZETE |
| **Sanayi ve Teknoloji Bakanlığı** | [https://sanayisicil.sanayi.gov.tr](https://sanayisicil.sanayi.gov.tr) | `Erişim Başarısız (timeout)` | `0` | - |
| **SGK Resmi Duyurular** | [https://www.sgk.gov.tr/Duyuru](https://www.sgk.gov.tr/Duyuru) | `Başarılı (200 OK)` | `40` | Sosyal Güvenlik Kurumu |
| **Ticaret Bakanlığı (Duyurular & MERSİS)** | [https://ticaret.gov.tr/duyurular](https://ticaret.gov.tr/duyurular) | `Başarılı (200 OK)` | `123` | Teşkilat Merkez Teşkilat Bölge Müdürlükleri |
| **TOBB Duyurular** | [https://www.tobb.org.tr/Sayfalar/AnaSayfa.php](https://www.tobb.org.tr/Sayfalar/AnaSayfa.php) | `Başarılı (200 OK)` | `206` | Türkiye Odalar ve Borsalar Birliği |
| **TRT Haber Ekonomi RSS** | [https://www.trthaber.com/ekonomi_articles.rss](https://www.trthaber.com/ekonomi_articles.rss) | `Başarılı (200 OK)` | `115` | Enerji verimliliği desteklerinde 2027 yılı üst limitleri belli oldu |
| **TÜRMOB Mevzuat Sirküleri** | [https://www.turmob.org.tr/sirkuler](https://www.turmob.org.tr/sirkuler) | `Başarılı (200 OK)` | `53` | TÜRMOB Hakkında |

### 📝 Kalıcı Karar Hafızası (data/timeline.json) Taslak Adayları

Aşağıdaki taslak kayıtları doğrulama sonrası `data/timeline.json` dosyasına kopyalayabilirsiniz:

```json
[
  {
    "category": "vergi",
    "date": "2026-12-19",
    "headline": "Turizm Payı Uygulama Rehberi",
    "id": "2026-12-19-ismmmo-mevzuat-1",
    "impact": "bilgilendirme",
    "macro_context": null,
    "official_source": "İSMMMO Mevzuat",
    "pinned": false,
    "plain_summary": "İSMMMO Mevzuat üzerinden 'turizm payı' anahtar kelimesiyle tespit edilen resmi/yarı resmi duyuru (insan incelemesi sonrası sadeleştirilmelidir).",
    "source_url": "https://www.ismmmo.org.tr/Mevzuat",
    "who_is_affected": [
      "Tüm İşletmeler"
    ]
  },
  {
    "category": "vergi",
    "date": "2026-12-19",
    "headline": "Vergi / 30.11.2026/132 İndirimli Konaklama Vergisi Oranı Uygulama Süresi Uzatıldı",
    "id": "2026-12-19-turmob-sirkuler-2",
    "impact": "bilgilendirme",
    "macro_context": null,
    "official_source": "TÜRMOB Mevzuat Sirküleri",
    "pinned": false,
    "plain_summary": "TÜRMOB Mevzuat Sirküleri üzerinden 'konaklama vergisi' anahtar kelimesiyle tespit edilen resmi/yarı resmi duyuru (insan incelemesi sonrası sadeleştirilmelidir).",
    "source_url": "https://www.turmob.org.tr/sirkuler",
    "who_is_affected": [
      "Tüm İşletmeler"
    ]
  }
]
```
