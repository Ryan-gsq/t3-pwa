/* T3 PWA Service Worker for mutable declarative notifications and legacy Web Push. */
self.addEventListener('install', (event) => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim());
});

let overviewUpdate = Promise.resolve();

self.addEventListener('push', (event) => {
  let payload = null;
  try {
    payload = event.data ? event.data.json() : null;
  } catch {
    payload = { notification: { title: 'T3 Code', body: event.data ? event.data.text() : '' } };
  }

  const notif = event.notification ?? payload?.notification ?? payload ?? {};
  const title = notif.title || 'T3 Code';
  const navigate = notif.navigate || notif.data?.navigate || '/';
  const badgeRaw = payload?.app_badge ?? notif.app_badge;
  const badgeNum = badgeRaw !== undefined && badgeRaw !== null ? Number(badgeRaw) : null;
  const tag = notif.tag || undefined;
  const isOverview = Boolean(tag && notif.data?.kind === 'status_overview');

  const displayNotification = async () => {
    if (isOverview) {
      // iOS can display multiple notifications with the same tag in Notification Center.
      try {
        const previous = await self.registration.getNotifications({ tag });
        for (const notification of previous) notification.close();
      } catch {}
    }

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
      tag,
      silent: Boolean(notif.silent),
      renotify: Boolean(tag && !notif.silent),
      icon: notif.icon || '/apple-touch-icon.png',
      lang: notif.lang || '',
      dir: notif.dir || 'auto',
      navigate,
      data: {
        ...(notif.data || {}),
        navigate,
      },
    });
  };

  if (isOverview) {
    const update = overviewUpdate.then(displayNotification);
    overviewUpdate = update.catch(() => {});
    event.waitUntil(update);
  } else {
    event.waitUntil(displayNotification());
  }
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
