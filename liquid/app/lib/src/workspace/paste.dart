import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../random_hex.dart';
import '../pasted_html.dart' show maxPageHtml;
import '../rust/third_party/liquid_core.dart' as core;
import 'language_picker.dart';

typedef PageCopy = ({String text, String id, int? change});

class const Pasted({
  final List<String> files = const [],
  final Uint8List? image,
  final String? code,
  final String language = '',
  final String? text,
  final String? linkTitle,
  final String? html,
  final String? cells,
  final int? change,
  final String? copyId,
  final int skipped = 0,
}) {
  PageCopy? get pageCopy {
    if (text == null ||
        copyId == null ||
        (change == null && defaultTargetPlatform != .linux) ||
        html != null ||
        cells != null ||
        image != null ||
        code != null ||
        files.isNotEmpty ||
        linkTitle != null ||
        skipped != 0) {
      return null;
    }
    return (
      text: text!,
      id: copyId!,
      change: defaultTargetPlatform == .linux ? null : change,
    );
  }

  String? get skippedNotice => switch (skipped) {
    0 => null,
    1 => '1 file was not pasted because its name is not valid UTF-8.',
    _ =>
      '$skipped files were not pasted because their names are not valid '
          'UTF-8.',
  };
}

Future<void> Function(String text) writeClipboard = (text) =>
    Clipboard.setData(ClipboardData(text: text));

const _clipboard = MethodChannel('liquid/clipboard');

Future<void> writeRichClipboard({
  String? text,
  String? html,
  String? cells,
  String? copyId,
  Uint8List? image,
}) => _clipboard.invokeMethod<void>('write', {
  'text': ?text,
  'html': ?html,
  'cells': ?cells,
  'copyId': ?copyId,
  'image': ?image,
});

Future<PageCopy?> writePageCopy(String text) async {
  final id = randomHex(16);
  try {
    await writeRichClipboard(text: text, copyId: id);
  } on MissingPluginException {
    await writeClipboard(text);
    return null;
  }
  try {
    final copy = (await readClipboard()).pageCopy;
    return copy?.id == id && copy?.text == text ? copy : null;
  } on Object {
    return null;
  }
}

Future<void> Function(core.Clipboard copied) writeCells = (copied) async {
  try {
    await writeRichClipboard(
      text: copied.text,
      html: copied.html,
      cells: copied.own,
    );
  } on MissingPluginException catch (_) {
    await writeClipboard(copied.text ?? '');
  }
};

core.Clipboard cellsOf(Pasted pasted, {bool plain = false}) => core.Clipboard(
  text: pasted.text,
  html: plain ? null : pasted.html,
  own: pasted.cells,
);

Future<Pasted> Function() readClipboard = () async {
  try {
    final read = await _clipboard.invokeMapMethod<String, Object?>('read');
    if (read != null) return pastedFrom(read);
  } on MissingPluginException catch (_) {}
  return Pasted(text: (await Clipboard.getData(Clipboard.kTextPlain))?.text);
};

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
    cells: read['cells'] as String?,
    change: change,
    copyId: read['copyId'] as String?,
    skipped: read['skipped'] as int? ?? 0,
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
    if (read['html'] case final String html
        when html.length <= maxPageHtml && _onlyPre(html)) {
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
  if (html is! String || html.length > maxPageHtml) return null;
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
