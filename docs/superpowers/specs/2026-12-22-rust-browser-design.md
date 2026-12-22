# Rust Browser — Mimari ve Ürün Tasarım Dokümanı

**Tarih:** 2026-12-22  
**Konum:** `C:\Users\USER\.gemini\antigravity\scratch\rust-browser`  
**Hedef Platform:** Windows 10 / 11 (x86_64)

---

## 1. Amaç ve Hedefler

Chrome'a alışık bir kullanıcı için sıfır yabancılaşmayla günlük kullanılabilen, **Rust** ile yazılmış, **Chrome'dan belirgin şekilde daha az RAM tüketen** ve **RustyFiles düzeyinde akıcı** bir masaüstü tarayıcı inşa etmek.

### Temel Hedefler
- **Düşük RAM tüketimi:** Tüm normal sekmeler tek bir paylaşılan WebView2 ortamı (`ICoreWebView2Environment`) altında çalışır; kullanılmayan arka plan sekmeleri otomatik olarak uyutulur (`ICoreWebView2_3::TrySuspend`), medya çalan veya sabitlenen sekmeler uyutulmaz.
- **Akıcı deneyim:** Native Win32/DWM çerçevesiz pencere, GPU hızlandırmalı arayüz, sıfır takılma ile sekme geçişi ve anlık klavye kısayolları.
- **Yerleşik Rust Reklam & İzleyici Engelleyici:** Ağ katmanında (`WebResourceRequested`) istek daha indirilmeden kesilir; kozmetik CSS gizleme ve YouTube reklam temizliği desteklenir. Ayarlardan tamamen veya site bazlı tek tıkla kapatılıp açılabilir.
- **Chrome alışkanlıkları:** Sekmeler, akıllı adres/arama çubuğu (Omnibox), yer imleri çubuğu, geçmiş, indirmeler, gizli pencere (`InPrivate`), sayfa içi arama (`Ctrl+F`), yakınlaştırma (`Ctrl++/-/0`), geliştirici araçları (`F12`), kapatılan sekmeyi geri açma (`Ctrl+Shift+T`), yatay veya dikey sekme seçimi.
- **Chrome Web Mağazası + Yerleşik Uzantı Desteği:** Mağaza sayfası doğrudan açılır; bir uzantı sayfasındayken üstte çıkan **Kur** düğmesi `.crx` (CRX3) paketini Rust ile indirip açar ve `ICoreWebView2Profile7::AddBrowserExtension` ile profile ekler. Ek olarak klasörden manuel uzantı yükleme ve aç/kapa/kaldır yönetimi sunulur.

### Kapsam Dışı (Non-Goals)
- Sıfırdan HTML/CSS/JS/Blink/V8 motoru yazmak.
- Google Hesabı bulut senkronizasyonu (Google'ın kapalı OAuth API kısıtı nedeniyle).
- Chrome'un WebView2 tarafından desteklenmeyen gelişmiş uzantı API'lerini (karmaşık toolbar popup'lı `chrome.webRequest`/`chrome.tabs` uzantıları) %100 emüle etmek — bu sınır uzantı yöneticisinde şeffaf biçimde belirtilir.

### Başarısızlık Kriterleri (Anti-Goals)
- Sekme açtıkça RAM'in kontrolsüz şişmesi veya her sekme için ayrı tarayıcı süreci başlaması.
- Adres çubuğu açılır listesinin veya menülerin web sayfası WebView'ı arkasında kesilmesi (z-order hatası).
- Arayüzün "yapay zekâ şablonu" gibi ağır, yavaş veya görsel olarak kalitesiz hissettirmesi.

---

## 2. Yaklaşımlar ve Seçilen Mimari

| Yaklaşım | Avantajlar | Dezavantajlar | Durum |
|---|---|---|---|
| **A. Rust + WebView2 (Paylaşılan Ortam + Çoklu Child WebView)** | ~10 MB tek `.exe`, düşük RAM (`TrySuspend` uyku sekmeleri), yerel `WebResourceRequested` reklam engelleyici, `ICoreWebView2BrowserExtension` desteği, hızlı derleme (`tao`/`wry`/`webview2-com` yerelde hazır) | Karmaşık Chrome toolbar-popup uzantılarında kısmi WebView2 API sınırı | **Seçildi** |
| **B. Rust + CEF (Chrome Runtime)** | Daha geniş Chrome uzantı uyumluluğu | 150–200 MB harici ikili paket, yüksek RAM (Chrome ile aynı), karmaşık C++/ABI derleme | Elendi (RAM hedefiyle çelişiyor) |
| **C. Chromium Çatallama** | %100 Chrome uyumluluğu | 100+ GB disk, saatlerce derleme, tek makinede sürdürülemez | Elendi |

---

## 3. Teknik Mimari

### Workspace Yapısı (`kenar-browser/`)
```text
kenar-browser/
├── Cargo.toml
├── crates/
│   ├── kb-core/       # Ayarlar, yer imleri, geçmiş, indirmeler, sekme durumu (SQLite / JSON kalıcılık)
│   ├── kb-adblock/    # Hızlı Rust reklam & izleyici motoru (domain trie + URL filtre + whitelist + sayaç)
│   ├── kb-crx/        # Chrome Web Mağazası URL ayrıştırıcı, CRX3 indirici ve ZIP açıcı
│   └── kb-app/        # Win32/tao ana pencere, paylaşılan WebView2 yöneticisi, uyku sekmeleri, IPC köprüsü
└── ui/                # Tarayıcı kabuğu arayüzü (üst/dikey sekme çubuğu, omnibox, yan paneller, dahili sayfalar)
```

### Pencere, Z-Order ve Akıcılık Tasarımı
1. **Çerçevesiz Native Windows 11 Penceresi (`tao` + DWM):**
   - Özel pencere başlık çubuğu (sekme şeridi başlık çubuğuyla birleşik, tıpkı Chrome gibi), koyu tema DWM kenarlık/yuvarlatma ve pencere sürükleme/tutma (`WM_NCHITTEST` veya `drag_window`).
2. **Paylaşılan WebView2 Ortamı & Çoklu Sekme:**
   - Uygulama açılışında **tek bir** `ICoreWebView2Environment` oluşturulur (`AreBrowserExtensionsEnabled = true`).
   - Normal sekmeler aynı profili paylaşır; **Gizli Pencere (`Ctrl+Shift+N`)** `SetIsInPrivateModeEnabled(true)` ile izole, diske geçmiş/çerez yazmayan ayrı denetleyici kullanır.
   - Her sekme kendi `ICoreWebView2Controller`'ına sahiptir; yalnızca **aktif sekme** görünürdür (`SetIsVisible(true)`), diğerleri gizlidir (`SetIsVisible(false)`).
3. **Z-Order Çakışmasını Önleyen Katman Yapısı:**
   - Üst bar (sekmeler + adres çubuğu + yer imleri çubuğu) sabit üst yüksekliktedir; aktif web sekmesi doğrudan onun altındaki dikdörtgene oturur.
   - **Dahili sayfalar** (`kenar://newtab`, `kenar://settings`, `kenar://history`, `kenar://bookmarks`, `kenar://downloads`, `kenar://extensions`): Bu sekmeler aktifken web sayfası WebView'ı gizlenir ve tam alan dahili arayüzü gösterir — sıfır z-order çakışması.
   - **Açılır katmanlar** (Omnibox önerileri, Kalkan/Adblock açılır penceresi, Ana menü `⋮`, İndirmeler hızlı paneli): Açıldığında içerik alanının üstüne şeffaf/üst-katman (`HWND_TOP`) bir overlay veya kenetlenmiş yan panel (side drawer, içerik genişliğini yumuşakça daraltarak) açılır — hiçbir menü web sayfasının altında kalmaz.

### RAM Optimizasyonu (Chrome'dan Hafif Olma Stratejisi)
- **Otomatik Sekme Uyutma (`TrySuspend`):** Arka planda kalan (görünmeyen), ses çalmayan ve sabitlenmemiş sekmeler ayarlanabilir süre sonunda (varsayılan: **5 dakika**) `ICoreWebView2_3::TrySuspend` ile dondurulur. Uyuyan sekmeler sekme çubuğunda hafif soluk/uyku simgesiyle gösterilir; tıklandığında anında uyanır.
- **Tembel Yükleme (Lazy Restore):** Uygulama açıldığında önceki oturumdaki arka plan sekmeleri yalnızca başlık/URL olarak geri yüklenir, kullanıcı tıklayana kadar WebView oluşturmaz.
- **Canlı RAM Göstergesi:** Ayarlar ve durum alanında aktif/uyuyan sekme sayısı ve tarayıcı bellek kullanımı görünür; tek tıkla "Arka Plan Sekmelerini Uyut" düğmesi bulunur.

### Yerleşik Rust Reklam & İzleyici Engelleyici (`kb-adblock`)
- **Ağ Katmanı Engelleme:** Her WebView sekmesi `AddWebResourceRequestedFilter("*", ALL)` ile Rust motoruna bağlanır.
  - Alan adı son-eki (suffix) hızlı eşleşmesi + URL desen kuralları ile reklam ağları, izleme betikleri ve telemetri istekleri `403/Empty` yanıtıyla ağa çıkmadan kesilir.
  - Başlangıçta gömülü kapsamlı Türkçe + global reklam/izleyici listesi gelir (EasyList / EasyPrivacy çekirdek alanları + popüler Türk haber/video siteleri + YouTube reklam uç noktaları).
- **Kozmetik & YouTube Temizliği:** Engelleyici açıkken sayfa içine hafif bir kozmetik CSS + YouTube reklam atlama/banner gizleme betiği (`AddScriptToExecuteOnDocumentCreated`) enjekte edilir.
- **Kontrol:**
  - Adres çubuğundaki **Kalkan** simgesi: o sitede engellenen reklam sayısını gösterir, tek tıkla o siteyi beyaz listeye (whitelist) alır/çıkarır.
  - **Ayarlar (`kenar://settings`)**: Reklam engelleyiciyi tamamen aç/kapa, özel filtre/alan adı ekle, beyaz liste yönet.

### Chrome Web Mağazası & Uzantı Sistemi (`kb-crx`)
- `chromewebstore.google.com` açıldığında adres çubuğu altındaki ince şeritte uzantı kimliği (`[a-p]{32}`) algılanır ve **"Kenar'a Kur"** düğmesi çıkar.
- Düğmeye basıldığında Rust tarafı resmi CRX güncelleme uç noktasından `.crx` dosyasını indirir, CRX3 başlığını çözüp ZIP içeriğini `%LOCALAPPDATA%\KenarBrowser\extensions\<id>` klasörüne açar ve `AddBrowserExtension` ile canlı olarak yükler.
- `kenar://extensions` sayfasından kurulu tüm uzantılar listelenebilir, açılıp kapatılabilir, kaldırılabilir veya bilgisayardan paketlenmemiş (`manifest.json` içeren) klasör eklenebilir.

---

## 4. Varsayılan Tercihler (Aksi Belirtilmedikçe)

- **Tarayıcı Adı:** `Rust Browser` (`rust://` dahili sayfalar, `%LOCALAPPDATA%\RustBrowser`)
- **Varsayılan Arama Motoru:** Google *(Ayarlardan DuckDuckGo, Bing, Yandex seçilebilir)*
- **Tema:** Koyu (Dark) varsayılan, Ayarlardan Açık (Light) seçeneği
- **Sekme Düzeni:** Chrome gibi üstte yatay sekmeler varsayılan; Ayarlardan **Dikey Sekmeler** (sol kenar çubuğu) açılabilir
- **Kısayollar:** `Ctrl+T` yeni sekme, `Ctrl+W` kapat, `Ctrl+Shift+T` son kapatılanı aç, `Ctrl+L` adres çubuğu, `Ctrl+R`/`F5` yenile, `Ctrl+D` yer imi, `Ctrl+H` geçmiş, `Ctrl+J` indirmeler, `Ctrl+F` sayfada bul, `Ctrl+Shift+N` gizli pencere, `Ctrl+Tab` / `Ctrl+1..9` sekme geçişi, `F12` DevTools

---

## 5. Uygulama Aşamaları (Özet)
1. **Çekirdek Kütüphaneler:** `kb-core` (kalıcı veri, ayarlar, yer imleri, geçmiş, indirmeler), `kb-adblock` (filtre motoru + testler), `kb-crx` (CRX3 indirici/açıcı + testler).
2. **Pencere & WebView2 Motoru (`kb-app`):** Paylaşılan ortam, çoklu sekme yaşam döngüsü, `TrySuspend` uyku yöneticisi, `WebResourceRequested` reklam kesici, uzantı yükleyici, gizli pencere.
3. **Chrome Benzeri Akıcı Arayüz (`ui/`):** Sekme çubuğu (yatay/dikey), Omnibox, Kalkan açılır penceresi, dahili sayfalar (`newtab`, `settings`, `history`, `bookmarks`, `downloads`, `extensions`).
4. **Derleme, Canlı Doğrulama & Masaüstü Kısayolu:** Birim testleri, release derlemesi, masaüstüne kısayol ve canlı tarayıcı testi.
