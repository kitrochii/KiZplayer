// Only this temporary local page knows the one-track connection URL.
if (document.querySelector('meta[name="kizplayer"][content="playback-v1"]')) {
  chrome.runtime.sendMessage({status:'ready'}).then(reply => {
    if (reply?.target) location.replace(reply.target);
  }).catch(() => {});
}
