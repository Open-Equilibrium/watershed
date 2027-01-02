import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'core_kit.dart';
import 'page_clipboard.dart';
import 'focus_kit.dart' show chord;

void main() {
  final kit = CoreKit();
  var board = const Pasted();
  setUp(() {
    pageClipboard((value) => board = value);
    readClipboard = () async => board;
  });
  const start = (para: 0, offset: 0);
  Future<void> copy(WidgetTester t, int end) async {
    await place(t, 0, start);
    editorOf(t, 0).select(start, (para: 0, offset: end));
    await chord(t, .metaLeft, .keyC);
    await t.pumpAndSettle();
  }

  Future<void> paste(WidgetTester t) async {
    await chord(t, .metaLeft, .keyV);
    await t.pumpAndSettle();
  }

  const link = BridgeMarkKind.link;
  const url = 'https://example.org/a';
  testWidgets('foreign plain Shift paste drops previous destination', (
    t,
  ) async {
    await kit.show(t, const [TextPart('Plan x'), TextPart('Y')]);
    await place(t, 0, start);
    editorOf(t, 0)
      ..select(start, (para: 0, offset: 4))
      ..paste(url);
    await copy(t, 4);
    board = const Pasted(text: 'Plan', change: 2);
    await place(t, 1, start);
    await t.sendKeyDownEvent(.shiftLeft);
    await paste(t);
    await t.sendKeyUpEvent(.shiftLeft);
    expect(editorOf(t, 1).model.paras.first.marksAt(0)[link]?.url, isNull);
  });
  testWidgets('plain URL pasted onto selection keeps label', (t) async {
    await kit.show(t, const [TextPart('$url more'), TextPart('Label')]);
    await copy(t, url.length);
    await place(t, 1, start);
    editorOf(t, 1).select(start, (para: 0, offset: 5));
    await paste(t);
    expect(kit.core.textsOf(kit.page).last, 'Label');
    expect(editorOf(t, 1).model.paras.first.marksAt(0)[link]?.url, url);
  });
  testWidgets('tabbed paragraphs remain text', (t) async {
    await kit.show(t, const [TextPart('A\tB\nC\tD'), TextPart('After')]);
    await place(t, 0, start);
    editorOf(t, 0).select(start, (para: 1, offset: 3));
    await chord(t, .metaLeft, .keyC);
    await t.pumpAndSettle();
    await place(t, 1, start);
    await paste(t);
    expect(kit.views.map((v) => v.kind.name), everyElement('section'));
  });
  for (final mode in [
    'intervening plain copy',
    'intervening rich copy',
    'unknown change',
    'later copy',
  ]) {
    testWidgets('private destination expires on $mode', (t) async {
      await kit.show(t, const [TextPart('Plan x'), TextPart('Y')]);
      await place(t, 0, start);
      editorOf(t, 0)
        ..select(start, (para: 0, offset: 4))
        ..paste(url);
      if (mode != 'later copy') {
        pageClipboard((value) {
          board = switch (mode) {
            'unknown change' => Pasted(text: value.text, copyId: value.copyId),
            'intervening plain copy' => Pasted(text: value.text, change: 2),
            _ => Pasted(text: value.text, html: '<b>Plan</b>', change: 2),
          };
        });
        readClipboard = () async => board;
      }
      await copy(t, 4);
      if (mode == 'later copy') {
        board = Pasted(text: board.text, copyId: board.copyId, change: 2);
      }
      await place(t, 1, start);
      await paste(t);
      final line = editorOf(t, 1).model.paras.first;
      expect(line.text, 'PlanY');
      expect(line.marksAt(0)[link], isNull);
      if (mode == 'intervening rich copy') {
        expect(line.marksAt(0).keys, contains(BridgeMarkKind.bold));
      }
    });
  }
  testWidgets('checkbox state preserved for other apps', (t) async {
    await kit.show(t, const [TextPart('Send\nCall\nOne\nTwo\nMore')]);
    await place(t, 0, start);
    final editor = editorOf(t, 0);
    editor.model
      ..restyle(0, .done)
      ..restyle(1, .todo)
      ..restyle(2, .numbered)
      ..restyle(3, .numbered)
      ..restyle(4, .bullet);
    await t.pumpAndSettle();
    editor.selectAll();
    await chord(t, .metaLeft, .keyC);
    expect(board.text, '- [x] Send\n- [ ] Call\n1. One\n2. Two\n• More');
  });

  testWidgets('list paste returns to the top level after a child', (t) async {
    await kit.show(t, const [TextPart('Parent\nChild\nPeer'), TextPart('')]);
    await place(t, 0, start);
    final source = editorOf(t, 0);
    for (var i = 0; i < 3; i++) {
      source.model.restyle(i, .bullet);
    }
    source.model.indentTo(1, 1);
    await t.pumpAndSettle();
    source.selectAll();
    await chord(t, .metaLeft, .keyC);
    await t.pumpAndSettle();
    await place(t, 1, start);
    await paste(t);
    final lines = kit.core
        .ask(.section, page: kit.page, block: kit.views.last.block)
        .section;
    expect(lines.take(3).map((line) => line.runs.single.text), [
      'Parent',
      'Child',
      'Peer',
    ]);
    expect(lines.take(3).map((line) => line.indent), [0, 1, 0]);
  });
}
