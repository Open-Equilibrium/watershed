import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'html_render.dart';
import 'sealed_page.dart';

const _types = {
  'avi': 'video/x-msvideo',
  'm2t': 'video/mp2t',
  'm2ts': 'video/mp2t',
  'm4v': 'video/mp4',
  'mkv': 'video/x-matroska',
  'mov': 'video/quicktime',
  'mp4': 'video/mp4',
  'ogv': 'video/ogg',
  'webm': 'video/webm',
  'mp3': 'audio/mpeg',
  'wav': 'audio/wav',
  'ogg': 'audio/ogg',
  'oga': 'audio/ogg',
  'flac': 'audio/flac',
  'aac': 'audio/aac',
  'm4a': 'audio/mp4',
  'opus': 'audio/ogg',
  'aiff': 'audio/aiff',
  'weba': 'audio/webm',
  'ttf': 'font/ttf',
  'otf': 'font/otf',
  'woff': 'font/woff',
  'woff2': 'font/woff2',
};

final _known = {
  ..._types.values,
  'audio/m4a',
  'audio/mp3',
  'audio/opus',
  'audio/wave',
  'audio/x-aiff',
  'audio/x-flac',
  'audio/x-m4a',
  'audio/x-wav',
  'video/x-m4v',
};

final _random = Random.secure();

const maxFontBytes = 10 * 1024 * 1024;

String? mediaPageType(String path) =>
    _types[path.substring(path.lastIndexOf('.') + 1).toLowerCase()];

String? knownMediaType(String mimeType) {
  final type = mimeType.split(';').first.trim().toLowerCase();
  return _known.contains(type) ? type : null;
}

String _nonce() =>
    base64UrlEncode([for (var at = 0; at < 18; at++) _random.nextInt(256)]);

String mediaPageDocument(
  String type,
  Uint8List bytes, {
  required String background,
  required String text,
  required bool dark,
}) {
  if (!_known.contains(type)) throw ArgumentError.value(type, 'type');
  final nonce = _nonce();
  final data = 'data:$type;base64,${base64Encode(bytes)}';
  final kind = type.substring(0, type.indexOf('/'));
  final (policy, style, body) = kind == 'font'
      ? ("font-src data:; style-src 'unsafe-inline'", _fontStyle(data), _sample)
      : (
          "media-src data:; style-src 'unsafe-inline'; "
              "script-src 'nonce-$nonce'",
          'html,body{height:100%}body{margin:0;padding:24px;'
              'box-sizing:border-box;display:flex;align-items:center;'
              'justify-content:center}audio{width:100%;max-width:576px}'
              'video{max-width:100%;max-height:100%}',
          '<$kind controls playsinline preload="metadata"></$kind>'
              '<script nonce="$nonce">'
              "const media=document.querySelector('$kind');"
              "media.addEventListener('error',()=>"
              '$sealedPageFailure.postMessage(""));'
              'media.src=${jsonEncode(data).replaceAll('<', r'\u003c')};'
              '</script>',
        );
  return '<!doctype html><html><head><meta charset="utf-8">'
      '<meta http-equiv="Content-Security-Policy" '
      'content="default-src \'none\'; $policy; base-uri \'none\'; '
      'form-action \'none\'">'
      '<style>html{color-scheme:${dark ? 'dark' : 'light'};'
      'background:$background;color:$text}$style</style></head>'
      '<body>$body</body></html>';
}

String _fontStyle(String data) =>
    "@font-face{font-family:preview;src:url('$data')}"
    'body{margin:0;padding:32px;font-family:preview;overflow-wrap:anywhere}'
    'h1{font-size:40px;font-weight:normal}p{line-height:1.4}'
    'small{font:12px monospace;display:block;opacity:.6;margin-bottom:8px}';

final _sample = [
  '<h1>Font preview</h1><p style="font-size:24px">',
  'ABCDEFGHIJKLMNOPQRSTUVWXYZ<br>abcdefghijklmnopqrstuvwxyz<br>',
  '0123456789 !?&amp;@#%(){}[]</p>',
  for (final size in [12, 16, 24, 40, 64])
    '<p style="font-size:${size}px"><small>$size px</small>'
        'The quick brown fox jumps over the lazy dog.</p>',
].join();

class MediaPage extends StatefulWidget {
  const MediaPage({
    super.key,
    required this.name,
    required this.type,
    required this.bytes,
  });

  final String name;
  final String type;
  final Uint8List bytes;

  @override
  State<MediaPage> createState() => _MediaPageState();
}

class _MediaPageState extends State<MediaPage> {
  var _failed = false;
  String? _document;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final ws = context.ws;
    if (_document != null && !widget.type.startsWith('font/')) return;
    _document = mediaPageDocument(
      widget.type,
      widget.bytes,
      background: cssHex(ws.surface),
      text: cssHex(ws.text),
      dark: Theme.of(context).brightness == Brightness.dark,
    );
  }

  String? get _refusal {
    final font = widget.type.startsWith('font/');
    if (font && widget.bytes.length > maxFontBytes) {
      return 'Font previews are limited to 10 MB.';
    }
    if (!_failed) return null;
    return widget.type.startsWith('audio/')
        ? 'Unable to load audio.'
        : 'Unable to load video.';
  }

  @override
  Widget build(BuildContext context) {
    if (_refusal case final refusal?) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(WsMetrics.space4),
          child: Text(refusal, style: TextStyle(color: context.ws.textMuted)),
        ),
      );
    }
    return SealedPage.view(
      _document!,
      widget.name,
      () => setState(() => _failed = true),
    );
  }
}
