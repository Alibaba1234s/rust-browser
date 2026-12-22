(() => {
  'use strict';

  const post = (payload) => {
    try {
      if (window.chrome && window.chrome.webview) {
        window.chrome.webview.postMessage(JSON.stringify(payload));
      }
    } catch (_) {}
  };

  const state = {
    incognito: false,
    maximized: false,
    activeTabId: 0,
    tabs: [],
    settings: {
      adblockEnabled: true,
      adblockWhitelist: [],
      adblockCustomDomains: [],
      sleepTimeoutSecs: 300,
      searchEngine: 'google',
      theme: 'dark',
      tabLayout: 'horizontal',
      showBookmarksBar: true,
      restoreSession: true,
    },
    bookmarks: [],
    history: [],
    downloads: [],
    extensions: [],
    totalBlocked: 0,
    ramMb: 0,
    sleepingCount: 0,
    cwsExtId: null,
    cwsInstalling: null,
    activeSiteHost: null,
    activeSiteWhitelisted: false,
    activeBookmarked: false,
  };

  // Transient UI state
  let activePanel = null; // 'shield' | 'downloads' | 'extensions' | 'menu' | null
  let omniboxOpen = false;
  let omniboxSuggestions = [];
  let omniboxSelectedIdx = -1;
  let contextTabId = null;
  let dismissedCwsId = null;
  let findOpen = false;
  let toastTimer = null;
  let historyQuery = '';
  let bookmarksQuery = '';
  let lastInternalKey = '';
  let omniboxEditing = false;

  // DOM refs
  const el = {
    html: document.documentElement,
    resizeEdges: document.getElementById('resize-edges'),
    incognitoBadge: document.getElementById('incognito-badge'),
    btnLayoutQuick: document.getElementById('btn-layout-quick'),
    tabsHorizontal: document.getElementById('tabs-horizontal-list'),
    tabsVerticalPinned: document.getElementById('tabs-vertical-pinned'),
    tabsVerticalList: document.getElementById('tabs-vertical-list'),
    btnNewTabTop: document.getElementById('btn-new-tab-top'),
    btnNewTabSide: document.getElementById('btn-new-tab-side'),
    titlebarDrag: document.getElementById('titlebar-drag'),
    btnWinMin: document.getElementById('btn-win-min'),
    btnWinMax: document.getElementById('btn-win-max'),
    iconWinMax: document.getElementById('icon-win-max'),
    iconWinRestore: document.getElementById('icon-win-restore'),
    btnWinClose: document.getElementById('btn-win-close'),
    btnBack: document.getElementById('btn-back'),
    btnForward: document.getElementById('btn-forward'),
    btnReload: document.getElementById('btn-reload'),
    iconReload: document.getElementById('icon-reload'),
    iconStop: document.getElementById('icon-stop'),
    btnHome: document.getElementById('btn-home'),
    omniboxSecIcon: document.getElementById('omnibox-sec-icon'),
    omniboxInput: document.getElementById('omnibox-input'),
    btnZoomChip: document.getElementById('btn-zoom-chip'),
    btnBookmark: document.getElementById('btn-bookmark'),
    btnShield: document.getElementById('btn-shield'),
    shieldCount: document.getElementById('shield-count'),
    btnDownloads: document.getElementById('btn-downloads'),
    downloadsDot: document.getElementById('downloads-dot'),
    btnExtensions: document.getElementById('btn-extensions'),
    btnRamPill: document.getElementById('btn-ram-pill'),
    ramText: document.getElementById('ram-text'),
    btnMenu: document.getElementById('btn-menu'),
    bookmarksBar: document.getElementById('bookmarks-bar'),
    bookmarksItems: document.getElementById('bookmarks-items'),
    btnBmAll: document.getElementById('btn-bm-all'),
    cwsBanner: document.getElementById('cws-banner'),
    cwsBannerText: document.getElementById('cws-banner-text'),
    btnCwsInstall: document.getElementById('btn-cws-install'),
    btnCwsDismiss: document.getElementById('btn-cws-dismiss'),
    findBar: document.getElementById('find-bar'),
    findInput: document.getElementById('find-input'),
    btnFindPrev: document.getElementById('btn-find-prev'),
    btnFindNext: document.getElementById('btn-find-next'),
    btnFindClose: document.getElementById('btn-find-close'),
    toastStrip: document.getElementById('toast-strip'),
    toastDot: document.getElementById('toast-dot'),
    toastText: document.getElementById('toast-text'),
    viewport: document.getElementById('content-viewport'),
    internalPage: document.getElementById('internal-page'),
    omniboxOverlay: document.getElementById('omnibox-overlay'),
    omniboxDropdown: document.getElementById('omnibox-dropdown'),
    contextOverlay: document.getElementById('context-overlay'),
    tabContextMenu: document.getElementById('tab-context-menu'),
    sidePanel: document.getElementById('side-panel'),
    sidePanelTitle: document.getElementById('side-panel-title'),
    sidePanelBody: document.getElementById('side-panel-body'),
    btnSidePanelClose: document.getElementById('btn-side-panel-close'),
  };

  function activeTab() {
    return state.tabs.find((t) => t.id === state.activeTabId) || state.tabs[0] || null;
  }

  function escapeHtml(s) {
    return String(s ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function hostFromUrl(rawUrl) {
    try {
      const u = new URL(rawUrl);
      return u.hostname || '';
    } catch (_) {
      return '';
    }
  }

  function faviconUrlFor(tabOrUrl, explicitFavicon) {
    // Never leak visited incognito hosts to external favicon endpoints or the persistent shell cache.
    if (state.incognito) return '';
    if (explicitFavicon) return explicitFavicon;
    const host = hostFromUrl(tabOrUrl);
    if (!host) return '';
    return `https://www.google.com/s2/favicons?sz=32&domain=${encodeURIComponent(host)}`;
  }

  function formatBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function formatTime(ts) {
    if (!ts) return '';
    try {
      return new Date(ts * 1000).toLocaleString('tr-TR', {
        day: '2-digit',
        month: 'short',
        hour: '2-digit',
        minute: '2-digit',
      });
    } catch (_) {
      return '';
    }
  }

  function engineLabel(engine) {
    switch (engine) {
      case 'duckduckgo': return 'DuckDuckGo';
      case 'bing': return 'Bing';
      case 'yandex': return 'Yandex';
      default: return 'Google';
    }
  }

  function syncLayoutRect() {
    const rect = el.viewport.getBoundingClientRect();
    const overlayOpen = omniboxOpen || contextTabId !== null;
    post({
      type: 'layoutRect',
      x: rect.left,
      y: rect.top,
      width: rect.width,
      height: rect.height,
      overlayOpen,
    });
  }

  const resizeObserver = new ResizeObserver(() => {
    syncLayoutRect();
  });
  resizeObserver.observe(el.viewport);

  function showToast(message, level = 'info') {
    if (toastTimer) clearTimeout(toastTimer);
    el.toastText.textContent = message;
    el.toastDot.className = `toast-dot ${level}`;
    el.toastStrip.classList.remove('hidden');
    syncLayoutRect();
    toastTimer = setTimeout(() => {
      el.toastStrip.classList.add('hidden');
      syncLayoutRect();
    }, 3400);
  }

  function setSidePanel(mode) {
    if (activePanel === mode) {
      activePanel = null;
    } else {
      activePanel = mode;
    }
    if (activePanel) {
      closeOverlays();
      el.sidePanel.classList.remove('hidden');
      renderSidePanel();
    } else {
      el.sidePanel.classList.add('hidden');
    }
    el.btnShield.classList.toggle('active', activePanel === 'shield');
    el.btnDownloads.classList.toggle('active', activePanel === 'downloads');
    el.btnExtensions.classList.toggle('active', activePanel === 'extensions');
    el.btnMenu.classList.toggle('active', activePanel === 'menu');
    requestAnimationFrame(syncLayoutRect);
  }

  function closeOverlays() {
    let changed = false;
    if (omniboxOpen) {
      omniboxOpen = false;
      omniboxSelectedIdx = -1;
      el.omniboxOverlay.classList.add('hidden');
      changed = true;
    }
    if (contextTabId !== null) {
      contextTabId = null;
      el.contextOverlay.classList.add('hidden');
      changed = true;
    }
    if (changed) syncLayoutRect();
  }

  function toggleFindBar(open) {
    findOpen = open;
    el.findBar.classList.toggle('hidden', !open);
    if (open) {
      el.findInput.focus();
      el.findInput.select();
    } else {
      post({ type: 'clearFind' });
    }
    requestAnimationFrame(syncLayoutRect);
  }

  // Render Tabs (Horizontal + Vertical)
  function createTabNode(tab) {
    const node = document.createElement('div');
    node.className = 'tab-item';
    if (tab.id === state.activeTabId) node.classList.add('active');
    if (tab.pinned) node.classList.add('pinned');
    if (tab.sleeping) node.classList.add('sleeping');
    node.title = tab.title || tab.url;

    if (tab.loading) {
      const spin = document.createElement('span');
      spin.className = 'tab-spinner';
      node.appendChild(spin);
    } else {
      const fav = document.createElement('span');
      fav.className = 'tab-favicon';
      if (tab.isInternal) {
        fav.innerHTML = `<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3"/></svg>`;
      } else {
        const src = faviconUrlFor(tab.url, tab.favicon);
        if (src) {
          const img = document.createElement('img');
          img.src = src;
          img.alt = '';
          img.onerror = () => {
            fav.textContent = (tab.title || hostFromUrl(tab.url) || 'W').slice(0, 1).toUpperCase();
          };
          fav.appendChild(img);
        } else {
          fav.textContent = (tab.title || 'S').slice(0, 1).toUpperCase();
        }
      }
      node.appendChild(fav);
    }

    const titleSpan = document.createElement('span');
    titleSpan.className = 'tab-title';
    titleSpan.textContent = tab.title || tab.url;
    node.appendChild(titleSpan);

    if (tab.sleeping && !tab.pinned) {
      const sleepBadge = document.createElement('span');
      sleepBadge.className = 'tab-badge sleep';
      sleepBadge.title = 'Uyku modunda (bellek tasarrufu)';
      sleepBadge.innerHTML = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>`;
      node.appendChild(sleepBadge);
    }

    if ((tab.audible || tab.muted) && !tab.pinned) {
      const audioBtn = document.createElement('button');
      audioBtn.className = 'tab-badge audio';
      audioBtn.title = tab.muted ? 'Sesi aç' : 'Sesi kapat';
      audioBtn.innerHTML = tab.muted
        ? `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><line x1="22" y1="9" x2="16" y2="15"/><line x1="16" y1="9" x2="22" y2="15"/></svg>`
        : `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M11 5 6 9H2v6h4l5 4V5Z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>`;
      audioBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        post({ type: 'muteTab', id: tab.id });
      });
      node.appendChild(audioBtn);
    }

    const closeBtn = document.createElement('button');
    closeBtn.className = 'tab-close';
    closeBtn.title = 'Sekmeyi kapat';
    closeBtn.innerHTML = `<svg width="11" height="11" viewBox="0 0 12 12"><path d="M2.8 2.8l6.4 6.4M9.2 2.8l-6.4 6.4" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/></svg>`;
    closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      post({ type: 'closeTab', id: tab.id });
    });
    node.appendChild(closeBtn);

    node.addEventListener('click', () => {
      post({ type: 'switchTab', id: tab.id });
    });

    node.addEventListener('auxclick', (e) => {
      if (e.button === 1) {
        e.preventDefault();
        post({ type: 'closeTab', id: tab.id });
      }
    });

    node.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      openTabContextMenu(tab, e.clientX, e.clientY);
    });

    return node;
  }

  function renderTabs() {
    el.tabsHorizontal.innerHTML = '';
    el.tabsVerticalPinned.innerHTML = '';
    el.tabsVerticalList.innerHTML = '';

    for (const tab of state.tabs) {
      el.tabsHorizontal.appendChild(createTabNode(tab));
      if (tab.pinned) {
        el.tabsVerticalPinned.appendChild(createTabNode(tab));
      } else {
        el.tabsVerticalList.appendChild(createTabNode(tab));
      }
    }
  }

  function openTabContextMenu(tab, clientX, clientY) {
    contextTabId = tab.id;
    omniboxOpen = false;
    el.omniboxOverlay.classList.add('hidden');

    const vRect = el.viewport.getBoundingClientRect();
    const x = Math.max(8, Math.min(clientX - vRect.left, vRect.width - 224));
    const y = Math.max(8, Math.min(clientY - vRect.top, vRect.height - 220));
    el.tabContextMenu.style.left = `${x}px`;
    el.tabContextMenu.style.top = `${y}px`;

    el.tabContextMenu.innerHTML = `
      <button class="ctx-item" data-act="pin">${tab.pinned ? 'Sabitlemeyi Kaldır' : 'Sekmeyi Sabitle'}</button>
      <button class="ctx-item" data-act="mute">${tab.muted ? 'Sesi Aç' : 'Sesi Kapat'}</button>
      <button class="ctx-item" data-act="dup">Sekmeyi Çoğalt</button>
      <div class="ctx-sep"></div>
      <button class="ctx-item" data-act="reopen">Kapatılan Sekmeyi Geri Aç</button>
      <button class="ctx-item danger" data-act="close">Sekmeyi Kapat</button>
    `;

    el.tabContextMenu.querySelectorAll('.ctx-item').forEach((btn) => {
      btn.addEventListener('click', () => {
        const act = btn.dataset.act;
        closeOverlays();
        if (act === 'pin') post({ type: 'pinTab', id: tab.id });
        if (act === 'mute') post({ type: 'muteTab', id: tab.id });
        if (act === 'dup') post({ type: 'duplicateTab', id: tab.id });
        if (act === 'reopen') post({ type: 'reopenClosedTab' });
        if (act === 'close') post({ type: 'closeTab', id: tab.id });
      });
    });

    el.contextOverlay.classList.remove('hidden');
    syncLayoutRect();
  }

  function renderToolbar() {
    const tab = activeTab();
    if (!tab) return;

    el.btnBack.disabled = !tab.canGoBack;
    el.btnForward.disabled = !tab.canGoForward;
    el.iconReload.classList.toggle('hidden', tab.loading);
    el.iconStop.classList.toggle('hidden', !tab.loading);
    el.btnReload.title = tab.loading ? 'Durdur' : 'Yenile (Ctrl+R)';

    if (!omniboxEditing) {
      el.omniboxInput.value = tab.url === 'rust://newtab' ? '' : tab.url;
    }

    // Security / scheme icon
    if (tab.url.startsWith('https://')) {
      el.omniboxSecIcon.className = 'omnibox-sec-icon secure';
      el.omniboxSecIcon.innerHTML = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>`;
    } else if (tab.isInternal) {
      el.omniboxSecIcon.className = 'omnibox-sec-icon internal';
      el.omniboxSecIcon.innerHTML = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3"/></svg>`;
    } else {
      el.omniboxSecIcon.className = 'omnibox-sec-icon';
      el.omniboxSecIcon.innerHTML = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>`;
    }

    // Zoom chip
    const zoomPct = Math.round((tab.zoomFactor || 1) * 100);
    if (zoomPct !== 100) {
      el.btnZoomChip.textContent = `${zoomPct}%`;
      el.btnZoomChip.classList.remove('hidden');
    } else {
      el.btnZoomChip.classList.add('hidden');
    }

    // Bookmark star
    el.btnBookmark.classList.toggle('bookmarked', state.activeBookmarked);

    // Shield badge
    const adblockActive = state.settings.adblockEnabled && !state.activeSiteWhitelisted;
    el.btnShield.classList.toggle('paused', !adblockActive);
    el.shieldCount.textContent = String(tab.blockedCount || 0);

    // Downloads dot
    const hasActiveDl = state.downloads.some((d) => d.state === 'in_progress');
    el.downloadsDot.classList.toggle('hidden', !hasActiveDl);

    // RAM pill
    el.ramText.textContent =
      state.sleepingCount > 0
        ? `${state.ramMb} MB · ${state.sleepingCount} uyuyor`
        : `${state.ramMb} MB`;

    // Bookmarks bar
    const showBm = state.settings.showBookmarksBar;
    el.bookmarksBar.classList.toggle('hidden', !showBm);
    if (showBm) {
      el.bookmarksItems.innerHTML = '';
      for (const bm of state.bookmarks.slice(0, 12)) {
        const btn = document.createElement('button');
        btn.className = 'bm-chip';
        btn.title = `${bm.title}\n${bm.url}`;
        const fav = faviconUrlFor(bm.url, '');
        btn.innerHTML = `${fav ? `<img src="${escapeHtml(fav)}" alt="">` : ''}<span>${escapeHtml(bm.title)}</span>`;
        btn.addEventListener('click', () => post({ type: 'navigate', input: bm.url }));
        el.bookmarksItems.appendChild(btn);
      }
      if (state.bookmarks.length === 0) {
        const hint = document.createElement('span');
        hint.style.cssText = 'color: var(--text-muted); font-size: 11.5px;';
        hint.textContent = 'Yer imi eklemek için adres çubuğundaki yıldıza (Ctrl+D) tıklayın';
        el.bookmarksItems.appendChild(hint);
      }
    }

    // Chrome Web Store banner
    const showCws = Boolean(state.cwsExtId && state.cwsExtId !== dismissedCwsId);
    el.cwsBanner.classList.toggle('hidden', !showCws);
    if (showCws) {
      const installing = state.cwsInstalling === state.cwsExtId;
      el.btnCwsInstall.disabled = installing;
      el.btnCwsInstall.textContent = installing ? 'Kuruluyor...' : 'Kur';
      el.cwsBannerText.textContent = installing
        ? 'Chrome Web Mağazası uzantısı indiriliyor ve paketten çıkarılıyor...'
        : "Chrome Web Mağazası uzantısı algılandı — Rust Browser'a Kur";
    }
  }

  // Omnibox Autocomplete
  function buildSuggestions(query) {
    const q = query.trim().toLowerCase();
    const out = [];
    if (!q) {
      for (const bm of state.bookmarks.slice(0, 5)) {
        out.push({ kind: 'Yer İmi', title: bm.title, url: bm.url });
      }
      for (const h of state.history.slice(0, 5)) {
        if (!out.some((x) => x.url === h.url)) {
          out.push({ kind: 'Geçmiş', title: h.title || h.url, url: h.url });
        }
      }
      return out;
    }

    for (const bm of state.bookmarks) {
      if (bm.title.toLowerCase().includes(q) || bm.url.toLowerCase().includes(q)) {
        out.push({ kind: 'Yer İmi', title: bm.title, url: bm.url });
      }
      if (out.length >= 4) break;
    }
    for (const h of state.history) {
      if (
        (h.title.toLowerCase().includes(q) || h.url.toLowerCase().includes(q)) &&
        !out.some((x) => x.url === h.url)
      ) {
        out.push({ kind: 'Geçmiş', title: h.title || h.url, url: h.url });
      }
      if (out.length >= 8) break;
    }
    return out;
  }

  function renderOmniboxSuggestions() {
    omniboxSuggestions = buildSuggestions(el.omniboxInput.value);
    if (omniboxSuggestions.length === 0) {
      if (omniboxOpen) {
        omniboxOpen = false;
        el.omniboxOverlay.classList.add('hidden');
        syncLayoutRect();
      }
      return;
    }

    omniboxOpen = true;
    contextTabId = null;
    el.contextOverlay.classList.add('hidden');
    el.omniboxDropdown.innerHTML = omniboxSuggestions
      .map(
        (item, idx) => `
      <div class="suggest-item ${idx === omniboxSelectedIdx ? 'selected' : ''}" data-idx="${idx}">
        <span class="suggest-kind">${escapeHtml(item.kind)}</span>
        <div class="suggest-text">
          <div class="suggest-title">${escapeHtml(item.title)}</div>
          <div class="suggest-url">${escapeHtml(item.url)}</div>
        </div>
      </div>`
      )
      .join('');

    el.omniboxDropdown.querySelectorAll('.suggest-item').forEach((node) => {
      node.addEventListener('mousedown', (e) => {
        e.preventDefault();
        const item = omniboxSuggestions[Number(node.dataset.idx)];
        if (item) {
          omniboxEditing = false;
          closeOverlays();
          el.omniboxInput.blur();
          post({ type: 'navigate', input: item.url });
        }
      });
    });

    el.omniboxOverlay.classList.remove('hidden');
    syncLayoutRect();
  }

  // Docked Right Side Panel
  function renderSidePanel() {
    if (!activePanel) return;
    const tab = activeTab();

    if (activePanel === 'shield') {
      el.sidePanelTitle.textContent = 'Kalkan ve Bellek Tasarrufu';
      const host = state.activeSiteHost;
      const whitelisted = state.activeSiteWhitelisted;
      el.sidePanelBody.innerHTML = `
        <div class="card" style="margin-bottom:0">
          <div class="setting-row" style="border-top:none;padding-top:0">
            <div class="setting-info">
              <span class="setting-name">Reklam ve İzleyici Engelleyici</span>
              <span class="setting-desc">${state.settings.adblockEnabled ? 'Aktif — YouTube ve ağ reklamları engelleniyor' : 'Devre dışı'}</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="sp-adblock-global" ${state.settings.adblockEnabled ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
          ${
            host
              ? `<div class="setting-row">
                  <div class="setting-info">
                    <span class="setting-name">${escapeHtml(host)}</span>
                    <span class="setting-desc">${whitelisted ? 'Bu sitede reklam engelleme duraklatıldı' : 'Bu sitede kalkan aktif'}</span>
                  </div>
                  <button class="btn-secondary small" id="sp-toggle-site">${whitelisted ? 'Kalkanı Aç' : 'İzin Ver'}</button>
                </div>`
              : ''
          }
        </div>
        <div class="stats-strip" style="grid-template-columns:1fr 1fr">
          <div class="stat-card">
            <span class="stat-value accent">${tab ? tab.blockedCount : 0}</span>
            <span class="stat-label">Bu sekmede engellenen</span>
          </div>
          <div class="stat-card">
            <span class="stat-value">${state.totalBlocked}</span>
            <span class="stat-label">Oturum toplamı</span>
          </div>
        </div>
        <div class="card" style="margin-bottom:0">
          <div class="card-title"><span>Bellek Tasarrufu</span><span class="badge ok">${state.ramMb} MB</span></div>
          <p class="setting-desc" style="margin-bottom:10px">Uyuyan sekmeler: <strong>${state.sleepingCount}</strong> · Otomatik uyutma: <strong>${
            state.settings.sleepTimeoutSecs === 0 ? 'Kapalı' : `${Math.round(state.settings.sleepTimeoutSecs / 60)} dk`
          }</strong></p>
          <button class="btn-primary" id="sp-sleep-now" style="width:100%">Arka Plan Sekmelerini Uyut</button>
        </div>
        <button class="btn-secondary" id="sp-open-adblock-settings" style="width:100%">Engelleme Ayarlarını Aç</button>
      `;

      document.getElementById('sp-adblock-global')?.addEventListener('change', (e) => {
        post({ type: 'setAdblockEnabled', enabled: e.target.checked });
      });
      document.getElementById('sp-toggle-site')?.addEventListener('click', () => {
        post({ type: 'toggleSiteWhitelist', host });
      });
      document.getElementById('sp-sleep-now')?.addEventListener('click', () => {
        post({ type: 'sleepBackgroundTabs' });
      });
      document.getElementById('sp-open-adblock-settings')?.addEventListener('click', () => {
        setSidePanel(null);
        post({ type: 'newTab', url: 'rust://settings' });
      });
      return;
    }

    if (activePanel === 'downloads') {
      el.sidePanelTitle.textContent = 'İndirilenler';
      const itemsHtml =
        state.downloads.length === 0
          ? `<div class="empty-state">Henüz indirilen dosya yok.</div>`
          : state.downloads
              .slice(0, 15)
              .map((d) => {
                const pct = d.totalBytes > 0 ? Math.min(100, Math.round((d.receivedBytes / d.totalBytes) * 100)) : d.state === 'completed' ? 100 : 0;
                const statusLabel =
                  d.state === 'completed' ? 'Tamamlandı' : d.state === 'interrupted' ? 'Kesildi' : `%${pct}`;
                return `
                  <div class="card" style="padding:12px;margin-bottom:0">
                    <div class="list-row-title">${escapeHtml(d.filename)}</div>
                    <div class="list-row-sub">${formatBytes(d.receivedBytes)}${d.totalBytes ? ' / ' + formatBytes(d.totalBytes) : ''} · ${statusLabel}</div>
                    <div class="progress-track"><div class="progress-fill ${d.state === 'completed' ? 'done' : ''}" style="width:${pct}%"></div></div>
                    <div class="list-row-actions" style="margin-top:8px">
                      ${d.state === 'completed' ? `<button class="btn-secondary small" data-dl-open="${escapeHtml(d.savePath)}">Aç</button>` : ''}
                      <button class="btn-secondary small" data-dl-folder="${escapeHtml(d.savePath)}">Klasör</button>
                    </div>
                  </div>
                `;
              })
              .join('');

      el.sidePanelBody.innerHTML = `
        ${itemsHtml}
        <button class="btn-secondary" id="sp-all-downloads" style="width:100%">Tüm İndirilenleri Gör</button>
      `;

      el.sidePanelBody.querySelectorAll('[data-dl-open]').forEach((b) =>
        b.addEventListener('click', () => post({ type: 'openDownload', path: b.dataset.dlOpen }))
      );
      el.sidePanelBody.querySelectorAll('[data-dl-folder]').forEach((b) =>
        b.addEventListener('click', () => post({ type: 'showDownloadInFolder', path: b.dataset.dlFolder }))
      );
      document.getElementById('sp-all-downloads')?.addEventListener('click', () => {
        setSidePanel(null);
        post({ type: 'newTab', url: 'rust://downloads' });
      });
      return;
    }

    if (activePanel === 'extensions') {
      el.sidePanelTitle.textContent = 'Uzantılar';
      const listHtml =
        state.extensions.length === 0
          ? `<div class="empty-state">Yüklü uzantı bulunamadı.</div>`
          : state.extensions
              .map(
                (ext) => `
                <div class="list-row" style="border:1px solid var(--border-subtle);background:var(--bg-surface)">
                  <div class="list-row-main">
                    <div class="list-row-title">${escapeHtml(ext.name)}</div>
                    <div class="list-row-sub">${ext.version ? `v${escapeHtml(ext.version)}` : escapeHtml(ext.id.slice(0, 12))}</div>
                  </div>
                  <label class="switch">
                    <input type="checkbox" data-sp-ext-toggle="${escapeHtml(ext.id)}" ${ext.enabled ? 'checked' : ''}>
                    <span class="switch-slider"></span>
                  </label>
                </div>`
              )
              .join('');

      el.sidePanelBody.innerHTML = `
        ${listHtml}
        <button class="btn-primary" id="sp-open-cws" style="width:100%">Chrome Web Mağazası'nı Aç</button>
        <button class="btn-secondary" id="sp-manage-exts" style="width:100%">Uzantıları Yönet</button>
      `;

      el.sidePanelBody.querySelectorAll('[data-sp-ext-toggle]').forEach((inp) =>
        inp.addEventListener('change', () =>
          post({ type: 'toggleExtension', id: inp.dataset.spExtToggle, enabled: inp.checked })
        )
      );
      document.getElementById('sp-open-cws')?.addEventListener('click', () => {
        setSidePanel(null);
        post({ type: 'newTab', url: 'https://chromewebstore.google.com' });
      });
      document.getElementById('sp-manage-exts')?.addEventListener('click', () => {
        setSidePanel(null);
        post({ type: 'newTab', url: 'rust://extensions' });
      });
      return;
    }

    if (activePanel === 'menu') {
      el.sidePanelTitle.textContent = 'Rust Browser';
      const zoomPct = Math.round(((tab && tab.zoomFactor) || 1) * 100);
      el.sidePanelBody.innerHTML = `
        <button class="menu-item" data-m="newTab"><span>Yeni Sekme</span><span class="menu-shortcut">Ctrl+T</span></button>
        <button class="menu-item" data-m="incognito"><span>Yeni Gizli Pencere</span><span class="menu-shortcut">Ctrl+Shift+N</span></button>
        <div class="menu-divider"></div>
        <div class="zoom-bar">
          <span>Yakınlaştır</span>
          <div class="zoom-bar-controls">
            <button class="btn-secondary small" id="m-zoom-out">−</button>
            <button class="btn-secondary small" id="m-zoom-reset">${zoomPct}%</button>
            <button class="btn-secondary small" id="m-zoom-in">+</button>
          </div>
        </div>
        <div class="menu-divider"></div>
        <button class="menu-item" data-m="history"><span>Geçmiş</span><span class="menu-shortcut">Ctrl+H</span></button>
        <button class="menu-item" data-m="bookmarks"><span>Yer İmleri</span><span class="menu-shortcut">Ctrl+Shift+B</span></button>
        <button class="menu-item" data-m="downloads"><span>İndirilenler</span><span class="menu-shortcut">Ctrl+J</span></button>
        <button class="menu-item" data-m="extensions"><span>Uzantılar</span><span class="menu-shortcut">CRX3</span></button>
        <button class="menu-item" data-m="find"><span>Sayfada Bul</span><span class="menu-shortcut">Ctrl+F</span></button>
        <div class="menu-divider"></div>
        <button class="menu-item" data-m="toggleLayout"><span>Sekme Düzeni: ${state.settings.tabLayout === 'horizontal' ? 'Yatay' : 'Dikey'}</span><span class="menu-shortcut">Değiştir</span></button>
        <button class="menu-item" data-m="toggleTheme"><span>Tema: ${state.settings.theme === 'dark' ? 'Koyu' : 'Açık'}</span><span class="menu-shortcut">Değiştir</span></button>
        <button class="menu-item" data-m="devtools"><span>Geliştirici Araçları</span><span class="menu-shortcut">F12</span></button>
        <div class="menu-divider"></div>
        <button class="menu-item" data-m="settings"><span>Ayarlar</span><span class="menu-shortcut">rust://settings</span></button>
      `;

      document.getElementById('m-zoom-out')?.addEventListener('click', () => post({ type: 'zoomDelta', delta: -0.1 }));
      document.getElementById('m-zoom-in')?.addEventListener('click', () => post({ type: 'zoomDelta', delta: 0.1 }));
      document.getElementById('m-zoom-reset')?.addEventListener('click', () => post({ type: 'zoomReset' }));

      el.sidePanelBody.querySelectorAll('[data-m]').forEach((btn) => {
        btn.addEventListener('click', () => {
          const m = btn.dataset.m;
          setSidePanel(null);
          if (m === 'newTab') post({ type: 'newTab' });
          if (m === 'incognito') post({ type: 'openIncognitoWindow' });
          if (m === 'history') post({ type: 'newTab', url: 'rust://history' });
          if (m === 'bookmarks') post({ type: 'newTab', url: 'rust://bookmarks' });
          if (m === 'downloads') post({ type: 'newTab', url: 'rust://downloads' });
          if (m === 'extensions') post({ type: 'newTab', url: 'rust://extensions' });
          if (m === 'find') toggleFindBar(true);
          if (m === 'devtools') post({ type: 'openDevTools' });
          if (m === 'settings') post({ type: 'newTab', url: 'rust://settings' });
          if (m === 'toggleLayout') {
            const next = state.settings.tabLayout === 'horizontal' ? 'vertical' : 'horizontal';
            post({ type: 'updateSettings', settings: { ...state.settings, tabLayout: next } });
          }
          if (m === 'toggleTheme') {
            const next = state.settings.theme === 'dark' ? 'light' : 'dark';
            post({ type: 'updateSettings', settings: { ...state.settings, theme: next } });
          }
        });
      });
    }
  }

  // Internal rust:// Pages Renderer
  function renderInternalPage(force = false) {
    const tab = activeTab();
    if (!tab || !tab.isInternal) {
      el.internalPage.classList.add('hidden');
      lastInternalKey = '';
      return;
    }

    el.internalPage.classList.remove('hidden');
    const route = tab.url.trim().toLowerCase();

    // Avoid blowing away focused inputs on live ticks when on settings/history/bookmarks/extensions.
    const focusedInside = el.internalPage.contains(document.activeElement) && document.activeElement.tagName === 'INPUT';
    const dlSig = state.downloads
      .map((d) => `${d.id}:${d.state}:${d.receivedBytes}:${d.totalBytes}`)
      .join(',');
    const extSig = state.extensions
      .map((e) => `${e.id}:${e.enabled}:${e.name}`)
      .join(',');
    const renderKey = `${route}:${state.totalBlocked}:${state.ramMb}:${state.sleepingCount}:${state.bookmarks.length}:${state.history.length}:${dlSig}:${extSig}:${JSON.stringify(state.settings)}`;
    if (!force && focusedInside && lastInternalKey.startsWith(route)) {
      return;
    }
    if (!force && renderKey === lastInternalKey) {
      return;
    }
    lastInternalKey = renderKey;

    if (route === 'rust://settings') return renderSettingsPage();
    if (route === 'rust://history') return renderHistoryPage();
    if (route === 'rust://bookmarks') return renderBookmarksPage();
    if (route === 'rust://downloads') return renderDownloadsPage();
    if (route === 'rust://extensions') return renderExtensionsPage();
    return renderNewTabPage();
  }

  function renderNewTabPage() {
    const quickLinks = [
      { label: 'Google', url: 'https://www.google.com' },
      { label: 'YouTube', url: 'https://www.youtube.com' },
      { label: 'GitHub', url: 'https://github.com' },
      { label: 'Vikipedi', url: 'https://tr.wikipedia.org' },
      { label: 'Web Mağazası', url: 'https://chromewebstore.google.com' },
      { label: 'Ayarlar', url: 'rust://settings', internal: true },
    ];

    el.internalPage.innerHTML = `
      <div class="newtab-wrap">
        <div class="newtab-brand">
          <div class="newtab-logo ${state.incognito ? 'incognito' : ''}">
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 6.36 15.36"/><circle cx="12" cy="12" r="3"/></svg>
          </div>
          <h1>${state.incognito ? 'Gizli Gezinme' : 'Rust Browser'}</h1>
          ${
            state.incognito
              ? `<p class="page-subtitle">Bu pencerede tarama geçmişi, oturum sekmeleri ve çerezler kaydedilmez.</p>`
              : ''
          }
        </div>

        <form class="newtab-search-form" id="nt-search-form">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="var(--text-muted)" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/></svg>
          <input type="text" id="nt-search-input" placeholder="${escapeHtml(engineLabel(state.settings.searchEngine))} ile arayın veya URL yazın" autocomplete="off" />
          <span class="engine-tag">${escapeHtml(engineLabel(state.settings.searchEngine))}</span>
        </form>

        <div class="quick-grid">
          ${quickLinks
            .map((q) => {
              const fav = q.internal ? '' : faviconUrlFor(q.url, '');
              return `
                <button class="quick-tile" data-nt-url="${escapeHtml(q.url)}">
                  <span class="quick-icon">${fav ? `<img src="${escapeHtml(fav)}" alt="">` : q.label.slice(0, 1)}</span>
                  <span class="quick-label">${escapeHtml(q.label)}</span>
                </button>`;
            })
            .join('')}
        </div>

        <div class="stats-strip">
          <div class="stat-card">
            <span class="stat-value accent">${state.totalBlocked}</span>
            <span class="stat-label">Engellenen Reklam</span>
          </div>
          <div class="stat-card">
            <span class="stat-value">${state.ramMb} MB</span>
            <span class="stat-label">Canlı Bellek Kullanımı</span>
          </div>
          <div class="stat-card">
            <span class="stat-value">${state.sleepingCount}</span>
            <span class="stat-label">Uyuyan Sekme</span>
          </div>
        </div>
      </div>
    `;

    document.getElementById('nt-search-form')?.addEventListener('submit', (e) => {
      e.preventDefault();
      const val = document.getElementById('nt-search-input').value.trim();
      if (val) post({ type: 'navigate', input: val });
    });

    el.internalPage.querySelectorAll('[data-nt-url]').forEach((btn) =>
      btn.addEventListener('click', () => post({ type: 'navigate', input: btn.dataset.ntUrl }))
    );
  }

  function renderSettingsPage() {
    const s = state.settings;
    el.internalPage.innerHTML = `
      <div class="page-container">
        <div class="page-header">
          <div>
            <h1 class="page-title">Ayarlar</h1>
            <p class="page-subtitle">Reklam engelleyici, bellek tasarrufu, görünüm ve arama tercihleri</p>
          </div>
        </div>

        <section class="card">
          <div class="card-title">Reklam ve İzleyici Engelleyici</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Yerleşik Reklam Engelleyici</span>
              <span class="setting-desc">Ağ düzeyinde reklam/izleyici engelleme ve YouTube reklam atlama</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-adblock" ${s.adblockEnabled ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>

          <div style="margin-top:12px">
            <div class="setting-name">İzin Verilen Siteler (Beyaz Liste)</div>
            <div class="chip-list">
              ${
                s.adblockWhitelist.length === 0
                  ? `<span class="setting-desc">İzin verilen site yok</span>`
                  : s.adblockWhitelist
                      .map((h) => `<span class="chip">${escapeHtml(h)}<button data-rm-wl="${escapeHtml(h)}" title="Kaldır">×</button></span>`)
                      .join('')
              }
            </div>
            <div class="inline-form">
              <input class="text-input" id="inp-wl-host" placeholder="Örn: ornek.com" />
              <button class="btn-secondary" id="btn-add-wl">Ekle</button>
            </div>
          </div>

          <div style="margin-top:16px">
            <div class="setting-name">Özel Engellenen Alan Adları</div>
            <div class="chip-list">
              ${
                s.adblockCustomDomains.length === 0
                  ? `<span class="setting-desc">Özel alan adı eklenmedi</span>`
                  : s.adblockCustomDomains
                      .map((d) => `<span class="chip">${escapeHtml(d)}<button data-rm-cd="${escapeHtml(d)}" title="Kaldır">×</button></span>`)
                      .join('')
              }
            </div>
            <div class="inline-form">
              <input class="text-input" id="inp-cd-host" placeholder="Örn: tracker.ornek.com" />
              <button class="btn-secondary" id="btn-add-cd">Ekle</button>
            </div>
          </div>
        </section>

        <section class="card">
          <div class="card-title"><span>Performans ve Bellek Tasarrufu</span><span class="badge ok">${state.ramMb} MB · ${state.sleepingCount} uyuyor</span></div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Arka Plan Sekmelerini Uyutma Süresi</span>
              <span class="setting-desc">Aktif, sabitli ve ses çalan sekmeler asla uyutulmaz</span>
            </div>
            <select class="select-input" id="set-sleep-timeout">
              <option value="60" ${s.sleepTimeoutSecs === 60 ? 'selected' : ''}>1 dakika</option>
              <option value="300" ${s.sleepTimeoutSecs === 300 ? 'selected' : ''}>5 dakika</option>
              <option value="900" ${s.sleepTimeoutSecs === 900 ? 'selected' : ''}>15 dakika</option>
              <option value="1800" ${s.sleepTimeoutSecs === 1800 ? 'selected' : ''}>30 dakika</option>
              <option value="0" ${s.sleepTimeoutSecs === 0 ? 'selected' : ''}>Kapalı</option>
            </select>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Anında Bellek Boşalt</span>
              <span class="setting-desc">Uygun tüm arka plan sekmelerini şimdi uyku moduna al</span>
            </div>
            <button class="btn-primary small" id="set-sleep-now">Şimdi Uyut</button>
          </div>
        </section>

        <section class="card">
          <div class="card-title">Görünüm ve Düzen</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Tema</span>
              <span class="setting-desc">Koyu veya açık arayüz teması</span>
            </div>
            <select class="select-input" id="set-theme">
              <option value="dark" ${s.theme === 'dark' ? 'selected' : ''}>Koyu</option>
              <option value="light" ${s.theme === 'light' ? 'selected' : ''}>Açık</option>
            </select>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Sekme Düzeni</span>
              <span class="setting-desc">Üstte yatay sekmeler veya solda dikey sekme kenar çubuğu</span>
            </div>
            <select class="select-input" id="set-layout">
              <option value="horizontal" ${s.tabLayout === 'horizontal' ? 'selected' : ''}>Yatay</option>
              <option value="vertical" ${s.tabLayout === 'vertical' ? 'selected' : ''}>Dikey</option>
            </select>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Yer İmleri Çubuğunu Göster</span>
              <span class="setting-desc">Kısayol: Ctrl+Shift+B</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-bm-bar" ${s.showBookmarksBar ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
        </section>

        <section class="card">
          <div class="card-title">Arama Motoru ve Oturum</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Varsayılan Arama Motoru</span>
              <span class="setting-desc">Adres çubuğu ve yeni sekme aramalarında kullanılır</span>
            </div>
            <select class="select-input" id="set-engine">
              <option value="google" ${s.searchEngine === 'google' ? 'selected' : ''}>Google</option>
              <option value="duckduckgo" ${s.searchEngine === 'duckduckgo' ? 'selected' : ''}>DuckDuckGo</option>
              <option value="bing" ${s.searchEngine === 'bing' ? 'selected' : ''}>Bing</option>
              <option value="yandex" ${s.searchEngine === 'yandex' ? 'selected' : ''}>Yandex</option>
            </select>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Başlangıçta Oturumu Geri Yükle</span>
              <span class="setting-desc">Arka plan sekmeleri tıklanana kadar bellek harcamadan bekler</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-restore" ${s.restoreSession ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
        </section>

        <section class="card">
          <div class="card-title">Gizlilik ve Tarama Verileri</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Tarama Geçmişi ve İndirme Listesi</span>
              <span class="setting-desc">Kaydedilmiş geçmiş veya indirme geçmişini temizleyin</span>
            </div>
            <div class="list-row-actions">
              <button class="btn-danger small" id="set-clear-history">Geçmişi Temizle</button>
              <button class="btn-secondary small" id="set-clear-downloads">İndirmeleri Temizle</button>
            </div>
          </div>
        </section>
      </div>
    `;

    const patchSettings = (patch) => {
      post({ type: 'updateSettings', settings: { ...state.settings, ...patch } });
    };

    document.getElementById('set-adblock')?.addEventListener('change', (e) => patchSettings({ adblockEnabled: e.target.checked }));
    document.getElementById('set-sleep-timeout')?.addEventListener('change', (e) => patchSettings({ sleepTimeoutSecs: Number(e.target.value) }));
    document.getElementById('set-sleep-now')?.addEventListener('click', () => post({ type: 'sleepBackgroundTabs' }));
    document.getElementById('set-theme')?.addEventListener('change', (e) => patchSettings({ theme: e.target.value }));
    document.getElementById('set-layout')?.addEventListener('change', (e) => patchSettings({ tabLayout: e.target.value }));
    document.getElementById('set-bm-bar')?.addEventListener('change', (e) => patchSettings({ showBookmarksBar: e.target.checked }));
    document.getElementById('set-engine')?.addEventListener('change', (e) => patchSettings({ searchEngine: e.target.value }));
    document.getElementById('set-restore')?.addEventListener('change', (e) => patchSettings({ restoreSession: e.target.checked }));
    document.getElementById('set-clear-history')?.addEventListener('click', () => post({ type: 'clearHistory' }));
    document.getElementById('set-clear-downloads')?.addEventListener('click', () => post({ type: 'clearDownloads' }));

    const submitWl = () => {
      const inp = document.getElementById('inp-wl-host');
      const val = inp.value.trim();
      if (val) {
        inp.value = '';
        post({ type: 'addWhitelistHost', host: val });
      }
    };
    const submitCd = () => {
      const inp = document.getElementById('inp-cd-host');
      const val = inp.value.trim();
      if (val) {
        inp.value = '';
        post({ type: 'addCustomDomain', domain: val });
      }
    };
    document.getElementById('btn-add-wl')?.addEventListener('click', submitWl);
    document.getElementById('inp-wl-host')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') submitWl();
    });
    document.getElementById('btn-add-cd')?.addEventListener('click', submitCd);
    document.getElementById('inp-cd-host')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') submitCd();
    });
    el.internalPage.querySelectorAll('[data-rm-wl]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'removeWhitelistHost', host: b.dataset.rmWl }))
    );
    el.internalPage.querySelectorAll('[data-rm-cd]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'removeCustomDomain', domain: b.dataset.rmCd }))
    );
  }

  function renderHistoryPage() {
    const q = historyQuery.trim().toLowerCase();
    const filtered = state.history.filter(
      (h) => !q || h.title.toLowerCase().includes(q) || h.url.toLowerCase().includes(q)
    );

    el.internalPage.innerHTML = `
      <div class="page-container">
        <div class="page-header">
          <div>
            <h1 class="page-title">Geçmiş</h1>
            <p class="page-subtitle">${state.history.length} kayıt</p>
          </div>
          <div class="list-row-actions">
            <input class="text-input" id="hist-search" placeholder="Geçmişte ara..." value="${escapeHtml(historyQuery)}" style="width:240px" />
            <button class="btn-danger" id="hist-clear">Geçmişi Temizle</button>
          </div>
        </div>
        <div class="card">
          ${
            filtered.length === 0
              ? `<div class="empty-state">Eşleşen geçmiş kaydı bulunamadı.</div>`
              : filtered
                  .map(
                    (h) => `
                  <div class="list-row">
                    <div class="list-row-main" data-open-url="${escapeHtml(h.url)}">
                      <div class="list-row-title">${escapeHtml(h.title || h.url)}</div>
                      <div class="list-row-sub">${escapeHtml(h.url)}</div>
                    </div>
                    <div class="list-row-actions">
                      <span class="badge">${h.visitCount}×</span>
                      <span class="setting-desc">${escapeHtml(formatTime(h.visitedAt))}</span>
                    </div>
                  </div>`
                  )
                  .join('')
          }
        </div>
      </div>
    `;

    const searchInp = document.getElementById('hist-search');
    searchInp?.addEventListener('input', (e) => {
      const start = e.target.selectionStart ?? e.target.value.length;
      const end = e.target.selectionEnd ?? start;
      historyQuery = e.target.value;
      renderHistoryPage();
      const refreshed = document.getElementById('hist-search');
      if (refreshed) {
        refreshed.focus();
        refreshed.setSelectionRange(start, end);
      }
    });
    document.getElementById('hist-clear')?.addEventListener('click', () => post({ type: 'clearHistory' }));
    el.internalPage.querySelectorAll('[data-open-url]').forEach((node) =>
      node.addEventListener('click', () => post({ type: 'navigate', input: node.dataset.openUrl }))
    );
  }

  function renderBookmarksPage() {
    const q = bookmarksQuery.trim().toLowerCase();
    const filtered = state.bookmarks.filter(
      (b) => !q || b.title.toLowerCase().includes(q) || b.url.toLowerCase().includes(q)
    );

    el.internalPage.innerHTML = `
      <div class="page-container">
        <div class="page-header">
          <div>
            <h1 class="page-title">Yer İmleri</h1>
            <p class="page-subtitle">${state.bookmarks.length} yer imi</p>
          </div>
          <input class="text-input" id="bm-search" placeholder="Yer imlerinde ara..." value="${escapeHtml(bookmarksQuery)}" style="width:240px" />
        </div>
        <div class="card">
          ${
            filtered.length === 0
              ? `<div class="empty-state">Henüz yer imi eklenmemiş.</div>`
              : filtered
                  .map(
                    (b) => `
                  <div class="list-row">
                    <div class="list-row-main" data-open-url="${escapeHtml(b.url)}">
                      <div class="list-row-title">${escapeHtml(b.title)}</div>
                      <div class="list-row-sub">${escapeHtml(b.url)}</div>
                    </div>
                    <div class="list-row-actions">
                      <button class="btn-danger small" data-del-bm="${escapeHtml(b.id)}">Sil</button>
                    </div>
                  </div>`
                  )
                  .join('')
          }
        </div>
      </div>
    `;

    const searchInp = document.getElementById('bm-search');
    searchInp?.addEventListener('input', (e) => {
      const start = e.target.selectionStart ?? e.target.value.length;
      const end = e.target.selectionEnd ?? start;
      bookmarksQuery = e.target.value;
      renderBookmarksPage();
      const refreshed = document.getElementById('bm-search');
      if (refreshed) {
        refreshed.focus();
        refreshed.setSelectionRange(start, end);
      }
    });
    el.internalPage.querySelectorAll('[data-open-url]').forEach((n) =>
      n.addEventListener('click', () => post({ type: 'navigate', input: n.dataset.openUrl }))
    );
    el.internalPage.querySelectorAll('[data-del-bm]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'deleteBookmark', id: b.dataset.delBm }))
    );
  }

  function renderDownloadsPage() {
    el.internalPage.innerHTML = `
      <div class="page-container">
        <div class="page-header">
          <div>
            <h1 class="page-title">İndirilenler</h1>
            <p class="page-subtitle">${state.downloads.length} dosya</p>
          </div>
          <button class="btn-secondary" id="dl-clear">Listeyi Temizle</button>
        </div>
        <div class="card">
          ${
            state.downloads.length === 0
              ? `<div class="empty-state">İndirilen dosya yok.</div>`
              : state.downloads
                  .map((d) => {
                    const pct = d.totalBytes > 0 ? Math.min(100, Math.round((d.receivedBytes / d.totalBytes) * 100)) : d.state === 'completed' ? 100 : 0;
                    const statusText =
                      d.state === 'completed' ? 'Tamamlandı' : d.state === 'interrupted' ? 'Kesildi' : `İndiriliyor (%${pct})`;
                    return `
                      <div class="list-row" style="align-items:flex-start">
                        <div class="list-row-main" style="cursor:default">
                          <div class="list-row-title">${escapeHtml(d.filename)}</div>
                          <div class="list-row-sub">${escapeHtml(d.savePath || d.url)}</div>
                          <div class="list-row-sub">${formatBytes(d.receivedBytes)}${d.totalBytes ? ' / ' + formatBytes(d.totalBytes) : ''} · ${statusText}</div>
                          <div class="progress-track"><div class="progress-fill ${d.state === 'completed' ? 'done' : ''}" style="width:${pct}%"></div></div>
                        </div>
                        <div class="list-row-actions">
                          ${d.state === 'completed' ? `<button class="btn-secondary small" data-dl-open="${escapeHtml(d.savePath)}">Aç</button>` : ''}
                          <button class="btn-secondary small" data-dl-folder="${escapeHtml(d.savePath)}">Klasörde Göster</button>
                        </div>
                      </div>`;
                  })
                  .join('')
          }
        </div>
      </div>
    `;

    document.getElementById('dl-clear')?.addEventListener('click', () => post({ type: 'clearDownloads' }));
    el.internalPage.querySelectorAll('[data-dl-open]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'openDownload', path: b.dataset.dlOpen }))
    );
    el.internalPage.querySelectorAll('[data-dl-folder]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'showDownloadInFolder', path: b.dataset.dlFolder }))
    );
  }

  function renderExtensionsPage() {
    el.internalPage.innerHTML = `
      <div class="page-container">
        <div class="page-header">
          <div>
            <h1 class="page-title">Uzantılar</h1>
            <p class="page-subtitle">Chrome Web Mağazası (.crx) ve paketlenmemiş Manifest V3 uzantıları</p>
          </div>
          <div class="list-row-actions">
            <button class="btn-secondary" id="ext-pick-folder">Paketlenmemiş Uzantı Yükle</button>
            <button class="btn-primary" id="ext-open-cws">Chrome Web Mağazası</button>
          </div>
        </div>

        <div class="info-banner">
          <strong>WebView2 Uzantı Kapsamı:</strong> Rust Browser, WebView2'nin yerel uzantı motorunu kullanır. İçerik betikleri, arka plan servis çalışanları ve filtreleme uzantıları doğrudan çalışır; araç çubuğu açılır pencereleri (action popup) bazı uzantılarda kısıtlı olabilir.
        </div>

        <div class="card">
          <div class="setting-name">Klasör Yolundan Yükle</div>
          <div class="inline-form">
            <input class="text-input" id="ext-path-input" placeholder="manifest.json içeren klasör yolunu yapıştırın..." />
            <button class="btn-secondary" id="ext-load-path">Yükle</button>
          </div>
        </div>

        ${
          state.extensions.length === 0
            ? `<div class="card"><div class="empty-state">Henüz kurulu uzantı yok. Chrome Web Mağazası'na gidip herhangi bir uzantı sayfasında üstteki <strong>Kur</strong> butonuna tıklayın.</div></div>`
            : `<div class="ext-grid">
                ${state.extensions
                  .map(
                    (ext) => `
                  <div class="ext-card">
                    <div class="ext-card-top">
                      <div>
                        <div class="list-row-title" style="font-size:14px">${escapeHtml(ext.name)}</div>
                        <div class="ext-meta" style="margin-top:4px">
                          ${ext.version ? `<span class="badge">v${escapeHtml(ext.version)}</span>` : ''}
                          <span class="badge">${escapeHtml(ext.id.slice(0, 16))}</span>
                        </div>
                      </div>
                      <label class="switch">
                        <input type="checkbox" data-ext-toggle="${escapeHtml(ext.id)}" ${ext.enabled ? 'checked' : ''}>
                        <span class="switch-slider"></span>
                      </label>
                    </div>
                    <div class="setting-desc">${escapeHtml(ext.description || 'Açıklama bulunmuyor.')}</div>
                    <div class="list-row-actions" style="justify-content:flex-end">
                      <button class="btn-danger small" data-ext-remove="${escapeHtml(ext.id)}">Kaldır</button>
                    </div>
                  </div>`
                  )
                  .join('')}
              </div>`
        }
      </div>
    `;

    document.getElementById('ext-pick-folder')?.addEventListener('click', () => post({ type: 'pickUnpackedExtension' }));
    document.getElementById('ext-open-cws')?.addEventListener('click', () =>
      post({ type: 'newTab', url: 'https://chromewebstore.google.com' })
    );
    const submitExtPath = () => {
      const inp = document.getElementById('ext-path-input');
      const path = inp.value.trim();
      if (path) {
        inp.value = '';
        post({ type: 'loadUnpackedExtensionPath', path });
      }
    };
    document.getElementById('ext-load-path')?.addEventListener('click', submitExtPath);
    document.getElementById('ext-path-input')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') submitExtPath();
    });
    el.internalPage.querySelectorAll('[data-ext-toggle]').forEach((inp) =>
      inp.addEventListener('change', () =>
        post({ type: 'toggleExtension', id: inp.dataset.extToggle, enabled: inp.checked })
      )
    );
    el.internalPage.querySelectorAll('[data-ext-remove]').forEach((btn) =>
      btn.addEventListener('click', () => post({ type: 'removeExtension', id: btn.dataset.extRemove }))
    );
  }

  function renderAll() {
    el.html.dataset.theme = state.settings.theme || 'dark';
    el.html.dataset.layout = state.settings.tabLayout || 'horizontal';
    el.incognitoBadge.classList.toggle('hidden', !state.incognito);
    el.resizeEdges.classList.toggle('hidden', state.maximized);
    el.iconWinMax.classList.toggle('hidden', state.maximized);
    el.iconWinRestore.classList.toggle('hidden', !state.maximized);
    el.btnWinMax.title = state.maximized ? 'Önceki boyut' : 'Ekranı kapla';

    renderTabs();
    renderToolbar();
    renderInternalPage();
    if (activePanel) renderSidePanel();
    requestAnimationFrame(syncLayoutRect);
  }

  // Event Bindings
  el.resizeEdges.querySelectorAll('.edge').forEach((edge) => {
    edge.addEventListener('mousedown', (e) => {
      if (e.button === 0) {
        e.preventDefault();
        post({ type: 'windowResize', direction: edge.dataset.dir });
      }
    });
  });

  el.titlebarDrag.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return;
    if (e.detail === 2) {
      post({ type: 'windowMaximizeToggle' });
    } else if (e.detail === 1) {
      post({ type: 'windowDrag' });
    }
  });

  el.btnWinMin.addEventListener('click', () => post({ type: 'windowMinimize' }));
  el.btnWinMax.addEventListener('click', () => post({ type: 'windowMaximizeToggle' }));
  el.btnWinClose.addEventListener('click', () => post({ type: 'windowClose' }));

  el.btnLayoutQuick.addEventListener('click', () => {
    const next = state.settings.tabLayout === 'horizontal' ? 'vertical' : 'horizontal';
    post({ type: 'updateSettings', settings: { ...state.settings, tabLayout: next } });
  });

  el.btnNewTabTop.addEventListener('click', () => post({ type: 'newTab' }));
  el.btnNewTabSide.addEventListener('click', () => post({ type: 'newTab' }));
  el.btnBack.addEventListener('click', () => post({ type: 'goBack' }));
  el.btnForward.addEventListener('click', () => post({ type: 'goForward' }));
  el.btnReload.addEventListener('click', () => post({ type: 'reloadOrStop' }));
  el.btnHome.addEventListener('click', () => post({ type: 'goHome' }));
  el.btnZoomChip.addEventListener('click', () => post({ type: 'zoomReset' }));
  el.btnBookmark.addEventListener('click', () => post({ type: 'toggleBookmark' }));
  el.btnShield.addEventListener('click', () => setSidePanel('shield'));
  el.btnRamPill.addEventListener('click', () => setSidePanel('shield'));
  el.btnDownloads.addEventListener('click', () => setSidePanel('downloads'));
  el.btnExtensions.addEventListener('click', () => setSidePanel('extensions'));
  el.btnMenu.addEventListener('click', () => setSidePanel('menu'));
  el.btnSidePanelClose.addEventListener('click', () => setSidePanel(null));
  el.btnBmAll.addEventListener('click', () => post({ type: 'newTab', url: 'rust://bookmarks' }));

  el.btnCwsInstall.addEventListener('click', () => {
    if (state.cwsExtId) post({ type: 'installCwsExtension', extId: state.cwsExtId });
  });
  el.btnCwsDismiss.addEventListener('click', () => {
    dismissedCwsId = state.cwsExtId;
    el.cwsBanner.classList.add('hidden');
    requestAnimationFrame(syncLayoutRect);
  });

  // Omnibox Events
  el.omniboxInput.addEventListener('focus', () => {
    omniboxEditing = true;
    el.omniboxInput.select();
    if (el.omniboxInput.value.trim().length > 0 || state.bookmarks.length > 0 || state.history.length > 0) {
      renderOmniboxSuggestions();
    }
  });

  el.omniboxInput.addEventListener('input', () => {
    omniboxSelectedIdx = -1;
    renderOmniboxSuggestions();
  });

  el.omniboxInput.addEventListener('blur', () => {
    omniboxEditing = false;
    setTimeout(() => {
      if (omniboxOpen) closeOverlays();
    }, 120);
  });

  el.omniboxInput.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      omniboxEditing = false;
      closeOverlays();
      el.omniboxInput.blur();
      renderToolbar();
      return;
    }
    if (e.key === 'ArrowDown' && omniboxSuggestions.length > 0) {
      e.preventDefault();
      omniboxSelectedIdx = (omniboxSelectedIdx + 1) % omniboxSuggestions.length;
      renderOmniboxSuggestions();
      return;
    }
    if (e.key === 'ArrowUp' && omniboxSuggestions.length > 0) {
      e.preventDefault();
      omniboxSelectedIdx = (omniboxSelectedIdx - 1 + omniboxSuggestions.length) % omniboxSuggestions.length;
      renderOmniboxSuggestions();
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      let target = el.omniboxInput.value.trim();
      if (omniboxSelectedIdx >= 0 && omniboxSuggestions[omniboxSelectedIdx]) {
        target = omniboxSuggestions[omniboxSelectedIdx].url;
      }
      omniboxEditing = false;
      closeOverlays();
      el.omniboxInput.blur();
      if (target) post({ type: 'navigate', input: target });
    }
  });

  el.omniboxOverlay.addEventListener('mousedown', (e) => {
    if (e.target === el.omniboxOverlay) closeOverlays();
  });
  el.contextOverlay.addEventListener('mousedown', (e) => {
    if (e.target === el.contextOverlay) closeOverlays();
  });

  // Find bar events
  el.findInput.addEventListener('input', () => {
    post({ type: 'findInPage', query: el.findInput.value, backwards: false });
  });
  el.findInput.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      toggleFindBar(false);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      post({ type: 'findInPage', query: el.findInput.value, backwards: e.shiftKey });
    }
  });
  el.btnFindNext.addEventListener('click', () =>
    post({ type: 'findInPage', query: el.findInput.value, backwards: false })
  );
  el.btnFindPrev.addEventListener('click', () =>
    post({ type: 'findInPage', query: el.findInput.value, backwards: true })
  );
  el.btnFindClose.addEventListener('click', () => toggleFindBar(false));

  // Global Escape handler inside shell
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      if (omniboxOpen || contextTabId !== null) {
        closeOverlays();
      } else if (findOpen) {
        toggleFindBar(false);
      } else if (activePanel) {
        setSidePanel(null);
      }
    }
  });

  // Incoming messages from Rust host
  if (window.chrome && window.chrome.webview) {
    window.chrome.webview.addEventListener('message', (event) => {
      const msg = typeof event.data === 'string' ? JSON.parse(event.data) : event.data;
      if (!msg || !msg.type) return;

      if (msg.type === 'state') {
        Object.assign(state, msg);
        if (state.cwsExtId !== dismissedCwsId && !state.cwsExtId) {
          dismissedCwsId = null;
        }
        renderAll();
      } else if (msg.type === 'adblockDelta') {
        state.totalBlocked = msg.totalBlocked;
        const tab = state.tabs.find((t) => t.id === msg.tabId);
        if (tab) tab.blockedCount = msg.tabBlocked;
        if (msg.tabId === state.activeTabId) {
          el.shieldCount.textContent = String(msg.tabBlocked || 0);
        }
        if (activePanel === 'shield') {
          renderSidePanel();
        }
      } else if (msg.type === 'downloadDelta') {
        const dl = state.downloads.find((d) => d.id === msg.id);
        if (dl) {
          dl.receivedBytes = msg.receivedBytes;
          if (msg.totalBytes > 0) dl.totalBytes = msg.totalBytes;
          dl.state = msg.state;
        }
        if (activePanel === 'downloads') {
          renderSidePanel();
        }
        const tab = activeTab();
        if (tab && tab.url.trim().toLowerCase() === 'rust://downloads') {
          renderInternalPage();
        }
      } else if (msg.type === 'uiAction') {
        if (msg.action === 'focusOmnibox') {
          el.omniboxInput.focus();
          el.omniboxInput.select();
        } else if (msg.action === 'openFind') {
          toggleFindBar(true);
        } else if (msg.action === 'toast' && msg.message) {
          showToast(msg.message, msg.level || 'info');
        }
      }
    });
  }

  // Handshake with Rust host
  post({ type: 'uiReady' });
  requestAnimationFrame(syncLayoutRect);
})();
