// Read the public web player's virtualized playlist using a temporary profile.
// No account, stored browser profile or private Spotify endpoints are needed.
const emit = value => process.stdout.write(JSON.stringify(value) + '\n');
const key = process.argv[2];
let browser;

async function openBrowser(executablePath) {
  let chromium;
  try { ({chromium} = require('../tools/playwright-core')); }
  catch { throw Error('adapter'); }
  const options = {headless: true, timeout: 15000, chromiumSandbox: true};
  if (process.env.KIZ_HTTP_PORT === 'direct') options.args = ['--no-proxy-server'];
  const port = Number(process.env.KIZ_HTTP_PORT);
  if (port > 0 && port <= 65535) options.proxy = {server: `http://127.0.0.1:${port}`};
  return chromium.launch({...options, executablePath});
}

function visibleRows() {
  const grid = document.querySelector('[data-testid="playlist-tracklist"]');
  if (!grid) return null;
  const total = Number(grid.getAttribute('aria-rowcount')) - 1;
  const rows = [];
  for (const row of grid.querySelectorAll('[role="row"][aria-rowindex]')) {
    const index = Number(row.getAttribute('aria-rowindex')) - 2;
    if (index < 0 || index >= total) continue;
    const link = row.querySelector('a[href*="/track/"]');
    const id = link?.pathname.match(/\/track\/([a-zA-Z0-9]{22})$/)?.[1];
    const title = link?.textContent.trim();
    const artist = [...row.querySelectorAll('a[href*="/artist/"]')]
      .map(a => a.textContent.trim()).filter(Boolean).join(', ');
    const time = row.innerText.trim().split('\n').pop();
    const duration = /^\d+:\d\d$/.test(time) ? time.split(':').reduce((n,s) => n*60+Number(s),0) : 0;
    const image = row.querySelector('img')?.src || '';
    if (id && title && artist) rows.push([index,{id,title,artist,duration,image}]);
    else if (row.querySelector('a[href*="/episode/"]')) rows.push([index,null]);
    else {
      // Local and delisted tracks can have text but no clickable credits.
      const cell = row.querySelectorAll('[role="gridcell"]')[1];
      const [label, credits] = (cell?.innerText || '').trim().split('\n');
      if (label && (duration || row.querySelector('[aria-disabled="true"]'))) {
        rows.push([index,{id,title:title || label,artist:artist || credits,duration,image}]);
      }
    }
  }
  return {total, rows, name:grid.getAttribute('aria-label')};
}

async function read() {
  const page = await browser.newPage({locale:'en-US', viewport:{width:1280,height:1800}});
  await page.route('**/*', route =>
    ['media','font'].includes(route.request().resourceType()) ? route.abort() : route.continue());
  await page.goto(`https://open.spotify.com/playlist/${key}`, {waitUntil:'domcontentloaded',timeout:25000});
  await page.locator('[data-testid="playlist-tracklist"] [aria-rowindex="2"]').first()
    .waitFor({state:'attached', timeout:16000});
  const tracks = new Map();
  let total, name, cursor = 0, stalled = 0;
  while (stalled < 25) {
    const batch = await page.evaluate(visibleRows);
    if (!batch || !(batch.total > 0 && batch.total <= 20000)) {
      if (!total) throw Error('spotify');
      stalled++;
      await page.waitForTimeout(300);
      continue;
    }
    if (total && total !== batch.total) throw Error('changed');
    total = batch.total;
    name = batch.name || 'Spotify';
    const before = tracks.size;
    for (const [i,t] of batch.rows) tracks.set(i,t);
    while (tracks.has(cursor)) cursor++;
    if (tracks.size !== before) {
      stalled = 0;
      emit({progress:[tracks.size,total],phase:'read'});
    } else stalled++;
    if (cursor === total) break;
    await page.evaluate(index => {
      const grid = document.querySelector('[data-testid="playlist-tracklist"]');
      const row = grid.querySelector('[role="row"][aria-rowindex]:not([aria-rowindex="1"])');
      if (!row) return;
      let pane = grid.parentElement;
      while (pane && (!/^(auto|scroll)$/.test(getComputedStyle(pane).overflowY) ||
             pane.scrollHeight <= pane.clientHeight)) pane = pane.parentElement;
      if (!pane) return;
      const bounds = row.getBoundingClientRect();
      const delta = index - (Number(row.getAttribute('aria-rowindex')) - 2);
      pane.scrollTop += bounds.top - pane.getBoundingClientRect().top + delta*bounds.height - 250;
    },cursor);
    await page.waitForTimeout(stalled ? 300 : 130);
  }
  if (cursor !== total) throw Error('incomplete');
  emit({name, tracks:Array.from({length:total},(_,i) => tracks.get(i))});
}

async function run() {
  if (!/^[a-zA-Z0-9]{22}$/.test(key)) throw Error('link');
  let failure = 'launch';
  for (const exe of process.argv.slice(3)) {
    try {
      browser = await openBrowser(exe);
      await read();
      return;
    } catch (e) {
      if (['adapter','changed'].includes(e.message)) throw e;
      if (browser) failure = e.message === 'incomplete' ? 'incomplete' : 'spotify';
    } finally {
      await browser?.close().catch(() => {});
      browser = undefined;
    }
  }
  throw Error(failure);
}

process.stdin.resume();
process.stdin.on('end',async () => { await browser?.close(); process.exit(1); });
run().catch(e => emit({error:['browser','launch','adapter','changed','incomplete'].includes(e.message) ? e.message : 'spotify'}))
  .finally(() => process.stdin.pause());
