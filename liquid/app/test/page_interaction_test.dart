import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'core_kit.dart';
import 'focus_kit.dart' show chord, tap;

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

  const link = BridgeMarkKind.link;
  const url = 'https://example.org/a';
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
  testWidgets('punctuation left outside destination', (t) async {
    await kit.show(t, const [TextPart('')]);
    await place(t, 0, start);
    await typeIn(t, '$url.');
    await typeIn(t, ' ');
    expect(editorOf(t, 0).model.paras.first.marksAt(0)[link]?.url, url);
  });
  testWidgets('inline code remains unlinked', (t) async {
    await kit.show(t, const [TextPart('')]);
    await place(t, 0, start);
    await typeIn(t, '`curl $url');
    await typeIn(t, ' ');
    expect(editorOf(t, 0).model.paras.first.marksAt(6)[link], isNull);
    await typeIn(t, '-I`');
    final m = editorOf(t, 0).model.paras.first.marksAt(6);
    expect(m.keys, contains(BridgeMarkKind.code));
    expect(m[link]?.url, isNull);
  });
  testWidgets('closing code around an existing address removes its link', (
    t,
  ) async {
    await kit.show(t, const [TextPart('')]);
    await place(t, 0, start);
    await typeIn(t, 'curl $url(a)). ');
    final editor = editorOf(t, 0);
    expect(editor.model.paras.first.marksAt(5)[link]?.url, '$url(a)');
    editor.place(start);
    await typeIn(t, '`');
    editor.place(editor.model.end(0));
    await typeIn(t, '-I`');
    expect(editor.model.paras.first.marksAt(5).keys, [BridgeMarkKind.code]);
  });
  testWidgets('Find uncovers the Page', (t) async {
    await kit.show(t, const [TextPart('Page')]);
    await t.binding.setSurfaceSize(const Size(640, 480));
    await t.pumpAndSettle();
    await tap(t, find.byTooltip('Show sidebar'));
    expect(find.byKey(const Key('sidebar over')), findsOneWidget);
    await chord(t, .metaLeft, .keyF);
    await t.pumpAndSettle();
    expect(find.byKey(const Key('sidebar over')), findsNothing);
    expect(
      t
          .widget<TextField>(find.byKey(const Key('document find field')))
          .focusNode!
          .hasFocus,
      isTrue,
    );
  });
  testWidgets('drag state clears after crossing edge', (t) async {
    await kit.show(t, [TextPart('Line\n' * 100)]);
    final id = kit.views.first.id;
    final slot = find.byKey(ValueKey(id));
    final handle = find.byKey(Key('handle $id'));
    final scroll = Scrollable.of(t.element(slot));
    final top = t.getTopLeft(find.byWidget(scroll.widget)).dy;
    final mouse = await t.createGesture(kind: .mouse);
    await mouse.addPointer(location: t.getTopLeft(slot) + const Offset(55, 10));
    await t.pumpAndSettle();
    final center = t.getCenter(handle);
    await mouse.moveTo(center);
    await mouse.down(center);
    await mouse.moveBy(const Offset(0, 30));
    await t.pump();
    scroll.position.jumpTo(center.dy - top + 8);
    await t.pumpAndSettle();
    await mouse.up();
    await mouse.removePointer();
    scroll.position.jumpTo(0);
    await t.pumpAndSettle();
    expect(
      find.descendant(
        of: slot,
        matching: find.byWidgetPredicate(
          (w) => w is Opacity && w.opacity == 0.4,
        ),
      ),
      findsNothing,
    );
  });
}
