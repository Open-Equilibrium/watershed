import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';

import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import '../theme/tokens.g.dart';

typedef AppSend = void Function(int handler, Object? value);

int? handlerOf(Map<String, Object?> props, String name) {
  final handler = props[name];
  return handler is Map ? handler['handler'] as int? : null;
}

Color toneOf(WsPalette ws, Object? name, Color fallback) => switch (name) {
  'text' => ws.text,
  'textMuted' => ws.textMuted,
  'accent' => ws.accent,
  'success' => ws.success,
  'warning' => ws.warning,
  'danger' => ws.danger,
  'data1' => ws.data1,
  'data2' => ws.data2,
  'data3' => ws.data3,
  _ => fallback,
};

TextStyle appType(
  double size,
  double line, {
  Color? color,
  FontWeight? weight,
  List<FontFeature>? features,
}) => TextStyle(
  fontSize: size,
  height: line / size,
  color: color,
  fontWeight: weight,
  fontFeatures: features,
);

class AppView extends ChangeNotifier {
  AppView(
    this._workspace, {
    required this.page,
    required this.block,
    required this.refused,
  }) : view = _opened++;

  static int _opened = 0;

  final LiquidWorkspace _workspace;
  final String page;
  final String block;
  final void Function(String message) refused;
  final int view;

  Map<String, Object?>? tree;
  String? error;
  StreamSubscription<BridgeAppView>? _stream;
  int _received = 0;
  var _closed = false;
  int events = 0;
  int ran = 0;
  void Function(Map<String, Object?> frame)? onFrame;

  Future<Map<String, Object?>> files() async {
    final text = await _workspace.appFiles(page: page, block: block);
    final app = jsonDecode(text) as Map<String, Object?>;
    return app['files']! as Map<String, Object?>;
  }

  Future<BridgeAppFonts> fonts(List<String> files, List<String> held) =>
      _workspace.appFonts(page: page, block: block, files: files, held: held);

  void open() {
    _stream ??= _workspace
        .openAppView(view: view, page: page, block: block)
        .listen(_arrived, onError: _failed);
  }

  void send(int handler, Object? value) {
    if (_closed) return;
    unawaited(
      _workspace
          .sendAppEvent(
            view: view,
            handlerId: handler,
            value: jsonEncode(value),
          )
          .catchError((Object error) => fail('$error')),
    );
  }

  void _arrived(BridgeAppView event) {
    _received++;
    unawaited(_workspace.confirmAppView(view: view, applied: _received));
    switch (event.kind) {
      case BridgeAppViewKind.tree:
        final sent = jsonDecode(event.text) as Map<String, Object?>;
        final framed = sent['type'] == 'frame';
        if (framed ? sent['tree'] : sent case final Map<String, Object?> next) {
          if (next['css'] case {'turn': null}) ran = 0;
          tree = next;
          error = null;
          notifyListeners();
        }
        if (framed) onFrame?.call(sent);
      case BridgeAppViewKind.refused when tree != null:
        refused(event.text);
      case BridgeAppViewKind.refused || BridgeAppViewKind.crashed:
        fail(event.text);
    }
  }

  void _failed(Object failure) {
    _received++;
    unawaited(_workspace.confirmAppView(view: view, applied: _received));
    fail('$failure');
  }

  void fail(String message) {
    if (_closed) return;
    tree = null;
    error = message;
    notifyListeners();
  }

  @override
  void dispose() {
    _closed = true;
    unawaited(_stream?.cancel());
    unawaited(_workspace.closeAppView(view: view));
    super.dispose();
  }
}
