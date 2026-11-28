/* T3 PWA isolated sub-scope Service Worker (`/_t3pwa/overview/`) for merging status overview pushes.
 * Intentionally has NO `notificationclick` listener and does NOT control `/`, so root-scope
 * Declarative Web Push notifications keep native OS deep-link navigation untouched.
 */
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
  const tag = notif.tag || 't3-status-overview';

  const displayOverview = async () => {
    try {
      const previous = await self.registration.getNotifications({ tag });
      for (const notification of previous) notification.close();
    } catch {}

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

  const update = overviewUpdate.then(displayOverview);
  overviewUpdate = update.catch(() => {});
  event.waitUntil(update);
});
