(() => {
  if (window.__t3codeIosAdapt) return;
  window.__t3codeIosAdapt = true;

  const run = () => {
    const HOLD_MS = 500;
    const TAP_MS = 320;
    const MOVE_LIMIT = 10;
    const EDGE_PX = 28;
    const SWIPE_EDGE_X = 40;
    const SWIPE_CLOSE_X = 56;
    const SWIPE_MAX_MS = 650;
    const HOVER_ATTR = 'data-ios-hover';
    const UI_SEL = 'aside,nav,button,a,[role="button"],[role="menuitem"],[role="treeitem"],[role="tab"],[role="option"]';
    const CLICKABLE_SEL = 'button,a,[role="button"],[role="menuitem"],[role="treeitem"],[role="tab"],[role="option"],label,summary';
    const SIDEBAR_BTN_SEL = 'button[data-slot="sidebar-trigger"][data-sidebar="trigger"],button[aria-label="Toggle main sidebar"]';
    const HOVER_RE = /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\\.|(:hover)(?![-\w])/g;
    const MEDIA_RE = /\(\s*(?:any-)?(?:hover\s*:\s*hover|pointer\s*:\s*fine)\s*\)/gi;

    const baseStyle = document.createElement('style');
    baseStyle.textContent = `html,body{overscroll-behavior-x:none}${UI_SEL}{-webkit-touch-callout:none}input,textarea,[contenteditable],[contenteditable] *{-webkit-touch-callout:default}`;

    const isStandalone = navigator.standalone === true ||
      window.matchMedia('(display-mode: standalone)').matches;
    if (isStandalone && CSS.supports('(-webkit-touch-callout: none) and (-webkit-background-clip: text)')) {
      // WebKit samples full-width fixed backgrounds thicker than 10px at the viewport edge.
      // Clipping to empty text leaves a color for WebKit to sample without painting over the header.
      baseStyle.textContent += `
        #t3pwa-top-edge {
          position: fixed;
          inset: 0 0 auto;
          height: 11px;
          z-index: 2147483647;
          pointer-events: none;
          background-color: inherit;
          -webkit-background-clip: text;
          background-clip: text;
        }
      `;
      const topEdge = document.createElement('div');
      topEdge.id = 't3pwa-top-edge';
      topEdge.setAttribute('aria-hidden', 'true');
      document.body.append(topEdge);
    }

    (document.head || document.documentElement).append(baseStyle);

    const seenSheets = new WeakSet();
    let syncQueued = false;

    const patchRules = (rules) => {
      for (const rule of rules) {
        try {
          if (rule.selectorText) {
            const next = rule.selectorText.replace(HOVER_RE, (full, hit) => (hit ? `[${HOVER_ATTR}]` : full));
            if (next !== rule.selectorText) rule.selectorText = next;
          } else if (rule.media && !/\bhover\s*:\s*none\b/i.test(rule.media.mediaText)) {
            const next = rule.media.mediaText.replace(MEDIA_RE, '(min-width: 0px)');
            if (next !== rule.media.mediaText) rule.media.mediaText = next;
          }
        } catch {}
        if (rule.cssRules?.length) patchRules(rule.cssRules);
        if (rule.styleSheet?.cssRules?.length) patchRules(rule.styleSheet.cssRules);
      }
    };

    const syncStyles = () => {
      syncQueued = false;
      for (const sheet of document.styleSheets) {
        if (sheet.ownerNode === baseStyle || seenSheets.has(sheet)) continue;
        try {
          if (!sheet.cssRules) continue;
          seenSheets.add(sheet);
          patchRules(sheet.cssRules);
        } catch {}
      }
    };

    const queueSync = () => {
      if (syncQueued) return;
      syncQueued = true;
      requestAnimationFrame(syncStyles);
    };

    syncStyles();
    document.addEventListener('load', queueSync, true);
    if (document.head) new MutationObserver(queueSync).observe(document.head, { childList: true });

    let holdTimer = null;
    let selTimer = null;
    let clearHoverTimer = null;
    let pendingClear = null;
    let gesture = null;
    let clickGuard = null;
    let lastSel = null;
    let hovered = [];

    const toEl = (node) => (node?.nodeType === 3 ? node.parentElement : node);
    const toPt = (touch) => ({ clientX: touch.clientX, clientY: touch.clientY });
    const far = (pos, origin, limit = MOVE_LIMIT) =>
      Math.hypot(pos.clientX - origin.clientX, pos.clientY - origin.clientY) > limit;
    const isEditable = (el) => Boolean(el && (el.isContentEditable || el.closest?.('input,textarea')));
    const isUi = (el) =>
      Boolean(el && !isEditable(el) && (
        el.closest?.(UI_SEL) ||
        (getComputedStyle(el).webkitUserSelect || getComputedStyle(el).userSelect) === 'none'
      ));
    const clearHold = () => { clearTimeout(holdTimer); holdTimer = null; };
    const isVisible = (el) => {
      if (!el || !el.isConnected) return false;
      const rect = el.getBoundingClientRect();
      if (!rect.width && !rect.height) return false;
      const style = getComputedStyle(el);
      return style.display !== 'none' && style.visibility !== 'hidden' && style.opacity !== '0';
    };
    const getSidebarBtn = () => {
      const buttons = [...document.querySelectorAll(SIDEBAR_BTN_SEL)];
      return buttons.find((btn) => isVisible(btn) && !btn.closest('[inert]'))
        || buttons.find((btn) => isVisible(btn))
        || buttons[0]
        || null;
    };
    const isSidebarOpen = (btn) => {
      const mobileSheet = document.querySelector('[data-slot="sidebar"][data-mobile="true"]');
      if (mobileSheet && mobileSheet.hasAttribute('data-open')) return true;
      const targetBtn = btn || getSidebarBtn();
      if (targetBtn) {
        const pressed = targetBtn.getAttribute('aria-pressed');
        if (pressed === 'true') return true;
        if (pressed === 'false') return false;
        const expanded = targetBtn.getAttribute('aria-expanded');
        if (expanded === 'true') return true;
        if (expanded === 'false') return false;
      }
      const desktopSidebar = document.querySelector('[data-slot="sidebar"][data-state]');
      if (desktopSidebar) {
        const state = desktopSidebar.getAttribute('data-state');
        if (state === 'expanded' || state === 'open') return true;
        if (state === 'collapsed' || state === 'closed') return false;
      }
      return null;
    };
    const setSidebar = (wantOpen) => {
      const btn = getSidebarBtn();
      const open = isSidebarOpen(btn);
      if (open !== null && open === wantOpen) return false;
      if (!wantOpen) {
        const mobileSheet = document.querySelector('[data-slot="sidebar"][data-mobile="true"][data-open]');
        if (mobileSheet) {
          if (btn && !btn.closest('[inert]')) {
            btn.click();
            return true;
          }
          document.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'Escape', code: 'Escape', bubbles: true, cancelable: true,
          }));
          const backdrop = document.querySelector('[data-slot="sheet-backdrop"]');
          if (backdrop && mobileSheet.hasAttribute('data-open')) backdrop.click();
          return true;
        }
      }
      if (!btn) return false;
      btn.click();
      return true;
    };
    const hasHorizontalScroll = (el) => {
      for (let cur = el; cur && cur !== document.documentElement; cur = cur.parentElement) {
        if (cur.scrollWidth <= cur.clientWidth + 2) continue;
        const ox = getComputedStyle(cur).overflowX;
        if (ox === 'auto' || ox === 'scroll' || ox === 'overlay') return true;
      }
      return false;
    };

    const snapSel = () => {
      const sel = window.getSelection();
      return sel && !sel.isCollapsed && sel.anchorNode && sel.focusNode
        ? [sel.anchorNode, sel.anchorOffset, sel.focusNode, sel.focusOffset]
        : null;
    };
    const sameSel = (left, right) => Boolean(left && right && left.every((val, idx) => val === right[idx]));

    const emit = (target, type, pt, extra = {}) => {
      const init = {
        bubbles: true,
        cancelable: type !== 'mouseenter' && type !== 'mouseleave',
        composed: true,
        view: window,
        clientX: pt.clientX,
        clientY: pt.clientY,
        screenX: pt.clientX,
        screenY: pt.clientY,
        ...extra,
      };
      if (window.PointerEvent && type !== 'contextmenu') {
        target.dispatchEvent(new PointerEvent(type.replace('mouse', 'pointer'), {
          ...init, pointerId: 1, pointerType: 'mouse', isPrimary: true,
        }));
      }
      target.dispatchEvent(new MouseEvent(type, init));
    };

    const setHover = (target, pt) => {
      clearTimeout(clearHoverTimer);
      clearHoverTimer = null;
      pendingClear = null;

      const next = [];
      for (let el = target; el?.nodeType === 1; el = el.parentElement) next.push(el);
      const prevEl = hovered[0] || null;
      const nextEl = next[0] || null;
      const prevSet = new Set(hovered);
      const nextSet = new Set(next);

      if (prevEl && prevEl !== nextEl) emit(prevEl, 'mouseout', pt, { relatedTarget: nextEl });
      for (const el of hovered) {
        if (nextSet.has(el)) continue;
        el.removeAttribute(HOVER_ATTR);
        emit(el, 'mouseleave', pt, { bubbles: false, relatedTarget: nextEl });
      }
      if (nextEl && prevEl !== nextEl) emit(nextEl, 'mouseover', pt, { relatedTarget: prevEl });
      for (const el of next.slice().reverse()) {
        if (prevSet.has(el)) continue;
        el.setAttribute(HOVER_ATTR, '');
        emit(el, 'mouseenter', pt, { bubbles: false, relatedTarget: prevEl });
      }
      if (nextEl) emit(nextEl, 'mousemove', pt);
      hovered = next;
    };

    const scheduleClearHover = (pt) => {
      pendingClear = pt;
      clearTimeout(clearHoverTimer);
      clearHoverTimer = setTimeout(() => setHover(null, pt), 350);
    };

    const emitSel = () => {
      if (gesture) return;
      const snap = snapSel();
      const sel = window.getSelection();
      if (!snap || !sel?.rangeCount) { lastSel = null; return; }
      if (sameSel(snap, lastSel)) return;

      const range = sel.getRangeAt(0);
      const startEl = toEl(range.startContainer);
      const endEl = toEl(range.endContainer);
      if (!startEl || !endEl || isEditable(startEl) || isEditable(endEl) || !range.toString().trim()) return;

      const rects = [...range.getClientRects()].filter((rect) => rect.width || rect.height);
      const first = rects[0] || range.getBoundingClientRect();
      const last = rects.at(-1) || first;
      if (!last || (!last.width && !last.height)) return;

      lastSel = snap;
      emit(startEl, 'mousedown', { clientX: first.left, clientY: first.top + first.height / 2 }, { buttons: 1 });
      emit(endEl, 'mouseup', { clientX: last.right, clientY: last.top + last.height / 2 });
    };

    const scheduleSel = (delay = 280) => {
      clearTimeout(selTimer);
      selTimer = setTimeout(emitSel, delay);
    };

    const blockClick = (ev, pt) => {
      ev.preventDefault();
      ev.stopPropagation();
      clickGuard = { until: Date.now() + 400, pt };
    };

    const checkMove = (touches) => {
      if (!gesture || gesture.editable) return;
      for (const touch of touches) {
        if (touch.identifier === gesture.primaryId) gesture.lastPt = toPt(touch);
        const origin = gesture.origins.get(touch.identifier);
        if (origin && far(touch, origin)) {
          gesture.moved = true;
          gesture.two = null;
          clearHold();
        }
      }
    };

    document.addEventListener('selectionchange', () => {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed) { clearTimeout(selTimer); lastSel = null; return; }
      scheduleSel();
    });

    document.addEventListener('touchstart', (ev) => {
      clearHold();
      if (!gesture) {
        clickGuard = null;
        const first = ev.touches[0];
        const target = toEl(ev.target);
        const pt = toPt(first);
        if (isEditable(target)) {
          clearTimeout(selTimer);
          if (hovered.length) setHover(null, pt);
          gesture = { editable: true };
          return;
        }
        const edge = ev.touches.length === 1
          ? (pt.clientX <= EDGE_PX ? 'left' : (pt.clientX >= window.innerWidth - EDGE_PX ? 'right' : null))
          : null;
        let edgePrevented = false;
        if (edge && ev.cancelable) {
          ev.preventDefault();
          edgePrevented = true;
        }
        gesture = {
          start: Date.now(),
          primaryId: first.identifier,
          origins: new Map(),
          max: 0,
          moved: false,
          held: false,
          target,
          pt,
          lastPt: pt,
          edge,
          edgePrevented,
          canSwipeClose: !edge && isSidebarOpen() === true && !hasHorizontalScroll(target),
          two: null,
          savedSel: snapSel(),
        };
        if (ev.touches.length === 1 && isUi(target)) {
          holdTimer = setTimeout(() => {
            holdTimer = null;
            if (!gesture || gesture.moved || gesture.max > 1) return;
            gesture.held = true;
            setHover(target, pt);
          }, HOLD_MS);
        }
      }
      if (gesture.editable) return;

      for (const touch of ev.touches) {
        if (!gesture.origins.has(touch.identifier)) gesture.origins.set(touch.identifier, toPt(touch));
      }
      gesture.max = Math.max(gesture.max, gesture.origins.size);
      if (gesture.max > 1) {
        gesture.edge = null;
        gesture.canSwipeClose = false;
      }

      if (gesture.max > 2 || gesture.moved || Date.now() - gesture.start >= TAP_MS) {
        gesture.two = null;
      } else if (ev.touches.length === 2) {
        const [first, second] = ev.touches;
        const pt = { clientX: (first.clientX + second.clientX) / 2, clientY: (first.clientY + second.clientY) / 2 };
        gesture.two = { pt, target: document.elementFromPoint(pt.clientX, pt.clientY) || toEl(ev.target) };
      }
    }, { passive: false, capture: true });

    document.addEventListener('touchmove', (ev) => checkMove(ev.changedTouches), { passive: true, capture: true });

    document.addEventListener('touchend', (ev) => {
      clearHold();
      if (!gesture) return;
      if (gesture.editable) { if (!ev.touches.length) gesture = null; return; }

      checkMove(ev.changedTouches);
      const isTwo = Boolean(gesture.two && gesture.max === 2 && !gesture.moved && Date.now() - gesture.start < TAP_MS);
      if (ev.touches.length) {
        if (isTwo) ev.preventDefault();
        return;
      }

      const done = gesture;
      gesture = null;

      const dx = done.lastPt.clientX - done.pt.clientX;
      const dy = done.lastPt.clientY - done.pt.clientY;
      const dt = Date.now() - done.start;
      const isLeftEdgeOpen = done.edge === 'left' && done.max === 1 && dt < SWIPE_MAX_MS
        && dx >= SWIPE_EDGE_X && Math.abs(dx) > Math.abs(dy) * 1.25;
      const isRightEdgeClose = done.edge === 'right' && done.max === 1 && dt < SWIPE_MAX_MS
        && dx <= -SWIPE_EDGE_X && Math.abs(dx) > Math.abs(dy) * 1.25;
      const isBodySwipeClose = done.canSwipeClose && done.max === 1 && dt < SWIPE_MAX_MS
        && dx <= -SWIPE_CLOSE_X && Math.abs(dx) > Math.abs(dy) * 1.6;

      if (isTwo) {
        blockClick(ev, done.two.pt);
        if (done.savedSel?.[0].isConnected && done.savedSel[2].isConnected) {
          const sel = window.getSelection();
          if (sel && !sameSel(snapSel(), done.savedSel)) {
            try { sel.setBaseAndExtent(...done.savedSel); } catch {}
          }
        }
        emit(done.two.target, 'contextmenu', done.two.pt, { button: 2, buttons: 2 });
      } else if (isLeftEdgeOpen) {
        blockClick(ev, done.lastPt);
        setSidebar(true);
      } else if (isRightEdgeClose || isBodySwipeClose) {
        blockClick(ev, done.lastPt);
        setSidebar(false);
      } else if (done.held) {
        blockClick(ev, done.pt);
      } else if (done.edgePrevented && !done.moved && done.max === 1) {
        if (hovered.length) setHover(null, done.pt);
        const clickable = done.target?.closest?.(CLICKABLE_SEL) || done.target;
        if (clickable) {
          if (typeof clickable.click === 'function') clickable.click();
          else emit(clickable, 'click', done.pt);
        }
      } else {
        if (!done.moved && done.max === 1 && hovered.length) scheduleClearHover(done.pt);
        if (snapSel()) scheduleSel(120);
      }
    }, { passive: false, capture: true });

    document.addEventListener('touchcancel', (ev) => {
      clearHold();
      if (!gesture) return;
      gesture.two = null;
      if (!ev.touches.length) gesture = null;
    }, { passive: true, capture: true });

    document.addEventListener('click', (ev) => {
      if (!clickGuard) return;
      if (Date.now() > clickGuard.until) { clickGuard = null; return; }
      if (!ev.isTrusted || !ev.detail || far(ev, clickGuard.pt, MOVE_LIMIT * 3)) return;
      ev.preventDefault();
      ev.stopImmediatePropagation();
      clickGuard = null;
    }, true);

    document.addEventListener('click', () => {
      if (pendingClear) setHover(null, pendingClear);
    });
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', run, { once: true });
  } else {
    run();
  }
})();
