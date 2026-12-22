const _ignored = {-999, 102, 204};

const _names = {
  -1001: 'ERR_TIMED_OUT',
  -1003: 'ERR_NAME_NOT_RESOLVED',
  -1004: 'ERR_CONNECTION_REFUSED',
  -1005: 'ERR_CONNECTION_CLOSED',
  -1006: 'ERR_NAME_RESOLUTION_FAILED',
  -1007: 'ERR_TOO_MANY_REDIRECTS',
  -1009: 'ERR_INTERNET_DISCONNECTED',
  -1201: 'ERR_CERT_DATE_INVALID',
  -1202: 'ERR_CERT_AUTHORITY_INVALID',
  -1203: 'ERR_CERT_AUTHORITY_INVALID',
  -1204: 'ERR_CERT_DATE_INVALID',
};

const _reasons = {
  'ERR_NAME_NOT_RESOLVED': 'DNS address could not be found',
  'ERR_NAME_RESOLUTION_FAILED': 'DNS address could not be found',
  'ERR_CONNECTION_REFUSED': 'Connection refused',
  'ERR_SOCKS_CONNECTION_FAILED': 'Could not reach this port on the agent host',
  'ERR_CONNECTION_RESET': 'Connection was reset',
  'ERR_CONNECTION_CLOSED': 'Connection was closed',
  'ERR_CONNECTION_TIMED_OUT': 'Connection timed out',
  'ERR_TIMED_OUT': 'Connection timed out',
  'ERR_INTERNET_DISCONNECTED': 'No internet connection',
  'ERR_CERT_AUTHORITY_INVALID': 'Certificate authority is not trusted',
  'ERR_CERT_COMMON_NAME_INVALID': 'Certificate hostname mismatch',
  'ERR_CERT_DATE_INVALID': 'Certificate is expired or not yet valid',
  'ERR_TOO_MANY_REDIRECTS': 'Too many redirects',
};

class BrowserFailure {
  const BrowserFailure(this.name, this.reason);

  final String name;
  final String reason;
}

BrowserFailure? browserFailureOf(int code, String description) {
  if (_ignored.contains(code)) return null;
  final name = _names[code] ?? 'ERR_${code.abs()}';
  final reason =
      _reasons[name] ?? (description.isEmpty ? 'Network error' : description);
  return BrowserFailure(name, reason);
}

BrowserFailure serverFailureOf(int code, String description) => BrowserFailure(
  description.isNotEmpty
      ? description
      : code == 0
      ? 'ERR_FAILED'
      : 'ERR_${code.abs()}',
  _reasons[description] ??
      (description.isEmpty ? 'Network error' : description),
);
