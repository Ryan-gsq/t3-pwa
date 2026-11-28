(() => {
  if (window.__t3pwaLoaded) return;
  window.__t3pwaLoaded = true;

  const API = '/_t3pwa/api';
  const ROUTES = {
    session: '/session',
    autoPair: '/auto-pair',
    pair: '/pair',
    status: '/status',
    desktopSettings: '/desktop-settings',
    vapidPublicKey: '/vapid-public-key',
    subscriptions: '/subscriptions',
  };
  const SW_URL = '/_t3pwa/sw.js';
  const OVERVIEW_SW_URL = '/_t3pwa/overview/sw.js';
  const OVERVIEW_SW_SCOPE = '/_t3pwa/overview/';
  const PANEL_PATH = '/_t3pwa/panel';
  const SUB_ID_KEY = 't3pwa:subscription-id:v1';
  const SUB_ORIGIN_KEY = 't3pwa:subscription-origin:v1';
  const SUB_ENDPOINT_KEY = 't3pwa:subscription-endpoint:v1';
  const SUB_CHANNEL_KEY = 't3pwa:subscription-channel:v1';
  const OVERVIEW_SUB_ID_KEY = 't3pwa:overview-subscription-id:v1';
  const OVERVIEW_SUB_ENDPOINT_KEY = 't3pwa:overview-subscription-endpoint:v1';
  const OPT_OUT_KEY = 't3pwa:push-opt-out:v1';
  const POS_KEY = 't3pwa:fab-pos:v1';
  const LANG_OVERRIDE_KEY = 't3pwa:lang:v1';
  const AUTO_DOCK_MS = 3200;

  const I18N = {
    en: {
      panelTitle: 'T3 Code PWA',
      close: 'Close',
      langAuto: 'Auto',
      langAutoTitle: 'Follow host language',
      fabPush: 'Push',
      fabOffline: 'Offline',
      fabAttention: (n) => `Needs ${n}`,
      fabRunning: (n) => `Running ${n}`,
      fabReady: 'Ready',
      connectFailed: 'Connection failed',
      statusRefreshFailed: 'Failed to refresh status',
      autoConnectFailed: 'Auto-connect failed',
      unableToReachProxy: 'Unable to reach local proxy',
      retryConnect: 'Retry Connection',
      pairIntro: 'Enter the pairing code shown in the desktop <b>T3 PWA</b> menu bar.',
      pairPlaceholder: 'Pair code (e.g. ABCD-1234)',
      pairSubmit: 'Pair & Continue',
      enterPairCodeFirst: 'Please enter the pairing code first',
      pairSuccess: 'Paired successfully',
      statusLoadFailed: (msg) => `Failed to load status: ${msg}`,
      pleaseRetry: 'Please retry',
      pairFailed: (msg) => `Pairing failed: ${msg}`,
      hostConnected: 'Host Connected',
      hostDisconnected: 'Host Disconnected',
      phaseUnpaired: 'Unpaired',
      phaseConnecting: 'Connecting',
      phaseSyncing: 'Syncing',
      phaseConnected: 'Host Connected',
      phaseReconnecting: 'Reconnecting',
      phaseError: 'Error',
      refreshStatus: 'Refresh status',
      metricRunning: 'Running',
      metricAttention: 'Attention',
      metricDevices: 'Devices',
      channelLabel: 'Channel',
      modeDeclarative: 'Declarative Push',
      modeSw: 'SW Fallback',
      modeUnsupported: 'Unavailable',
      permLabel: 'Permission',
      permGranted: 'Allowed',
      permDenied: 'Denied',
      permDefault: 'Not set',
      permUnsupported: 'Unsupported',
      iosHomeScreenNotice: 'On iOS, tap Safari Share → Add to Home Screen, then open from the Home Screen icon to enable Web Push.',
      pushTitle: 'Push Notifications',
      pushDescOn: 'Enabled · Alerts on completion or approval needed',
      pushDescDenied: 'Permission denied in system settings',
      pushDescHomeScreen: 'Add to Home Screen first to enable notifications',
      pushDescUnsupported: 'Web Push is not supported in this browser',
      pushDescOff: 'Disabled · Turn on to receive push alerts on this device',
      syncDeskTitle: 'Sync Desktop T3 Code Settings',
      syncDeskDesc: 'Mirror desktop theme and UI preferences to this device',
      footnote: 'Drag the pill to dock it on either edge.',
      pushDisabledOk: 'Push notifications disabled for this device',
      pushDisableFailed: (msg) => `Failed to disable push: ${msg}`,
      permNotGranted: (p) => `Notification permission not granted (${p})`,
      permDeniedErr: 'Notification permission is denied in system settings',
      pushUnsupportedErr: 'Web Push is not supported in this browser',
      pushEnabledOk: (mode) => `Push notifications enabled (${mode})`,
      pushEnableFailed: (msg) => `Failed to enable push: ${msg}`,
      desktopSettingsEmpty: 'Desktop settings payload is empty',
      desktopSettingsSynced: 'Desktop T3 Code settings synced. Reloading...',
      desktopSettingsFailed: (msg) => `Failed to sync desktop settings: ${msg}`,
    },
    zh: {
      panelTitle: 'T3 Code PWA 助手',
      close: '关闭',
      langAuto: '自动',
      langAutoTitle: '跟随主机语言',
      fabPush: '推送',
      fabOffline: '离线',
      fabAttention: (n) => `待处理 ${n}`,
      fabRunning: (n) => `运行 ${n}`,
      fabReady: '已就绪',
      connectFailed: '连接失败',
      statusRefreshFailed: '状态刷新失败',
      autoConnectFailed: '自动连接失败',
      unableToReachProxy: '无法连接本机代理',
      retryConnect: '重试连接',
      pairIntro: '首次使用需输入主机端 <b>T3 PWA</b> 菜单栏显示的配对码。',
      pairPlaceholder: '输入配对码 (如 ABCD-1234)',
      pairSubmit: '配对并继续',
      enterPairCodeFirst: '请先输入配对码',
      pairSuccess: '配对成功',
      statusLoadFailed: (msg) => `状态加载失败：${msg}`,
      pleaseRetry: '请重试',
      pairFailed: (msg) => `配对失败：${msg}`,
      hostConnected: '主机已连接',
      hostDisconnected: '主机未连接',
      phaseUnpaired: '未配对',
      phaseConnecting: '连接中',
      phaseSyncing: '同步中',
      phaseConnected: '主机已连接',
      phaseReconnecting: '重连中',
      phaseError: '连接异常',
      refreshStatus: '刷新状态',
      metricRunning: '运行中',
      metricAttention: '待处理',
      metricDevices: '已订阅设备',
      channelLabel: '通道',
      modeDeclarative: '声明式 Web Push',
      modeSw: 'SW 兼容后备',
      modeUnsupported: '未就绪',
      permLabel: '权限',
      permGranted: '已允许',
      permDenied: '已拒绝',
      permDefault: '未授权',
      permUnsupported: '不支持',
      iosHomeScreenNotice: 'iOS 需先点击 Safari 底部「分享 → 添加到主屏幕」，再从主屏幕图标打开此页面才能开启 Web Push。',
      pushTitle: '本机推送通知',
      pushDescOn: '已开启 · 任务完成或待审批时推送提醒',
      pushDescDenied: '通知权限已被系统拒绝，请在系统设置中开启',
      pushDescHomeScreen: '需先添加到主屏幕后再开启通知',
      pushDescUnsupported: '当前浏览器环境暂不支持 Web Push',
      pushDescOff: '未开启 · 打开开关以接收本机推送提醒',
      syncDeskTitle: '同步桌面端 T3 Code 配置',
      syncDeskDesc: '将桌面端的主题与界面设置同步到本机',
      footnote: '悬浮胶囊可拖动至屏幕任一侧贴边。',
      pushDisabledOk: '已关闭本机推送通知',
      pushDisableFailed: (msg) => `关闭推送失败：${msg}`,
      permNotGranted: (p) => `通知权限未授予 (${p})`,
      permDeniedErr: '通知权限已被系统拒绝，请到系统设置中开启',
      pushUnsupportedErr: '当前环境不支持 Web Push',
      pushEnabledOk: (mode) => `已开启本机推送通知 (${mode})`,
      pushEnableFailed: (msg) => `开启推送失败：${msg}`,
      desktopSettingsEmpty: '桌面端配置内容为空',
      desktopSettingsSynced: '桌面端 T3 Code 配置已同步，正在刷新页面生效...',
      desktopSettingsFailed: (msg) => `同步桌面端配置失败：${msg}`,
    },
  };

  const normalizeLang = (raw) => {
    const v = String(raw || '').trim().toLowerCase();
    if (v.startsWith('zh')) return 'zh';
    if (v.startsWith('en')) return 'en';
    return null;
  };

  const loadLangOverride = () => {
    try {
      return normalizeLang(localStorage.getItem(LANG_OVERRIDE_KEY));
    } catch {
      return null;
    }
  };

  const saveLangOverride = (lang) => {
    try {
      if (lang === 'en' || lang === 'zh') {
        localStorage.setItem(LANG_OVERRIDE_KEY, lang);
      } else {
        localStorage.removeItem(LANG_OVERRIDE_KEY);
      }
    } catch {}
  };

  const detectBrowserLang = () => (
    String(navigator.language || '').toLowerCase().startsWith('zh') ? 'zh' : 'en'
  );

  const escapeHtml = (value) => String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

  const urlBase64ToUint8Array = (base64String) => {
    const padding = '='.repeat((4 - (base64String.length % 4)) % 4);
    const base64 = (base64String + padding).replace(/-/g, '+').replace(/_/g, '/');
    const raw = atob(base64);
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i += 1) out[i] = raw.charCodeAt(i);
    return out;
  };

  const detectCapabilities = () => {
    const isStandalone = Boolean(
      window.matchMedia?.('(display-mode: standalone)')?.matches ||
      window.navigator?.standalone === true
    );
    const isIOS = /iPhone|iPad|iPod/i.test(navigator.userAgent || '') ||
      (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
    const hasWindowPush = typeof window.pushManager !== 'undefined' &&
      typeof window.pushManager?.subscribe === 'function';
    const hasSwPush = Boolean('serviceWorker' in navigator && 'PushManager' in window);
    const hasNotification = typeof Notification !== 'undefined';
    const hasBadging = typeof navigator.setAppBadge === 'function';
    return {
      isStandalone,
      isIOS,
      hasWindowPush,
      hasSwPush,
      hasNotification,
      hasBadging,
      preferredMode: hasWindowPush ? 'declarative' : (hasSwPush ? 'service-worker' : 'unsupported'),
    };
  };

  const updateLocalBadge = async (runningCount) => {
    try {
      if (typeof navigator.setAppBadge !== 'function') return;
      if (runningCount > 0) {
        await navigator.setAppBadge(runningCount);
      } else if (typeof navigator.clearAppBadge === 'function') {
        await navigator.clearAppBadge();
      } else {
        await navigator.setAppBadge(0);
      }
    } catch {}
  };

  const apiFetch = async (path, init = {}) => {
    const res = await fetch(`${API}${path}`, {
      credentials: 'same-origin',
      headers: {
        'Content-Type': 'application/json',
        ...(init.headers || {}),
      },
      ...init,
    });
    const text = await res.text();
    let data = null;
    try { data = text ? JSON.parse(text) : null; } catch { data = { raw: text }; }
    if (!res.ok) {
      const msg = data?.error || data?.message || `HTTP ${res.status}`;
      const err = new Error(msg);
      err.status = res.status;
      throw err;
    }
    return data;
  };

  const loadSavedPos = () => {
    try {
      const parsed = JSON.parse(localStorage.getItem(POS_KEY) || 'null');
      if (parsed && (parsed.side === 'left' || parsed.side === 'right') && Number.isFinite(parsed.topPx)) {
        return parsed;
      }
    } catch {}
    return { side: 'right', topPx: Math.max(120, Math.round(window.innerHeight * 0.72)) };
  };

  const savePos = (pos) => {
    try { localStorage.setItem(POS_KEY, JSON.stringify(pos)); } catch {}
  };

  const clampTop = (topPx) => {
    const minTop = 58;
    const maxTop = Math.max(minTop, window.innerHeight - 96);
    return Math.min(maxTop, Math.max(minTop, Math.round(topPx)));
  };

  const init = () => {
    const host = document.createElement('div');
    host.id = 't3pwa-root';
    host.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483000;';
    document.body.appendChild(host);

    const shadow = host.attachShadow({ mode: 'open' });
    shadow.innerHTML = `
      <style>
        :host { all: initial; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", system-ui, sans-serif; }
        .fab {
          pointer-events: auto;
          position: fixed;
          height: 36px;
          min-width: 36px;
          padding: 0 11px;
          border-radius: 999px;
          border: 1px solid rgba(255,255,255,0.16);
          background: rgba(24,24,27,0.88);
          color: #f4f4f5;
          backdrop-filter: blur(12px);
          -webkit-backdrop-filter: blur(12px);
          box-shadow: 0 6px 20px rgba(0,0,0,0.35);
          display: inline-flex;
          align-items: center;
          gap: 6px;
          font-size: 12px;
          font-weight: 600;
          cursor: pointer;
          user-select: none;
          -webkit-user-select: none;
          -webkit-tap-highlight-color: transparent;
          touch-action: none;
          transition:
            transform 0.24s cubic-bezier(0.22, 1, 0.36, 1),
            opacity 0.24s ease,
            padding 0.22s ease,
            border-radius 0.22s ease,
            left 0.22s ease,
            right 0.22s ease;
        }
        .fab.dragging {
          transition: none !important;
          opacity: 0.98 !important;
          transform: scale(1.04);
        }
        .fab.side-right {
          right: max(10px, env(safe-area-inset-right));
          left: auto;
        }
        .fab.side-left {
          left: max(10px, env(safe-area-inset-left));
          right: auto;
        }
        .fab.docked {
          opacity: 0.62;
          height: 38px;
          min-width: 24px;
          gap: 3px;
        }
        .fab.docked.side-right {
          right: 0;
          padding: 0 6px 0 8px;
          border-right: none;
          border-radius: 999px 0 0 999px;
        }
        .fab.docked.side-left {
          left: 0;
          padding: 0 8px 0 6px;
          border-left: none;
          border-radius: 0 999px 999px 0;
        }
        .fab.docked .label-full { display: none; }
        .fab:not(.docked) .label-mini { display: none; }
        .label-mini {
          font-size: 11px;
          font-weight: 700;
          line-height: 1;
        }
        .dot { width: 8px; height: 8px; border-radius: 50%; background: #71717a; flex-shrink: 0; }
        .dot.ok { background: #22c55e; }
        .dot.running { background: #38bdf8; box-shadow: 0 0 0 3px rgba(56,189,248,0.25); }
        .dot.warn { background: #f59e0b; }
        .dot.err { background: #ef4444; }
        .backdrop {
          pointer-events: auto;
          position: fixed;
          inset: 0;
          background: rgba(0,0,0,0.52);
          backdrop-filter: blur(4px);
          -webkit-backdrop-filter: blur(4px);
          display: none;
          align-items: flex-end;
          justify-content: center;
          padding: 16px 14px max(18px, env(safe-area-inset-bottom));
        }
        .backdrop.open { display: flex; }
        .sheet {
          width: 100%;
          max-width: 412px;
          background: rgba(24,24,27,0.97);
          color: #f4f4f5;
          border: 1px solid rgba(255,255,255,0.11);
          border-radius: 22px;
          padding: 10px 16px 16px;
          box-shadow: 0 22px 60px rgba(0,0,0,0.58);
          box-sizing: border-box;
        }
        .grabber {
          width: 36px;
          height: 4px;
          border-radius: 999px;
          background: rgba(255,255,255,0.18);
          margin: 0 auto 12px;
        }
        .hdr { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 14px; }
        .hdr-actions { display: inline-flex; align-items: center; gap: 8px; flex-shrink: 0; }
        .title { font-size: 15.5px; font-weight: 700; letter-spacing: -0.01em; display: flex; align-items: center; gap: 8px; min-width: 0; }
        .lang-seg {
          display: inline-flex;
          align-items: center;
          background: rgba(255,255,255,0.06);
          border: 1px solid rgba(255,255,255,0.09);
          border-radius: 999px;
          padding: 2px;
          gap: 1px;
        }
        .lang-opt {
          border: none;
          background: transparent;
          color: #a1a1aa;
          font-size: 11px;
          font-weight: 600;
          padding: 3px 7px;
          border-radius: 999px;
          cursor: pointer;
          line-height: 1.2;
          transition: background 0.15s ease, color 0.15s ease;
        }
        .lang-opt:hover { color: #f4f4f5; }
        .lang-opt.active { background: rgba(255,255,255,0.16); color: #fafafa; }
        .close {
          background: rgba(255,255,255,0.08);
          border: none;
          color: #a1a1aa;
          width: 28px;
          height: 28px;
          border-radius: 999px;
          font-size: 17px;
          line-height: 1;
          display: inline-flex;
          align-items: center;
          justify-content: center;
          cursor: pointer;
          transition: background 0.15s ease, color 0.15s ease;
        }
        .close:hover { background: rgba(255,255,255,0.14); color: #f4f4f5; }
        .card {
          background: rgba(255,255,255,0.04);
          border: 1px solid rgba(255,255,255,0.08);
          border-radius: 14px;
          padding: 12px;
          margin-bottom: 12px;
          font-size: 12.5px;
          line-height: 1.5;
        }
        .status-card {
          background: linear-gradient(180deg, rgba(255,255,255,0.055), rgba(255,255,255,0.025));
          border: 1px solid rgba(255,255,255,0.09);
          border-radius: 16px;
          padding: 12px 14px;
          margin-bottom: 12px;
        }
        .status-bar {
          display: flex;
          align-items: center;
          justify-content: space-between;
          gap: 8px;
          margin-bottom: 12px;
        }
        .conn-pill {
          display: inline-flex;
          align-items: center;
          gap: 7px;
          font-size: 12.5px;
          font-weight: 600;
          color: #e4e4e7;
        }
        .icon-btn {
          width: 28px;
          height: 28px;
          border-radius: 8px;
          border: 1px solid rgba(255,255,255,0.09);
          background: rgba(255,255,255,0.06);
          color: #d4d4d8;
          display: inline-flex;
          align-items: center;
          justify-content: center;
          cursor: pointer;
          padding: 0;
          transition: background 0.15s ease, color 0.15s ease, transform 0.15s ease;
        }
        .icon-btn:hover { background: rgba(255,255,255,0.12); color: #fff; }
        .icon-btn:active { transform: scale(0.94); }
        .icon-btn:disabled { opacity: 0.5; cursor: not-allowed; }
        .icon-btn.spinning svg { animation: t3spin 0.7s linear infinite; }
        @keyframes t3spin { from { transform: rotate(0deg); } to { transform: rotate(360deg); } }
        .metrics {
          display: grid;
          grid-template-columns: repeat(3, 1fr);
          gap: 8px;
          margin-bottom: 11px;
        }
        .metric {
          background: rgba(0,0,0,0.24);
          border: 1px solid rgba(255,255,255,0.06);
          border-radius: 11px;
          padding: 9px 8px;
          text-align: center;
        }
        .metric-val {
          font-size: 19px;
          font-weight: 700;
          line-height: 1.15;
          font-variant-numeric: tabular-nums;
          color: #f4f4f5;
        }
        .metric-val.running { color: #38bdf8; }
        .metric-val.warn { color: #fbbf24; }
        .metric-lbl {
          font-size: 11px;
          color: #a1a1aa;
          margin-top: 3px;
        }
        .meta-strip {
          display: flex;
          align-items: center;
          justify-content: space-between;
          gap: 8px;
          padding-top: 9px;
          border-top: 1px solid rgba(255,255,255,0.07);
          font-size: 11.5px;
          color: #a1a1aa;
        }
        .meta-item { display: inline-flex; align-items: center; gap: 5px; }
        .meta-val { color: #e4e4e7; font-weight: 500; }
        .meta-val.ok { color: #86efac; }
        .meta-val.err { color: #fca5a5; }
        .notice-warn {
          background: rgba(245,158,11,0.12);
          border: 1px solid rgba(245,158,11,0.28);
          color: #fde68a;
          border-radius: 12px;
          padding: 10px 12px;
          margin-bottom: 12px;
          font-size: 12px;
          line-height: 1.5;
        }
        .action-group {
          display: flex;
          flex-direction: column;
          gap: 8px;
          margin-bottom: 12px;
        }
        .action-row {
          width: 100%;
          box-sizing: border-box;
          display: flex;
          align-items: center;
          gap: 12px;
          padding: 12px;
          border-radius: 14px;
          border: 1px solid rgba(255,255,255,0.09);
          background: rgba(255,255,255,0.045);
          color: #f4f4f5;
          text-align: left;
          cursor: pointer;
          transition: background 0.15s ease, border-color 0.15s ease, transform 0.12s ease;
        }
        .action-row:hover { background: rgba(255,255,255,0.08); border-color: rgba(255,255,255,0.15); }
        .action-row:active { transform: scale(0.99); }
        .action-row:disabled { opacity: 0.52; cursor: not-allowed; transform: none; }
        .action-icon {
          width: 36px;
          height: 36px;
          border-radius: 10px;
          display: inline-flex;
          align-items: center;
          justify-content: center;
          flex-shrink: 0;
        }
        .action-icon.push-on { background: rgba(34,197,94,0.16); color: #4ade80; }
        .action-icon.push-off { background: rgba(59,130,246,0.16); color: #60a5fa; }
        .action-icon.sync { background: linear-gradient(135deg, rgba(99,102,241,0.26), rgba(6,182,212,0.26)); color: #67e8f9; }
        .action-body { flex: 1; min-width: 0; }
        .action-title { font-size: 13.5px; font-weight: 600; color: #fafafa; line-height: 1.3; }
        .action-desc { font-size: 11.5px; color: #a1a1aa; margin-top: 2px; line-height: 1.35; }
        .action-trail { color: #71717a; flex-shrink: 0; display: inline-flex; align-items: center; }
        .switch {
          width: 44px;
          height: 26px;
          border-radius: 999px;
          background: rgba(255,255,255,0.16);
          padding: 3px;
          box-sizing: border-box;
          display: inline-flex;
          align-items: center;
          flex-shrink: 0;
          transition: background 0.2s ease;
        }
        .switch.on { background: #22c55e; }
        .switch-thumb {
          width: 20px;
          height: 20px;
          border-radius: 50%;
          background: #fff;
          box-shadow: 0 1px 4px rgba(0,0,0,0.35);
          transform: translateX(0);
          transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
        }
        .switch.on .switch-thumb { transform: translateX(18px); }
        .footnote {
          font-size: 11px;
          color: #71717a;
          text-align: center;
          line-height: 1.45;
        }
        .muted { color: #a1a1aa; }
        .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
        .input {
          width: 100%;
          box-sizing: border-box;
          padding: 10px 12px;
          border-radius: 10px;
          border: 1px solid rgba(255,255,255,0.16);
          background: rgba(0,0,0,0.35);
          color: #fafafa;
          font-size: 15px;
          letter-spacing: 0.08em;
          margin-bottom: 10px;
        }
        .btn {
          width: 100%;
          padding: 10px 14px;
          border-radius: 11px;
          border: none;
          font-size: 13.5px;
          font-weight: 600;
          cursor: pointer;
          margin-bottom: 8px;
          background: #3b82f6;
          color: #fff;
        }
        .btn:disabled { opacity: 0.5; cursor: not-allowed; }
        .msg { font-size: 12px; margin-top: 10px; padding: 9px 11px; border-radius: 10px; display: none; line-height: 1.4; }
        .msg.show { display: block; }
        .msg.info { background: rgba(59,130,246,0.15); color: #93c5fd; }
        .msg.ok { background: rgba(34,197,94,0.15); color: #86efac; }
        .msg.err { background: rgba(239,68,68,0.18); color: #fca5a5; }
      </style>
      <button class="fab side-right" id="fab" type="button" aria-label="T3 PWA">
        <span class="dot" id="fabDot"></span>
        <span class="label-full" id="fabText">PWA</span>
        <span class="label-mini" id="fabMini"></span>
      </button>
      <div class="backdrop" id="backdrop">
        <div class="sheet" id="sheet" role="dialog" aria-label="T3 Code PWA">
          <div class="grabber" aria-hidden="true"></div>
          <div class="hdr">
            <div class="title" id="sheetTitle">T3 Code PWA</div>
            <div class="hdr-actions">
              <div class="lang-seg" id="langSeg" role="group" aria-label="Language">
                <button class="lang-opt" type="button" data-lang="host" id="langAutoBtn">Auto</button>
                <button class="lang-opt" type="button" data-lang="en">EN</button>
                <button class="lang-opt" type="button" data-lang="zh">中</button>
              </div>
              <button class="close" id="closeBtn" type="button" aria-label="Close">×</button>
            </div>
          </div>
          <div id="content"></div>
          <div class="msg" id="feedback"></div>
        </div>
      </div>
    `;

    const fab = shadow.getElementById('fab');
    const fabDot = shadow.getElementById('fabDot');
    const fabText = shadow.getElementById('fabText');
    const fabMini = shadow.getElementById('fabMini');
    const backdrop = shadow.getElementById('backdrop');
    const sheet = shadow.getElementById('sheet');
    const sheetTitle = shadow.getElementById('sheetTitle');
    const langSeg = shadow.getElementById('langSeg');
    const langAutoBtn = shadow.getElementById('langAutoBtn');
    const closeBtn = shadow.getElementById('closeBtn');
    const content = shadow.getElementById('content');
    const feedback = shadow.getElementById('feedback');

    let fabPos = loadSavedPos();
    let dockTimer = null;

    const applyFabPos = () => {
      fabPos.topPx = clampTop(fabPos.topPx);
      fab.style.top = `${fabPos.topPx}px`;
      fab.classList.toggle('side-right', fabPos.side === 'right');
      fab.classList.toggle('side-left', fabPos.side === 'left');
    };

    const scheduleAutoDock = (delay = AUTO_DOCK_MS) => {
      clearTimeout(dockTimer);
      if (backdrop.classList.contains('open')) return;
      dockTimer = setTimeout(() => {
        if (!backdrop.classList.contains('open') && !fab.classList.contains('dragging')) {
          fab.classList.add('docked');
        }
      }, delay);
    };

    const undockTemporarily = (delay = AUTO_DOCK_MS) => {
      fab.classList.remove('docked');
      scheduleAutoDock(delay);
    };

    applyFabPos();
    scheduleAutoDock(2200);
    window.addEventListener('resize', () => applyFabPos());

    // Draggable edge-snapping gesture (touch + mouse via Pointer Events)
    let dragState = null;
    let suppressClickUntil = 0;

    fab.addEventListener('pointerdown', (ev) => {
      if (ev.button !== 0 && ev.pointerType === 'mouse') return;
      clearTimeout(dockTimer);
      const rect = fab.getBoundingClientRect();
      dragState = {
        pointerId: ev.pointerId,
        startX: ev.clientX,
        startY: ev.clientY,
        origTop: rect.top,
        origLeft: rect.left,
        moved: false,
      };
      try { fab.setPointerCapture(ev.pointerId); } catch {}
    });

    fab.addEventListener('pointermove', (ev) => {
      if (!dragState || ev.pointerId !== dragState.pointerId) return;
      const dx = ev.clientX - dragState.startX;
      const dy = ev.clientY - dragState.startY;
      if (!dragState.moved && Math.hypot(dx, dy) > 8) {
        dragState.moved = true;
        fab.classList.remove('docked');
        fab.classList.add('dragging');
        fab.classList.remove('side-left', 'side-right');
        fab.style.right = 'auto';
      }
      if (!dragState.moved) return;
      const nextTop = clampTop(dragState.origTop + dy);
      const nextLeft = Math.min(window.innerWidth - 44, Math.max(4, dragState.origLeft + dx));
      fab.style.top = `${nextTop}px`;
      fab.style.left = `${nextLeft}px`;
      fabPos.topPx = nextTop;
    });

    const endDrag = (ev) => {
      if (!dragState || ev.pointerId !== dragState.pointerId) return;
      const wasMoved = dragState.moved;
      dragState = null;
      fab.classList.remove('dragging');
      try { fab.releasePointerCapture(ev.pointerId); } catch {}

      if (wasMoved) {
        suppressClickUntil = Date.now() + 350;
        const rect = fab.getBoundingClientRect();
        fabPos.side = (rect.left + rect.width / 2) < window.innerWidth / 2 ? 'left' : 'right';
        fabPos.topPx = clampTop(rect.top);
        fab.style.left = '';
        fab.style.right = '';
        applyFabPos();
        savePos(fabPos);
        scheduleAutoDock(1400);
      }
    };

    fab.addEventListener('pointerup', endDrag);
    fab.addEventListener('pointercancel', endDrag);

    const state = {
      authenticated: false,
      autoPair: true,
      status: null,
      connectError: null,
      subscriptionId: localStorage.getItem(SUB_ID_KEY) || null,
      hostLanguage: null,
      langOverride: loadLangOverride(),
      busy: false,
    };

    const effectiveLang = () => (
      state.langOverride || state.hostLanguage || detectBrowserLang() || 'en'
    );

    const t = () => I18N[effectiveLang()] || I18N.en;

    const syncHeaderChrome = () => {
      const tr = t();
      sheetTitle.textContent = tr.panelTitle;
      sheet.setAttribute('aria-label', tr.panelTitle);
      closeBtn.setAttribute('aria-label', tr.close);
      langAutoBtn.textContent = tr.langAuto;
      langAutoBtn.title = tr.langAutoTitle;
      const activeMode = state.langOverride || 'host';
      for (const btn of langSeg.querySelectorAll('.lang-opt')) {
        btn.classList.toggle('active', btn.dataset.lang === activeMode);
      }
    };

    for (const btn of langSeg.querySelectorAll('.lang-opt')) {
      btn.onclick = async () => {
        const next = btn.dataset.lang === 'host' ? null : btn.dataset.lang;
        state.langOverride = next;
        saveLangOverride(next);
        syncHeaderChrome();
        updateFab();
        await render();
      };
    }

    const showFeedback = (kind, text) => {
      feedback.className = `msg show ${kind}`;
      feedback.textContent = text;
    };

    const clearFeedback = () => {
      feedback.className = 'msg';
      feedback.textContent = '';
    };

    const runBusy = async (btn, fn) => {
      if (state.busy) return;
      state.busy = true;
      if (btn) btn.disabled = true;
      try {
        await fn();
      } finally {
        state.busy = false;
        if (btn && btn.isConnected) btn.disabled = false;
      }
    };

    const updateFab = () => {
      const tr = t();
      if (!state.authenticated || !state.status) {
        fabDot.className = 'dot';
        fabText.textContent = tr.fabPush;
        fabMini.textContent = '';
        return;
      }
      const running = state.status.runningCount || 0;
      const attention = state.status.pendingAttentionCount || 0;
      const connected = state.status.listenerConnected;
      if (!connected) {
        fabDot.className = 'dot err';
        fabText.textContent = tr.fabOffline;
        fabMini.textContent = '';
      } else if (attention > 0) {
        fabDot.className = 'dot warn';
        fabText.textContent = tr.fabAttention(attention);
        fabMini.textContent = `!${attention}`;
      } else if (running > 0) {
        fabDot.className = 'dot running';
        fabText.textContent = tr.fabRunning(running);
        fabMini.textContent = String(running);
      } else {
        fabDot.className = 'dot ok';
        fabText.textContent = tr.fabReady;
        fabMini.textContent = '';
      }
    };

    const getExistingSubscription = async (caps) => {
      try {
        if (caps.hasWindowPush) {
          return await window.pushManager.getSubscription();
        }
        if (caps.hasSwPush) {
          const reg = await navigator.serviceWorker.getRegistration('/');
          return reg ? await reg.pushManager.getSubscription() : null;
        }
      } catch {}
      return null;
    };

    let refreshInFlight = null;
    let autoSyncAttemptedKey = null;
    let cleanedLegacyRootWorker = false;

    if (navigator.serviceWorker && typeof navigator.serviceWorker.addEventListener === 'function') {
      navigator.serviceWorker.addEventListener('message', (event) => {
        if (event?.data?.type !== 't3pwa:navigate' || typeof event.data.url !== 'string') return;
        try {
          const target = new URL(event.data.url, location.origin);
          if (target.origin === location.origin && target.href !== location.href) {
            window.location.assign(target.href);
          }
        } catch {}
      });
    }

    // Keep root `/` free of any Service Worker on Declarative Web Push devices so native
    // OS deep-link navigation (`notification.navigate`) on task completion is never intercepted.
    const cleanupLegacyRootWorker = async (caps) => {
      if (!caps.hasWindowPush || !navigator.serviceWorker || cleanedLegacyRootWorker) return;
      try {
        const reg = await navigator.serviceWorker.getRegistration('/');
        const worker = reg?.active ?? reg?.waiting ?? reg?.installing;
        if (worker?.scriptURL === new URL(SW_URL, location.origin).href) {
          await reg.unregister();
        }
        cleanedLegacyRootWorker = true;
      } catch {}
    };

    const waitForSwActive = (reg, timeoutMs = 5000) => {
      if (!reg) return Promise.resolve(null);
      if (reg.active) return Promise.resolve(reg);
      const sw = reg.installing || reg.waiting;
      if (!sw) return Promise.resolve(reg);
      return new Promise((resolve) => {
        let settled = false;
        const done = () => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          resolve(reg);
        };
        const timer = setTimeout(done, timeoutMs);
        sw.addEventListener('statechange', () => {
          if (sw.state === 'activated' || sw.state === 'redundant') done();
        });
      });
    };

    const persistSubscriptionMeta = (savedId, endpoint, channel = 'all') => {
      if (savedId) {
        state.subscriptionId = savedId;
        localStorage.setItem(SUB_ID_KEY, savedId);
      }
      localStorage.setItem(SUB_ORIGIN_KEY, location.origin);
      if (endpoint) localStorage.setItem(SUB_ENDPOINT_KEY, endpoint);
      localStorage.setItem(SUB_CHANNEL_KEY, channel);
      localStorage.removeItem(OPT_OUT_KEY);
    };

    const persistOverviewMeta = (savedId, endpoint) => {
      if (savedId) localStorage.setItem(OVERVIEW_SUB_ID_KEY, savedId);
      if (endpoint) localStorage.setItem(OVERVIEW_SUB_ENDPOINT_KEY, endpoint);
    };

    const clearOverviewMeta = () => {
      localStorage.removeItem(OVERVIEW_SUB_ID_KEY);
      localStorage.removeItem(OVERVIEW_SUB_ENDPOINT_KEY);
    };

    const clearSubscriptionMeta = () => {
      state.subscriptionId = null;
      localStorage.removeItem(SUB_ID_KEY);
      localStorage.removeItem(SUB_ORIGIN_KEY);
      localStorage.removeItem(SUB_ENDPOINT_KEY);
      localStorage.removeItem(SUB_CHANNEL_KEY);
      clearOverviewMeta();
    };

    const syncSubscriptionToBackend = async (sub, caps, mode, channel = 'all') => {
      const suffix = channel === 'overview' ? 'overview' : mode;
      const deviceLabel = `${caps.isIOS ? 'iOS' : 'Web'} ${caps.isStandalone ? 'PWA' : 'Browser'} (${suffix})`;
      const saved = await apiFetch(ROUTES.subscriptions, {
        method: 'POST',
        body: JSON.stringify({
          subscription: sub.toJSON(),
          mode,
          channel,
          deviceLabel,
        }),
      });
      if (channel === 'overview') {
        persistOverviewMeta(saved?.id, sub.endpoint);
      } else {
        persistSubscriptionMeta(saved?.id || state.subscriptionId, sub.endpoint, channel);
      }
      return saved;
    };

    const teardownOverviewSubscription = async () => {
      const overviewId = localStorage.getItem(OVERVIEW_SUB_ID_KEY);
      if (navigator.serviceWorker) {
        try {
          const reg = await navigator.serviceWorker.getRegistration(OVERVIEW_SW_SCOPE);
          if (reg) {
            const sub = reg.pushManager ? await reg.pushManager.getSubscription().catch(() => null) : null;
            if (sub) await sub.unsubscribe().catch(() => {});
            await reg.unregister().catch(() => {});
          }
        } catch {}
      }
      if (overviewId) {
        await apiFetch(`${ROUTES.subscriptions}/${encodeURIComponent(overviewId)}`, { method: 'DELETE' }).catch(() => {});
      }
      clearOverviewMeta();
    };

    // Register an isolated `/_t3pwa/overview/` Service Worker with its own push subscription
    // so status overview notifications can deduplicate without attaching a SW to root `/`.
    const ensureOverviewSubscription = async (caps, mainSub, applicationServerKey = null) => {
      if (!caps.hasWindowPush || !navigator.serviceWorker || !mainSub?.endpoint) {
        return null;
      }
      try {
        const reg = await navigator.serviceWorker.register(OVERVIEW_SW_URL, { scope: OVERVIEW_SW_SCOPE });
        if (typeof reg.update === 'function') {
          reg.update().catch(() => {});
        }
        await waitForSwActive(reg);
        if (!reg.pushManager) return null;

        let overviewSub = await reg.pushManager.getSubscription();
        if (!overviewSub) {
          let key = applicationServerKey;
          if (!key) {
            const { publicKey } = await apiFetch(ROUTES.vapidPublicKey);
            key = urlBase64ToUint8Array(publicKey);
          }
          overviewSub = await reg.pushManager.subscribe({
            userVisibleOnly: true,
            applicationServerKey: key,
          });
        }
        if (!overviewSub || !overviewSub.endpoint) return null;
        if (overviewSub.endpoint === mainSub.endpoint) {
          // Browser reused the root endpoint instead of isolating by scope; remove redundant SW.
          await reg.unregister().catch(() => {});
          clearOverviewMeta();
          return null;
        }
        await syncSubscriptionToBackend(overviewSub, caps, 'service-worker', 'overview');
        return overviewSub;
      } catch {
        return null;
      }
    };

    const autoSyncSubscriptionIfNeeded = async () => {
      if (!state.authenticated || localStorage.getItem(OPT_OUT_KEY) === '1') return;
      const caps = detectCapabilities();
      if (caps.preferredMode === 'unsupported') return;
      if (caps.hasNotification && Notification.permission !== 'granted') return;
      const existingSub = await getExistingSubscription(caps);
      if (!existingSub) return;

      await cleanupLegacyRootWorker(caps);

      let overviewSub = null;
      if (caps.hasWindowPush) {
        overviewSub = await ensureOverviewSubscription(caps, existingSub);
      }
      const desiredChannel = overviewSub ? 'events' : 'all';

      const savedOrigin = localStorage.getItem(SUB_ORIGIN_KEY);
      const savedEndpoint = localStorage.getItem(SUB_ENDPOINT_KEY);
      const savedChannel = localStorage.getItem(SUB_CHANNEL_KEY);
      const backendEmpty = Number(state.status?.subscriptionCount ?? 0) === 0;
      const needsSync =
        savedOrigin !== location.origin ||
        savedEndpoint !== existingSub.endpoint ||
        savedChannel !== desiredChannel ||
        !state.subscriptionId ||
        backendEmpty;

      const attemptKey = `${location.origin}|${existingSub.endpoint}|${desiredChannel}|${backendEmpty ? '0' : '1'}`;
      if (!needsSync || autoSyncAttemptedKey === attemptKey) return;
      autoSyncAttemptedKey = attemptKey;

      try {
        const mode = caps.hasWindowPush ? 'declarative' : 'service-worker';
        await syncSubscriptionToBackend(existingSub, caps, mode, desiredChannel);
        state.status = await apiFetch(ROUTES.status);
      } catch {}
    };

    const refreshStatus = () => {
      if (refreshInFlight) return refreshInFlight;
      refreshInFlight = (async () => {
        state.connectError = null;
        try {
          const session = await apiFetch(ROUTES.session);
          if (normalizeLang(session?.language)) {
            state.hostLanguage = normalizeLang(session.language);
          }
          state.autoPair = session?.autoPair !== false;
          state.authenticated = Boolean(session?.authenticated);
          if (!state.authenticated && state.autoPair) {
            await apiFetch(ROUTES.autoPair, { method: 'POST', body: '{}' });
            state.authenticated = true;
          }
          if (state.authenticated) {
            state.status = await apiFetch(ROUTES.status);
            if (normalizeLang(state.status?.language)) {
              state.hostLanguage = normalizeLang(state.status.language);
            }
            await autoSyncSubscriptionIfNeeded();
            await updateLocalBadge(state.status?.runningCount || 0);
          } else {
            state.status = null;
          }
        } catch (err) {
          state.connectError = err?.message || t().connectFailed;
          if (err?.status === 401) {
            state.authenticated = false;
            state.status = null;
          }
        }
        syncHeaderChrome();
        updateFab();
      })().finally(() => {
        refreshInFlight = null;
      });
      return refreshInFlight;
    };

    const formatListenerPhase = (phase, connected, tr) => {
      if (connected) return tr.phaseConnected;
      switch (phase) {
        case 'unpaired': return tr.phaseUnpaired;
        case 'connecting': return tr.phaseConnecting;
        case 'syncing': return tr.phaseSyncing;
        case 'reconnecting': return tr.phaseReconnecting;
        case 'error': return tr.phaseError;
        default: return tr.hostDisconnected;
      }
    };

    const render = async () => {
      syncHeaderChrome();
      const tr = t();
      const caps = detectCapabilities();
      if ((!state.authenticated && state.autoPair) || (state.authenticated && !state.status && state.connectError)) {
        const heading = state.authenticated ? tr.statusRefreshFailed : tr.autoConnectFailed;
        content.innerHTML = `
          <div class="card">${escapeHtml(heading)}: ${escapeHtml(state.connectError || tr.unableToReachProxy)}</div>
          <button class="btn" id="retryAutoPairBtn" type="button">${escapeHtml(tr.retryConnect)}</button>
        `;
        const retryBtn = shadow.getElementById('retryAutoPairBtn');
        retryBtn.onclick = () => runBusy(retryBtn, async () => {
          await refreshStatus();
          await render();
        });
        return;
      }
      if (!state.authenticated) {
        content.innerHTML = `
          <div class="card">
            <div>${tr.pairIntro}</div>
          </div>
          <input class="input mono" id="pairCode" type="text" autocomplete="one-time-code" placeholder="${escapeHtml(tr.pairPlaceholder)}" />
          <button class="btn" id="pairBtn" type="button">${escapeHtml(tr.pairSubmit)}</button>
        `;
        const pairBtn = shadow.getElementById('pairBtn');
        pairBtn.onclick = () => runBusy(pairBtn, async () => {
          const code = shadow.getElementById('pairCode').value.trim();
          if (!code) { showFeedback('err', tr.enterPairCodeFirst); return; }
          clearFeedback();
          try {
            await apiFetch(ROUTES.pair, { method: 'POST', body: JSON.stringify({ code }) });
            state.authenticated = true;
            await refreshStatus();
            if (state.authenticated && !state.connectError) {
              showFeedback('ok', t().pairSuccess);
            } else {
              showFeedback('err', t().statusLoadFailed(state.connectError || t().pleaseRetry));
            }
            await render();
          } catch (err) {
            showFeedback('err', t().pairFailed(err.message));
          }
        });
        return;
      }

      const st = state.status || {};
      const existingSub = await getExistingSubscription(caps);
      const isSubscribed = Boolean(existingSub);
      const perm = caps.hasNotification ? Notification.permission : 'unsupported';
      const needsHomeScreen = caps.isIOS && !caps.isStandalone && caps.preferredMode === 'unsupported';
      const runningCount = Number(st.runningCount ?? 0);
      const attentionCount = Number(st.pendingAttentionCount ?? 0);
      const subCount = Number(st.subscriptionCount ?? 0);
      const connDotClass = st.listenerConnected ? 'ok' : 'err';
      const listenerText = escapeHtml(formatListenerPhase(st.listenerState, st.listenerConnected, tr));
      const modeText = caps.preferredMode === 'declarative'
        ? tr.modeDeclarative
        : caps.preferredMode === 'service-worker'
          ? tr.modeSw
          : tr.modeUnsupported;
      const permLabel = perm === 'granted'
        ? tr.permGranted
        : perm === 'denied'
          ? tr.permDenied
          : perm === 'default'
            ? tr.permDefault
            : tr.permUnsupported;
      const permClass = perm === 'granted' ? 'ok' : (perm === 'denied' ? 'err' : '');
      const pushDisabled = !isSubscribed && caps.preferredMode === 'unsupported';
      const pushDesc = isSubscribed
        ? tr.pushDescOn
        : perm === 'denied'
          ? tr.pushDescDenied
          : needsHomeScreen
            ? tr.pushDescHomeScreen
            : caps.preferredMode === 'unsupported'
              ? tr.pushDescUnsupported
              : tr.pushDescOff;

      content.innerHTML = `
        <div class="status-card">
          <div class="status-bar">
            <div class="conn-pill">
              <span class="dot ${connDotClass}"></span>
              <span>${listenerText}</span>
            </div>
            <button class="icon-btn" id="refreshBtn" type="button" title="${escapeHtml(tr.refreshStatus)}" aria-label="${escapeHtml(tr.refreshStatus)}">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M21 12a9 9 0 1 1-2.64-6.36"/>
                <polyline points="21 3 21 9 15 9"/>
              </svg>
            </button>
          </div>
          <div class="metrics">
            <div class="metric">
              <div class="metric-val ${runningCount > 0 ? 'running' : ''}">${runningCount}</div>
              <div class="metric-lbl">${escapeHtml(tr.metricRunning)}</div>
            </div>
            <div class="metric">
              <div class="metric-val ${attentionCount > 0 ? 'warn' : ''}">${attentionCount}</div>
              <div class="metric-lbl">${escapeHtml(tr.metricAttention)}</div>
            </div>
            <div class="metric">
              <div class="metric-val">${subCount}</div>
              <div class="metric-lbl">${escapeHtml(tr.metricDevices)}</div>
            </div>
          </div>
          <div class="meta-strip">
            <span class="meta-item">${escapeHtml(tr.channelLabel)} <span class="meta-val">${escapeHtml(modeText)}</span></span>
            <span class="meta-item">${escapeHtml(tr.permLabel)} <span class="meta-val ${permClass}">${escapeHtml(permLabel)}</span></span>
          </div>
        </div>
        ${needsHomeScreen ? `<div class="notice-warn">${escapeHtml(tr.iosHomeScreenNotice)}</div>` : ''}
        <div class="action-group">
          <button class="action-row" id="pushToggleBtn" type="button" role="switch" aria-checked="${isSubscribed ? 'true' : 'false'}" ${pushDisabled ? 'disabled' : ''}>
            <span class="action-icon ${isSubscribed ? 'push-on' : 'push-off'}" aria-hidden="true">
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9"/>
                <path d="M13.73 21a2 2 0 0 1-3.46 0"/>
              </svg>
            </span>
            <span class="action-body">
              <div class="action-title">${escapeHtml(tr.pushTitle)}</div>
              <div class="action-desc">${escapeHtml(pushDesc)}</div>
            </span>
            <span class="switch ${isSubscribed ? 'on' : ''}" aria-hidden="true">
              <span class="switch-thumb"></span>
            </span>
          </button>
          <button class="action-row" id="syncDeskBtn" type="button">
            <span class="action-icon sync" aria-hidden="true">
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect x="2" y="3" width="20" height="14" rx="2"/>
                <line x1="8" y1="21" x2="16" y2="21"/>
                <line x1="12" y1="17" x2="12" y2="21"/>
              </svg>
            </span>
            <span class="action-body">
              <div class="action-title">${escapeHtml(tr.syncDeskTitle)}</div>
              <div class="action-desc">${escapeHtml(tr.syncDeskDesc)}</div>
            </span>
            <span class="action-trail" aria-hidden="true">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="9 18 15 12 9 6"/>
              </svg>
            </span>
          </button>
        </div>
        <div class="footnote">${escapeHtml(tr.footnote)}</div>
      `;

      const pushToggleBtn = shadow.getElementById('pushToggleBtn');
      pushToggleBtn.onclick = () => runBusy(pushToggleBtn, async () => {
        clearFeedback();
        const curTr = t();
        if (isSubscribed) {
          try {
            const sub = await getExistingSubscription(caps);
            if (sub) await sub.unsubscribe().catch(() => {});
            if (state.subscriptionId) {
              await apiFetch(`${ROUTES.subscriptions}/${encodeURIComponent(state.subscriptionId)}`, { method: 'DELETE' }).catch(() => {});
            }
            await teardownOverviewSubscription();
            clearSubscriptionMeta();
            localStorage.setItem(OPT_OUT_KEY, '1');
            autoSyncAttemptedKey = null;
            await updateLocalBadge(0);
            await refreshStatus();
            showFeedback('ok', curTr.pushDisabledOk);
            await render();
          } catch (err) {
            showFeedback('err', curTr.pushDisableFailed(err.message));
          }
          return;
        }

        try {
          if (caps.hasNotification && Notification.permission === 'default') {
            const nextPerm = await Notification.requestPermission();
            if (nextPerm !== 'granted') {
              showFeedback('err', curTr.permNotGranted(nextPerm));
              await render();
              return;
            }
          }
          if (caps.hasNotification && Notification.permission === 'denied') {
            showFeedback('err', curTr.permDeniedErr);
            return;
          }
          const { publicKey } = await apiFetch(ROUTES.vapidPublicKey);
          const applicationServerKey = urlBase64ToUint8Array(publicKey);

          let sub = null;
          let mode = caps.preferredMode;
          let channel = 'all';
          if (caps.hasWindowPush) {
            await cleanupLegacyRootWorker(caps);
            sub = await window.pushManager.getSubscription();
            if (!sub) {
              sub = await window.pushManager.subscribe({
                userVisibleOnly: true,
                applicationServerKey,
              });
            }
            const overviewSub = await ensureOverviewSubscription(caps, sub, applicationServerKey);
            channel = overviewSub ? 'events' : 'all';
            mode = 'declarative';
          } else if (caps.hasSwPush) {
            const reg = await navigator.serviceWorker.register(SW_URL, { scope: '/' });
            await navigator.serviceWorker.ready;
            sub = await reg.pushManager.getSubscription();
            if (!sub) {
              sub = await reg.pushManager.subscribe({
                userVisibleOnly: true,
                applicationServerKey,
              });
            }
            mode = 'service-worker';
          } else {
            throw new Error(curTr.pushUnsupportedErr);
          }

          await syncSubscriptionToBackend(sub, caps, mode, channel);
          autoSyncAttemptedKey = null;
          await refreshStatus();
          showFeedback('ok', curTr.pushEnabledOk(mode));
          await render();
        } catch (err) {
          showFeedback('err', curTr.pushEnableFailed(err.message));
        }
      });

      const syncDeskBtn = shadow.getElementById('syncDeskBtn');
      syncDeskBtn.onclick = () => runBusy(syncDeskBtn, async () => {
        clearFeedback();
        const curTr = t();
        try {
          const res = await apiFetch(ROUTES.desktopSettings);
          const key = res?.storageKey || 't3code:client-settings:v1';
          if (!res?.clientSettings || typeof res.clientSettings !== 'object') {
            throw new Error(curTr.desktopSettingsEmpty);
          }
          const serialized = JSON.stringify(res.clientSettings);
          localStorage.setItem(key, serialized);
          try {
            window.dispatchEvent(new StorageEvent('storage', { key, newValue: serialized }));
          } catch {}
          showFeedback('ok', curTr.desktopSettingsSynced);
          setTimeout(() => location.reload(), 550);
        } catch (err) {
          showFeedback('err', curTr.desktopSettingsFailed(err.message));
        }
      });

      const refreshBtn = shadow.getElementById('refreshBtn');
      refreshBtn.onclick = () => runBusy(refreshBtn, async () => {
        clearFeedback();
        refreshBtn.classList.add('spinning');
        try {
          await refreshStatus();
        } finally {
          refreshBtn.classList.remove('spinning');
        }
        await render();
      });
    };

    const closePanel = () => {
      backdrop.classList.remove('open');
      scheduleAutoDock(1800);
    };

    const openPanel = async () => {
      clearTimeout(dockTimer);
      fab.classList.remove('docked');
      backdrop.classList.add('open');
      clearFeedback();
      await refreshStatus();
      await render();
    };

    window.__t3pwaOpenPanel = openPanel;

    fab.onclick = () => {
      if (Date.now() < suppressClickUntil) return;
      openPanel();
    };
    closeBtn.onclick = closePanel;
    backdrop.onclick = (ev) => {
      if (ev.target === backdrop) closePanel();
    };

    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') {
        refreshStatus();
        if (!backdrop.classList.contains('open')) scheduleAutoDock(1500);
      }
    });

    setInterval(() => {
      if (document.visibilityState === 'visible' && state.authenticated) {
        refreshStatus();
      }
    }, 15000);

    if (location.pathname.startsWith(PANEL_PATH)) {
      openPanel();
    } else {
      refreshStatus();
      undockTemporarily(2500);
    }
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init, { once: true });
  } else {
    init();
  }
})();
