import 'package:flutter/painting.dart';

import 'css_value.dart';

final class CssFonts {
  CssFonts([this._own = const {}]);

  final Map<String, String> _own;
  final _canvas = <String, TextStyle>{};

  static const _generic = {
    'system-ui': '.AppleSystemUIFont',
    '-apple-system': '.AppleSystemUIFont',
    'blinkmacsystemfont': '.AppleSystemUIFont',
    'ui-sans-serif': '.AppleSystemUIFont',
    'sans-serif': 'Helvetica Neue',
    'ui-rounded': 'Arial Rounded MT Bold',
    'serif': 'Times New Roman',
    'ui-serif': 'Iowan Old Style',
    'monospace': 'Menlo',
    'ui-monospace': 'Menlo',
    'cursive': 'Snell Roundhand',
    'fantasy': 'Papyrus',
  };

  String name(String family) =>
      _own[family] ?? _generic[family.toLowerCase()] ?? family;

  TextStyle canvas(String font) {
    if (_canvas.length > 500) _canvas.clear();
    return _canvas[font] ??= _parsed(font);
  }

  TextStyle _parsed(String text) {
    final size = RegExp(r'([\d.]+)px').firstMatch(text);
    final families = size == null
        ? 'sans-serif'
        : text.substring(size.end).replaceFirst(RegExp(r'^/\S+'), '').trim();
    final head = size == null ? text : text.substring(0, size.start);
    final weight = RegExp(r'\b([1-9]00)\b').firstMatch(head)?[1];
    final bold = head.contains('bold') ? 700 : int.parse(weight ?? '400');
    final names = [
      for (final family in families.split(','))
        name(family.trim().replaceAll(RegExp('["\']'), '')),
    ];
    return TextStyle(
      inherit: false,
      fontSize: number(size?[1], 10),
      fontWeight: FontWeight.values[bold ~/ 100 - 1],
      fontStyle: head.contains('italic') ? FontStyle.italic : null,
      fontFamily: names.first,
      fontFamilyFallback: names.sublist(1),
    );
  }
}
