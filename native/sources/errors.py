import subprocess


def tls_reason(error):
    text = str(error).lower()
    if "wrong_version_number" in text or "wrong version number" in text:
        return "tls-protocol"
    if "сертификат" in text or "certificateverifyerror" in text:
        if "срок" in text:
            return "tls-date"
        if "имя" in text:
            return "tls-host"
    if "hostname mismatch" in text or "not valid for" in text or "ip address mismatch" in text:
        return "tls-host"
    if "certificate has expired" in text or "certificate is not yet valid" in text:
        return "tls-date"
    if any(
        s in text
        for s in (
            "certificate_verify_failed",
            "certificate verify failed",
            "self-signed certificate",
            "unable to get local issuer",
            "certificate bundle",
            "certificateverifyerror",
            "sslcertverificationerror",
            "сертификат",
        )
    ):
        return "tls-trust"
    if any(
        s in text
        for s in (
            "unexpected_eof",
            "eof occurred in violation",
            "tlsv1 alert",
            "ssl_error_syscall",
            "handshake operation timed out",
            "connection reset by peer",
            "winerror 10054",
        )
    ):
        return "tls-reset"
    if "certificate" in text or "tls" in text or "ssl:" in text or "sslerror" in text:
        return "tls"


def transient(error):
    code = tls_reason(error)
    if code:
        return code in ("tls", "tls-reset")
    text = str(error).lower()
    return isinstance(error, (TimeoutError, ConnectionError)) or any(
        s in text
        for s in (
            "timed out",
            "timeout",
            "connection reset",
            "connection aborted",
            "remote end closed",
            "getaddrinfo",
            "name resolution",
            "network is unreachable",
            "winerror 10054",
            "unable to extract client id",
            "winerror 10060",
            "http error 502",
            "http error 503",
            "http error 504",
        )
    )


def reason(error):
    text = str(error).lower()
    if text == "tls" and error.__cause__:
        return tls_reason(error.__cause__) or "tls"
    if text == "login" or "требует входа" in text or "sign in" in text:
        return "login"
    if code := tls_reason(error):
        return code
    if "proxy" in text:
        return "proxy"
    if any(s in text for s in ("getaddrinfo", "name resolution", "resolve host")):
        return "dns"
    if "timed out" in text or "timeout" in text or isinstance(error, subprocess.TimeoutExpired):
        return "timeout"
    if "429" in text:
        return "429"
    if "403" in text or "not available in your country" in text:
        return "403"
    if isinstance(error, PermissionError):
        return "disk"
    if isinstance(error, subprocess.CalledProcessError) or "ffmpeg" in text:
        return "ffmpeg"
    return "unavailable"
