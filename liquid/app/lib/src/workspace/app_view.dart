import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';

import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import 'app_tree.dart';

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

class AppView(
  final LiquidWorkspace _workspace, {
  required final String page,
  required final String block,
  required final void Function(String message) refused,
}) extends ChangeNotifier {
  this : view = _opened++;

  static int _opened = 0;

  final int view;

  Map<String, Object?>? tree;
  final _sent = AppTree();
  String? error;
  StreamSubscription<BridgeAppView>? _stream;
  int _received = 0;
  var _closed = false;
  int events = 0;
  int ran = 0;
  int drew = 0;

  Map<String, Object?> get done => {'ran': ran, 'drew': drew};

  void Function(Map<String, Object?> frame)? onFrame;

  Future<BridgeAppPicture?> picture(String path) =>
      _workspace.appPicture(page: page, block: block, path: path);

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
      case .tree:
        try {
          _taken(event.text);
        } on Object catch (error) {
          fail('Liquid cannot draw this App: $error');
        }
      case .refused when tree != null:
        refused(event.text);
      case .refused || .crashed:
        fail(event.text);
    }
  }

  void _taken(String text) {
    final sent = jsonDecode(text) as Map<String, Object?>;
    final framed = sent['type'] == 'frame';
    if (framed ? sent['tree'] : sent case final Map<String, Object?> next) {
      if (next['css'] case {'turn': null}) ran = drew = 0;
      tree = _sent.take(next);
      error = null;
      notifyListeners();
    }
    if (framed) onFrame?.call(sent);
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
