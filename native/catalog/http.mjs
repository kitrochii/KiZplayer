import { AsyncLocalStorage } from 'node:async_hooks';
import { Agent, EnvHttpProxyAgent, ProxyAgent, setGlobalDispatcher } from 'undici';
import { transient } from './errors.mjs';

export const userAgent = 'KiZplayer/1.0';
export const browserAgent = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';

export function route(env = process.env) {
  const port = env.KIZ_HTTP_PORT;
  if (port === 'direct') return { mode: 'direct' };
  if (/^\d+$/.test(port) && +port > 0 && +port <= 65535) {
    return { mode: 'manual-proxy', uri: 'http://127.0.0.1:' + port };
  }
  const proxy = env.all_proxy || env.ALL_PROXY || env.KIZ_SYSTEM_PROXY;
  const httpProxy = env.http_proxy || env.HTTP_PROXY || proxy;
  const httpsProxy = env.https_proxy || env.HTTPS_PROXY || proxy || httpProxy;
  return httpProxy || httpsProxy
    ? { mode: 'system-proxy', httpProxy, httpsProxy }
    : { mode: 'system' };
}

function dispatcher(ipv4) {
  const { mode, uri, httpProxy, httpsProxy } = route();
  const options = {
    connect: { timeout: 8000, ...(ipv4 && { family: 4 }) },
    headersTimeout: 16000, bodyTimeout: 20000,
  };
  if (uri) return new ProxyAgent({ ...options, uri });
  if (mode === 'system-proxy') return new EnvHttpProxyAgent({ ...options, httpProxy, httpsProxy });
  return new Agent(options);
}

let agent, fallback;
const useIPv4 = new AsyncLocalStorage();

function connection(ipv4 = useIPv4.getStore()) {
  return ipv4 ? fallback ??= dispatcher(true) : agent ??= dispatcher(false);
}

export function configureNetwork() {
  setGlobalDispatcher({
    dispatch(options, handler) {
      return connection().dispatch({ ...options, headersTimeout: 15000, bodyTimeout: 20000 }, handler);
    },
  });
}

export function timedFetch(url, options = {}, timeout = 15000, ipv4) {
  const limit = AbortSignal.timeout(timeout);
  const signal = options.signal ? AbortSignal.any([options.signal, limit]) : limit;
  return fetch(url, {
    ...options, signal,
    dispatcher: connection(ipv4),
  });
}

export async function request(url, { timeout, ipv4, ...options } = {}) {
  const headers = new Headers(options.headers);
  if (!headers.has('user-agent')) headers.set('user-agent', userAgent);
  const response = await timedFetch(url, { ...options, headers }, timeout, ipv4);
  if (!response.ok) {
    await response.body?.cancel();
    throw Error('HTTP ' + response.status);
  }
  return response;
}

export async function bytes(response, limit) {
  if (+response.headers.get('content-length') > limit) {
    await response.body?.cancel();
    throw Error('size');
  }
  const chunks = [];
  let size = 0;
  for await (const chunk of response.body ?? []) {
    size += chunk.length;
    if (size > limit) throw Error('size');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks, size);
}

export async function text(url, options, limit = 8_000_000) {
  return (await bytes(await request(url, options), limit)).toString('utf8');
}

export async function json(url, options, limit) {
  return JSON.parse(await text(url, options, limit));
}

export async function retryNetwork(operation) {
  try {
    return await operation(false);
  } catch (error) {
    if (!transient(error)) throw error;
    return useIPv4.run(true, () => operation(true));
  }
}

export function httpsOn(value, domain) {
  const url = URL.parse(value);
  return !!url && url.protocol === 'https:' && !url.port && !url.username && !url.password &&
    (url.hostname === domain || url.hostname.endsWith('.' + domain));
}
