import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import '../../rust/api/replica.dart';
import '../../rust/api/workspace.dart';

base class RenderLink implements LiquidWorkspace {
  RenderLink(Stream<String> lines, this._ask) {
    lines.listen(heard, onDone: _ended);
  }

  final void Function(String line) _ask;
  final given = Queue<Uint8List>();
  final _files = Completer<String>();
  final _fonts = Queue<Completer<String>>();
  final _views = StreamController<BridgeAppView>();

  void heard(String line) {
    final said = jsonDecode(line) as Map<String, Object?>;
    final text = said['text']! as String;
    if (said['kind'] == 'file') return given.add(base64Decode(text));
    if (said['kind'] == 'files') return _files.complete(text);
    if (said['kind'] == 'fonts') return _fonts.removeFirst().complete(text);
    final kind = BridgeAppViewKind.values.byName(said['kind']! as String);
    _views.add(BridgeAppView(kind: kind, text: text));
  }

  void _ended() {
    const gone = 'Liquid closed the App.';
    if (!_files.isCompleted) return _files.completeError(gone);
    _views.add(
      const BridgeAppView(kind: BridgeAppViewKind.crashed, text: gone),
    );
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
  }) async => _ask('[$handlerId,$value]');

  @override
  Future<String> appFiles({required String page, required String block}) =>
      _files.future;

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
