/* T3 PWA Service Worker fallback for browsers without Declarative Web Push (window.pushManager).
 * Understands the exact same Declarative Web Push JSON envelope (`{ web_push: 8030, notification: { ... } }`).
 */
self.addEventListener('install', (event) => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener('push', (event) => {
  let payload = null;
  try {
    payload = event.data ? event.data.json() : null;
  } catch {
    payload = { notification: { title: 'T3 Code', body: event.data ? event.data.text() : '' } };
  }

  const notif = payload?.notification || payload || {};
  const title = notif.title || 'T3 Code';
  const navigate = notif.navigate || notif.data?.navigate || '/';
  const badgeRaw = payload?.app_badge ?? notif.app_badge;
  const badgeNum = badgeRaw !== undefined && badgeRaw !== null ? Number(badgeRaw) : null;

  const work = (async () => {
    try {
      if (badgeNum !== null && Number.isFinite(badgeNum)) {
        if (badgeNum > 0 && typeof self.navigator?.setAppBadge === 'function') {
          await self.navigator.setAppBadge(badgeNum);
        } else if (badgeNum === 0 && typeof self.navigator?.clearAppBadge === 'function') {
          await self.navigator.clearAppBadge();
        }
      }
    } catch {}

    await self.registration.showNotification(title, {
      body: notif.body || '',
      tag: notif.tag || undefined,
      silent: Boolean(notif.silent),
      renotify: !notif.silent,
      icon: notif.icon || '/apple-touch-icon.png',
      data: {
        ...(notif.data || {}),
        navigate,
      },
    });
  })();

  event.waitUntil(work);
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const targetUrl = event.notification?.data?.navigate || '/';

  event.waitUntil((async () => {
    const allClients = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
    const absTarget = new URL(targetUrl, self.location.origin).href;
    for (const client of allClients) {
      if (new URL(client.url).origin === self.location.origin) {
        try {
          await client.focus();
          if ('navigate' in client && client.url !== absTarget) {
            await client.navigate(absTarget);
          }
          return;
        } catch {}
      }
    }
    if (self.clients.openWindow) {
      await self.clients.openWindow(absTarget);
    }
  })());
});
