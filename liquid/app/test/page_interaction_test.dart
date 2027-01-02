import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'core_kit.dart';
import 'focus_kit.dart' show chord;

void main() {
  final kit = CoreKit();
  var board = const Pasted();
  setUp(() {
    readClipboard = () async => board;
  });
  const start = (para: 0, offset: 0);
  Future<void> paste(WidgetTester t) async {
    await chord(t, .metaLeft, .keyV);
    await t.pumpAndSettle();
  }

  testWidgets('nested deletion keeps bold', (t) async {
    await kit.show(t, const [TextPart('')]);
    board = const Pasted(text: 'old', html: '<del><s><b>old</b></s></del>');
    await place(t, 0, start);
    await paste(t);
    expect(
      editorOf(t, 0).model.paras.first.marksAt(1).keys,
      unorderedEquals([BridgeMarkKind.bold, BridgeMarkKind.strike]),
    );
  });
}
