final _explicitAuthority = RegExp(
  r'^[a-z][a-z\d+.-]*://',
  caseSensitive: false,
);
final _hostAndPort = RegExp(r'^[^/?#:@]+:\d+(?:[/?#]|$)');
final _otherScheme = RegExp(r'^[a-z][a-z\d+.-]*:', caseSensitive: false);
final _dottedHost = RegExp(r'^[^.]+(?:\.[^.]+)+\.?$');
final _whitespace = RegExp(r'\s');

Uri? browserAddressOf(String input) {
  final text = input.trim();
  if (text.isEmpty) return null;
  if (_explicitAuthority.hasMatch(text)) {
    final uri = Uri.tryParse(text);
    if (uri == null || !_isWeb(uri)) throw _refused();
    return uri;
  }
  if (_whitespace.hasMatch(text)) return _search(text);
  final bare = _hostAndPort.hasMatch(text);
  if (!bare && _otherScheme.hasMatch(text)) throw _refused();
  final loopback = Uri.tryParse('http://$text');
  if (loopback != null && browserIsLoopback(loopback)) return loopback;
  final web = Uri.tryParse('https://$text');
  if (web != null && (bare || _dottedHost.hasMatch(web.host))) return web;
  return _search(text);
}

bool browserMayShow(Uri uri) =>
    _isWeb(uri) || (uri.scheme == 'about' && uri.path == 'blank');

bool browserIsLoopback(Uri uri) {
  final host = uri.host.toLowerCase();
  return host == 'localhost' ||
      host.endsWith('.localhost') ||
      host == '127.0.0.1' ||
      host == '::1' ||
      host == '0.0.0.0' ||
      host == '::';
}

bool _isWeb(Uri uri) =>
    (uri.scheme == 'http' || uri.scheme == 'https') && uri.host.isNotEmpty;

Uri _search(String text) => Uri.https('duckduckgo.com', '/', {'q': text});

FormatException _refused() =>
    const FormatException('The Browser tab opens only web pages.');
