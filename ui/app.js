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
    splitTabId: null,
    splitRatio: 0.5,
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
      bookmarksBarMode: 'always',
      bookmarksShowIcons: true,
      bookmarksCompact: false,
      bookmarksOpenInNewTab: false,
      restoreSession: true,
    },
    bookmarks: [],
    bookmarkFolders: [],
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
  let activePanel = null; // 'shield' | 'memory' | 'downloads' | 'extensions' | 'menu' | 'bookmarkForm' | 'bookmarkFolder' | null
  let bookmarkFormState = { mode: 'add', id: '', title: '', url: '', folder: '' };
  let activeFolderName = '';
  let omniboxOpen = false;
  let omniboxSuggestions = [];
  let omniboxSelectedIdx = -1;
  let contextMenuOpen = false;
  let dismissedCwsId = null;
  let findOpen = false;
  let toastTimer = null;
  let historyQuery = '';
  let bookmarksQuery = '';
  let bookmarksSelectedFolder = '__all__'; // '__all__' | '' | folderName
  let settingsSection = 'appearance'; // 'appearance' | 'bookmarks' | 'privacy' | 'memory' | 'search' | 'extensions'
  let confirmClearBookmarks = false;
  let renamingFolderKey = null; // folder name currently being renamed inline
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
    btnSplit: document.getElementById('btn-split'),
    btnSplitSwap: document.getElementById('btn-split-swap'),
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

  function brandLogoSvg(size, uid) {
    return `
      <svg width="${size}" height="${size}" viewBox="0 0 64 64" fill="none" aria-hidden="true">
        <defs>
          <clipPath id="rb-clip-${uid}"><circle cx="32" cy="32" r="30"/></clipPath>
          <linearGradient id="rb-orange-${uid}" x1="22" y1="4" x2="58" y2="44" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="#FF600C"/>
            <stop offset="100%" stop-color="#FF9E10"/>
          </linearGradient>
          <linearGradient id="rb-yellow-${uid}" x1="56" y1="38" x2="10" y2="56" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="#FFD624"/>
            <stop offset="100%" stop-color="#FFB800"/>
          </linearGradient>
          <linearGradient id="rb-dark-${uid}" x1="4" y1="14" x2="30" y2="50" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="#22222B"/>
            <stop offset="100%" stop-color="#111116"/>
          </linearGradient>
          <linearGradient id="rb-letter-${uid}" x1="32" y1="20" x2="32" y2="44" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="#FFD624"/>
            <stop offset="55%" stop-color="#FF9E10"/>
            <stop offset="100%" stop-color="#FF600C"/>
          </linearGradient>
        </defs>
        <g clip-path="url(#rb-clip-${uid})">
          <path d="M32 32 L23.5 0 A32 32 0 0 1 62 46 Z" fill="url(#rb-orange-${uid})"/>
          <path d="M32 32 L62 46 A32 32 0 0 1 5 51 Z" fill="url(#rb-yellow-${uid})"/>
          <path d="M32 32 L5 51 A32 32 0 0 1 23.5 0 Z" fill="url(#rb-dark-${uid})"/>
          <path d="M32 32 L23.5 0 M32 32 L62 46 M32 32 L5 51" stroke="#0B0B0F" stroke-opacity="0.45" stroke-width="1.4"/>
        </g>
        <circle cx="32" cy="32" r="18.8" fill="#121218" stroke="#09090D" stroke-width="1.4"/>
        <circle cx="32" cy="32" r="16.2" fill="none" stroke="url(#rb-letter-${uid})" stroke-width="1.5" stroke-opacity="0.82"/>
        <path d="M25.4 42.5V21.5h8.2c4.4 0 7.1 2.4 7.1 6.2 0 2.7-1.4 4.8-3.8 5.6l4.4 9.2h-4.7l-3.9-8.3h-3.1v8.3h-4.2zm4.2-11.8h3.7c2.1 0 3.3-1.1 3.3-2.9s-1.2-2.8-3.3-2.8h-3.7v5.7z" fill="url(#rb-letter-${uid})"/>
      </svg>`;
  }

  function folderIconSvg(size = 13) {
    return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>`;
  }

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

  function themeLabel(theme) {
    switch (theme) {
      case 'purple': return 'Mor';
      case 'light': return 'Açık';
      default: return 'Siyah';
    }
  }

  function effectiveBookmarksBarMode() {
    if (state.settings.bookmarksBarMode) return state.settings.bookmarksBarMode;
    return state.settings.showBookmarksBar ? 'always' : 'hidden';
  }

  function patchSettings(patch) {
    const next = { ...state.settings, ...patch };
    if (Object.prototype.hasOwnProperty.call(patch, 'bookmarksBarMode')) {
      next.showBookmarksBar = patch.bookmarksBarMode !== 'hidden';
    } else if (Object.prototype.hasOwnProperty.call(patch, 'showBookmarksBar')) {
      next.bookmarksBarMode = patch.showBookmarksBar ? 'always' : 'hidden';
    }
    post({ type: 'updateSettings', settings: next });
  }

  function openBookmark(bm, forceNewTab = false) {
    if (forceNewTab || state.settings.bookmarksOpenInNewTab) {
      post({ type: 'newTab', url: bm.url, activate: true });
    } else {
      post({ type: 'navigate', input: bm.url });
    }
  }

  function copyTextToClipboard(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard
        .writeText(text)
        .then(() => showToast('URL panoya kopyalandı', 'success'))
        .catch(() => fallbackCopy(text));
    } else {
      fallbackCopy(text);
    }
  }

  function fallbackCopy(text) {
    try {
      const ta = document.createElement('textarea');
      ta.value = text;
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      document.execCommand('copy');
      document.body.removeChild(ta);
      showToast('URL panoya kopyalandı', 'success');
    } catch (_) {
      showToast('URL kopyalanamadı', 'error');
    }
  }

  function syncLayoutRect() {
    const rect = el.viewport.getBoundingClientRect();
    const overlayOpen = omniboxOpen || contextMenuOpen;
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
    }, 3600);
  }

  function setSidePanel(mode, forceOpen = false) {
    if (!forceOpen && activePanel === mode) {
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
    el.btnRamPill.classList.toggle('active', activePanel === 'memory');
    el.btnDownloads.classList.toggle('active', activePanel === 'downloads');
    el.btnExtensions.classList.toggle('active', activePanel === 'extensions');
    el.btnMenu.classList.toggle('active', activePanel === 'menu');
    renderBookmarksBar();
    requestAnimationFrame(syncLayoutRect);
  }

  function openBookmarkForm(mode, bmOrDefaults = {}) {
    bookmarkFormState = {
      mode,
      id: bmOrDefaults.id || '',
      title: bmOrDefaults.title || '',
      url: bmOrDefaults.url || '',
      folder: bmOrDefaults.folder || '',
    };
    setSidePanel('bookmarkForm', true);
    requestAnimationFrame(() => {
      const inp = document.getElementById('bm-form-title');
      if (inp) {
        inp.focus();
        inp.select();
      }
    });
  }

  function openBookmarkFolderPanel(folderName) {
    if (activePanel === 'bookmarkFolder' && activeFolderName === folderName) {
      setSidePanel(null);
      return;
    }
    activeFolderName = folderName;
    setSidePanel('bookmarkFolder', true);
  }

  function openSettingsSection(section) {
    settingsSection = section;
    setSidePanel(null);
    const tab = activeTab();
    if (tab && tab.url.trim().toLowerCase() === 'rust://settings') {
      renderInternalPage(true);
    } else {
      post({ type: 'newTab', url: 'rust://settings' });
    }
  }

  function closeOverlays() {
    let changed = false;
    if (omniboxOpen) {
      omniboxOpen = false;
      omniboxSelectedIdx = -1;
      el.omniboxOverlay.classList.add('hidden');
      changed = true;
    }
    if (contextMenuOpen) {
      contextMenuOpen = false;
      el.contextOverlay.classList.add('hidden');
      changed = true;
    }
    if (changed) syncLayoutRect();
  }

  function openContextMenu(clientX, clientY, items) {
    contextMenuOpen = true;
    omniboxOpen = false;
    el.omniboxOverlay.classList.add('hidden');

    el.tabContextMenu.innerHTML = items
      .map((item, idx) => {
        if (item.sep) return `<div class="ctx-sep"></div>`;
        return `<button class="ctx-item ${item.danger ? 'danger' : ''}" data-ctx-idx="${idx}">${escapeHtml(item.label)}</button>`;
      })
      .join('');

    el.tabContextMenu.querySelectorAll('[data-ctx-idx]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const item = items[Number(btn.dataset.ctxIdx)];
        closeOverlays();
        if (item && typeof item.action === 'function') {
          item.action();
        }
      });
    });

    const vRect = el.viewport.getBoundingClientRect();
    const estH = Math.min(340, items.length * 33 + 16);
    const estW = 236;
    const x = Math.max(8, Math.min(clientX - vRect.left, Math.max(8, vRect.width - estW)));
    const y = Math.max(8, Math.min(clientY - vRect.top, Math.max(8, vRect.height - estH)));
    el.tabContextMenu.style.left = `${x}px`;
    el.tabContextMenu.style.top = `${y}px`;

    el.contextOverlay.classList.remove('hidden');
    syncLayoutRect();
  }

  function openTabContextMenu(tab, clientX, clientY) {
    const isSplitSecond = state.splitTabId === tab.id;
    openContextMenu(clientX, clientY, [
      {
        label: isSplitSecond ? 'Bölünmüş Görünümü Kapat' : 'Yanında Aç (İkiye Böl)',
        action: () =>
          post({
            type: 'toggleSplitView',
            secondaryTabId: isSplitSecond ? null : tab.id,
          }),
      },
      { sep: true },
      { label: tab.pinned ? 'Sabitlemeyi Kaldır' : 'Sekmeyi Sabitle', action: () => post({ type: 'pinTab', id: tab.id }) },
      { label: tab.muted ? 'Sesi Aç' : 'Sesi Kapat', action: () => post({ type: 'muteTab', id: tab.id }) },
      { label: 'Sekmeyi Çoğalt', action: () => post({ type: 'duplicateTab', id: tab.id }) },
      { sep: true },
      { label: 'Kapatılan Sekmeyi Geri Aç', action: () => post({ type: 'reopenClosedTab' }) },
      { label: 'Sekmeyi Kapat', danger: true, action: () => post({ type: 'closeTab', id: tab.id }) },
    ]);
  }

  function openBookmarkContextMenu(bm, clientX, clientY, orientation = 'horizontal') {
    const moveBackLabel = orientation === 'horizontal' ? 'Sola taşı' : 'Yukarı taşı';
    const moveFwdLabel = orientation === 'horizontal' ? 'Sağa taşı' : 'Aşağı taşı';
    openContextMenu(clientX, clientY, [
      { label: 'Yeni sekmede aç', action: () => post({ type: 'newTab', url: bm.url, activate: true }) },
      { label: 'Gizli pencerede aç', action: () => post({ type: 'openUrlInIncognito', url: bm.url }) },
      { label: 'Düzenle…', action: () => openBookmarkForm('edit', bm) },
      { label: "URL'yi kopyala", action: () => copyTextToClipboard(bm.url) },
      { sep: true },
      { label: moveBackLabel, action: () => post({ type: 'moveBookmark', id: bm.id, delta: -1 }) },
      { label: moveFwdLabel, action: () => post({ type: 'moveBookmark', id: bm.id, delta: 1 }) },
      { sep: true },
      { label: 'Sil', danger: true, action: () => post({ type: 'deleteBookmark', id: bm.id }) },
    ]);
  }

  function openBookmarksBarEmptyMenu(clientX, clientY) {
    const tab = activeTab();
    const items = [];
    if (tab && !tab.isInternal) {
      items.push({
        label: 'Bu sayfayı yer imlerine ekle',
        action: () => post({ type: 'addBookmark', url: tab.url, title: tab.title || tab.url, folder: '' }),
      });
    }
    items.push(
      { label: 'Yeni yer imi ekle…', action: () => openBookmarkForm('add', { folder: '' }) },
      { label: 'Yer imi yöneticisi', action: () => post({ type: 'newTab', url: 'rust://bookmarks' }) },
      { sep: true },
      { label: 'Yer imleri çubuğunu gizle', action: () => patchSettings({ bookmarksBarMode: 'hidden' }) }
    );
    openContextMenu(clientX, clientY, items);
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
    if (state.splitTabId && tab.id === state.splitTabId) node.classList.add('split-secondary');
    if (tab.pinned) node.classList.add('pinned');
    if (tab.sleeping) node.classList.add('sleeping');
    node.title = tab.title || tab.url;

    if (tab.loading) {
      const spin = document.createElement('span');
      spin.className = 'tab-spinner';
      node.appendChild(spin);
    } else {
      const fav = document.createElement('span');
      fav.className = tab.isInternal ? 'tab-favicon internal-fav' : 'tab-favicon';
      if (tab.isInternal) {
        fav.innerHTML = brandLogoSvg(15, `tab-${tab.id}`);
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

    if (state.splitTabId && tab.id === state.splitTabId && !tab.pinned) {
      const splitBadge = document.createElement('span');
      splitBadge.className = 'tab-badge split';
      splitBadge.title = 'Sağ bölmede açık';
      splitBadge.textContent = '2';
      node.appendChild(splitBadge);
    }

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

  function renderBookmarksBar() {
    const tab = activeTab();
    const mode = effectiveBookmarksBarMode();
    const isNewTab = Boolean(tab && tab.url.trim().toLowerCase() === 'rust://newtab');
    const showBm = mode === 'always' || (mode === 'newTabOnly' && isNewTab);

    el.bookmarksBar.classList.toggle('hidden', !showBm);
    el.bookmarksBar.classList.toggle('compact', Boolean(state.settings.bookmarksCompact));
    if (!showBm) return;

    el.bookmarksItems.innerHTML = '';
    const showIcons = state.settings.bookmarksShowIcons !== false;
    const rootBookmarks = state.bookmarks.filter((b) => !(b.folder || '').trim());
    const folders = state.bookmarkFolders || [];

    for (const bm of rootBookmarks) {
      const btn = document.createElement('button');
      btn.className = 'bm-chip';
      btn.title = `${bm.title}\n${bm.url}`;
      const fav = showIcons ? faviconUrlFor(bm.url, '') : '';
      btn.innerHTML = `${fav ? `<img src="${escapeHtml(fav)}" alt="">` : ''}<span>${escapeHtml(bm.title)}</span>`;
      btn.addEventListener('click', () => openBookmark(bm));
      btn.addEventListener('auxclick', (e) => {
        if (e.button === 1) {
          e.preventDefault();
          post({ type: 'newTab', url: bm.url, activate: false });
        }
      });
      btn.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        e.stopPropagation();
        openBookmarkContextMenu(bm, e.clientX, e.clientY, 'horizontal');
      });
      el.bookmarksItems.appendChild(btn);
    }

    for (const folder of folders) {
      const count = state.bookmarks.filter((b) => (b.folder || '').trim() === folder).length;
      if (count === 0) continue;
      const fbtn = document.createElement('button');
      fbtn.className = 'bm-chip folder';
      if (activePanel === 'bookmarkFolder' && activeFolderName === folder) {
        fbtn.classList.add('active');
      }
      fbtn.title = `${folder} (${count} yer imi)`;
      fbtn.innerHTML = `${folderIconSvg(13)}<span>${escapeHtml(folder)}</span><span class="bm-folder-count">${count}</span>`;
      fbtn.addEventListener('click', () => openBookmarkFolderPanel(folder));
      fbtn.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        e.stopPropagation();
        openContextMenu(e.clientX, e.clientY, [
          { label: 'Yan panelde aç', action: () => openBookmarkFolderPanel(folder) },
          {
            label: 'Yer imi yöneticisinde aç',
            action: () => {
              bookmarksSelectedFolder = folder;
              post({ type: 'newTab', url: 'rust://bookmarks' });
            },
          },
          { label: 'Bu klasöre yeni yer imi ekle…', action: () => openBookmarkForm('add', { folder }) },
        ]);
      });
      el.bookmarksItems.appendChild(fbtn);
    }

    if (rootBookmarks.length === 0 && folders.length === 0) {
      const hint = document.createElement('span');
      hint.style.cssText = 'color: var(--text-muted); font-size: 11.5px; padding: 0 4px;';
      hint.textContent = 'Yer imi eklemek için yıldıza (Ctrl+D) tıklayın veya sağ tıklayın';
      el.bookmarksItems.appendChild(hint);
    }
  }

  function renderToolbar() {
    const splitOn = Boolean(state.splitTabId);
    if (el.btnSplit) {
      el.btnSplit.classList.toggle('active', splitOn);
      el.btnSplit.title = splitOn ? 'Bölünmüş Görünümü Kapat' : 'Ekranı İkiye Böl (Çift Sekme)';
    }
    if (el.btnSplitSwap) {
      el.btnSplitSwap.classList.toggle('hidden', !splitOn);
    }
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

    // Compact BT Memory Saver pill (ONLY "BT" inside pill; full live metrics in tooltip & side panel)
    el.ramText.textContent = 'BT';
    el.btnRamPill.title = `Bellek Tasarrufu — ${state.ramMb} MB · ${state.sleepingCount} uyuyan sekme`;

    // Bookmarks bar
    renderBookmarksBar();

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
    contextMenuOpen = false;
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

    if (activePanel === 'memory') {
      el.sidePanelTitle.textContent = 'Bellek Tasarrufu (BT)';
      const s = state.settings;
      const tabRows = state.tabs
        .map((t) => {
          const status =
            t.id === state.activeTabId
              ? 'Aktif'
              : t.sleeping
                ? 'Uyuyor'
                : t.pinned
                  ? 'Sabitli'
                  : t.audible
                    ? 'Sesli'
                    : 'Açık';
          const badgeClass = t.sleeping ? 'badge ok' : t.id === state.activeTabId ? 'badge accent' : 'badge';
          return `
            <div class="list-row" style="padding:8px 10px">
              <div class="list-row-main" data-sp-tab="${t.id}">
                <div class="list-row-title">${escapeHtml(t.title || t.url)}</div>
                <div class="list-row-sub">${escapeHtml(t.url)}</div>
              </div>
              <span class="${badgeClass}">${status}</span>
            </div>`;
        })
        .join('');

      el.sidePanelBody.innerHTML = `
        <div class="stats-strip" style="grid-template-columns:1fr 1fr">
          <div class="stat-card">
            <span class="stat-value accent">${state.ramMb} MB</span>
            <span class="stat-label">Canlı Bellek</span>
          </div>
          <div class="stat-card">
            <span class="stat-value">${state.sleepingCount}</span>
            <span class="stat-label">Uyuyan Sekme</span>
          </div>
        </div>
        <div class="card" style="margin-bottom:0">
          <div class="setting-row" style="border-top:none;padding-top:0">
            <div class="setting-info">
              <span class="setting-name">Otomatik Uyutma</span>
              <span class="setting-desc">Etkin olmayan sekmeleri dondurur</span>
            </div>
            <select class="select-input" id="sp-sleep-timeout">
              <option value="60" ${s.sleepTimeoutSecs === 60 ? 'selected' : ''}>1 dk</option>
              <option value="300" ${s.sleepTimeoutSecs === 300 ? 'selected' : ''}>5 dk</option>
              <option value="900" ${s.sleepTimeoutSecs === 900 ? 'selected' : ''}>15 dk</option>
              <option value="1800" ${s.sleepTimeoutSecs === 1800 ? 'selected' : ''}>30 dk</option>
              <option value="0" ${s.sleepTimeoutSecs === 0 ? 'selected' : ''}>Kapalı</option>
            </select>
          </div>
          <button class="btn-primary" id="sp-sleep-now" style="width:100%;margin-top:8px">Arka Plan Sekmelerini Uyut</button>
        </div>
        <div class="card" style="margin-bottom:0;padding:12px">
          <div class="card-title" style="margin-bottom:6px"><span>Sekme Durumları</span><span class="badge">${state.tabs.length}</span></div>
          ${tabRows}
        </div>
        <button class="btn-secondary" id="sp-open-memory-settings" style="width:100%">Bellek Ayarlarını Aç</button>
      `;

      document.getElementById('sp-sleep-timeout')?.addEventListener('change', (e) => {
        patchSettings({ sleepTimeoutSecs: Number(e.target.value) });
      });
      document.getElementById('sp-sleep-now')?.addEventListener('click', () => {
        post({ type: 'sleepBackgroundTabs' });
      });
      document.getElementById('sp-open-memory-settings')?.addEventListener('click', () => {
        openSettingsSection('memory');
      });
      el.sidePanelBody.querySelectorAll('[data-sp-tab]').forEach((node) => {
        node.addEventListener('click', () => post({ type: 'switchTab', id: Number(node.dataset.spTab) }));
      });
      return;
    }

    if (activePanel === 'shield') {
      el.sidePanelTitle.textContent = 'Kalkan ve Gizlilik';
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
        <button class="btn-secondary" id="sp-open-adblock-settings" style="width:100%">Engelleme Ayarlarını Aç</button>
      `;

      document.getElementById('sp-adblock-global')?.addEventListener('change', (e) => {
        post({ type: 'setAdblockEnabled', enabled: e.target.checked });
      });
      document.getElementById('sp-toggle-site')?.addEventListener('click', () => {
        post({ type: 'toggleSiteWhitelist', host });
      });
      document.getElementById('sp-open-adblock-settings')?.addEventListener('click', () => {
        openSettingsSection('privacy');
      });
      return;
    }

    if (activePanel === 'bookmarkForm') {
      const isEdit = bookmarkFormState.mode === 'edit';
      el.sidePanelTitle.textContent = isEdit ? 'Yer İmini Düzenle' : 'Yeni Yer İmi Ekle';
      const folderOptions = (state.bookmarkFolders || [])
        .map((f) => `<option value="${escapeHtml(f)}"></option>`)
        .join('');

      el.sidePanelBody.innerHTML = `
        <form id="bm-edit-form" class="card" style="margin-bottom:0">
          <div class="bm-form-group">
            <label class="bm-form-label" for="bm-form-title">İsim</label>
            <input class="text-input" id="bm-form-title" value="${escapeHtml(bookmarkFormState.title)}" placeholder="Örn: GitHub" required />
          </div>
          <div class="bm-form-group">
            <label class="bm-form-label" for="bm-form-url">URL</label>
            <input class="text-input" id="bm-form-url" value="${escapeHtml(bookmarkFormState.url)}" placeholder="https://ornek.com" required />
          </div>
          <div class="bm-form-group">
            <label class="bm-form-label" for="bm-form-folder">Klasör</label>
            <input class="text-input" id="bm-form-folder" list="bm-folder-datalist" value="${escapeHtml(bookmarkFormState.folder)}" placeholder="Boş bırak = Yer İmleri Çubuğu" />
            <datalist id="bm-folder-datalist">${folderOptions}</datalist>
          </div>
          <div class="action-grid" style="margin-top:14px">
            <button type="submit" class="btn-primary" style="flex:1">Kaydet</button>
            <button type="button" class="btn-secondary" id="bm-form-cancel">İptal</button>
          </div>
          ${
            isEdit
              ? `<button type="button" class="btn-danger" id="bm-form-delete" style="width:100%;margin-top:8px">Yer İmini Sil</button>`
              : ''
          }
        </form>
      `;

      document.getElementById('bm-edit-form')?.addEventListener('submit', (e) => {
        e.preventDefault();
        const title = document.getElementById('bm-form-title').value.trim();
        const url = document.getElementById('bm-form-url').value.trim();
        const folder = document.getElementById('bm-form-folder').value.trim();
        if (!url) return;
        if (isEdit) {
          post({ type: 'updateBookmark', id: bookmarkFormState.id, title, url, folder });
        } else {
          post({ type: 'addBookmark', title, url, folder });
        }
        setSidePanel(null);
      });
      document.getElementById('bm-form-cancel')?.addEventListener('click', () => setSidePanel(null));
      document.getElementById('bm-form-delete')?.addEventListener('click', () => {
        if (bookmarkFormState.id) {
          post({ type: 'deleteBookmark', id: bookmarkFormState.id });
        }
        setSidePanel(null);
      });
      return;
    }

    if (activePanel === 'bookmarkFolder') {
      el.sidePanelTitle.textContent = activeFolderName || 'Klasör';
      const items = state.bookmarks.filter((b) => (b.folder || '').trim() === activeFolderName);
      const showIcons = state.settings.bookmarksShowIcons !== false;

      el.sidePanelBody.innerHTML = `
        <div class="action-grid">
          <button class="btn-primary small" id="sp-folder-add" style="flex:1">+ Yer İmi Ekle</button>
          <button class="btn-secondary small" id="sp-folder-mgr">Yönetici</button>
        </div>
        ${
          items.length === 0
            ? `<div class="empty-state">Bu klasörde yer imi yok.</div>`
            : `<div class="card" style="padding:8px;margin-bottom:0">
                ${items
                  .map((bm) => {
                    const fav = showIcons ? faviconUrlFor(bm.url, '') : '';
                    return `
                    <div class="list-row" data-sp-bm-id="${escapeHtml(bm.id)}" style="padding:8px 10px">
                      ${
                        showIcons
                          ? `<span class="bm-row-fav">${fav ? `<img src="${escapeHtml(fav)}" alt="">` : escapeHtml((bm.title || 'Y').slice(0, 1).toUpperCase())}</span>`
                          : ''
                      }
                      <div class="list-row-main" data-sp-bm-open="${escapeHtml(bm.id)}">
                        <div class="list-row-title">${escapeHtml(bm.title)}</div>
                        <div class="list-row-sub">${escapeHtml(bm.url)}</div>
                      </div>
                      <button class="icon-btn small" data-sp-bm-edit="${escapeHtml(bm.id)}" title="Düzenle">
                        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4Z"/></svg>
                      </button>
                    </div>`;
                  })
                  .join('')}
              </div>`
        }
      `;

      document.getElementById('sp-folder-add')?.addEventListener('click', () => {
        openBookmarkForm('add', { folder: activeFolderName });
      });
      document.getElementById('sp-folder-mgr')?.addEventListener('click', () => {
        bookmarksSelectedFolder = activeFolderName;
        setSidePanel(null);
        post({ type: 'newTab', url: 'rust://bookmarks' });
      });

      el.sidePanelBody.querySelectorAll('[data-sp-bm-open]').forEach((node) => {
        const bm = items.find((x) => x.id === node.dataset.spBmOpen);
        if (!bm) return;
        node.addEventListener('click', () => openBookmark(bm));
      });
      el.sidePanelBody.querySelectorAll('[data-sp-bm-edit]').forEach((btn) => {
        const bm = items.find((x) => x.id === btn.dataset.spBmEdit);
        if (!bm) return;
        btn.addEventListener('click', (e) => {
          e.stopPropagation();
          openBookmarkForm('edit', bm);
        });
      });
      el.sidePanelBody.querySelectorAll('[data-sp-bm-id]').forEach((row) => {
        const bm = items.find((x) => x.id === row.dataset.spBmId);
        if (!bm) return;
        row.addEventListener('contextmenu', (e) => {
          e.preventDefault();
          openBookmarkContextMenu(bm, e.clientX, e.clientY, 'vertical');
        });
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
        <button class="menu-item" data-m="toggleTheme"><span>Tema: ${themeLabel(state.settings.theme)}</span><span class="menu-shortcut">Değiştir</span></button>
        <button class="menu-item" data-m="importChrome"><span>Chrome'dan Verileri Aktar</span><span class="menu-shortcut">İçe Aktar</span></button>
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
          if (m === 'importChrome') post({ type: 'importChromeData' });
          if (m === 'toggleLayout') {
            const next = state.settings.tabLayout === 'horizontal' ? 'vertical' : 'horizontal';
            patchSettings({ tabLayout: next });
          }
          if (m === 'toggleTheme') {
            const order = ['dark', 'purple', 'light'];
            const idx = order.indexOf(state.settings.theme);
            const next = order[(idx + 1) % order.length];
            patchSettings({ theme: next });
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

    const focusedInside =
      el.internalPage.contains(document.activeElement) &&
      (document.activeElement.tagName === 'INPUT' || document.activeElement.tagName === 'SELECT');
    const dlSig = state.downloads
      .map((d) => `${d.id}:${d.state}:${d.receivedBytes}:${d.totalBytes}`)
      .join(',');
    const extSig = state.extensions
      .map((e) => `${e.id}:${e.enabled}:${e.name}`)
      .join(',');
    const bmSig = state.bookmarks
      .map((b) => `${b.id}:${b.title}:${b.url}:${b.folder || ''}`)
      .join('|');
    const renderKey = `${route}:${settingsSection}:${bookmarksSelectedFolder}:${confirmClearBookmarks}:${renamingFolderKey || ''}:${state.totalBlocked}:${state.ramMb}:${state.sleepingCount}:${bmSig}:${state.history.length}:${dlSig}:${extSig}:${JSON.stringify(state.settings)}`;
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
            ${
              state.incognito
                ? `<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12h20"/><path d="M5 12 7 5h10l2 7"/><circle cx="8" cy="17" r="3"/><circle cx="16" cy="17" r="3"/><path d="M11 17h2"/></svg>`
                : brandLogoSvg(58, 'newtab')
            }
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
    const bmMode = effectiveBookmarksBarMode();
    const folders = state.bookmarkFolders || [];
    const navItems = [
      { id: 'appearance', label: 'Görünüm ve Tema', icon: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="13.5" cy="6.5" r="1.5"/><circle cx="17.5" cy="10.5" r="1.5"/><circle cx="8.5" cy="7.5" r="1.5"/><circle cx="6.5" cy="12.5" r="1.5"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.9 0 1.6-.7 1.6-1.6 0-.4-.2-.8-.4-1.1-.3-.3-.4-.7-.4-1.1 0-.9.7-1.6 1.6-1.6H16c3.3 0 6-2.7 6-6 0-4.9-4.5-8.6-10-8.6Z"/></svg>` },
      { id: 'bookmarks', label: 'Yer İmleri Ayarları', icon: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>` },
      { id: 'privacy', label: 'Reklam Engelleyici ve Gizlilik', icon: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/></svg>` },
      { id: 'memory', label: 'Bellek Tasarrufu (BT)', icon: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>` },
      { id: 'search', label: 'Arama ve Başlangıç', icon: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/></svg>` },
      { id: 'extensions', label: 'Uzantılar ve Mağaza', icon: `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 2L2 7l10 5 10-5-10-5z"/><path d="M2 17l10 5 10-5"/><path d="M2 12l10 5 10-5"/></svg>` },
    ];

    let contentHtml = '';

    if (settingsSection === 'appearance') {
      contentHtml = `
        <div class="page-header">
          <div>
            <h1 class="page-title">Görünüm ve Tema</h1>
            <p class="page-subtitle">Arayüz renk paleti ve sekme çubuğu düzeni</p>
          </div>
        </div>
        <section class="card">
          <div class="card-title">Renk Teması</div>
          <div class="theme-cards-grid">
            <button class="theme-card ${s.theme === 'dark' ? 'selected' : ''}" data-pick-theme="dark">
              <div class="theme-preview" style="background:#070709">
                <div class="theme-preview-tabs">
                  <div class="theme-preview-tab" style="background:#0E0E12;border:1px solid #20202A"></div>
                  <div class="theme-preview-tab" style="background:#141419"></div>
                </div>
                <div class="theme-preview-bar" style="background:#09090D;border:1px solid #20202A">
                  <div class="theme-preview-dot" style="background:#FF8A1E"></div>
                  <div class="theme-preview-dot" style="background:#FFD028"></div>
                </div>
                <div class="theme-preview-body" style="background:#141419">
                  <div class="theme-preview-pill" style="background:#FF8A1E"></div>
                </div>
              </div>
              <div class="theme-card-meta">
                <div>
                  <div class="theme-card-name">Siyah</div>
                  <div class="theme-card-sub">Ana Tema · Obsidyen</div>
                </div>
                ${s.theme === 'dark' ? `<span class="badge accent">Aktif</span>` : ''}
              </div>
            </button>

            <button class="theme-card ${s.theme === 'purple' ? 'selected' : ''}" data-pick-theme="purple">
              <div class="theme-preview" style="background:#0B0714">
                <div class="theme-preview-tabs">
                  <div class="theme-preview-tab" style="background:#130D22;border:1px solid #2E204D"></div>
                  <div class="theme-preview-tab" style="background:#1B1230"></div>
                </div>
                <div class="theme-preview-bar" style="background:#0E091A;border:1px solid #2E204D">
                  <div class="theme-preview-dot" style="background:#A855F7"></div>
                  <div class="theme-preview-dot" style="background:#C084FC"></div>
                </div>
                <div class="theme-preview-body" style="background:#1B1230">
                  <div class="theme-preview-pill" style="background:#A855F7"></div>
                </div>
              </div>
              <div class="theme-card-meta">
                <div>
                  <div class="theme-card-name">Mor</div>
                  <div class="theme-card-sub">İkincil Tema · Gece Moru</div>
                </div>
                ${s.theme === 'purple' ? `<span class="badge accent">Aktif</span>` : ''}
              </div>
            </button>

            <button class="theme-card ${s.theme === 'light' ? 'selected' : ''}" data-pick-theme="light">
              <div class="theme-preview" style="background:#E6E9EF;border-color:#D6DBE5">
                <div class="theme-preview-tabs">
                  <div class="theme-preview-tab" style="background:#F5F6F9;border:1px solid #D6DBE5"></div>
                  <div class="theme-preview-tab" style="background:#FFFFFF"></div>
                </div>
                <div class="theme-preview-bar" style="background:#ECEFF4;border:1px solid #D6DBE5">
                  <div class="theme-preview-dot" style="background:#E06B14"></div>
                  <div class="theme-preview-dot" style="background:#0D9468"></div>
                </div>
                <div class="theme-preview-body" style="background:#FFFFFF">
                  <div class="theme-preview-pill" style="background:#E06B14"></div>
                </div>
              </div>
              <div class="theme-card-meta">
                <div>
                  <div class="theme-card-name">Açık</div>
                  <div class="theme-card-sub">Aydınlık Arayüz</div>
                </div>
                ${s.theme === 'light' ? `<span class="badge accent">Aktif</span>` : ''}
              </div>
            </button>
          </div>
        </section>

        <section class="card">
          <div class="card-title">Sekme Düzeni</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Sekme Çubuğu Konumu</span>
              <span class="setting-desc">Üstte klasik yatay Chrome sekmeleri veya solda dikey sekme kenar çubuğu</span>
            </div>
            <select class="select-input" id="set-layout">
              <option value="horizontal" ${s.tabLayout === 'horizontal' ? 'selected' : ''}>Yatay Sekmeler</option>
              <option value="vertical" ${s.tabLayout === 'vertical' ? 'selected' : ''}>Dikey Kenar Çubuğu</option>
            </select>
          </div>
        </section>
      `;
    } else if (settingsSection === 'bookmarks') {
      const folderRows =
        folders.length === 0
          ? `<div class="setting-desc" style="padding:6px 0">Henüz özel klasör bulunmuyor. Yer imlerini düzenlerken klasör adı yazabilirsiniz.</div>`
          : folders
              .map((folder) => {
                const count = state.bookmarks.filter((b) => (b.folder || '').trim() === folder).length;
                const isRenaming = renamingFolderKey === folder;
                return `
                  <div class="setting-row">
                    <div class="setting-info" style="flex:1">
                      ${
                        isRenaming
                          ? `<div class="inline-form" style="margin-top:0">
                              <input class="text-input" id="set-rename-folder-inp" value="${escapeHtml(folder)}" />
                              <button class="btn-primary small" id="set-rename-folder-save">Kaydet</button>
                              <button class="btn-secondary small" id="set-rename-folder-cancel">İptal</button>
                            </div>`
                          : `<span class="setting-name">${escapeHtml(folder)}</span>
                             <span class="setting-desc">${count} yer imi</span>`
                      }
                    </div>
                    ${
                      isRenaming
                        ? ''
                        : `<button class="btn-secondary small" data-rename-folder="${escapeHtml(folder)}">Yeniden Adlandır</button>`
                    }
                  </div>`;
              })
              .join('');

      contentHtml = `
        <div class="page-header">
          <div>
            <h1 class="page-title">Yer İmleri Ayarları</h1>
            <p class="page-subtitle">Yer imleri çubuğu, klasörler ve Google Chrome veri aktarımı</p>
          </div>
          <span class="badge accent">${state.bookmarks.length} yer imi</span>
        </div>

        <section class="card">
          <div class="card-title">Yer İmleri Çubuğu Görünümü</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Çubuk Görünürlüğü</span>
              <span class="setting-desc">Hızlı geçiş kısayolu: Ctrl+Shift+B</span>
            </div>
            <select class="select-input" id="set-bm-mode">
              <option value="always" ${bmMode === 'always' ? 'selected' : ''}>Her zaman göster</option>
              <option value="newTabOnly" ${bmMode === 'newTabOnly' ? 'selected' : ''}>Sadece Yeni Sekmede</option>
              <option value="hidden" ${bmMode === 'hidden' ? 'selected' : ''}>Gizli</option>
            </select>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Site Simgelerini Göster</span>
              <span class="setting-desc">Yer imleri çubuğu ve yöneticisinde site ikonlarını (favicon) gösterir</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-bm-icons" ${s.bookmarksShowIcons !== false ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Kompakt Görünüm</span>
              <span class="setting-desc">Çubukta daha fazla yer imi görmek için ince aralıklar kullanır</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-bm-compact" ${s.bookmarksCompact ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Tıklayınca Yeni Sekmede Aç</span>
              <span class="setting-desc">Yer imine sol tıkladığınızda mevcut sekme yerine yeni sekmede açar</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-bm-newtab" ${s.bookmarksOpenInNewTab ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
        </section>

        <section class="card">
          <div class="card-title">İçe / Dışa Aktarma ve Yönetim</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Google Chrome'dan Verileri Aktar</span>
              <span class="setting-desc">Yerel Chrome profilindeki yer imleri, geçmiş ve indirmeleri Rust Browser'a aktarır</span>
            </div>
            <button class="btn-primary small" id="set-import-chrome" ${state.incognito ? 'disabled' : ''}>Google Chrome'dan Verileri Aktar</button>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Yedekle ve Yönet</span>
              <span class="setting-desc">Netscape HTML formatında dışa aktarın veya tam yöneticiyi açın</span>
            </div>
            <div class="list-row-actions">
              <button class="btn-secondary small" id="set-export-bm">HTML Olarak Dışa Aktar</button>
              <button class="btn-secondary small" id="set-open-bm-mgr">Yer İmi Yöneticisi</button>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Tüm Yer İmlerini Sil</span>
              <span class="setting-desc">Bu işlem tüm kayıtlı yer imlerini ve klasörleri kalıcı olarak temizler</span>
            </div>
            ${
              confirmClearBookmarks
                ? `<div class="list-row-actions">
                    <button class="btn-danger small" id="set-clear-bm-confirm">Eminim, Hepsini Sil</button>
                    <button class="btn-secondary small" id="set-clear-bm-cancel">Vazgeç</button>
                  </div>`
                : `<button class="btn-danger small" id="set-clear-bm-ask" ${state.bookmarks.length === 0 ? 'disabled' : ''}>Tüm Yer İmlerini Sil</button>`
            }
          </div>
        </section>

        <section class="card">
          <div class="card-title"><span>Yer İmi Klasörleri</span><span class="badge">${folders.length}</span></div>
          ${folderRows}
        </section>
      `;
    } else if (settingsSection === 'privacy') {
      contentHtml = `
        <div class="page-header">
          <div>
            <h1 class="page-title">Reklam Engelleyici ve Gizlilik</h1>
            <p class="page-subtitle">Ağ filtreleme kuralları, beyaz liste ve tarama verileri</p>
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
          <div class="card-title">Tarama Verilerini Temizle</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Geçmiş ve İndirmeler</span>
              <span class="setting-desc">${state.history.length} geçmiş kaydı · ${state.downloads.length} indirme kaydı</span>
            </div>
            <div class="list-row-actions">
              <button class="btn-danger small" id="set-clear-history">Geçmişi Temizle</button>
              <button class="btn-secondary small" id="set-clear-downloads">İndirmeleri Temizle</button>
            </div>
          </div>
        </section>
      `;
    } else if (settingsSection === 'memory') {
      contentHtml = `
        <div class="page-header">
          <div>
            <h1 class="page-title">Bellek Tasarrufu (BT)</h1>
            <p class="page-subtitle">Arka plan sekmelerini dondurarak RAM kullanımını minimumda tutun</p>
          </div>
        </div>
        <div class="stats-strip" style="margin-bottom:14px">
          <div class="stat-card">
            <span class="stat-value accent">${state.ramMb} MB</span>
            <span class="stat-label">Canlı Toplam RAM</span>
          </div>
          <div class="stat-card">
            <span class="stat-value">${state.sleepingCount}</span>
            <span class="stat-label">Uyuyan Sekme</span>
          </div>
          <div class="stat-card">
            <span class="stat-value">${state.tabs.length}</span>
            <span class="stat-label">Toplam Açık Sekme</span>
          </div>
        </div>
        <section class="card">
          <div class="card-title">Uyutma Politikası</div>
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
      `;
    } else if (settingsSection === 'search') {
      contentHtml = `
        <div class="page-header">
          <div>
            <h1 class="page-title">Arama ve Başlangıç</h1>
            <p class="page-subtitle">Varsayılan arama motoru ve oturum kurtarma ayarları</p>
          </div>
        </div>
        <section class="card">
          <div class="card-title">Arama Motoru</div>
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
        </section>
        <section class="card">
          <div class="card-title">Başlangıç</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Başlangıçta Oturumu Geri Yükle</span>
              <span class="setting-desc">Arka plan sekmeleri tıklanana kadar sıfır bellek harcayarak uyku halinde bekler</span>
            </div>
            <label class="switch">
              <input type="checkbox" id="set-restore" ${s.restoreSession ? 'checked' : ''}>
              <span class="switch-slider"></span>
            </label>
          </div>
        </section>
      `;
    } else if (settingsSection === 'extensions') {
      const enabledCount = state.extensions.filter((e) => e.enabled).length;
      contentHtml = `
        <div class="page-header">
          <div>
            <h1 class="page-title">Uzantılar ve Chrome Mağazası</h1>
            <p class="page-subtitle">Manifest V3 ve Chrome Web Mağazası (.crx) uzantı desteği</p>
          </div>
        </div>
        <div class="stats-strip" style="grid-template-columns:1fr 1fr;margin-bottom:14px">
          <div class="stat-card">
            <span class="stat-value">${state.extensions.length}</span>
            <span class="stat-label">Kurulu Uzantı</span>
          </div>
          <div class="stat-card">
            <span class="stat-value accent">${enabledCount}</span>
            <span class="stat-label">Etkin Uzantı</span>
          </div>
        </div>
        <section class="card">
          <div class="card-title">Hızlı İşlemler</div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Uzantı Yöneticisi</span>
              <span class="setting-desc">Yüklü uzantıları etkinleştirin, devre dışı bırakın veya kaldırın</span>
            </div>
            <button class="btn-secondary small" id="set-open-ext-mgr">Uzantıları Yönet</button>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Chrome Web Mağazası</span>
              <span class="setting-desc">Herhangi bir uzantı sayfasında üstteki Kur çubuğuyla tek tıkla yükleyin</span>
            </div>
            <button class="btn-primary small" id="set-open-cws">Chrome Mağazasını Aç</button>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-name">Paketlenmemiş Uzantı Yükle</span>
              <span class="setting-desc">Bilgisayarınızdan manifest.json içeren bir klasör seçin</span>
            </div>
            <button class="btn-secondary small" id="set-pick-unpacked">Klasör Seç</button>
          </div>
        </section>
      `;
    }

    el.internalPage.innerHTML = `
      <div class="settings-shell">
        <nav class="settings-nav">
          <div class="settings-nav-heading">Ayarlar</div>
          ${navItems
            .map(
              (item) => `
            <button class="settings-nav-item ${settingsSection === item.id ? 'active' : ''}" data-set-nav="${item.id}">
              ${item.icon}
              <span>${escapeHtml(item.label)}</span>
            </button>`
            )
            .join('')}
        </nav>
        <div class="settings-content">${contentHtml}</div>
      </div>
    `;

    el.internalPage.querySelectorAll('[data-set-nav]').forEach((btn) => {
      btn.addEventListener('click', () => {
        settingsSection = btn.dataset.setNav;
        confirmClearBookmarks = false;
        renamingFolderKey = null;
        renderInternalPage(true);
      });
    });

    // Appearance bindings
    el.internalPage.querySelectorAll('[data-pick-theme]').forEach((card) => {
      card.addEventListener('click', () => patchSettings({ theme: card.dataset.pickTheme }));
    });
    document.getElementById('set-layout')?.addEventListener('change', (e) => patchSettings({ tabLayout: e.target.value }));

    // Bookmarks bindings
    document.getElementById('set-bm-mode')?.addEventListener('change', (e) => patchSettings({ bookmarksBarMode: e.target.value }));
    document.getElementById('set-bm-icons')?.addEventListener('change', (e) => patchSettings({ bookmarksShowIcons: e.target.checked }));
    document.getElementById('set-bm-compact')?.addEventListener('change', (e) => patchSettings({ bookmarksCompact: e.target.checked }));
    document.getElementById('set-bm-newtab')?.addEventListener('change', (e) => patchSettings({ bookmarksOpenInNewTab: e.target.checked }));
    document.getElementById('set-import-chrome')?.addEventListener('click', () => post({ type: 'importChromeData' }));
    document.getElementById('set-export-bm')?.addEventListener('click', () => post({ type: 'exportBookmarksHtml' }));
    document.getElementById('set-open-bm-mgr')?.addEventListener('click', () => post({ type: 'newTab', url: 'rust://bookmarks' }));
    document.getElementById('set-clear-bm-ask')?.addEventListener('click', () => {
      confirmClearBookmarks = true;
      renderInternalPage(true);
    });
    document.getElementById('set-clear-bm-cancel')?.addEventListener('click', () => {
      confirmClearBookmarks = false;
      renderInternalPage(true);
    });
    document.getElementById('set-clear-bm-confirm')?.addEventListener('click', () => {
      confirmClearBookmarks = false;
      post({ type: 'clearBookmarks' });
    });

    el.internalPage.querySelectorAll('[data-rename-folder]').forEach((btn) => {
      btn.addEventListener('click', () => {
        renamingFolderKey = btn.dataset.renameFolder;
        renderInternalPage(true);
        requestAnimationFrame(() => {
          const inp = document.getElementById('set-rename-folder-inp');
          if (inp) {
            inp.focus();
            inp.select();
          }
        });
      });
    });
    const commitFolderRename = () => {
      const inp = document.getElementById('set-rename-folder-inp');
      if (!inp || !renamingFolderKey) return;
      const oldName = renamingFolderKey;
      const newName = inp.value.trim();
      renamingFolderKey = null;
      if (newName && newName !== oldName) {
        post({ type: 'renameBookmarkFolder', oldName, newName });
      } else {
        renderInternalPage(true);
      }
    };
    document.getElementById('set-rename-folder-save')?.addEventListener('click', commitFolderRename);
    document.getElementById('set-rename-folder-cancel')?.addEventListener('click', () => {
      renamingFolderKey = null;
      renderInternalPage(true);
    });
    document.getElementById('set-rename-folder-inp')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') commitFolderRename();
      if (e.key === 'Escape') {
        renamingFolderKey = null;
        renderInternalPage(true);
      }
    });

    // Privacy bindings
    document.getElementById('set-adblock')?.addEventListener('change', (e) => patchSettings({ adblockEnabled: e.target.checked }));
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

    // Memory bindings
    document.getElementById('set-sleep-timeout')?.addEventListener('change', (e) => patchSettings({ sleepTimeoutSecs: Number(e.target.value) }));
    document.getElementById('set-sleep-now')?.addEventListener('click', () => post({ type: 'sleepBackgroundTabs' }));

    // Search bindings
    document.getElementById('set-engine')?.addEventListener('change', (e) => patchSettings({ searchEngine: e.target.value }));
    document.getElementById('set-restore')?.addEventListener('change', (e) => patchSettings({ restoreSession: e.target.checked }));

    // Extensions bindings
    document.getElementById('set-open-ext-mgr')?.addEventListener('click', () => post({ type: 'newTab', url: 'rust://extensions' }));
    document.getElementById('set-open-cws')?.addEventListener('click', () => post({ type: 'newTab', url: 'https://chromewebstore.google.com' }));
    document.getElementById('set-pick-unpacked')?.addEventListener('click', () => post({ type: 'pickUnpackedExtension' }));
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
            <input class="text-input search-pill" id="hist-search" placeholder="Geçmişte ara..." value="${escapeHtml(historyQuery)}" style="width:250px" />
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
    const folders = state.bookmarkFolders || [];
    if (
      bookmarksSelectedFolder !== '__all__' &&
      bookmarksSelectedFolder !== '' &&
      !folders.includes(bookmarksSelectedFolder)
    ) {
      bookmarksSelectedFolder = '__all__';
    }

    const q = bookmarksQuery.trim().toLowerCase();
    const rootCount = state.bookmarks.filter((b) => !(b.folder || '').trim()).length;
    const filtered = state.bookmarks.filter((b) => {
      const folder = (b.folder || '').trim();
      if (bookmarksSelectedFolder === '' && folder !== '') return false;
      if (bookmarksSelectedFolder !== '__all__' && bookmarksSelectedFolder !== '' && folder !== bookmarksSelectedFolder) {
        return false;
      }
      if (!q) return true;
      return (
        b.title.toLowerCase().includes(q) ||
        b.url.toLowerCase().includes(q) ||
        folder.toLowerCase().includes(q)
      );
    });

    const showIcons = state.settings.bookmarksShowIcons !== false;
    const currentFolderTitle =
      bookmarksSelectedFolder === '__all__'
        ? 'Tüm Yer İmleri'
        : bookmarksSelectedFolder === ''
          ? 'Yer İmleri Çubuğu'
          : bookmarksSelectedFolder;

    el.internalPage.innerHTML = `
      <div class="bm-manager-shell">
        <aside class="bm-folder-tree">
          <div class="settings-nav-heading">Klasörler</div>
          <button class="folder-tree-item ${bookmarksSelectedFolder === '__all__' ? 'active' : ''}" data-bm-folder="__all__">
            <span class="folder-tree-left">${folderIconSvg(14)}<span class="folder-tree-name">Tümü</span></span>
            <span class="badge">${state.bookmarks.length}</span>
          </button>
          <button class="folder-tree-item ${bookmarksSelectedFolder === '' ? 'active' : ''}" data-bm-folder="">
            <span class="folder-tree-left">${folderIconSvg(14)}<span class="folder-tree-name">Yer İmleri Çubuğu</span></span>
            <span class="badge">${rootCount}</span>
          </button>
          ${folders
            .map((folder) => {
              const cnt = state.bookmarks.filter((b) => (b.folder || '').trim() === folder).length;
              const isRenaming = renamingFolderKey === folder;
              if (isRenaming) {
                return `
                  <div class="inline-form" style="margin:4px 0;gap:4px">
                    <input class="text-input" id="bm-mgr-rename-inp" value="${escapeHtml(folder)}" style="height:30px;padding:0 8px" />
                    <button class="btn-primary small" id="bm-mgr-rename-save" style="padding:0 9px">✓</button>
                  </div>`;
              }
              return `
                <div class="folder-tree-item ${bookmarksSelectedFolder === folder ? 'active' : ''}" data-bm-folder="${escapeHtml(folder)}">
                  <span class="folder-tree-left">${folderIconSvg(14)}<span class="folder-tree-name" title="${escapeHtml(folder)}">${escapeHtml(folder)}</span></span>
                  <span class="folder-tree-right">
                    <span class="badge">${cnt}</span>
                    <button class="icon-btn small" data-bm-rename-folder="${escapeHtml(folder)}" title="Klasörü yeniden adlandır" style="width:22px;height:22px">
                      <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4Z"/></svg>
                    </button>
                  </span>
                </div>`;
            })
            .join('')}
        </aside>

        <div class="bm-manager-main">
          <div class="page-header">
            <div>
              <h1 class="page-title">${escapeHtml(currentFolderTitle)}</h1>
              <p class="page-subtitle">${filtered.length} yer imi gösteriliyor</p>
            </div>
            <div class="list-row-actions">
              <input class="text-input search-pill" id="bm-search" placeholder="Yer imlerinde ara..." value="${escapeHtml(bookmarksQuery)}" style="width:220px" />
              <button class="btn-primary small" id="bm-btn-add">+ Yeni Yer İmi</button>
              <button class="btn-secondary small" id="bm-btn-import" ${state.incognito ? 'disabled' : ''}>Chrome'dan Aktar</button>
              <button class="btn-secondary small" id="bm-btn-export">HTML Dışa Aktar</button>
            </div>
          </div>

          <div class="card">
            ${
              filtered.length === 0
                ? `<div class="empty-state">Bu görünümde yer imi bulunamadı. "+ Yeni Yer İmi" veya "Chrome'dan Aktar" ile başlayabilirsiniz.</div>`
                : filtered
                    .map((b) => {
                      const fav = showIcons ? faviconUrlFor(b.url, '') : '';
                      const folderTag =
                        bookmarksSelectedFolder === '__all__' && (b.folder || '').trim()
                          ? `<span class="badge">${escapeHtml(b.folder)}</span>`
                          : '';
                      return `
                        <div class="list-row" data-bm-row-id="${escapeHtml(b.id)}">
                          ${
                            showIcons
                              ? `<span class="bm-row-fav">${fav ? `<img src="${escapeHtml(fav)}" alt="">` : escapeHtml((b.title || 'Y').slice(0, 1).toUpperCase())}</span>`
                              : ''
                          }
                          <div class="list-row-main" data-bm-open-id="${escapeHtml(b.id)}">
                            <div class="list-row-title">${escapeHtml(b.title)}</div>
                            <div class="list-row-sub">${escapeHtml(b.url)}</div>
                          </div>
                          <div class="list-row-actions">
                            ${folderTag}
                            <button class="icon-btn small" data-bm-up="${escapeHtml(b.id)}" title="Yukarı taşı">↑</button>
                            <button class="icon-btn small" data-bm-down="${escapeHtml(b.id)}" title="Aşağı taşı">↓</button>
                            <button class="btn-secondary small" data-bm-edit="${escapeHtml(b.id)}">Düzenle</button>
                            <button class="btn-danger small" data-del-bm="${escapeHtml(b.id)}">Sil</button>
                          </div>
                        </div>`;
                    })
                    .join('')
            }
          </div>
        </div>
      </div>
    `;

    // Folder selection & rename
    el.internalPage.querySelectorAll('[data-bm-folder]').forEach((node) => {
      node.addEventListener('click', (e) => {
        if (e.target.closest('[data-bm-rename-folder]')) return;
        bookmarksSelectedFolder = node.dataset.bmFolder;
        renamingFolderKey = null;
        renderInternalPage(true);
      });
    });
    el.internalPage.querySelectorAll('[data-bm-rename-folder]').forEach((btn) => {
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        renamingFolderKey = btn.dataset.bmRenameFolder;
        renderInternalPage(true);
        requestAnimationFrame(() => {
          const inp = document.getElementById('bm-mgr-rename-inp');
          if (inp) {
            inp.focus();
            inp.select();
          }
        });
      });
    });
    const commitMgrRename = () => {
      const inp = document.getElementById('bm-mgr-rename-inp');
      if (!inp || !renamingFolderKey) return;
      const oldName = renamingFolderKey;
      const newName = inp.value.trim();
      renamingFolderKey = null;
      if (newName && newName !== oldName) {
        if (bookmarksSelectedFolder === oldName) bookmarksSelectedFolder = newName;
        post({ type: 'renameBookmarkFolder', oldName, newName });
      } else {
        renderInternalPage(true);
      }
    };
    document.getElementById('bm-mgr-rename-save')?.addEventListener('click', commitMgrRename);
    document.getElementById('bm-mgr-rename-inp')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') commitMgrRename();
      if (e.key === 'Escape') {
        renamingFolderKey = null;
        renderInternalPage(true);
      }
    });

    // Search (caret-preserving)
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

    // Top actions
    document.getElementById('bm-btn-add')?.addEventListener('click', () => {
      const defaultFolder = bookmarksSelectedFolder === '__all__' ? '' : bookmarksSelectedFolder;
      openBookmarkForm('add', { folder: defaultFolder });
    });
    document.getElementById('bm-btn-import')?.addEventListener('click', () => post({ type: 'importChromeData' }));
    document.getElementById('bm-btn-export')?.addEventListener('click', () => post({ type: 'exportBookmarksHtml' }));

    // Row actions & context menu
    el.internalPage.querySelectorAll('[data-bm-open-id]').forEach((n) => {
      const bm = state.bookmarks.find((x) => x.id === n.dataset.bmOpenId);
      if (!bm) return;
      n.addEventListener('click', () => openBookmark(bm));
    });
    el.internalPage.querySelectorAll('[data-bm-up]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'moveBookmark', id: b.dataset.bmUp, delta: -1 }))
    );
    el.internalPage.querySelectorAll('[data-bm-down]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'moveBookmark', id: b.dataset.bmDown, delta: 1 }))
    );
    el.internalPage.querySelectorAll('[data-bm-edit]').forEach((b) => {
      const bm = state.bookmarks.find((x) => x.id === b.dataset.bmEdit);
      if (!bm) return;
      b.addEventListener('click', () => openBookmarkForm('edit', bm));
    });
    el.internalPage.querySelectorAll('[data-del-bm]').forEach((b) =>
      b.addEventListener('click', () => post({ type: 'deleteBookmark', id: b.dataset.delBm }))
    );
    el.internalPage.querySelectorAll('[data-bm-row-id]').forEach((row) => {
      const bm = state.bookmarks.find((x) => x.id === row.dataset.bmRowId);
      if (!bm) return;
      row.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        openBookmarkContextMenu(bm, e.clientX, e.clientY, 'vertical');
      });
    });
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
    const sideFocused =
      el.sidePanel.contains(document.activeElement) &&
      (document.activeElement.tagName === 'INPUT' || document.activeElement.tagName === 'SELECT');
    if (activePanel && activePanel !== 'bookmarkForm' && !sideFocused) {
      renderSidePanel();
    }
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
    patchSettings({ tabLayout: next });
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
  el.btnRamPill.addEventListener('click', () => setSidePanel('memory'));
  if (el.btnSplit) {
    el.btnSplit.addEventListener('click', () => post({ type: 'toggleSplitView', secondaryTabId: null }));
  }
  if (el.btnSplitSwap) {
    el.btnSplitSwap.addEventListener('click', () => post({ type: 'swapSplitTabs' }));
  }
  el.btnDownloads.addEventListener('click', () => setSidePanel('downloads'));
  el.btnExtensions.addEventListener('click', () => setSidePanel('extensions'));
  el.btnMenu.addEventListener('click', () => setSidePanel('menu'));
  el.btnSidePanelClose.addEventListener('click', () => setSidePanel(null));
  el.btnBmAll.addEventListener('click', () => post({ type: 'newTab', url: 'rust://bookmarks' }));

  // Bookmarks bar empty-area right-click & smooth wheel scroll
  el.bookmarksBar.addEventListener('contextmenu', (e) => {
    if (e.target.closest('.bm-chip') || e.target.closest('.bm-all-btn')) return;
    e.preventDefault();
    openBookmarksBarEmptyMenu(e.clientX, e.clientY);
  });
  el.bookmarksItems.addEventListener(
    'wheel',
    (e) => {
      if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
        el.bookmarksItems.scrollLeft += e.deltaY;
      }
    },
    { passive: true }
  );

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
      if (omniboxOpen || contextMenuOpen) {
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
