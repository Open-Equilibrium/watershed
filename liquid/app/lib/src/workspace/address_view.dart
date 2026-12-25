import 'dart:async';

import 'package:flutter/material.dart';

import '../copied.dart';
import '../hidden_characters.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'paste.dart';
import 'section/section_links.dart';
import 'table_cells.dart';

final _scheme = RegExp('^https?://', caseSensitive: false);
final _named = RegExp(r'\.[^.\d][^.]*$');
final _mail = RegExp(r'^[^\s@<>(),;:"\\/?&%]+@([^\s@<>(),;:"\\/?&%]+)$');
final _call = RegExp(r'^\+?[\d\s().\-/]+$');
final _trunk = RegExp(r'^\+.*\(0\)');
final _digits = RegExp(r'\d');
final _apart = RegExp(r'\s/|/\s');
final _between = RegExp(r'/|\s-\s');
final _filler = RegExp(r'[\s().\-]');
final _areaCode = RegExp(r'^(?:0[1-9]\d{0,4}|(?:\+|00)[1-9]\d{0,7})$');
final _leadingZero = RegExp(r'^[\s(]*0');
final _long = RegExp(r'\d{6,}');

String? addressOf(BridgeAddressKind? kind, String? text) {
  final value = (text ?? '').trim();
  if (hiddenCharacters.hasMatch(value)) return null;
  return switch (kind) {
    null => null,
    .url => _page(value),
    .email => _mailTo(value),
    .phone => _callTo(value),
  };
}

String? _page(String value) {
  final typed = _scheme.hasMatch(value);
  final uri = Uri.tryParse(typedAddress(value) ?? '');
  if (uri == null || !_scheme.hasMatch('$uri') || uri.host.isEmpty) return null;
  if (uri.userInfo.isNotEmpty) return null;
  if (!typed && !_named.hasMatch(uri.host)) return null;
  return '$uri';
}

String? _mailTo(String value) {
  final written = value.startsWith('mailto:') ? value.substring(7) : value;
  final domain = _mail.firstMatch(written)?.group(1);
  if (domain == null || !_named.hasMatch(domain)) return null;
  return '${Uri(scheme: 'mailto', path: written)}';
}

String? _callTo(String value) {
  final written = value.startsWith('tel:') ? value.substring(4) : value;
  if (!_call.hasMatch(written)) return null;
  final dialled = _trunk.hasMatch(written)
      ? written.replaceFirst('(0)', '')
      : written;
  if (!_oneNumber(dialled)) return null;
  final digits = _digits.allMatches(dialled).map((digit) => digit[0]).join();
  if (digits.length < 3 || digits.length > 15) return null;
  return 'tel:${dialled.startsWith('+') ? '+' : ''}$digits';
}

bool _oneNumber(String text) {
  if (_apart.hasMatch(text) || _long.allMatches(text).length > 1) return false;
  final parts = text.split(_between);
  return parts.length == 1 ||
      parts.length == 2 &&
          _areaCode.hasMatch(parts.first.replaceAll(_filler, '')) &&
          !_leadingZero.hasMatch(parts.last);
}

Future<void> openAddress(String address) => address.startsWith('tel:')
    ? Links.dial(address.substring('tel:'.length))
    : Links.open(address);

String opensAddress(BridgeAddressKind kind) => switch (kind) {
  .url => 'Open link',
  .email => 'Write an email',
  .phone => 'Call',
};

class const AddressView({
  super.key,
  required final String text,
  required final String address,
}) extends StatefulWidget {
  @override
  State<AddressView> createState() => _AddressViewState();
}

class _AddressViewState() extends State<AddressView> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    hitTestBehavior: .translucent,
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: Row(
      children: [
        Expanded(
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            heightFactor: 1,
            child: Semantics(
              link: true,
              child: MouseRegion(
                cursor: SystemMouseCursors.click,
                child: GestureDetector(
                  key: const Key('address'),
                  onTap: () => unawaited(openAddress(widget.address)),
                  child: cellText(
                    widget.text,
                    style: TextStyle(
                      color: context.ws.accent,
                      decoration: _hovered ? .underline : null,
                      decorationColor: context.ws.accent,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        if (_hovered)
          SizedBox(
            width: WsMetrics.sizeButton,
            height: WsMetrics.lhCompact,
            child: OverflowBox(
              minHeight: WsMetrics.sizeButton,
              maxHeight: WsMetrics.sizeButton,
              child: CopyButton(
                label: 'Copy',
                copy: () => writeClipboard(widget.text),
                onError: null,
              ),
            ),
          ),
      ],
    ),
  );
}
