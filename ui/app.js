/* easy2fa desktop frontend — vanilla JS, talks to the Rust side over Tauri IPC. */
(() => {
  'use strict';

  const $ = (selector, root = document) => root.querySelector(selector);
  const $$ = (selector, root = document) => Array.from(root.querySelectorAll(selector));

  const RING_CIRCUMFERENCE = 2 * Math.PI * 20; // r=20 in the 48x48 timer SVG
  const KIND_LABEL = { totp: 'TOTP', hotp: 'HOTP', steam: 'Steam' };
  const KIND_TITLE = {
    all: 'All accounts',
    totp: 'TOTP accounts',
    hotp: 'HOTP accounts',
    steam: 'Steam Guard accounts',
  };

  // Tauri mobile serves this same page inside the Android/iOS WebView; there
  // the native barcode-scanner plugin handles the camera instead of the
  // desktop scan commands.
  const IS_MOBILE = /Android|iPhone|iPad|iPod/.test(navigator.userAgent);

  const dom = {
    addBtn: $('#addBtn'),
    emptyBtn: $('#emptyBtn'),
    emptyBtnLabel: $('#emptyBtnLabel'),
    backupBtn: $('#backupBtn'),
    themeBtn: $('#themeBtn'),
    search: $('#search'),
    filters: $('#filters'),
    vaultInfo: $('#vaultInfo'),
    vaultPath: $('#vaultPath'),
    errorView: $('#errorView'),
    errorMsg: $('#errorMsg'),
    errorPath: $('#errorPath'),
    retryBtn: $('#retryBtn'),
    mainView: $('#mainView'),
    viewTitle: $('#viewTitle'),
    viewSubtitle: $('#viewSubtitle'),
    grid: $('#grid'),
    empty: $('#empty'),
    emptyTitle: $('#emptyTitle'),
    emptyText: $('#emptyText'),
    addModal: $('#addModal'),
    backupModal: $('#backupModal'),
    scanPane: $('#scanPane'),
    scanStage: $('#scanStage'),
    scanPreview: $('#scanPreview'),
    scanPlaceholder: $('#scanPlaceholder'),
    scanPlaceholderText: $('#scanPlaceholderText'),
    scanStatus: $('#scanStatus'),
    scanCamera: $('#scanCamera'),
    scanToggleBtn: $('#scanToggleBtn'),
    scanToggleLabel: $('#scanToggleLabel'),
    scanError: $('#scanError'),
    scanFileInput: $('#scanFileInput'),
    scanFileBtn: $('#scanFileBtn'),
    uriForm: $('#uriForm'),
    manualForm: $('#manualForm'),
    uriInput: $('#uriInput'),
    uriError: $('#uriError'),
    manualError: $('#manualError'),
    mIssuer: $('#mIssuer'),
    mLabel: $('#mLabel'),
    mSecret: $('#mSecret'),
    mKind: $('#mKind'),
    mAlgorithm: $('#mAlgorithm'),
    mDigits: $('#mDigits'),
    mPeriod: $('#mPeriod'),
    mCounter: $('#mCounter'),
    periodField: $('#periodField'),
    counterField: $('#counterField'),
    toggleSecret: $('#toggleSecret'),
    backupText: $('#backupText'),
    backupError: $('#backupError'),
    backupCopyBtn: $('#backupCopyBtn'),
    backupImportBtn: $('#backupImportBtn'),
    toasts: $('#toasts'),
  };

  const state = {
    accounts: [],
    vaultPath: '',
    error: null,
    timestamp: 0,
    fetchPerf: performance.now(),
    filter: 'all',
    search: '',
    pendingDelete: null,
    copyingId: null,
    loaded: false,
    refreshing: false,
    lastRefreshAt: 0,
    emptyAction: 'add',
    theme: 'system',
    cards: new Map(),
    lastCodes: new Map(),
    lastRenderKey: '',
    activeModal: null,
    activeTab: 'scan',
    lastFocus: null,
  };

  const scan = {
    token: 0,
    active: false,
    busy: false,
    timer: null,
    lastSeq: 0,
    cameras: [],
  };

  const media = window.matchMedia('(prefers-color-scheme: dark)');

  /* ---------- Tauri bridge ---------- */

  async function call(command, args) {
    const invoke = window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke;
    if (typeof invoke !== 'function') {
      throw new Error('Tauri bridge is unavailable');
    }
    return invoke(command, args);
  }

  function applySnapshot(snap) {
    state.accounts = Array.isArray(snap.accounts) ? snap.accounts : [];
    state.vaultPath = snap.vaultPath || '';
    state.error = snap.error || null;
    state.timestamp = Number.isFinite(snap.timestamp) ? snap.timestamp : Math.floor(Date.now() / 1000);
    state.fetchPerf = performance.now();
    state.loaded = true;
    if (state.pendingDelete && !state.accounts.some((account) => account.id === state.pendingDelete)) {
      state.pendingDelete = null;
    }
    render();
  }

  async function refresh(options = {}) {
    const silent = Boolean(options.silent);
    if (state.refreshing) return;
    state.refreshing = true;
    state.lastRefreshAt = performance.now();
    try {
      const snap = await call('snapshot');
      applySnapshot(snap);
    } catch (err) {
      if (!state.loaded) {
        state.loaded = true;
        state.error = describeError(err);
        render();
      } else if (!silent) {
        showToast(describeError(err), 'error');
      }
    } finally {
      state.refreshing = false;
    }
  }

  /* ---------- Formatting helpers ---------- */

  function kindShort(kind) {
    return KIND_LABEL[kind] || kind || 'OTP';
  }

  function formatCode(raw) {
    if (!raw) return '— — —';
    if (raw.length === 6) return `${raw.slice(0, 3)} ${raw.slice(3)}`;
    if (raw.length === 8) return `${raw.slice(0, 4)} ${raw.slice(4)}`;
    if (raw.length === 7) return `${raw.slice(0, 3)} ${raw.slice(3)}`;
    return raw;
  }

  function hashHue(text) {
    let hash = 0;
    for (const ch of String(text || '')) {
      hash = (hash * 31 + ch.codePointAt(0)) >>> 0;
    }
    return hash % 360;
  }

  function firstChar(text) {
    const chars = Array.from(String(text || '').trim());
    return chars.length ? chars[0] : '';
  }

  function initials(account) {
    const issuer = (account.issuer || '').trim();
    const label = (account.label || '').trim();
    const source = issuer || label || account.displayName || '?';
    const words = source.split(/[\s._\-+/@]+/).filter(Boolean);
    if (words.length >= 2) {
      return (firstChar(words[0]) + firstChar(words[1])).toUpperCase();
    }
    if (issuer && label && issuer.toLowerCase() !== label.toLowerCase()) {
      return (firstChar(issuer) + firstChar(label)).toUpperCase();
    }
    return Array.from(source).slice(0, 2).join('').toUpperCase();
  }

  function metaText(account) {
    const parts = [account.algorithm || 'SHA1', `${account.digits} digits`];
    if (account.kind !== 'hotp' && account.period && account.period !== 30) {
      parts.push(`${account.period}s`);
    }
    return parts.join(' · ');
  }

  /* ---------- Toasts & inline errors ---------- */

  function showToast(message, type = 'success') {
    const toast = document.createElement('div');
    toast.className = `toast toast-${type === 'error' ? 'error' : 'success'}`;
    toast.innerHTML = `<span class="toast-icon"><svg class="icon"><use href="#i-${type === 'error' ? 'alert' : 'check'}"></use></svg></span><span class="toast-text"></span>`;
    $('.toast-text', toast).textContent = message;
    dom.toasts.appendChild(toast);
    while (dom.toasts.children.length > 4) {
      dom.toasts.firstElementChild.remove();
    }
    requestAnimationFrame(() => toast.classList.add('is-visible'));
    const dismiss = () => {
      toast.classList.remove('is-visible');
      setTimeout(() => toast.remove(), 300);
    };
    setTimeout(dismiss, 2800);
  }

  function showFormError(element, message) {
    element.textContent = message;
    element.classList.remove('hidden');
  }

  /// Tauri mobile plugin commands reject with `{ message }` objects instead of
  /// Error instances, so `String(err)` would render as "[object Object]".
  function describeError(err) {
    if (err == null) return 'Unknown error';
    if (typeof err === 'string') return err;
    if (typeof err === 'object') {
      if (typeof err.message === 'string' && err.message) return err.message;
      try {
        return JSON.stringify(err);
      } catch (_) {
        /* fall through */
      }
    }
    return String(err);
  }

  function hideFormError(element) {
    element.textContent = '';
    element.classList.add('hidden');
  }

  /* ---------- Rendering ---------- */

  function visibleAccounts() {
    const needle = state.search.trim().toLowerCase();
    return state.accounts.filter((account) => {
      if (state.filter !== 'all' && account.kind !== state.filter) return false;
      if (!needle) return true;
      const haystack = [account.issuer, account.label, account.displayName, account.kind, account.algorithm]
        .filter(Boolean)
        .join(' ')
        .toLowerCase();
      return haystack.includes(needle);
    });
  }

  function countByKind() {
    const counts = { all: state.accounts.length, totp: 0, hotp: 0, steam: 0 };
    for (const account of state.accounts) {
      if (counts[account.kind] !== undefined) counts[account.kind] += 1;
    }
    return counts;
  }

  function render() {
    if (!state.loaded) return;

    const hasError = Boolean(state.error);
    dom.errorView.classList.toggle('hidden', !hasError);
    dom.mainView.classList.toggle('hidden', hasError);
    if (state.vaultPath) {
      dom.vaultPath.textContent = state.vaultPath;
      dom.vaultInfo.title = `Vault: ${state.vaultPath}`;
    }
    if (hasError) {
      dom.errorMsg.textContent = state.error;
      dom.errorPath.textContent = state.vaultPath ? `Vault file: ${state.vaultPath}` : '';
      return;
    }

    const counts = countByKind();
    for (const key of Object.keys(counts)) {
      const el = $(`[data-count="${key}"]`);
      if (el) el.textContent = String(counts[key]);
    }
    for (const btn of $$('.filter', dom.filters)) {
      btn.classList.toggle('is-active', btn.dataset.filter === state.filter);
      btn.setAttribute('aria-pressed', String(btn.dataset.filter === state.filter));
    }

    const visible = visibleAccounts();
    const total = state.accounts.length;
    const trimmed = state.search.trim();
    const filtered = trimmed.length > 0 || state.filter !== 'all';

    dom.viewTitle.textContent = KIND_TITLE[state.filter] || KIND_TITLE.totp;

    if (total === 0) {
      dom.viewSubtitle.textContent = 'No accounts yet';
    } else if (filtered) {
      dom.viewSubtitle.textContent = `${visible.length} of ${total} account${total === 1 ? '' : 's'}`;
    } else {
      const summary = [`${total} account${total === 1 ? '' : 's'}`];
      for (const kind of ['totp', 'hotp', 'steam']) {
        if (counts[kind] > 0) summary.push(`${kindShort(kind)} ${counts[kind]}`);
      }
      dom.viewSubtitle.textContent = summary.join(' · ');
    }

    if (visible.length === 0) {
      dom.grid.classList.add('hidden');
      dom.empty.classList.remove('hidden');
      if (total === 0) {
        state.emptyAction = 'add';
        dom.emptyTitle.textContent = 'No accounts yet';
        dom.emptyText.textContent =
          'Scan a QR code, paste an otpauth:// setup link or enter a secret key by hand to add your first account.';
        dom.emptyBtnLabel.textContent = 'Add your first account';
        dom.emptyBtn.classList.remove('hidden');
      } else {
        state.emptyAction = 'clear';
        dom.emptyTitle.textContent = 'No matching accounts';
        dom.emptyText.textContent = trimmed
          ? `Nothing matches “${trimmed}”${state.filter !== 'all' ? ` in ${kindShort(state.filter)}` : ''}. Try a different search or filter.`
          : `There are no ${kindShort(state.filter)} accounts yet. Choose another filter or add one.`;
        dom.emptyBtnLabel.textContent = 'Clear filters';
        dom.emptyBtn.classList.remove('hidden');
      }
      return;
    }

    dom.empty.classList.add('hidden');
    dom.grid.classList.remove('hidden');

    const key = visible.map((account) => account.id).join('\u0001') + '|' + (state.pendingDelete || '');
    if (key !== state.lastRenderKey) {
      rebuildCards(visible, key);
    }
    updateCards();
    tick();
  }

  function cardSkeleton() {
    return `
      <div class="card-top">
        <div class="avatar" aria-hidden="true"></div>
        <div class="card-id">
          <h3 class="issuer"></h3>
          <p class="label"></p>
        </div>
        <button type="button" class="icon-btn card-delete" title="Remove account" aria-label="Remove account">
          <svg class="icon"><use href="#i-trash"></use></svg>
        </button>
      </div>
      <div class="card-body">
        <button type="button" class="code-btn" title="Copy code">
          <span class="code"></span>
          <span class="copy-hint">
            <svg class="icon"><use href="#i-copy"></use></svg>
            <span class="copy-label">Click to copy</span>
          </span>
        </button>
        <div class="timer" aria-hidden="true">
          <svg viewBox="0 0 48 48">
            <circle class="ring-track" cx="24" cy="24" r="20"></circle>
            <circle class="ring-value" cx="24" cy="24" r="20"></circle>
          </svg>
          <span class="seconds"></span>
        </div>
        <div class="hotp-pill hidden" title="Copying advances the counter to the next code">
          <svg class="icon"><use href="#i-refresh"></use></svg>
          <span class="hotp-counter"></span>
        </div>
      </div>
      <div class="card-foot">
        <span class="badge"></span>
        <span class="meta"></span>
        <span class="code-error hidden"></span>
      </div>
      <div class="confirm-row">
        <div class="confirm-text">
          <span class="confirm-name"></span>
          <small>This can't be undone unless you have a backup.</small>
        </div>
        <div class="confirm-actions">
          <button type="button" class="btn btn-sm btn-ghost confirm-cancel">Cancel</button>
          <button type="button" class="btn btn-sm btn-danger confirm-ok">Remove</button>
        </div>
      </div>`;
  }

  function rebuildCards(visible, key) {
    state.cards.clear();
    dom.grid.textContent = '';
    visible.forEach((account, index) => {
      const card = document.createElement('article');
      card.className = 'card';
      card.dataset.id = account.id;
      card.setAttribute('role', 'listitem');
      card.style.setProperty('--i', String(Math.min(index, 8)));
      card.innerHTML = cardSkeleton();

      const refs = {
        root: card,
        avatar: $('.avatar', card),
        issuerEl: $('.issuer', card),
        labelEl: $('.label', card),
        deleteBtn: $('.card-delete', card),
        codeBtn: $('.code-btn', card),
        codeEl: $('.code', card),
        copyLabel: $('.copy-label', card),
        timer: $('.timer', card),
        seconds: $('.seconds', card),
        ringValue: $('.ring-value', card),
        hotpPill: $('.hotp-pill', card),
        hotpCounter: $('.hotp-counter', card),
        badge: $('.badge', card),
        meta: $('.meta', card),
        codeError: $('.code-error', card),
        confirmName: $('.confirm-name', card),
      };
      refs.ringValue.style.strokeDasharray = String(RING_CIRCUMFERENCE);
      if (state.pendingDelete === account.id) {
        card.classList.add('is-confirming');
        refs.confirmName.textContent = `Remove ${account.displayName}?`;
      }
      state.cards.set(account.id, refs);
      dom.grid.appendChild(card);
    });
    state.lastRenderKey = key;
  }

  function updateCards() {
    for (const account of state.accounts) {
      const refs = state.cards.get(account.id);
      if (!refs) continue;

      const issuerText = account.issuer || account.label || 'Untitled';
      const labelText = account.issuer ? account.label || '—' : 'No service name';
      refs.issuerEl.textContent = issuerText;
      refs.issuerEl.title = issuerText;
      refs.labelEl.textContent = labelText;
      refs.labelEl.title = labelText;

      const hue = hashHue(`${account.issuer || ''}|${account.label || ''}`);
      refs.avatar.textContent = initials(account);
      refs.avatar.style.setProperty('--avatar-from', `hsl(${hue}, 68%, 54%)`);
      refs.avatar.style.setProperty('--avatar-to', `hsl(${(hue + 42) % 360}, 66%, 42%)`);

      refs.badge.textContent = kindShort(account.kind);
      refs.badge.dataset.kind = account.kind;
      refs.meta.textContent = metaText(account);
      refs.codeBtn.setAttribute('aria-label', `Copy code for ${account.displayName}`);
      refs.deleteBtn.setAttribute('aria-label', `Remove ${account.displayName}`);

      const isHotp = account.kind === 'hotp';
      refs.timer.classList.toggle('hidden', isHotp);
      refs.hotpPill.classList.toggle('hidden', !isHotp);
      if (isHotp) {
        refs.hotpCounter.textContent = `Counter ${account.counter || 0}`;
      }

      if (account.codeError) {
        refs.codeError.textContent = account.codeError;
        refs.codeError.classList.remove('hidden');
      } else {
        refs.codeError.classList.add('hidden');
        refs.codeError.textContent = '';
      }

      const raw = account.code || '';
      const previous = state.lastCodes.get(account.id);
      if (raw) {
        const formatted = formatCode(raw);
        if (refs.codeEl.textContent !== formatted) {
          refs.codeEl.textContent = formatted;
          if (previous && previous !== raw) {
            refs.codeEl.classList.remove('is-flipping');
            void refs.codeEl.offsetWidth;
            refs.codeEl.classList.add('is-flipping');
          }
        }
        state.lastCodes.set(account.id, raw);
      } else if (refs.codeEl.textContent === '' || previous) {
        refs.codeEl.textContent = '— — —';
        state.lastCodes.delete(account.id);
      }
    }
  }

  /* ---------- Live countdown ---------- */

  function localNow() {
    return state.timestamp + (performance.now() - state.fetchPerf) / 1000;
  }

  function tick() {
    if (!state.loaded || state.error) return;
    const nowLocal = localNow();
    let expired = false;

    for (const account of state.accounts) {
      if (account.kind === 'hotp' || !account.remaining) continue;
      const refs = state.cards.get(account.id);
      if (!refs) continue;
      const expireAt = state.timestamp + account.remaining;
      if (nowLocal >= expireAt) expired = true;
      const period = account.period || 30;
      const left = Math.max(0, expireAt - nowLocal);
      const seconds = Math.max(0, Math.ceil(left - 1e-6));
      const fraction = Math.min(1, Math.max(0, left / period));

      refs.ringValue.style.strokeDashoffset = String(RING_CIRCUMFERENCE * (1 - fraction));
      const secondsText = String(seconds);
      if (refs.seconds.textContent !== secondsText) {
        refs.seconds.textContent = secondsText;
      }
      const urgency = left <= 5 ? 'danger' : left <= 10 ? 'warn' : 'ok';
      if (refs.timer.dataset.urgency !== urgency) {
        refs.timer.dataset.urgency = urgency;
      }
    }

    if (expired && !state.refreshing && performance.now() - state.lastRefreshAt > 400) {
      refresh({ silent: true });
    }
  }

  /* ---------- Account actions ---------- */

  async function copyCode(id) {
    if (state.copyingId) return;
    state.copyingId = id;
    try {
      const result = await call('copy_code', { id });
      let copied = Boolean(result && result.copied);
      if (!copied && result && result.value) {
        try {
          await navigator.clipboard.writeText(result.value);
          copied = true;
        } catch (_) {
          copied = false;
        }
      }
      const value = result && result.value ? formatCode(result.value) : 'code';
      showToast(copied ? `Copied ${value} to clipboard` : `Copy failed — your code is ${value}`, copied ? 'success' : 'error');

      const refs = state.cards.get(id);
      if (refs && copied) {
        refs.root.classList.add('just-copied');
        refs.copyLabel.textContent = 'Copied!';
        setTimeout(() => {
          if (!refs.root.isConnected) return;
          refs.root.classList.remove('just-copied');
          refs.copyLabel.textContent = 'Click to copy';
        }, 1300);
      }
      await refresh({ silent: true });
    } catch (err) {
      showToast(describeError(err), 'error');
    } finally {
      state.copyingId = null;
    }
  }

  async function removeAccount(id) {
    try {
      const name = await call('remove_account', { id });
      state.pendingDelete = null;
      state.lastCodes.delete(id);
      showToast(`Removed ${name}`, 'success');
      await refresh();
      dom.addBtn.focus();
    } catch (err) {
      state.pendingDelete = null;
      showToast(describeError(err), 'error');
      render();
    }
  }

  function requestDelete(id, focusConfirm) {
    state.pendingDelete = id;
    state.lastRenderKey = '';
    render();
    const card = dom.grid.querySelector('.card.is-confirming');
    if (card) {
      const target = focusConfirm ? $('.confirm-cancel', card) : $('.card-delete', card);
      if (target) target.focus();
    }
  }

  /* ---------- QR scanning ---------- */

  function setScanStage(stateName, statusText) {
    dom.scanStage.dataset.state = stateName;
    dom.scanStatus.textContent = statusText || '';
  }

  function resetScanControls() {
    if (IS_MOBILE) {
      dom.scanToggleLabel.textContent = 'Scan QR code';
      dom.scanToggleBtn.classList.add('btn-primary');
      dom.scanToggleBtn.classList.remove('btn-ghost');
      dom.scanToggleBtn.disabled = false;
      return;
    }
    const hasCamera = scan.cameras.length > 0;
    dom.scanToggleLabel.textContent = 'Start camera';
    dom.scanToggleBtn.classList.add('btn-primary');
    dom.scanToggleBtn.classList.remove('btn-ghost');
    dom.scanToggleBtn.disabled = !hasCamera;
    dom.scanCamera.disabled = !hasCamera;
  }

  function resetScanStage() {
    dom.scanPreview.hidden = true;
    dom.scanPreview.removeAttribute('src');
    dom.scanPlaceholder.hidden = false;
    dom.scanStatus.textContent = '';
    dom.scanStage.dataset.state = 'idle';
    dom.scanPlaceholderText.textContent = IS_MOBILE
      ? 'Tap the button to scan a setup QR code with the camera.'
      : 'Start the camera or choose an image with a setup QR code.';
  }

  function stopScan(options = {}) {
    scan.token += 1;
    const wasBusy = scan.active || scan.busy;
    scan.active = false;
    scan.busy = false;
    if (scan.timer) {
      clearTimeout(scan.timer);
      scan.timer = null;
    }
    if (wasBusy && !IS_MOBILE) {
      call('scan_stop').catch(() => {});
    }
    resetScanControls();
    if (options.resetStage !== false) {
      resetScanStage();
    }
    if (options.clearError) {
      hideFormError(dom.scanError);
    }
  }

  async function loadScanCameras() {
    if (IS_MOBILE) {
      // Camera handling lives in the native barcode-scanner plugin.
      scan.cameras = [];
      return;
    }
    let cameras = [];
    try {
      const result = await call('scan_cameras');
      cameras = Array.isArray(result) ? result : [];
    } catch (_) {
      cameras = [];
    }
    scan.cameras = cameras;
    const previous = dom.scanCamera.value;
    dom.scanCamera.textContent = '';
    for (const [index, camera] of cameras.entries()) {
      const option = document.createElement('option');
      option.value = camera.id;
      option.textContent = camera.label || `Camera ${index + 1}`;
      dom.scanCamera.appendChild(option);
    }
    if (previous && cameras.some((camera) => camera.id === previous)) {
      dom.scanCamera.value = previous;
    }
    if (!cameras.length) {
      dom.scanPlaceholderText.textContent =
        'No camera was found. Choose an image with a QR code instead.';
    } else if (!scan.active) {
      dom.scanPlaceholderText.textContent =
        'Start the camera or choose an image with a setup QR code.';
    }
    if (!scan.active) {
      resetScanControls();
    }
  }

  async function startScan() {
    if (scan.active || scan.busy) return;
    hideFormError(dom.scanError);
    if (IS_MOBILE) {
      startMobileScan();
      return;
    }
    if (!scan.cameras.length) {
      await loadScanCameras();
    }
    if (!scan.cameras.length) {
      showFormError(dom.scanError, 'No camera was found. Choose an image with a QR code instead.');
      return;
    }
    const token = ++scan.token;
    scan.busy = true;
    dom.scanToggleBtn.disabled = true;
    dom.scanCamera.disabled = true;
    setScanStage('starting', 'Starting camera…');
    try {
      await call('scan_start', { camera: dom.scanCamera.value || null });
      if (token !== scan.token) return;
      scan.active = true;
      scan.lastSeq = 0;
      dom.scanPreview.hidden = true;
      dom.scanPreview.removeAttribute('src');
      dom.scanPlaceholder.hidden = false;
      dom.scanToggleLabel.textContent = 'Stop camera';
      dom.scanToggleBtn.classList.remove('btn-primary');
      dom.scanToggleBtn.classList.add('btn-ghost');
      dom.scanToggleBtn.disabled = false;
      dom.scanCamera.disabled = false;
      scheduleScanPoll(token);
    } catch (err) {
      if (token === scan.token) {
        scan.active = false;
        resetScanControls();
        resetScanStage();
        showFormError(dom.scanError, describeError(err));
      }
    } finally {
      if (token === scan.token) {
        scan.busy = false;
      }
    }
  }

  function scheduleScanPoll(token) {
    if (token !== scan.token || !scan.active) return;
    scan.timer = setTimeout(() => pollScan(token), 110);
  }

  /// Mobile scan: hand off to the native barcode-scanner plugin and import
  /// the scanned payload through the regular `add_uris` command.
  async function startMobileScan() {
    const invoke = window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke;
    if (typeof invoke !== 'function') {
      showFormError(dom.scanError, 'Tauri bridge is unavailable');
      return;
    }
    const token = ++scan.token;
    scan.busy = true;
    dom.scanToggleBtn.disabled = true;
    setScanStage('starting', 'Opening the camera…');
    try {
      // The native plugin requires the runtime camera permission to be granted
      // before `scan`; requesting it here also covers already-granted installs.
      const permission = await invoke('plugin:barcode-scanner|request_permissions', {
        permissions: ['camera'],
      });
      if (token !== scan.token) return;
      if (!permission || permission.camera !== 'granted') {
        showFormError(
          dom.scanError,
          'Camera permission is required to scan QR codes. Allow camera access in system settings and try again.',
        );
        return;
      }
      const scanned = await invoke('plugin:barcode-scanner|scan', {
        cameraDirection: 'back',
        formats: ['QR_CODE'],
      });
      if (token !== scan.token) return;
      const content = scanned && typeof scanned.content === 'string' ? scanned.content : '';
      if (content) {
        const count = await call('add_uris', { text: content });
        closeModal();
        showToast(count === 1 ? 'Added 1 account' : `Added ${count} accounts`, 'success');
        refresh();
      }
    } catch (err) {
      // A cancelled scan rejects quietly; real errors surface in the form.
      const message = describeError(err);
      if (token === scan.token && !/cancel/i.test(message)) {
        showFormError(dom.scanError, message);
      }
    } finally {
      if (token === scan.token) {
        scan.busy = false;
        resetScanControls();
        resetScanStage();
      }
    }
  }

  async function pollScan(token) {
    if (token !== scan.token || !scan.active) return;
    let poll;
    try {
      poll = await call('scan_poll', { sinceFrame: scan.lastSeq });
    } catch (err) {
      if (token === scan.token) {
        stopScan({ resetStage: true });
        showFormError(dom.scanError, describeError(err));
      }
      return;
    }
    if (token !== scan.token || !scan.active) return;
    handleScanPoll(poll);
    if (token === scan.token && scan.active) {
      scheduleScanPoll(token);
    }
  }

  function handleScanPoll(poll) {
    if (poll.frameSeq && poll.frameSeq !== scan.lastSeq) {
      scan.lastSeq = poll.frameSeq;
      if (poll.jpegBase64) {
        dom.scanPreview.src = `data:image/jpeg;base64,${poll.jpegBase64}`;
        dom.scanPreview.hidden = false;
        dom.scanPlaceholder.hidden = true;
        dom.scanStage.dataset.state = 'scanning';
      }
    }

    if (Array.isArray(poll.addedNames) && poll.addedNames.length) {
      const names = poll.addedNames;
      stopScan({ resetStage: true });
      closeModal();
      showToast(
        names.length === 1 ? `Added ${names[0]}` : `Added ${names.length} accounts`,
        'success',
      );
      refresh();
      return;
    }

    if (poll.rejected) {
      showFormError(dom.scanError, poll.rejected);
    }

    switch (poll.status) {
      case 'starting':
        if (dom.scanPreview.hidden) {
          setScanStage('starting', 'Starting camera…');
        }
        break;
      case 'permission':
        setScanStage(
          'permission',
          'Waiting for camera permission — allow access in the system prompt.',
        );
        break;
      case 'scanning':
        if (dom.scanPreview.hidden) {
          setScanStage('scanning', 'Point your camera at a QR code');
        } else {
          dom.scanStatus.textContent = 'Point your camera at a QR code';
        }
        break;
      case 'failed':
        stopScan({ resetStage: true });
        showFormError(dom.scanError, poll.error || 'Camera scanning failed.');
        break;
      case 'stopped':
        stopScan({ resetStage: true });
        break;
      default:
        break;
    }
  }

  function readFileAsDataUrl(file) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result || ''));
      reader.onerror = () => reject(new Error('Could not read that image file.'));
      reader.readAsDataURL(file);
    });
  }

  async function scanImageFile(file) {
    if (!file) return;
    hideFormError(dom.scanError);
    if (scan.active || scan.busy) {
      stopScan({ resetStage: true });
    }
    const label = $('span', dom.scanFileBtn);
    dom.scanFileBtn.disabled = true;
    label.textContent = 'Reading image…';
    try {
      const dataUrl = await readFileAsDataUrl(file);
      label.textContent = 'Scanning image…';
      const count = await call('scan_image', { dataBase64: dataUrl });
      closeModal();
      showToast(
        count === 1 ? 'Added 1 account from the QR code' : `Added ${count} accounts from the QR code`,
        'success',
      );
      refresh();
    } catch (err) {
      showFormError(dom.scanError, describeError(err));
    } finally {
      dom.scanFileBtn.disabled = false;
      label.textContent = 'Choose image…';
      dom.scanFileInput.value = '';
    }
  }

  /* ---------- Modals ---------- */

  function focusableIn(layer) {
    return $$(
      'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [href], [tabindex]:not([tabindex="-1"])',
      layer,
    ).filter((el) => el.offsetParent !== null);
  }

  function openModal(id) {
    state.lastFocus = document.activeElement;
    state.activeModal = id;
    document.getElementById(id).classList.remove('hidden');
  }

  function closeModal() {
    if (!state.activeModal) return;
    const closing = state.activeModal;
    if (closing === 'addModal') {
      stopScan({ resetStage: true });
    }
    document.getElementById(closing).classList.add('hidden');
    state.activeModal = null;
    hideFormError(dom.uriError);
    hideFormError(dom.manualError);
    hideFormError(dom.backupError);
    hideFormError(dom.scanError);
    if (state.lastFocus && document.contains(state.lastFocus)) {
      state.lastFocus.focus();
    }
  }

  function switchTab(tab, options = {}) {
    state.activeTab = tab;
    for (const btn of $$('.tab', dom.addModal)) {
      const active = btn.dataset.tab === tab;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-selected', String(active));
    }
    dom.scanPane.classList.toggle('hidden', tab !== 'scan');
    dom.uriForm.classList.toggle('hidden', tab !== 'uri');
    dom.manualForm.classList.toggle('hidden', tab !== 'manual');
    hideFormError(dom.uriError);
    hideFormError(dom.manualError);
    if (tab !== 'scan') {
      if (scan.active || scan.busy) stopScan({ resetStage: true });
      (tab === 'uri' ? dom.uriInput : dom.mIssuer).focus();
      return;
    }
    if (options.autoStart) {
      loadScanCameras().then(() => {
        if (state.activeModal === 'addModal' && state.activeTab === 'scan') {
          startScan();
        }
      });
    } else if (!scan.cameras.length) {
      loadScanCameras();
    }
  }

  function resetManualForm() {
    dom.manualForm.reset();
    dom.mKind.value = 'totp';
    dom.mAlgorithm.value = 'sha1';
    dom.mDigits.value = '6';
    dom.mPeriod.value = '30';
    dom.mCounter.value = '0';
    dom.mSecret.type = 'password';
    dom.toggleSecret.innerHTML = '<svg class="icon"><use href="#i-eye"></use></svg>';
    dom.toggleSecret.setAttribute('aria-label', 'Show secret key');
    dom.toggleSecret.title = 'Show secret key';
    syncManualFields();
  }

  function syncManualFields() {
    const kind = dom.mKind.value;
    dom.periodField.classList.toggle('hidden', kind === 'hotp');
    dom.counterField.classList.toggle('hidden', kind !== 'hotp');
    if (kind === 'steam') {
      dom.mDigits.value = '5';
      dom.mDigits.disabled = true;
      dom.mAlgorithm.value = 'sha1';
      dom.mAlgorithm.disabled = true;
    } else {
      dom.mDigits.disabled = false;
      dom.mAlgorithm.disabled = false;
      if (dom.mDigits.value === '5') dom.mDigits.value = '6';
    }
  }

  function resetScanState() {
    stopScan({ resetStage: true });
    hideFormError(dom.scanError);
    dom.scanFileInput.value = '';
    dom.scanFileBtn.disabled = false;
    $('span', dom.scanFileBtn).textContent = 'Choose image…';
    resetScanStage();
  }

  function openAdd() {
    hideFormError(dom.uriError);
    hideFormError(dom.manualError);
    dom.uriInput.value = '';
    resetManualForm();
    resetScanState();
    openModal('addModal');
    switchTab('scan', { autoStart: false });
  }

  function setFormBusy(form, busy) {
    for (const btn of $$('button[type="submit"], button', form)) {
      btn.disabled = busy;
    }
    if (!busy && form === dom.manualForm) syncManualFields();
  }

  async function submitUri(event) {
    event.preventDefault();
    hideFormError(dom.uriError);
    const text = dom.uriInput.value.trim();
    if (!text) {
      showFormError(dom.uriError, 'Paste an otpauth:// or steam:// URI first.');
      dom.uriInput.focus();
      return;
    }
    setFormBusy(dom.uriForm, true);
    try {
      const count = await call('add_uris', { text });
      dom.uriInput.value = '';
      closeModal();
      showToast(`Added ${count} account${count === 1 ? '' : 's'}`, 'success');
      await refresh();
    } catch (err) {
      showFormError(dom.uriError, describeError(err));
    } finally {
      setFormBusy(dom.uriForm, false);
    }
  }

  async function submitManual(event) {
    event.preventDefault();
    hideFormError(dom.manualError);
    const issuer = dom.mIssuer.value.trim();
    const label = dom.mLabel.value.trim();
    const secret = dom.mSecret.value.trim();
    const kind = dom.mKind.value;
    const algorithm = dom.mAlgorithm.value;
    const digits = Number.parseInt(dom.mDigits.value, 10);

    if (!issuer && !label) {
      showFormError(dom.manualError, 'Enter a service name or an account label.');
      dom.mIssuer.focus();
      return;
    }
    if (!secret) {
      showFormError(dom.manualError, 'Enter the Base32 secret key.');
      dom.mSecret.focus();
      return;
    }
    if (kind === 'steam') {
      if (digits !== 5) {
        showFormError(dom.manualError, 'Steam Guard codes always use 5 characters.');
        return;
      }
    } else if (!Number.isInteger(digits) || digits < 6 || digits > 8) {
      showFormError(dom.manualError, 'Digits must be between 6 and 8 (Steam uses 5).');
      dom.mDigits.focus();
      return;
    }

    const payload = { issuer, label, secret, kind, algorithm, digits };
    if (kind === 'hotp') {
      const counter = Number.parseInt(dom.mCounter.value, 10);
      if (!Number.isInteger(counter) || counter < 0) {
        showFormError(dom.manualError, 'Counter must be zero or a positive whole number.');
        dom.mCounter.focus();
        return;
      }
      payload.counter = counter;
    } else {
      const period = Number.parseInt(dom.mPeriod.value, 10);
      if (!Number.isInteger(period) || period < 1) {
        showFormError(dom.manualError, 'Period must be a positive number of seconds.');
        dom.mPeriod.focus();
        return;
      }
      payload.period = period;
    }

    setFormBusy(dom.manualForm, true);
    try {
      const name = await call('add_manual', { account: payload });
      closeModal();
      resetManualForm();
      showToast(`Added ${name}`, 'success');
      await refresh();
    } catch (err) {
      showFormError(dom.manualError, describeError(err));
    } finally {
      setFormBusy(dom.manualForm, false);
      if (!dom.manualForm.classList.contains('hidden')) syncManualFields();
    }
  }

  async function openBackup() {
    hideFormError(dom.backupError);
    dom.backupText.value = '';
    dom.backupText.placeholder = 'Loading backup…';
    openModal('backupModal');
    try {
      dom.backupText.value = await call('export_backup');
    } catch (err) {
      showFormError(dom.backupError, describeError(err));
    } finally {
      dom.backupText.placeholder = 'otpauth://totp/...';
    }
  }

  async function copyBackup() {
    hideFormError(dom.backupError);
    const text = dom.backupText.value;
    if (!text.trim()) {
      showFormError(dom.backupError, 'There is nothing to copy yet.');
      return;
    }
    let copied = false;
    try {
      copied = Boolean(await call('copy_text', { text }));
    } catch (_) {
      copied = false;
    }
    if (!copied) {
      try {
        await navigator.clipboard.writeText(text);
        copied = true;
      } catch (_) {
        copied = false;
      }
    }
    if (copied) {
      showToast('Backup copied to clipboard', 'success');
    } else {
      showFormError(dom.backupError, 'Could not access the clipboard. Select the text and copy it manually.');
    }
  }

  async function importBackup() {
    hideFormError(dom.backupError);
    const text = dom.backupText.value.trim();
    if (!text) {
      showFormError(dom.backupError, 'Paste or load backup text to import.');
      dom.backupText.focus();
      return;
    }
    dom.backupImportBtn.disabled = true;
    try {
      const count = await call('import_backup', { text });
      showToast(`Imported ${count} account${count === 1 ? '' : 's'}`, 'success');
      await refresh();
      try {
        dom.backupText.value = await call('export_backup');
      } catch (_) {
        /* keep imported text visible */
      }
    } catch (err) {
      showFormError(dom.backupError, describeError(err));
    } finally {
      dom.backupImportBtn.disabled = false;
    }
  }

  /* ---------- Theme ---------- */

  function applyTheme() {
    const dark = state.theme === 'dark';
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
    dom.themeBtn.innerHTML = `<svg class="icon"><use href="#i-${dark ? 'moon' : 'sun'}"></use></svg>`;
    const label = `Switch to ${dark ? 'light' : 'dark'} theme`;
    dom.themeBtn.title = label;
    dom.themeBtn.setAttribute('aria-label', label);
  }

  function loadTheme() {
    let stored = null;
    try {
      stored = localStorage.getItem('easy2fa.theme');
    } catch (_) {
      stored = null;
    }
    if (stored === 'light' || stored === 'dark') {
      state.theme = stored;
    } else {
      state.theme = media.matches ? 'dark' : 'light';
    }
    applyTheme();
  }

  function cycleTheme() {
    state.theme = state.theme === 'dark' ? 'light' : 'dark';
    try {
      localStorage.setItem('easy2fa.theme', state.theme);
    } catch (_) {
      /* private mode: theme still applies for this session */
    }
    applyTheme();
  }

  /* ---------- Event wiring ---------- */

  dom.addBtn.addEventListener('click', openAdd);
  dom.emptyBtn.addEventListener('click', () => {
    if (state.emptyAction === 'add') {
      openAdd();
    } else {
      state.search = '';
      dom.search.value = '';
      state.filter = 'all';
      state.pendingDelete = null;
      state.lastRenderKey = '';
      render();
      dom.search.focus();
    }
  });
  dom.backupBtn.addEventListener('click', openBackup);
  dom.themeBtn.addEventListener('click', cycleTheme);

  dom.search.addEventListener('input', () => {
    state.search = dom.search.value;
    render();
  });

  dom.filters.addEventListener('click', (event) => {
    const button = event.target.closest('.filter');
    if (!button) return;
    state.filter = button.dataset.filter || 'all';
    render();
  });

  dom.retryBtn.addEventListener('click', async () => {
    dom.retryBtn.disabled = true;
    try {
      applySnapshot(await call('reload_vault'));
    } catch (err) {
      state.error = describeError(err);
      render();
    } finally {
      dom.retryBtn.disabled = false;
    }
  });

  dom.grid.addEventListener('click', (event) => {
    const card = event.target.closest('.card');
    if (!card) return;
    const id = card.dataset.id;

    if (event.target.closest('.card-delete')) {
      requestDelete(id, true);
      return;
    }
    if (event.target.closest('.confirm-cancel')) {
      requestDelete(null, false);
      const previous = dom.grid.querySelector(`.card[data-id="${CSS.escape(id)}"] .card-delete`);
      if (previous) previous.focus();
      return;
    }
    if (event.target.closest('.confirm-ok')) {
      const ok = card.querySelector('.confirm-ok');
      if (ok) ok.disabled = true;
      removeAccount(id);
      return;
    }
    if (event.target.closest('.code-btn')) {
      copyCode(id);
    }
  });

  dom.uriForm.addEventListener('submit', submitUri);
  dom.manualForm.addEventListener('submit', submitManual);
  dom.mKind.addEventListener('change', syncManualFields);
  dom.toggleSecret.addEventListener('click', () => {
    const show = dom.mSecret.type === 'password';
    dom.mSecret.type = show ? 'text' : 'password';
    dom.toggleSecret.innerHTML = `<svg class="icon"><use href="#i-${show ? 'eye-off' : 'eye'}"></use></svg>`;
    const label = show ? 'Hide secret key' : 'Show secret key';
    dom.toggleSecret.setAttribute('aria-label', label);
    dom.toggleSecret.title = label;
  });

  document.addEventListener('click', (event) => {
    const closer = event.target.closest('[data-close]');
    if (closer && state.activeModal) {
      closeModal();
    }
  });

  for (const tab of $$('.tab', dom.addModal)) {
    tab.addEventListener('click', () => switchTab(tab.dataset.tab, { autoStart: true }));
  }

  dom.scanToggleBtn.addEventListener('click', () => {
    hideFormError(dom.scanError);
    if (scan.active || scan.busy) {
      stopScan({ resetStage: true });
    } else {
      startScan();
    }
  });

  dom.scanCamera.addEventListener('change', () => {
    if (scan.active || scan.busy) {
      stopScan({ resetStage: false });
      startScan();
    }
  });

  dom.scanFileBtn.addEventListener('click', () => {
    dom.scanFileInput.click();
  });

  dom.scanFileInput.addEventListener('change', () => {
    const file = dom.scanFileInput.files && dom.scanFileInput.files[0];
    scanImageFile(file);
  });

  dom.backupCopyBtn.addEventListener('click', copyBackup);
  dom.backupImportBtn.addEventListener('click', importBackup);

  document.addEventListener('keydown', (event) => {
    if (state.activeModal) {
      if (event.key === 'Escape') {
        event.preventDefault();
        closeModal();
        return;
      }
      if (event.key === 'Tab') {
        const layer = document.getElementById(state.activeModal);
        const focusables = focusableIn(layer);
        if (!focusables.length) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
      }
      return;
    }

    if (event.key === 'Escape') {
      if (state.pendingDelete) {
        requestDelete(null, false);
        return;
      }
      if (dom.search.value) {
        dom.search.value = '';
        state.search = '';
        render();
        dom.search.focus();
      }
      return;
    }

    const target = event.target;
    const typing =
      target &&
      (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT' || target.isContentEditable);
    if (event.key === '/' && !typing && !event.metaKey && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      dom.search.focus();
      dom.search.select();
    }
  });

  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refresh({ silent: true });
  });
  window.addEventListener('focus', () => refresh({ silent: true }));

  /* ---------- Boot ---------- */

  // On mobile the camera is driven by the native scanner plugin, so the
  // desktop-only camera picker and image-file QR option stay out of the way.
  if (IS_MOBILE) {
    dom.scanCamera.hidden = true;
    const cameraField = dom.scanCamera.closest('.scan-camera-field');
    if (cameraField) cameraField.hidden = true;
    const scanDivider = $('.scan-divider', dom.scanPane);
    if (scanDivider) scanDivider.hidden = true;
    const scanImageRow = $('.scan-image-row', dom.scanPane);
    if (scanImageRow) scanImageRow.hidden = true;
    dom.scanFileInput.disabled = true;
  }

  loadTheme();
  resetManualForm();
  resetScanControls();
  resetScanStage();
  refresh();
  setInterval(tick, 100);

  // Expose a tiny hook for the dev preview harness.
  window.__easy2fa = { state, refresh };
})();
