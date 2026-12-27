const sessions = chrome.storage.session;
const tabKey = id => `playback-${id}`;
const validTarget = url => /^https:\/\/(?:(?:www|music)\.youtube\.com\/watch\?v=[\w-]{11}|soundcloud\.com\/[\w-]+\/[\w-]+)$/.test(url);

function sameTrack(actual, target) {
  const url = new URL(actual);
  const wanted = new URL(target);
  return url.origin === wanted.origin && url.pathname === wanted.pathname &&
    url.searchParams.get('v') === wanted.searchParams.get('v');
}

async function closeTab(id, matches) {
  const tab = await chrome.tabs.get(id);
  if (tab.url && !tab.pendingUrl && matches(tab.url)) await chrome.tabs.remove(id);
}

async function post(endpoint, state) {
  const result = await fetch(endpoint, {
    method:'POST', headers:{'X-KiZplayer':'1'}, credentials:'omit', redirect:'error',
    body:JSON.stringify(state), signal:AbortSignal.timeout(3000)
  });
  if (!result.ok) throw Error('Disconnected');
  return result.json();
}

async function message(state, sender) {
  if (sender.frameId !== 0 || !sender.tab || sender.id !== chrome.runtime.id) return;
  const id = sender.tab.id;
  const key = tabKey(id);
  if (state.status === 'ready') {
    const endpoint = sender.url;
    if (!/^http:\/\/127\.0\.0\.1:\d{1,5}\/kizplayer\/[a-f0-9]{48}$/.test(endpoint)) return;
    const {target, stop} = await post(endpoint, {status:'ready'}).catch(() => ({stop:true}));
    if (stop) {
      await closeTab(id, url => url === endpoint);
      return;
    }
    if (!validTarget(target)) return;
    await sessions.set({[key]:{endpoint,target}});
    return {target};
  }
  const session = (await sessions.get(key))[key];
  if (!session) return;
  if (!sameTrack(sender.url, session.target) || state.status === 'leave') {
    await sessions.remove(key);
    return;
  }
  if (state.status === 'attached') return {target:session.target};
  const command = state.status === 'disconnect' ? {stop:true} : await post(session.endpoint, state);
  if (command.stop) {
    await sessions.remove(key);
    await closeTab(id, url => sameTrack(url, session.target));
  }
  // Use the worker's timer: inactive tabs can throttle their own timers for a minute.
  if (!Object.keys(command).length) await new Promise(resolve => setTimeout(resolve, 400));
  return command;
}

chrome.runtime.onMessage.addListener((state,sender,reply) => {
  message(state,sender).then(reply, () => reply({disconnected:true}));
  return true;
});
chrome.tabs.onRemoved.addListener(id => sessions.remove(tabKey(id)));
