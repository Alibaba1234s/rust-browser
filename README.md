# Rust Browser

Windows için **Rust + WebView2** tabanlı hızlı, hafif ve modern masaüstü web tarayıcısı.

## İndirme (Windows x64)

Hazır derlenmiş sürümü doğrudan [GitHub Releases](https://github.com/Alibaba1234s/rust-browser/releases/latest) sayfasından indirebilirsin:

- **Tek Dosya (Önerilen):** `rust-browser.exe` — kurulum gerektirmez, çift tıklayıp hemen çalıştır.
- **Arşiv Paketi:** `rust-browser-windows-x64.zip`

> **Gereksinim:** Windows 10/11 (Microsoft Edge WebView2 Runtime — Windows 11'de yerleşik gelir).

## Özellikler
- **Hafif Rust çekirdeği (`kb-core`, `kb-app`):** Düşük bellek tüketimi ve hızlı açılış.
- **Dahili Reklam Engelleyici (`kb-adblock`):** Yerleşik filtreleme desteği.
- **Eklenti Desteği (`kb-crx`):** CRX eklenti tarama ve yönetim altyapısı.
- **Chrome Veri Aktarımı:** Google Chrome yer imleri ve verilerini içe aktarma.
- **Özel Temalar & Arayüz:** Siyah / mor temalar, kompakt araç çubuğu, tam yer imi ve gizli sekme kontrolleri.

## Kaynaktan Derleme
```bash
cargo build --release
```
Derlenen dosya `target/release/rust-browser.exe` konumunda oluşur.
