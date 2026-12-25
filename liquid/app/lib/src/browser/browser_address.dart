import 'dart:io';

final _explicitAuthority = RegExp(
  r'^[a-z][a-z\d+.-]*://',
  caseSensitive: false,
);
final _hostAndPort = RegExp(r'^[^/?#:@]+:\d+(?:[/?#]|$)');
final _otherScheme = RegExp(r'^[a-z][a-z\d+.-]*:', caseSensitive: false);
final _dottedHost = RegExp(r'^[^.]+(?:\.[^.]+)+\.?$');
final _whitespace = RegExp(r'\s');
final _httpsPort = RegExp(r'^[^/?#]*:0*443(?:[/?#]|$)');

const duckDuckGoSearch = 'https://duckduckgo.com/?q=%s';

Uri? browserAddressOf(String input, {String search = duckDuckGoSearch}) {
  final text = input.trim();
  if (text.isEmpty) return null;
  if (_explicitAuthority.hasMatch(text)) {
    final uri = Uri.tryParse(text);
    if (uri == null || !browserIsWeb(uri)) throw _refused();
    return uri;
  }
  if (_whitespace.hasMatch(text)) return _search(text, search);
  final bare = _hostAndPort.hasMatch(text);
  if (!bare && _otherScheme.hasMatch(text)) throw _refused();
  final loopback = Uri.tryParse('http://$text');
  if (loopback != null && browserIsLoopback(loopback)) return loopback;
  final web = Uri.tryParse('https://$text');
  if (web != null && (bare || _dottedHost.hasMatch(web.host))) return web;
  return _search(text, search);
}

bool browserGuessedScheme(String input, Uri url) {
  final text = input.trim();
  return url.isScheme('https') &&
      !_explicitAuthority.hasMatch(text) &&
      !_whitespace.hasMatch(text) &&
      !_httpsPort.hasMatch(text) &&
      Uri.tryParse('https://$text') == url;
}

String browserPlainHostOf(Uri url) {
  final host = url.host.toLowerCase();
  return host.endsWith('.') ? host.substring(0, host.length - 1) : host;
}

bool browserIsNearby(Uri url) {
  final host = browserPlainHostOf(url);
  if (host.endsWith('.local')) return host.length > '.local'.length;
  if (host.endsWith('.ts.net')) return url.hasPort;
  final bytes = switch (_ipv4(host)) {
    final address? => [address >> 24, (address >> 16) & 0xff],
    null => _ipv6(host),
  };
  return switch (bytes) {
    null => false,
    [10, _] || [192, 168] || [169, 254] => true,
    [172, final second] => second >= 16 && second <= 31,
    [100, final second] => second >= 64 && second <= 127,
    [_, _] => false,
    [final first, final second, ...] =>
      first & 0xfe == 0xfc || (first == 0xfe && second & 0xc0 == 0x80),
    _ => false,
  };
}

List<int>? _ipv6(String host) {
  final address = InternetAddress.tryParse(host);
  if (address == null || address.type != .IPv6) return null;
  final bytes = address.rawAddress;
  final mapped =
      bytes.take(10).every((byte) => byte == 0) &&
      bytes[10] == 0xff &&
      bytes[11] == 0xff;
  return mapped ? bytes.sublist(12, 14) : bytes;
}

bool browserNotSecure(Uri? url) =>
    url != null && url.isScheme('http') && !browserIsLoopback(url);

String browserHostOf(Uri url) => url.host.isEmpty
    ? url.toString()
    : url.authority.substring(url.authority.lastIndexOf('@') + 1);

int? loopbackPortOf(Uri? url) =>
    url != null && browserIsLoopback(url) ? url.port : null;

bool browserIsLoopback(Uri uri) {
  final host = browserPlainHostOf(uri);
  if (host == 'localhost' || host.endsWith('.localhost')) return true;
  final ipv4 = _ipv4(host);
  if (ipv4 != null) return ipv4 >> 24 == 127 || ipv4 == 0;
  final address = InternetAddress.tryParse(host);
  if (address == null || address.type != .IPv6) {
    return false;
  }
  final bytes = address.rawAddress;
  if (bytes.every((byte) => byte == 0)) return true;
  if (address.isLoopback) return true;
  final mapped =
      bytes.take(10).every((byte) => byte == 0) &&
      bytes[10] == 0xff &&
      bytes[11] == 0xff;
  return mapped && (bytes[12] == 127 || bytes.skip(12).every((b) => b == 0));
}

int? _ipv4(String host) {
  final parts = host.split('.');
  if (parts.isEmpty || parts.length > 4) return null;
  final values = <int>[];
  for (final part in parts) {
    final value = _ipv4Part(part);
    if (value == null || value < 0) return null;
    values.add(value);
  }
  final last = values.removeLast();
  if (values.any((value) => value > 0xff)) return null;
  if (last >= 1 << (8 * (4 - values.length))) return null;
  var address = 0;
  for (final value in values) {
    address = (address << 8) | value;
  }
  return (address << (8 * (4 - values.length))) | last;
}

int? _ipv4Part(String part) {
  if (part.isEmpty) return null;
  if (part.startsWith('0x')) return int.tryParse(part.substring(2), radix: 16);
  if (part.length > 1 && part.startsWith('0')) {
    return int.tryParse(part.substring(1), radix: 8);
  }
  return int.tryParse(part);
}

bool browserIsWeb(Uri uri) =>
    (uri.scheme == 'http' || uri.scheme == 'https') && uri.host.isNotEmpty;

bool isSearchTemplate(String template) {
  if (!template.contains('%s')) return false;
  final first = Uri.tryParse(_filled(template, 'a'));
  final second = Uri.tryParse(_filled(template, 'b'));
  return first != null &&
      second != null &&
      browserIsWeb(first) &&
      first.authority == second.authority;
}

String _filled(String template, String text) =>
    template.replaceAll('%s', Uri.encodeComponent(text));

Uri _search(String text, String template) => Uri.parse(_filled(template, text));

FormatException _refused() =>
    const FormatException('The Browser tab opens only web pages.');
