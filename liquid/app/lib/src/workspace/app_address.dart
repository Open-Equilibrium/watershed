import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'section/section_links.dart';

const maxAddress = 2048;
const openDelay = Duration(milliseconds: 500);

Duration pressLife = const Duration(seconds: 5);

sealed class const AppAddress();

final class const WebAddress(
  final List<String> parts, {
  final String opener = 'browser',
}) extends AppAddress {
  String get text => parts.join();
}

final class const BadAddress(final String message) extends AppAddress;

const _unreadable = BadAddress(
  'This link holds no address a browser can open.',
);
const _long = BadAddress(
  'This link is longer than 2,048 characters, so Liquid does not open it.',
);

final _web = RegExp('^https?:', caseSensitive: false);
final _edges = RegExp(r'^[\x00-\x20]+|[\x00-\x20]+$');
final _authority = RegExp(r'^https?://([^/?#]+)', caseSensitive: false);
final _label = RegExp(r'^[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?$');
final _number = RegExp(r'^\[[0-9a-f:.]+\]$');
final _letters = RegExp(r'^[\p{L}\p{M}\p{N}-]+$', unicode: true);
final _safe = RegExp(
  r"^(?:[A-Za-z0-9\-._~:/?#\[\]@!$&'()*+,;=]|%[0-9A-Fa-f]{2})+$",
);

AppAddress? webAddress(String given) {
  final text = given.replaceAll(_edges, '');
  if (!_web.hasMatch(text)) return null;
  if (text.length > maxAddress) return _long;
  final authority = _authority.firstMatch(text)?[1];
  final uri = Uri.tryParse(text);
  if (uri == null || authority == null || authority.contains(r'\')) {
    return _unreadable;
  }
  final host = _host(uri.host);
  if (host == null || uri.port > 65535) return _unreadable;
  String plain(String part) =>
      part.replaceAll('[', '%5B').replaceAll(']', '%5D');
  final user = uri.userInfo.isEmpty ? '' : '${plain(uri.userInfo)}@';
  final rest = [
    if (uri.hasPort) ':${uri.port}',
    plain(uri.path),
    if (uri.hasQuery) '?${plain(uri.query)}',
    if (uri.hasFragment) '#${plain(uri.fragment)}',
  ].join();
  final made = WebAddress(['${uri.scheme}://$user', host, rest]);
  if (made.text.length > maxAddress) return _long;
  return _safe.hasMatch(made.text) ? made : _unreadable;
}

AppAddress fileAddress(String given) =>
    webAddress(given) ?? _mailAddress(given.replaceAll(_edges, ''));

AppAddress _mailAddress(String text) {
  final uri = Uri.tryParse(text);
  if (uri == null || !uri.isScheme('mailto') || !uri.path.contains('@')) {
    return _unreadable;
  }
  if (text.length > maxAddress) return _long;
  final query = uri.hasQuery ? '?${uri.query}' : '';
  final made = WebAddress(['mailto:', uri.path, query], opener: 'mail app');
  return _safe.hasMatch(made.text) ? made : _unreadable;
}

String? _host(String given) {
  if (given.contains(':')) {
    final number = '[$given]';
    return _number.hasMatch(number) ? number : null;
  }
  final String text;
  try {
    text = Uri.decodeComponent(given).toLowerCase();
  } on Object {
    return null;
  }
  final labels = <String>[];
  for (final label in text.split('.')) {
    final ascii = label.runes.every((rune) => rune < 0x80);
    if (!ascii && !_letters.hasMatch(label)) return null;
    final made = ascii ? label : 'xn--${_punycode(label.runes.toList())}';
    if (label.isEmpty && labels.length == text.split('.').length - 1) {
      labels.add('');
      continue;
    }
    if (made.length > 63 || !_label.hasMatch(made)) return null;
    labels.add(made);
  }
  final host = labels.join('.');
  return host.isEmpty || host == '.' || host.length > 253 ? null : host;
}

const _base = 36;
const _least = 1;
const _most = 26;
const _skew = 38;
const _damp = 700;

String _punycode(List<int> runes) {
  String digit(int value) =>
      .fromCharCode(value < 26 ? 97 + value : 22 + value);
  final made = StringBuffer();
  final plain = runes.where((rune) => rune < 0x80);
  made.write(String.fromCharCodes(plain));
  if (plain.isNotEmpty) made.write('-');
  var (point, delta, bias, done) = (0x80, 0, 72, plain.length);
  while (done < runes.length) {
    final next = runes
        .where((rune) => rune >= point)
        .reduce((one, other) => one < other ? one : other);
    delta += (next - point) * (done + 1);
    point = next;
    for (final rune in runes) {
      if (rune < point) delta++;
      if (rune != point) continue;
      var rest = delta;
      for (var step = _base; ; step += _base) {
        final edge = (step - bias).clamp(_least, _most);
        if (rest < edge) break;
        made.write(digit(edge + (rest - edge) % (_base - edge)));
        rest = (rest - edge) ~/ (_base - edge);
      }
      made.write(digit(rest));
      delta = done == plain.length ? delta ~/ _damp : delta ~/ 2;
      delta += delta ~/ (done + 1);
      var turns = 0;
      for (; delta > (_base - _least) * _most ~/ 2; turns += _base) {
        delta ~/= _base - _least;
      }
      bias = turns + (_base - _least + 1) * delta ~/ (delta + _skew);
      delta = 0;
      done++;
    }
    delta++;
    point++;
  }
  return '$made';
}

abstract final class AppLinks() {
  static var _asking = false;

  static bool get asking => _asking;

  static Future<bool> visit(
    BuildContext context,
    AppAddress? address, {
    required void Function(String message) refused,
    String from = 'this App',
  }) async {
    if (_asking) return false;
    switch (address) {
      case null:
        break;
      case BadAddress(:final message):
        refused(message);
      case final WebAddress address:
        _asking = true;
        try {
          final open = await showOwnedDialog<bool>(
            context: context,
            builder: (_) => _Question(address, from),
          );
          if (open ?? false) {
            await Links.browse(address.text);
            return true;
          }
        } finally {
          _asking = false;
        }
    }
    return false;
  }
}

class const _Question(final WebAddress address, final String from)
    extends StatefulWidget {
  @override
  State<_Question> createState() => _QuestionState();
}

class _QuestionState() extends State<_Question> {
  late final Timer _wait;
  var _ready = false;

  @override
  void initState() {
    super.initState();
    _wait = Timer(openDelay, () => _ready = true);
  }

  @override
  void dispose() {
    AppLinks._asking = false;
    _wait.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final [before, host, after] = widget.address.parts;
    final muted = DangerDialog.text(context);
    return ActionDialog(
      title: 'Open this address in your ${widget.address.opener}?',
      cancelled: false,
      cancelFirst: true,
      actions: [
        PrimaryButton(
          label: 'Open',
          onPressed: () {
            if (_ready) Navigator.of(context).pop(true);
          },
        ),
      ],
      children: [
        Text.rich(
          TextSpan(
            style: muted,
            children: [
              TextSpan(text: before),
              TextSpan(
                text: host,
                style: TextStyle(
                  color: ws.text,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
              TextSpan(text: after),
            ],
          ),
          textDirection: .ltr,
        ),
        Text('The address can contain data from ${widget.from}.', style: muted),
      ],
    );
  }
}
