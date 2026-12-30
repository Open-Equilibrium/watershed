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

class const BrowserFailure(final String name, final String reason);

BrowserFailure serverFailureOf(int code, String description) => BrowserFailure(
  description.isNotEmpty
      ? description
      : code == 0
      ? 'ERR_FAILED'
      : 'ERR_${code.abs()}',
  _reasons[description] ??
      (description.isEmpty ? 'Network error' : description),
);
