import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';

import '../../rust/api/replica.dart';
import '../../rust/api/workspace.dart';

const _rounds = 8;

base class RenderLink(
  Stream<String> lines,
  final void Function(String line) _ask,
) implements LiquidWorkspace {
  this {
    lines.listen(heard, onDone: _ended);
  }

  final given = Queue<Uint8List>();
  final _pictures = Queue<Completer<String>>();
  final _fonts = Queue<Completer<String>>();
  final _views = StreamController<BridgeAppView>();
  int _sent = 0;

  void heard(String line) {
    final said = jsonDecode(line) as Map<String, Object?>;
    final text = said['text']! as String;
    if (said['kind'] == 'file') return given.add(base64Decode(text));
    if (said['kind'] == 'picture') {
      return _pictures.removeFirst().complete(text);
    }
    if (said['kind'] == 'fonts') return _fonts.removeFirst().complete(text);
    final kind = BridgeAppViewKind.values.byName(said['kind']! as String);
    _views.add(BridgeAppView(kind: kind, text: text));
  }

  void _ended() {
    const gone = 'Liquid closed the App.';
    for (final waiting in [_fonts, _pictures]) {
      for (final answer in waiting) {
        answer.completeError(gone);
      }
      waiting.clear();
    }
    _views.add(const BridgeAppView(kind: .crashed, text: gone));
  }

  @override
  Stream<BridgeAppView> openAppView({
    required int view,
    required String page,
    required String block,
    String? role,
  }) => _views.stream;

  @override
  Future<void> sendAppEvent({
    required int view,
    required int handlerId,
    required String value,
  }) async {
    _sent++;
    _ask('[$handlerId,$value]');
  }

  Future<void> answered() async {
    for (var round = 0; round < _rounds; round++) {
      final sent = _sent;
      await appFonts(page: '', block: '', files: const [], held: const []);
      await WidgetsBinding.instance.endOfFrame;
      if (sent == _sent) return;
    }
  }

  @override
  Future<BridgeAppPicture?> appPicture({
    required String page,
    required String block,
    required String path,
  }) async {
    final answer = Completer<String>();
    _pictures.add(answer);
    final asked = {'op': 'picture', 'file': path};
    _ask('[0,${jsonEncode(asked)}]');
    return switch (jsonDecode(await answer.future)) {
      {
        'bytes': final String bytes,
        'width': final int width,
        'height': final int height,
      } =>
        .new(bytes: base64Decode(bytes), width: width, height: height),
      _ => null,
    };
  }

  @override
  Future<BridgeAppFonts> appFonts({
    required String page,
    required String block,
    required List<String> files,
    required List<String> held,
  }) async {
    final answer = Completer<String>();
    _fonts.add(answer);
    final asked = {'op': 'fonts', 'files': files, 'held': held};
    _ask('[0,${jsonEncode(asked)}]');
    final family = jsonDecode(await answer.future) as Map<String, Object?>;
    return BridgeAppFonts(
      key: family['key']! as String,
      fonts: [
        for (final font in family['fonts']! as List) base64Decode('$font'),
      ],
    );
  }

  @override
  Future<void> confirmAppView({
    required int view,
    required int applied,
  }) async {}

  @override
  Future<void> closeAppView({required int view}) async {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
