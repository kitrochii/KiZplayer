// Read the public web player's virtualized playlist using a temporary profile.
// No account, stored browser profile or private Spotify endpoints are needed.
const fs = require('node:fs');
const path = require('node:path');
const emit = value => process.stdout.write(JSON.stringify(value) + '\n');
const key = process.argv[2];
let browser;

function browserPaths() {
  if (process.argv[3]) return [process.argv[3]];
  const custom = process.env.KIZ_SPOTIFY_BROWSER;
  const candidates = custom && path.isAbsolute(custom) ? [custom] : [];
  if (process.platform === 'win32') {
    const roots = [process.env.LOCALAPPDATA, process.env.ProgramFiles,
                   process.env['ProgramFiles(x86)'], process.env.ProgramW6432];
    for (const relative of [
      'imput/Helium/Application/chrome.exe', 'Helium/Application/chrome.exe',
      'Microsoft/Edge/Application/msedge.exe', 'Google/Chrome/Application/chrome.exe',
      'Chromium/Application/chrome.exe', 'BraveSoftware/Brave-Browser/Application/brave.exe',
      'Vivaldi/Application/vivaldi.exe', 'Yandex/YandexBrowser/Application/browser.exe'
    ]) {
      for (const root of roots) if (root) candidates.push(path.join(root,relative));
    }
  } else {
    candidates.push('/usr/bin/helium','/usr/local/bin/helium','/opt/helium/chrome',
      '/usr/bin/chromium','/usr/bin/chromium-browser','/usr/bin/google-chrome',
      '/usr/bin/google-chrome-stable','/usr/bin/microsoft-edge','/snap/bin/chromium',
      '/usr/bin/brave-browser','/usr/bin/vivaldi');
  }
  return [...new Set(candidates)].filter(p => fs.existsSync(p));
}

async function openBrowser() {
  let chromium;
  try { ({chromium} = require('../tools/playwright-core')); }
  catch { throw Error('adapter'); }
  const options = {headless: true, timeout: 15000, chromiumSandbox: true};
  if (process.env.KIZ_HTTP_PORT === 'direct') options.args = ['--no-proxy-server'];
  const port = Number(process.env.KIZ_HTTP_PORT);
  if (port > 0 && port <= 65535) options.proxy = {server: `http://127.0.0.1:${port}`};
  const paths = browserPaths();
  for (const executablePath of paths) {
    try { return await chromium.launch({...options, executablePath}); } catch {}
  }
  throw Error(paths.length ? 'launch' : 'browser');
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
  if (!/^[a-zA-Z0-9]{22}$/.test(key)) throw Error('link');
  browser = await openBrowser();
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
    if (!batch || !(batch.total > 0 && batch.total <= 20000)) throw Error('spotify');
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
      while (pane && !/^(auto|scroll)$/.test(getComputedStyle(pane).overflowY)) pane = pane.parentElement;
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

process.stdin.resume();
process.stdin.on('end',async () => { await browser?.close(); process.exit(1); });
read().catch(e => emit({error:['browser','launch','adapter','changed','incomplete'].includes(e.message) ? e.message : 'spotify'}))
  .finally(async () => { await browser?.close(); process.stdin.pause(); });
