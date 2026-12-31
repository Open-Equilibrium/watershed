import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:webview_flutter/webview_flutter.dart';

import '../browser/end_page.dart';
import 'sealed_navigation.dart';

typedef EngineMessage = Map<String, Object?>;

const _channel = 'LiquidPreview';
const mostToldAtOnce = 16 * 1024 * 1024;

EngineMessage? heard(String said) {
  if (said.length > mostToldAtOnce) return null;
  try {
    final message = jsonDecode(said);
    return message is EngineMessage &&
            message['type'] is String &&
            message['type'] != 'oversized'
        ? message
        : null;
  } on FormatException {
    return null;
  }
}

const viewerPolicy =
    'worker-src blob:; img-src blob: data:; font-src blob: data:; '
    "style-src 'unsafe-inline'; ";
const viewerScripts = " blob: 'wasm-unsafe-eval'";

Future<void> answerPart(
  SealedEngine? engine,
  String path,
  String? asset,
) async {
  String? content;
  if (asset != null) {
    try {
      final data = await rootBundle.load(asset);
      content = base64Encode(Uint8List.sublistView(data));
    } on FlutterError {
      content = null;
    }
  }
  engine?.call('part', [path, content]);
}

abstract interface class SealedEngine() {
  static SealedEngine Function(
    String document, {
    required ValueChanged<EngineMessage> onMessage,
    required ValueChanged<String> onGone,
  })
  start = _WebKitEngine.new;

  static bool get draws => start != _WebKitEngine.new || drawsPages;

  void call(String name, List<Object?> arguments);

  Future<bool> pressed();

  Widget view(String label);

  void close();
}

String _literal(Object? value) =>
    jsonEncode(value)
        .replaceAll('<', r'\u003c')
        .replaceAll('\u2028', r'\u2028')
        .replaceAll('\u2029', r'\u2029');

Future<String> previewPart(String name) =>
    rootBundle.loadString('assets/previews/$name', cache: false);

Future<String> sealedEngineDocument({
  required List<String> scripts,
  required String start,
  required Map<String, Object?> options,
  Uint8List? bytes,
  String scriptSources = '',
  String policy = '',
  String style = '',
}) async {
  final random = Random.secure();
  final nonce = base64UrlEncode([
    for (var at = 0; at < 18; at++) random.nextInt(256),
  ]);
  final sources = [
    for (final name in ['seal', ...scripts]) await previewPart('$name.js'),
  ];
  return '<!doctype html><html><head><meta charset="utf-8">'
      '<meta http-equiv="Content-Security-Policy" '
      'content="default-src \'none\'; script-src \'nonce-$nonce\'$scriptSources; '
      '$policy'
      'base-uri \'none\'; form-action \'none\'">'
      '<style>$style</style></head><body>'
      '<script type="application/octet-stream" id="file">'
      '${bytes == null ? '' : base64Encode(bytes)}</script>'
      '<script nonce="$nonce">${sources.join('\n')}\n'
      'sealPage(${_literal(scriptSources)});'
      "const file=document.getElementById('file');file.remove();"
      'const engine=$start({...${_literal(options)},'
      'bytes:${bytes == null ? 'null' : 'fromBase64(file.textContent)'}},'
      'tellWithin($mostToldAtOnce,said=>$_channel.postMessage(said)));'
      '</script></body></html>';
}

class _WebKitEngine(
  String document, {
  required ValueChanged<EngineMessage> onMessage,
  required ValueChanged<String> onGone,
}) implements SealedEngine {
  this {
    _controller
      ..setJavaScriptMode(.unrestricted)
      ..addJavaScriptChannel(
        _channel,
        onMessageReceived: (message) {
          if (_closed) return;
          final told = heard(message.message);
          told == null ? onGone('preview-too-large') : onMessage(told);
        },
      )
      ..setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (request) {
            if (followedLink(request.url) case final link? when _loaded) {
              call('follow', [link]);
              return .prevent;
            }
            return sealedNavigation(
              request.url,
              loaded: _loaded,
              inner: !request.isMainFrame,
            );
          },
          onPageFinished: (_) {
            _loaded = true;
            _early.forEach(_run);
            _early.clear();
          },
          onWebResourceError: (error) {
            if (!_closed && error.errorType == .webContentProcessTerminated) {
              onGone(switch (error.description) {
                'wayland' || 'preview-too-large' => error.description,
                _ => '',
              });
            }
          },
        ),
      );
    unawaited(_controller.loadHtmlString(document));
  }

  final _controller = openPage();
  final _early = <String>[];
  var _loaded = false;
  var _closed = false;

  @override
  void call(String name, List<Object?> arguments) {
    if (_closed) return;
    final given = arguments.map(_literal).join(',');
    final script = 'engine.$name($given);undefined';
    _loaded ? _run(script) : _early.add(script);
  }

  void _run(String script) => unawaited(_controller.runJavaScript(script));

  @override
  Future<bool> pressed() => wasPressed(_controller);

  @override
  Widget view(String label) => Semantics(
    label: label,
    child: WebViewWidget(controller: _controller),
  );

  @override
  void close() {
    _closed = true;
    _loaded = false;
    _early.clear();
    unawaited(endPage(_controller));
  }
}
