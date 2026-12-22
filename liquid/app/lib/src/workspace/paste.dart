import 'dart:convert';

import 'package:flutter/services.dart';

import 'language_picker.dart';

class Pasted {
  const Pasted({
    this.files = const [],
    this.image,
    this.code,
    this.language = '',
    this.text,
    this.linkTitle,
    this.html,
    this.change,
  });

  final List<String> files;

  final Uint8List? image;

  final String? code;
  final String language;

  final String? text;

  final String? linkTitle;

  final String? html;

  final int? change;
}

Future<void> Function(String text) writeClipboard = (text) =>
    Clipboard.setData(ClipboardData(text: text));

const _clipboard = MethodChannel('liquid/clipboard');

Future<void> writeRichClipboard({
  String? text,
  String? html,
  Uint8List? image,
}) => _clipboard.invokeMethod<void>('write', {
  'text': ?text,
  'html': ?html,
  'image': ?image,
});

Future<Pasted> Function() readClipboard = () async {
  try {
    final read = await _clipboard.invokeMapMethod<String, Object?>('read');
    if (read != null) return pastedFrom(read);
  } on MissingPluginException catch (_) {}
  return Pasted(text: (await Clipboard.getData(Clipboard.kTextPlain))?.text);
};

bool isPaste(KeyEvent event) => _pastes(event, shift: false);

bool isPlainPaste(KeyEvent event) => _pastes(event, shift: true);

bool _pastes(KeyEvent event, {required bool shift}) {
  final keys = HardwareKeyboard.instance;
  return event.logicalKey == LogicalKeyboardKey.keyV &&
      keys.isMetaPressed &&
      keys.isShiftPressed == shift &&
      !keys.isControlPressed &&
      !keys.isAltPressed;
}

Pasted pastedFrom(Map<String, Object?> read) {
  final change = read['change'] as int?;
  final pasted = _pastedFrom(read);
  return Pasted(
    files: pasted.files,
    image: pasted.image,
    code: pasted.code,
    language: pasted.language,
    text: pasted.text,
    linkTitle: _linkTitle(read),
    html: read['html'] as String?,
    change: change,
  );
}

Pasted _pastedFrom(Map<String, Object?> read) {
  final text = read['text'] as String?;
  final files = (read['files'] as List?)?.cast<String>() ?? const [];
  if (files.isNotEmpty) return Pasted(files: files, text: text);
  final address =
      text != null && RegExp(r'^https?://\S+$').hasMatch(text.trim());
  if (read['image'] case final Uint8List image
      when text == null || text.trim().isEmpty || address) {
    return Pasted(image: image, text: text);
  }
  if (text != null && text.isNotEmpty) {
    if (read['vscode'] case final String data) {
      return Pasted(code: text, language: _vscodeLanguage(data), text: text);
    }
    if (read['html'] case final String html when _onlyPre(html)) {
      return Pasted(code: text, text: text);
    }
  }
  return Pasted(text: text);
}

final _anchor = RegExp(
  r'^<a\s[^>]*href="([^"]*)"[^>]*>(.*?)</a>$',
  caseSensitive: false,
  dotAll: true,
);

String? _linkTitle(Map<String, Object?> read) {
  if (read['urlName'] case final String name when name.trim().isNotEmpty) {
    return name.trim();
  }
  final html = read['html'];
  if (html is! String) return null;
  final match = _anchor.firstMatch(html.replaceAll(_wrapper, '').trim());
  if (match == null || match[1]!.trim() != (read['text'] as String?)?.trim()) {
    return null;
  }
  final title = match[2]!
      .replaceAll(RegExp('<[^>]*>'), '')
      .replaceAll('&amp;', '&')
      .replaceAll('&lt;', '<')
      .replaceAll('&gt;', '>')
      .replaceAll('&quot;', '"')
      .replaceAll('&#39;', "'")
      .trim();
  return title.isEmpty ? null : title;
}

String _vscodeLanguage(String data) {
  try {
    final mode = (jsonDecode(data) as Map)['mode'];
    final name = switch (mode) {
      'shellscript' => 'bash',
      'typescriptreact' => 'typescript',
      'javascriptreact' => 'javascript',
      _ => mode,
    };
    return codeLanguages.any((known) => known.$1 == name) ? name as String : '';
  } on Object {
    return '';
  }
}

final _wrapper = RegExp(
  r'<!--.*?-->|<meta[^>]*>|</?(html|head|body)[^>]*>',
  caseSensitive: false,
  dotAll: true,
);

bool _onlyPre(String html) {
  final bare = html.replaceAll(_wrapper, '').trim().toLowerCase();
  return bare.startsWith('<pre') &&
      bare.endsWith('</pre>') &&
      '<pre'.allMatches(bare).length == 1;
}
