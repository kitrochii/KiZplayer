// Ordinary site tabs receive no commands. No cookies, audio or page contents leave the site.
(async () => {
  const send = state => chrome.runtime.sendMessage(state);
  const session = await send({status:'attached'});
  if (!session?.target) return;
  const target = new URL(session.target);
  const sc = target.hostname === 'soundcloud.com';
  const stillHere = () => location.pathname === target.pathname &&
    new URL(location.href).searchParams.get('v') === target.searchParams.get('v');
  let started = false, prompted = false, failures = 0;
  const clock = selector => {
    const text = document.querySelector(selector)?.textContent || '';
    return /^\d+(?::\d\d)+$/.test(text.trim()) ?
      text.trim().split(':').reduce((n,s) => n*60+Number(s),0) : 0;
  };
  while (stillHere()) {
    const media = document.querySelector(sc ? 'audio' : 'video.html5-main-video, video');
    const button = sc && document.querySelector('.playControl:not(.disabled)');
    const play = sc && document.querySelector('.soundTitle__playButton :is(button,[role=button])');
    const ad = document.querySelector('.ad-showing, .ad-interrupting');
    const ready = !ad && (media?.readyState >= 1 || (button && play && (started || play.classList.contains('playing'))));
    const paused = media ? media.paused : !button?.classList.contains('playing');
    const pos = media?.currentTime || clock('.playbackTimeline__timePassed span[aria-hidden=true]');
    const duration = media?.duration || clock('.playbackTimeline__duration span[aria-hidden=true]');
    if (ready && !paused) started = true;
    const ended = media?.ended || (sc && started && paused && duration && pos >= duration-1);
    const status = !ready ? 'waiting' : ended ? 'ended' : paused ? 'paused' : 'playing';
    const cmd = await send({status, pos:pos || 0, duration:Number.isFinite(duration) ? duration : 0});
    if (!stillHere()) break;
    if (!cmd || cmd.disconnected) {
      if (++failures < 3) {
        await new Promise(resolve => setTimeout(resolve, 400));
        continue;
      }
    } else failures = 0;
    if (cmd?.stop || failures >= 3) {
      if (started && !paused && !ad) media ? media.pause() : button?.click();
      if (failures >= 3) await send({status:'disconnect'});
      return;
    }
    if (!ready) {
      if (sc && !prompted) {
        if (play && !play.classList.contains('playing')) { prompted = true; play.click(); }
      }
      await new Promise(resolve => setTimeout(resolve, 300));
      continue;
    }
    if (media) {
      if (typeof cmd.volume === 'number') media.volume = cmd.volume;
      if (typeof cmd.seek === 'number' && cmd.seek < duration) media.currentTime = cmd.seek;
      if (cmd.play === false) media.pause();
      if (cmd.play === true && paused) media.play().catch(() => {});
    } else if (button && cmd.play === paused) {
      button.click();
    }
  }
  await send({status:'leave'});
})().catch(() => {});
