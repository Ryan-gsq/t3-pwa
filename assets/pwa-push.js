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
    testPush: '/test-push',
  };
  const SW_URL = '/_t3pwa/sw.js';
  const PANEL_PATH = '/_t3pwa/panel';
  const HIDE_KEY = 't3pwa:fab-hidden:v1';
  const SUB_ID_KEY = 't3pwa:subscription-id:v1';
  const POS_KEY = 't3pwa:fab-pos:v1';
  const AUTO_DOCK_MS = 3200;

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
        .fab.hidden { display: none; }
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
          background: rgba(0,0,0,0.45);
          display: none;
          align-items: flex-end;
          justify-content: center;
          padding: 16px 16px max(18px, env(safe-area-inset-bottom));
        }
        .backdrop.open { display: flex; }
        .sheet {
          width: 100%;
          max-width: 420px;
          background: #18181b;
          color: #f4f4f5;
          border: 1px solid rgba(255,255,255,0.12);
          border-radius: 18px;
          padding: 16px;
          box-shadow: 0 18px 50px rgba(0,0,0,0.5);
          box-sizing: border-box;
        }
        .hdr { display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px; }
        .title { font-size: 15px; font-weight: 700; display: flex; align-items: center; gap: 8px; }
        .close {
          background: rgba(255,255,255,0.08); border: none; color: #d4d4d8;
          width: 28px; height: 28px; border-radius: 999px; font-size: 16px; cursor: pointer;
        }
        .card {
          background: rgba(255,255,255,0.04);
          border: 1px solid rgba(255,255,255,0.08);
          border-radius: 12px;
          padding: 10px 12px;
          margin-bottom: 10px;
          font-size: 12.5px;
          line-height: 1.5;
        }
        .row { display: flex; justify-content: space-between; gap: 8px; padding: 2px 0; }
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
          border-radius: 10px;
          border: none;
          font-size: 13.5px;
          font-weight: 600;
          cursor: pointer;
          margin-bottom: 8px;
          background: #3b82f6;
          color: #fff;
        }
        .btn:disabled { opacity: 0.5; cursor: not-allowed; }
        .btn.accent { background: linear-gradient(135deg, #6366f1, #06b6d4); color: #fff; }
        .btn.secondary { background: rgba(255,255,255,0.1); color: #f4f4f5; }
        .btn.danger { background: rgba(239,68,68,0.18); color: #fca5a5; }
        .btn-row { display: flex; gap: 8px; }
        .btn-row .btn { flex: 1; }
        .msg { font-size: 12px; margin-top: 6px; padding: 8px 10px; border-radius: 8px; display: none; }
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
        <div class="sheet" role="dialog" aria-label="T3 Code PWA 助手">
          <div class="hdr">
            <div class="title">T3 Code PWA 助手</div>
            <button class="close" id="closeBtn" type="button" aria-label="关闭">×</button>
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

    const hideFab = () => {
      localStorage.setItem(HIDE_KEY, '1');
      fab.classList.add('hidden');
      backdrop.classList.remove('open');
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

    if (localStorage.getItem(HIDE_KEY) === '1' && !location.pathname.startsWith(PANEL_PATH)) {
      fab.classList.add('hidden');
    }

    const state = {
      authenticated: false,
      autoPair: true,
      status: null,
      connectError: null,
      subscriptionId: localStorage.getItem(SUB_ID_KEY) || null,
      busy: false,
    };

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
      if (!state.authenticated || !state.status) {
        fabDot.className = 'dot';
        fabText.textContent = '推送';
        fabMini.textContent = '';
        return;
      }
      const running = state.status.runningCount || 0;
      const attention = state.status.pendingAttentionCount || 0;
      const connected = state.status.listenerConnected;
      if (!connected) {
        fabDot.className = 'dot err';
        fabText.textContent = '离线';
        fabMini.textContent = '';
      } else if (attention > 0) {
        fabDot.className = 'dot warn';
        fabText.textContent = `待处理 ${attention}`;
        fabMini.textContent = `!${attention}`;
      } else if (running > 0) {
        fabDot.className = 'dot running';
        fabText.textContent = `运行 ${running}`;
        fabMini.textContent = String(running);
      } else {
        fabDot.className = 'dot ok';
        fabText.textContent = '已就绪';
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

    const refreshStatus = () => {
      if (refreshInFlight) return refreshInFlight;
      refreshInFlight = (async () => {
        state.connectError = null;
        try {
          const session = await apiFetch(ROUTES.session);
          state.autoPair = session?.autoPair !== false;
          state.authenticated = Boolean(session?.authenticated);
          if (!state.authenticated && state.autoPair) {
            await apiFetch(ROUTES.autoPair, { method: 'POST', body: '{}' });
            state.authenticated = true;
          }
          if (state.authenticated) {
            state.status = await apiFetch(ROUTES.status);
            await updateLocalBadge(state.status?.runningCount || 0);
          } else {
            state.status = null;
          }
        } catch (err) {
          state.connectError = err?.message || '连接失败';
          if (err?.status === 401) {
            state.authenticated = false;
            state.status = null;
          }
        }
        updateFab();
      })().finally(() => {
        refreshInFlight = null;
      });
      return refreshInFlight;
    };

    const render = async () => {
      const caps = detectCapabilities();
      if ((!state.authenticated && state.autoPair) || (state.authenticated && !state.status && state.connectError)) {
        const heading = state.authenticated ? '状态刷新失败' : '自动连接失败';
        content.innerHTML = `
          <div class="card">${heading}：${escapeHtml(state.connectError || '无法连接本机代理')}</div>
          <button class="btn" id="retryAutoPairBtn" type="button">重试连接</button>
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
            <div>首次使用需输入 Mac 菜单栏 <b>T3 PWA</b> 显示的配对码。</div>
          </div>
          <input class="input mono" id="pairCode" type="text" autocomplete="one-time-code" placeholder="输入配对码 (如 ABCD-1234)" />
          <button class="btn" id="pairBtn" type="button">配对并继续</button>
          <button class="btn secondary" id="hideFabBtn" type="button">暂时隐藏悬浮按钮</button>
        `;
        const pairBtn = shadow.getElementById('pairBtn');
        pairBtn.onclick = () => runBusy(pairBtn, async () => {
          const code = shadow.getElementById('pairCode').value.trim();
          if (!code) { showFeedback('err', '请先输入配对码'); return; }
          clearFeedback();
          try {
            await apiFetch(ROUTES.pair, { method: 'POST', body: JSON.stringify({ code }) });
            state.authenticated = true;
            await refreshStatus();
            if (state.authenticated && !state.connectError) {
              showFeedback('ok', '配对成功');
            } else {
              showFeedback('err', `状态加载失败：${state.connectError || '请重试'}`);
            }
            await render();
          } catch (err) {
            showFeedback('err', `配对失败：${err.message}`);
          }
        });
        shadow.getElementById('hideFabBtn').onclick = hideFab;
        return;
      }

      const st = state.status || {};
      const existingSub = await getExistingSubscription(caps);
      const perm = caps.hasNotification ? Notification.permission : 'unsupported';
      const needsHomeScreen = caps.isIOS && !caps.isStandalone && caps.preferredMode === 'unsupported';
      const listenerText = st.listenerConnected ? '已连接' : escapeHtml(st.listenerState || '未连接');
      const modeText = caps.preferredMode === 'declarative'
        ? '声明式 Web Push'
        : caps.preferredMode === 'service-worker'
          ? 'SW 兼容后备'
          : '未就绪';

      content.innerHTML = `
        <div class="card">
          <div class="row"><span class="muted">Mac 监听状态</span><span>${listenerText}</span></div>
          <div class="row"><span class="muted">运行中任务</span><span>${Number(st.runningCount ?? 0)}</span></div>
          <div class="row"><span class="muted">待审批/输入</span><span>${Number(st.pendingAttentionCount ?? 0)}</span></div>
          <div class="row"><span class="muted">已订阅设备</span><span>${Number(st.subscriptionCount ?? 0)}</span></div>
          <div class="row"><span class="muted">推送模式</span><span>${modeText}</span></div>
          <div class="row"><span class="muted">通知权限</span><span>${escapeHtml(perm)}</span></div>
        </div>
        ${needsHomeScreen ? '<div class="card" style="color:#fcd34d;">iOS 需先点击 Safari 底部「分享 → 添加到主屏幕」，再从主屏幕图标打开此页面才能开启 Web Push。</div>' : ''}
        <button class="btn" id="subscribeBtn" type="button" ${caps.preferredMode === 'unsupported' ? 'disabled' : ''}>
          ${existingSub ? '刷新本机推送订阅' : '开启通知并订阅本机'}
        </button>
        <button class="btn accent" id="syncDeskBtn" type="button">同步桌面端配置</button>
        <div class="btn-row">
          <button class="btn secondary" id="testPushBtn" type="button">发送测试推送</button>
          <button class="btn secondary" id="refreshBtn" type="button">刷新状态</button>
        </div>
        <div class="btn-row">
          ${existingSub || state.subscriptionId ? '<button class="btn danger" id="unsubBtn" type="button">取消本机订阅</button>' : ''}
          <button class="btn secondary" id="hideFabAuthedBtn" type="button">隐藏悬浮按钮</button>
        </div>
        <div class="muted" style="font-size:11px;margin-top:4px;">
          悬浮胶囊闲置自动贴边收起，支持上下/左右拖动换位；主屏幕角标在推送到达与打开页面时同步当前运行任务数。
        </div>
      `;

      const subscribeBtn = shadow.getElementById('subscribeBtn');
      subscribeBtn.onclick = () => runBusy(subscribeBtn, async () => {
        clearFeedback();
        try {
          if (caps.hasNotification && Notification.permission === 'default') {
            const nextPerm = await Notification.requestPermission();
            if (nextPerm !== 'granted') {
              showFeedback('err', `通知权限未授予 (${nextPerm})`);
              await render();
              return;
            }
          }
          if (caps.hasNotification && Notification.permission === 'denied') {
            showFeedback('err', '通知权限已被系统拒绝，请到系统设置中开启');
            return;
          }
          const { publicKey } = await apiFetch(ROUTES.vapidPublicKey);
          const applicationServerKey = urlBase64ToUint8Array(publicKey);

          let sub = null;
          let mode = caps.preferredMode;
          if (caps.hasWindowPush) {
            sub = await window.pushManager.getSubscription();
            if (!sub) {
              sub = await window.pushManager.subscribe({
                userVisibleOnly: true,
                applicationServerKey,
              });
            }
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
            throw new Error('当前环境不支持 Web Push');
          }

          const deviceLabel = `${caps.isIOS ? 'iOS' : 'Web'} ${caps.isStandalone ? 'PWA' : 'Browser'} (${mode})`;
          const saved = await apiFetch(ROUTES.subscriptions, {
            method: 'POST',
            body: JSON.stringify({
              subscription: sub.toJSON(),
              mode,
              deviceLabel,
            }),
          });
          if (saved?.id) {
            state.subscriptionId = saved.id;
            localStorage.setItem(SUB_ID_KEY, saved.id);
          }
          await refreshStatus();
          showFeedback('ok', `订阅成功 (${mode})`);
          await render();
        } catch (err) {
          showFeedback('err', `订阅失败：${err.message}`);
        }
      });

      const syncDeskBtn = shadow.getElementById('syncDeskBtn');
      syncDeskBtn.onclick = () => runBusy(syncDeskBtn, async () => {
        clearFeedback();
        try {
          const res = await apiFetch(ROUTES.desktopSettings);
          const key = res?.storageKey || 't3code:client-settings:v1';
          if (!res?.clientSettings || typeof res.clientSettings !== 'object') {
            throw new Error('桌面端配置内容为空');
          }
          const serialized = JSON.stringify(res.clientSettings);
          localStorage.setItem(key, serialized);
          try {
            window.dispatchEvent(new StorageEvent('storage', { key, newValue: serialized }));
          } catch {}
          showFeedback('ok', '桌面端配置已同步，正在刷新页面生效...');
          setTimeout(() => location.reload(), 550);
        } catch (err) {
          showFeedback('err', `同步桌面端配置失败：${err.message}`);
        }
      });

      const testPushBtn = shadow.getElementById('testPushBtn');
      testPushBtn.onclick = () => runBusy(testPushBtn, async () => {
        clearFeedback();
        try {
          const res = await apiFetch(ROUTES.testPush, { method: 'POST', body: '{}' });
          showFeedback('ok', `测试推送已发送：成功 ${res.sent}，失败 ${res.failed}`);
        } catch (err) {
          showFeedback('err', `测试推送失败：${err.message}`);
        }
      });

      const refreshBtn = shadow.getElementById('refreshBtn');
      refreshBtn.onclick = () => runBusy(refreshBtn, async () => {
        clearFeedback();
        await refreshStatus();
        await render();
      });

      const unsubBtn = shadow.getElementById('unsubBtn');
      if (unsubBtn) {
        unsubBtn.onclick = () => runBusy(unsubBtn, async () => {
          clearFeedback();
          try {
            const sub = await getExistingSubscription(caps);
            if (sub) await sub.unsubscribe().catch(() => {});
            if (state.subscriptionId) {
              await apiFetch(`${ROUTES.subscriptions}/${encodeURIComponent(state.subscriptionId)}`, { method: 'DELETE' }).catch(() => {});
              state.subscriptionId = null;
              localStorage.removeItem(SUB_ID_KEY);
            }
            await updateLocalBadge(0);
            await refreshStatus();
            showFeedback('ok', '已取消本机推送订阅');
            await render();
          } catch (err) {
            showFeedback('err', `取消订阅失败：${err.message}`);
          }
        });
      }

      shadow.getElementById('hideFabAuthedBtn').onclick = hideFab;
    };

    const closePanel = () => {
      backdrop.classList.remove('open');
      scheduleAutoDock(1800);
    };

    const openPanel = async () => {
      clearTimeout(dockTimer);
      fab.classList.remove('hidden', 'docked');
      localStorage.removeItem(HIDE_KEY);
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
