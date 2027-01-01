import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'core_kit.dart';
import 'mac_input.dart';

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

  testWidgets('Backspace restores slash choices after a typo', (tester) async {
    await kit.show(tester, const [TextPart('')]);
    await tapAndPump(tester, section(0));
    await typeIn(tester, '/');
    await typeIn(tester, 'tablx');
    await key(tester, .backspace);
    await key(tester, .enter);
    await key(tester, .enter);
    expect(kinds(), [BridgeBlockKind.database, BridgeBlockKind.section]);
  });

  testWidgets('typing during an image upload keeps the Section', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart(''), TextPart('After')]);
    await tapAndPump(tester, section(0));
    final waiting = kit.core.holds['add_bytes'] = Completer<void>();
    readClipboard = () async => Pasted(image: .fromList([137, 80]));
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
    expect(kit.core.calls.any((call) => call.name == 'add_bytes'), isTrue);
    await (macOf(tester)..hear()).type('Draft');
    await tester.pump();
    waiting.complete();
    await tester.pumpAndSettle();
    expect(kinds(), contains(BridgeBlockKind.media));
    expect(kit.texts, contains('Draft'));
  });

  final ways = <String, (BridgeBlockKind, Future<void> Function(WidgetTester))>{
    '/table': (
      .database,
      (tester) async {
        await slash(tester, 'table');
        await key(tester, .enter);
      },
    ),
    '/calc': (.calculation, (tester) => slash(tester, 'calc')),
    'a pasted Table': (
      .database,
      (tester) => paste(
        tester,
        const Pasted(text: 'Name\tAmount\nAster\t415\nBirch\t20\n'),
      ),
    ),
    'a pasted picture': (
      .media,
      (tester) => paste(tester, Pasted(image: .fromList([137, 80]))),
    ),
  };

  for (final MapEntry(key: way, value: (kind, add)) in ways.entries) {
    testWidgets('$way replaces a blank Section in one Undo', (tester) async {
      await kit.show(tester, const [TextPart('After')]);
      kit.change(mutation(.addSection, page: kit.page, text: ''));
      await tester.pumpAndSettle();
      await tapAndPump(tester, section(0));
      await add(tester);
      expect(kinds(), [kind, BridgeBlockKind.section]);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(kit.core.sectionsOf(kit.page), [
        [''],
        ['After'],
      ]);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(kit.core.sectionsOf(kit.page), [
        ['After'],
      ]);
    });

    for (final (place: at, :parts) in const [
      (place: 'the first line of a blank Page', parts: <Part>[]),
      (place: 'the empty line of a Section', parts: [TextPart('')]),
    ]) {
      testWidgets('$way adds its Block on $at', (tester) async {
        await kit.show(tester, parts);
        await tapAndPump(tester, section(0));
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
}
