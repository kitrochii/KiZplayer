function optionsFor(executablePath, env = process.env) {
  const options = { executablePath, headless: true, timeout: 15_000, chromiumSandbox: true };
  const port = env.KIZ_HTTP_PORT;
  if (port === 'direct') options.args = ['--no-proxy-server'];
  if (/^\d+$/.test(port) && +port > 0 && +port <= 65535) {
    options.proxy = { server: 'http://127.0.0.1:' + port };
  }
  return options;
}

async function openBrowser(executablePath) {
  let chromium;
  try {
    ({ chromium } = require('playwright-core'));
  } catch {
    throw Error('adapter');
  }
  return chromium.launch(optionsFor(executablePath));
}

function visibleRows() {
  const grid = document.querySelector('[data-testid="playlist-tracklist"]');
  if (!grid) return null;
  const total = Number(grid.getAttribute('aria-rowcount')) - 1;
  const rows = [];
  for (const row of grid.querySelectorAll('[role="row"][aria-rowindex]')) {
    const index = Number(row.getAttribute('aria-rowindex')) - 2;
    if (!Number.isInteger(index) || index < 0 || index >= total) continue;
    const link = row.querySelector('a[href*="/track/"]');
    const id = link?.pathname.match(/\/track\/([a-zA-Z0-9]{22})$/)?.[1];
    const title = link?.textContent.trim();
    const artist = [...row.querySelectorAll('a[href*="/artist/"]')]
      .map(a => a.textContent.trim()).filter(Boolean).join(', ');
    const time = row.innerText.trim().split('\n').pop();
    const duration = /^\d+:\d\d$/.test(time) ? time.split(':').reduce((n, s) => n * 60 + Number(s), 0) : 0;
    const image = row.querySelector('img')?.src || '';
    if (id && title && artist) rows.push([index, { id, title, artist, duration, image }]);
    else if (row.querySelector('a[href*="/episode/"]')) rows.push([index, null]);
    else {
      const cell = row.querySelectorAll('[role="gridcell"]')[1];
      const [label, credits] = (cell?.innerText || '').trim().split('\n');
      if (label && (duration || row.querySelector('[aria-disabled="true"]'))) {
        rows.push([index, { id, title: title || label, artist: artist || credits, duration, image }]);
      }
    }
  }
  return { total, rows, name: grid.getAttribute('aria-label') };
}

function moveTo(index) {
  const grid = document.querySelector('[data-testid="playlist-tracklist"]');
  const row = grid?.querySelector('[role="row"][aria-rowindex]:not([aria-rowindex="1"])');
  if (!row) return;
  let pane = grid.parentElement;
  while (pane && (!/^(auto|scroll)$/.test(getComputedStyle(pane).overflowY)
    || pane.scrollHeight <= pane.clientHeight)) pane = pane.parentElement;
  if (!pane) return;
  const bounds = row.getBoundingClientRect();
  const delta = index - (Number(row.getAttribute('aria-rowindex')) - 2);
  pane.scrollTop += bounds.top - pane.getBoundingClientRect().top + delta * bounds.height - 250;
}

async function collect(page, progress) {
  let tracks, count = 0, cursor = 0, stalled = 0;
  while (stalled < 25) {
    const batch = await page.evaluate(visibleRows);
    if (!Number.isInteger(batch?.total) || batch.total <= 0 || batch.total > 20_000) {
      if (!tracks) throw Error('spotify');
      stalled++;
      await page.waitForTimeout(300);
      continue;
    }
    tracks ??= Array(batch.total);
    if (tracks.length !== batch.total) throw Error('changed');
    const before = count;
    for (const [i, track] of batch.rows) {
      if (!(i in tracks)) count++;
      else if (track?.id && tracks[i]?.id && track.id !== tracks[i].id) throw Error('changed');
      tracks[i] = track;
    }
    while (cursor in tracks) cursor++;
    if (count !== before) {
      stalled = 0;
      progress(count, tracks.length);
    } else stalled++;
    if (cursor === tracks.length) return { name: batch.name || 'Spotify', tracks };
    await page.evaluate(moveTo, cursor);
    await page.waitForTimeout(stalled ? 300 : 130);
  }
  throw Error('incomplete');
}

async function run(id, shell, ipc = process, launch = openBrowser) {
  if (!/^[a-zA-Z0-9]{22}$/.test(id) || !shell) throw Error('link');
  const browser = await launch(shell).catch(error => {
    throw Error(error.message === 'adapter' ? 'adapter' : 'launch');
  });
  let closing;
  const close = () => closing ??= browser.close().catch(() => {});
  ipc.once('disconnect', close);
  try {
    if (!ipc.connected) return;
    const page = await browser.newPage({ locale: 'en-US', viewport: { width: 1280, height: 1800 } });
    await page.route('**/*', route =>
      ['media', 'font'].includes(route.request().resourceType()) ? route.abort() : route.continue());
    await page.goto('https://open.spotify.com/playlist/' + id, { waitUntil: 'domcontentloaded', timeout: 25_000 });
    await page.locator('[data-testid="playlist-tracklist"] [aria-rowindex="2"]').first()
      .waitFor({ state: 'attached', timeout: 16_000 });
    return await collect(page, (done, total) => {
      if (ipc.connected) ipc.send({ progress: [done, total] }, () => {});
    });
  } finally {
    ipc.off('disconnect', close);
    await close();
  }
}

async function main() {
  const reply = await run(process.argv[2], process.argv[3]).catch(error => ({
    error: ['launch', 'adapter', 'changed', 'incomplete', 'link'].includes(error.message) ? error.message : 'spotify',
  }));
  if (process.connected) process.send(reply, () => {
    if (process.connected) process.disconnect();
  });
}

if (require.main === module) main();
module.exports = { collect, optionsFor, run };
