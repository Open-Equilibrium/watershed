import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import '../random_hex.dart';

enum PrintMargin(final int mm) {
  normal(18),
  narrow(10),
  wide(25),
}

class const PrintSettings({
  final bool letter = false,
  final bool landscape = false,
  final PrintMargin margin = .normal,
}) {
  double get _short => letter ? 215.9 : 210;
  double get _long => letter ? 279.4 : 297;
  double get height => (landscape ? _short : _long) - 2 * margin.mm - 12;

  (int, int) pixels(int width, int tall) {
    final room = (landscape ? _long : _short) - 2 * margin.mm;
    final scale = math.min(
      1.0,
      math.min(room / width, height / tall) * 300 / 25.4,
    );
    return (
      math.max(1, (width * scale).round()),
      math.max(1, (tall * scale).round()),
    );
  }
}

String escaped(String text) => const HtmlEscape(.element).convert(text);

class PrintHtml() {
  final body = StringBuffer();

  final pages = <String>{};
  final photos = <String, String>{};
  final _parts = <FutureOr<String> Function()>[];

  void defer(FutureOr<String> Function() part) {
    final prior = body.toString();
    body.clear();
    _parts.add(() => prior);
    _parts.add(part);
  }

  void internal(String page, String label) {
    defer(
      () => pages.contains(page)
          ? '<a href="#p-${Uri.encodeComponent(page)}">${escaped(label)}</a>'
          : escaped(label),
    );
  }

  void link(String url, String label) {
    final uri = Uri.tryParse(url);
    final safe =
        uri != null &&
        switch (uri.scheme) {
          'http' || 'https' => uri.host.isNotEmpty && uri.userInfo.isEmpty,
          'mailto' => uri.path.contains('@'),
          _ => false,
        };
    if (safe) {
      body.write(
        '<a rel="noreferrer" href="${const HtmlEscape(.attribute).convert(url)}">',
      );
    }
    body.write(escaped(label));
    if (safe) body.write('</a>');
  }

  void box(String label, [String? address]) {
    body.write('<aside><b>${escaped(label)}</b>');
    if (address != null) {
      body.write('<br>');
      link(address, address);
    }
    body.write('</aside>');
  }

  void picture(String name, String png, {double? width}) {
    body.write(
      '<img alt="${htmlEscape.convert(name)}" '
      '${width == null ? '' : 'width="${width.ceil()}" '}src="data:image/png;base64,$png">',
    );
  }

  Stream<String> finish(
    String title,
    PrintSettings settings,
    List<int> serif,
  ) async* {
    final nonce = randomHex(16);
    final paper = settings.letter ? 'letter' : 'A4';
    final direction = settings.landscape ? 'landscape' : 'portrait';
    final margin = settings.margin.mm;
    yield '''<!doctype html>
<html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'; img-src data:; font-src data:; style-src 'nonce-$nonce'; script-src 'sha256-MguIPR6qNR8D3B+eAlK+bIRTZe8t3wkOY4B/56Me9FU='">
<meta name="referrer" content="no-referrer">
<meta http-equiv="x-dns-prefetch-control" content="off">
<title>${escaped(title)}</title>
<style nonce="$nonce">
@page{size:$paper $direction;margin:${margin}mm}
@font-face{font-family:Liquid;src:url(data:font/ttf;base64,${base64Encode(serif)});font-weight:bold}
html{color-scheme:light;background:white;color:#232323;font:11pt/1.48 system-ui,sans-serif;overflow-wrap:anywhere}
body{margin:0}
@media screen{body{max-width:48rem;margin:auto;padding:2rem}}
article+article{break-before:page}
h1,h2{font-family:Liquid,serif;line-height:1.16}
h1{font-size:25pt;margin:0 0 .7em}
h2{font-size:18pt}
h2,h3,h4{margin:1em 0 .35em}
h1,h2,h3,h4,thead,.group{break-after:avoid}
p,pre,aside,blockquote,img,svg{margin:.5em 0;break-inside:avoid}
p,pre,blockquote,td{white-space:pre-wrap}
a{color:#145c94}
pre,aside,blockquote{padding:.65em 1em;border:1px solid #ccc;border-radius:4px}
blockquote{border-width:0 0 0 3px}
pre,code{font:10pt/1.5 monospace}
img,svg{display:block;max-width:100%;max-height:${settings.height}mm;object-fit:contain}
table{width:100%;border-collapse:collapse;table-layout:fixed;font-size:9.5pt;font-variant-numeric:tabular-nums;margin:.8em 0}
thead{display:table-header-group}
tr{break-inside:avoid}
th,td{text-align:start;vertical-align:top;padding:.34em .5em;border-bottom:1px solid #ddd}
th{border-color:#999}
</style></head><body>''';
    for (final part in _parts) {
      yield await part();
    }
    yield '$body<script>window.print()</script></body></html>';
  }
}
