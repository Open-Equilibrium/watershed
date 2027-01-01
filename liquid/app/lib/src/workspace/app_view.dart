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

final class AppOpening(final AppView app) {
  Object? number;
  int events = 0;
  int ran = 0;
  int drew = 0;
  var shown = false;
  final _ticking = <int>{};

  bool get current => identical(this, app.opening);

  Map<String, Object?> get done => {'ran': ran, 'drew': drew};

  void send(int handler, Map<String, Object?> value, {bool interval = false}) {
    if (app._closed || !current) return;
    if (interval && !_ticking.add(handler)) return;
    unawaited(
      app._workspace
          .sendAppEvent(
            view: app.view,
            handlerId: handler,
            value: jsonEncode({
              ...value,
              'opened': number,
              if (interval) 'interval': true,
            }),
          )
          .catchError((Object error) {
            if (current) app.fail('$error');
          })
          .whenComplete(() => interval && _ticking.remove(handler)),
    );
  }
}

class AppView(
  final LiquidWorkspace _workspace, {
  required final String page,
  required final String block,
  required final void Function(String message) refused,
  final ValueChanged<String>? openRow,
  final Set<VoidCallback>? recent,
}) extends ChangeNotifier {
  static int _opened = 0;

  int view = _opened++;

  Map<String, Object?>? tree;
  var _sent = AppTree();
  String? error;
  StreamSubscription<BridgeAppView>? _stream;
  int _received = 0;
  var _closed = false;
  late var opening = AppOpening(this);
  AppOpening? pictured;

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

  void startAgain() {
    unawaited(_stream?.cancel());
    unawaited(_workspace.closeAppView(view: view));
    view = _opened++;
    _stream = null;
    _received = 0;
    _sent = AppTree();
    opening = AppOpening(this);
    tree = pictured = error = null;
    notifyListeners();
    open();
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
      final number = (next['css'] as Map<String, Object?>?)?['opened'];
      if ((opening.number ??= number) != number) {
        opening = AppOpening(this)..number = number;
      }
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
    tree = pictured = null;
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
