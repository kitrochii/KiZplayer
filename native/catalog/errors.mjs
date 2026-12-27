const known = new Set([
  'login', 'tls', 'tls-reset', 'tls-protocol', 'tls-host', 'tls-date', 'tls-trust', 'proxy',
  'dns', 'timeout', '403', '429', 'disk', 'ffmpeg', 'empty', 'unavailable', 'missing',
]);

function details(error) {
  const messages = [];
  for (let e = error; e && messages.length < 6; e = e.cause) {
    messages.push([e.code, e.name, e.message ?? e].join(' '));
  }
  return messages.join(' ').toLowerCase();
}

export function reason(error) {
  if (known.has(error?.message) && !error.cause) return error.message;
  const text = details(error);
  if (/sign in|login[ _]required|requires authentication/.test(text)) return 'login';
  if (/wrong[ _]version[ _]number|unsupported protocol/.test(text)) return 'tls-protocol';
  if (/hostname mismatch|not valid for|altname_invalid|ip address mismatch|имя сертификата/.test(text)) return 'tls-host';
  if (/cert_has_expired|cert_not_yet_valid|certificate (has expired|is not yet valid)|срок действия сертификата/.test(text)) return 'tls-date';
  if (/certificate[ _]verify|self.signed|unable_to_verify|unable[ _]to[ _]get|certificate chain|cert_untrusted|сертификат/.test(text)) return 'tls-trust';
  if (/unexpected_eof|tlsv1 alert|winerror 10054|econnreset|connection reset|other side closed/.test(text)) return 'tls-reset';
  if (/certificate|tls|ssl:|sslerror/.test(text)) return 'tls';
  if (text.includes('proxy')) return 'proxy';
  if (/enotfound|eai_again|getaddrinfo|name resolution|resolve host/.test(text)) return 'dns';
  if (/timed out|timeout|etimedout/.test(text)) return 'timeout';
  if (/\b429\b/.test(text)) return '429';
  if (/\b403\b|not available in your country/.test(text)) return '403';
  if (/eacces|eperm|enospc|erofs|edquot/.test(text)) return 'disk';
  if (text.includes('ffmpeg')) return 'ffmpeg';
  if (/err_module_not_found|module_not_found/.test(text)) return 'missing';
  return 'unavailable';
}

export function transient(error) {
  return ['tls-reset', 'tls', 'dns', 'timeout'].includes(reason(error)) ||
    /\b50[234]\b|enetunreach|econnaborted|econnrefused|und_err_socket/.test(details(error));
}
