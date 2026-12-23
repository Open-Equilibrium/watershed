import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show mutation;

import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  List<BridgeView> views() => kit.core.viewsOf(kit.page);

  List<BridgeBlockKind> kinds() => [for (final view in views()) view.kind];

  Future<void> paste(WidgetTester tester, Pasted pasted) async {
    readClipboard = () async => pasted;
    await tester.sendKeyDownEvent(.metaLeft);
    await key(tester, .keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> slash(WidgetTester tester, String name) async {
    await typeIn(tester, '/');
    await typeIn(tester, name);
    await key(tester, .enter);
  }

  final ways = <String, (BridgeBlockKind, Future<void> Function(WidgetTester))>{
    '/table': (
      .database,
      (tester) async {
        await slash(tester, 'table');
        await key(tester, .enter);
      },
    ),
    '/calc': (.calculation, (tester) => slash(tester, 'calc')),
    'a pasted picture': (
      .media,
      (tester) => paste(tester, Pasted(image: Uint8List.fromList([137, 80]))),
    ),
  };

  for (final MapEntry(key: way, value: (kind, add)) in ways.entries) {
    for (final (place: at, :parts) in const [
      (place: 'the first line of a blank Page', parts: <Part>[]),
      (place: 'the empty line of a Section', parts: [TextPart('')]),
    ]) {
      testWidgets('$way adds its Block on $at', (tester) async {
        await kit.show(tester, parts);
        await tester.tap(section(0));
        await tester.pump();
        await add(tester);
        expect(kinds(), [kind, BridgeBlockKind.section]);
        expect(kit.core.sectionsOf(kit.page), [
          [''],
        ]);
      });
    }

    testWidgets('$way on an empty line splits the Section there', (
      tester,
    ) async {
      await kit.show(tester, const [TextPart('Plan\n\nIdeas')]);
      await place(tester, 0, (para: 1, offset: 0));
      await add(tester);
      expect(kinds(), [BridgeBlockKind.section, kind, BridgeBlockKind.section]);
      expect(kit.core.sectionsOf(kit.page), [
        ['Plan'],
        ['Ideas'],
      ]);
    });
  }

  for (final text in ['', 'Plan\n\nIdeas']) {
    testWidgets('a copied Table pastes below the Section "$text"', (
      tester,
    ) async {
      await kit.show(tester, [TextPart(text)]);
      final table = kit.core.now(
        (bridge) => bridge.apply(
          mutation: mutation(
            .createTable,
            area: kit.core.areas.first.id,
            text: 'Costs',
          ),
        ),
      );
      kit.workspace.copiedView = (
        text: 'Costs',
        change: 1,
        table: table.block!,
        title: 'Costs',
        tabs: const [],
      );
      await place(tester, 0, (para: text.isEmpty ? 0 : 1, offset: 0));
      await paste(tester, const Pasted(text: 'Costs', change: 1));
      expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.database]);
      expect(views().last.block, isNot(table.block));
      expect(kit.core.sectionsOf(kit.page), [text.split('\n')]);
    });
  }

  testWidgets('a pasted Markdown table fills the empty line as text', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('')]);
    await place(tester, 0, (para: 0, offset: 0));
    await paste(tester, const Pasted(text: '| City |\n| --- |\n| Porto |'));
    expect(kinds(), [BridgeBlockKind.section]);
    expect(kit.texts, ['| City |', '| --- |', '| Porto |']);
  });
}
