# TR Compliance Engine - Tüm Mimari, Veri ve SEO Notları

## 1. Kapsam ve Hedef Kitle
- Türkiye'deki ~4,24 milyon aktif ticari işletme ve 130.000+ mali müşavire hitap eder.
- Şahıs, Limited ve Anonim şirketler için aylık, 3 aylık, yıllık ve sektörel (Sanayi, E-Ticaret, İnşaat, Gıda, Hizmet) yükümlülükleri kapsar.

## 2. 14 Veri Kaynağı ve Güven Hiyerarşisi
1. **Birincil Resmi Kurumlar (6 Kaynak):** Resmî Gazete, GİB, SGK, Ticaret Bakanlığı (MERSİS/ETBİS), Sanayi Bakanlığı, ÇSGB/KVKK. Sadece bu kaynaklar kesin tarih değişikliği önerebilir.
2. **Meslek Odaları (3 Kaynak):** TÜRMOB, TOBB, İSMMMO.
3. **Ekonomi Haber Portalları (4 Kaynak):** AA Ekonomi, Ekonomim, Bloomberg HT, TRT Haber Ekonomi (Erken uyarı sinyali üretir).
4. **Algoritmik İç Motor (1 Kaynak):** Rust `icu_calendar` ile 2026–2125 arası Hicri–Miladi dini bayram ve sabit resmi tatil hesaplayıcı.

## 3. Otonom "Kur ve Unut" Mimarisi
- **Watcher Bot (`src/bin/watcher.rs`):** Günde iki kez 14 kaynağı tarar, sinyal bulursa `PR_REPORT.md` ile insan moderatöre tek tıkla onaylanacak Pull Request açar.
- **Quality Guard (`cargo test`):** Geçersiz tarihleri ve hatalı URL'leri yayından önce otomatik engeller.
- **Programatik SEO (`src/bin/seo_builder.rs`):** Her sektör için statik HTML sayfaları, `sitemap.xml` ve `robots.txt` üretir.
