import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_text.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final code = inside(find.byType(CodeBlock), find.byKey(const Key('code')));

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];
  String codeOf(int index) =>
      kit.fake.texts[kit.fake.views[kit.page]![index].block]!;

  TextEditingValue valueOf(String text, [int? offset]) => TextEditingValue(
    text: text,
    selection: .collapsed(offset: offset ?? text.length),
  );

  Future<void> input(WidgetTester tester, TextEditingValue value) async {
    tester.testTextInput.updateEditingValue(value);
    await tester.pumpAndSettle();
  }

  Future<void> caretInCode(WidgetTester tester, int offset) async {
    await tester.tap(code);
    await tester.pump();
    codeIn(tester, code).selection = .collapsed(offset: offset);
    await tester.pump();
  }

  testWidgets('⏎ keeps the indentation; ⇥ and ⇧⇥ indent lines', (tester) async {
    await kit.show(tester, [const CodePart('if (total) {\n  return 0;')]);
    await caretInCode(tester, 24);

    await key(tester, .enter);
    expect(codeOf(0), 'if (total) {\n  return 0;\n  ');
    await input(tester, valueOf('if (total) {\n  return 0;\n  }', 28));
    expect(codeOf(0), 'if (total) {\n  return 0;\n  }');

    codeIn(tester, code).selection = const TextSelection(
      baseOffset: 16,
      extentOffset: 28,
    );
    await tester.pump();
    await key(tester, .tab);
    expect(codeOf(0), 'if (total) {\n    return 0;\n    }');
    await tester.sendKeyDownEvent(.shiftLeft);
    await key(tester, .tab);
    await key(tester, .tab);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(codeOf(0), 'if (total) {\nreturn 0;\n}');
    expect(
      linesIn(tester, code).widget.focusNode.hasFocus,
      isTrue,
      reason: 'no move',
    );
  });

  testWidgets('a caret move keeps the colored code, and new text or another '
      'language colors it again', (tester) async {
    await kit.show(tester, [const CodePart('let x = 1;\nlet y = 2;')]);
    await caretInCode(tester, 0);
    LineText line(int at) => tester
        .widgetList<LineText>(inside(code, find.byType(LineText)))
        .toList()[at];
    final first = line(0);
    await caretInCode(tester, 4);
    expect(line(0), same(first));
    final field = linesIn(tester, code);
    final laidOut = field.linesLaidOut;

    await input(tester, valueOf('let xy = 1;\nlet y = 2;', 6));
    expect(line(0).map.text, 'let xy = 1;');
    expect(
      line(0).map.span(const TextStyle(), (_, _) {}).children,
      hasLength(1),
    );
    expect(field.linesLaidOut, laidOut + 1, reason: 'only the line typed in');

    await tap(tester, find.text('Plain text'));
    await typeInto(tester, find.byKey(const Key('language search')), 'rust');
    await key(tester, .enter);
    for (final at in [0, 1]) {
      final shown = line(at).map.span(const TextStyle(), (_, _) {}).children!;
      expect(shown.length, greaterThan(1));
    }
  });

  testWidgets('the language picker filters and sets it', (tester) async {
    await kit.show(tester, [const CodePart('let x = 1;')]);
    await tap(tester, find.text('Plain text'));
    await typeInto(tester, find.byKey(const Key('language search')), 'type');
    expectOne(find.text('TypeScript'));
    expectNone(find.text('Rust'));
    await key(tester, .enter);

    final block = kit.fake.views[kit.page]![0].block;
    expect(kit.fake.languages[block], 'typescript');
    expectNone(find.byKey(const Key('language search')));
    expect(find.text('TypeScript'), findsOneWidget, reason: 'in the header');
  });

  testWidgets('the header always names the language and copies the code '
      'from its options', (tester) async {
    String? copied;
    final original = writeClipboard;
    writeClipboard = (text) async => copied = text;
    addTearDown(() => writeClipboard = original);
    await kit.show(tester, [const CodePart('let x = 1;')]);

    expectOne(find.text('Plain text'));
    expectOne(find.text('· snippet, never runs'));
    expectNone(find.text('Copy'));
    await tap(
      tester,
      inside(
        find.byKey(const Key('code options')),
        find.byTooltip('More actions'),
      ),
    );
    await tap(tester, find.text('Copy'));
    expect(copied, 'let x = 1;');
  });

  testWidgets(
    '↓ on the last line of a Code Block that ends the Page adds a Section',
    (tester) async {
      await kit.show(tester, [const TextPart('Intro'), const CodePart('a\nb')]);
      await caretInCode(tester, 3);
      await key(tester, .arrowRight);
      expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.code]);

      await key(tester, .arrowDown);
      expect(kinds(), [
        BridgeBlockKind.section,
        BridgeBlockKind.code,
        BridgeBlockKind.section,
      ]);
      expect(codeOf(1), 'a\nb');
      expect(kit.fake.sectionsOf(kit.page).last, ['']);
      expect(editorOf(tester, 1).focus.hasFocus, isTrue);
    },
  );

  testWidgets('⌫ in an empty Code Block makes a Section again, joined to the '
      'one above', (tester) async {
    await kit.show(tester, [const TextPart('Intro'), const CodePart('')]);
    await caretInCode(tester, 0);
    await key(tester, .backspace);

    expect(kinds(), [BridgeBlockKind.section]);
    expect(kit.fake.sectionsOf(kit.page), [
      ['Intro', ''],
    ]);
    expectNone(find.byType(CodeBlock));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
  });

  testWidgets(
    'a click while the Section above is read still makes the Code Block a Section',
    (tester) async {
      await kit.show(tester, [const TextPart('Intro'), const CodePart('')]);
      await caretInCode(tester, 0);
      kit.fake.deferReads(.section);
      await key(tester, .backspace);
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.pump();
      for (final read in [...kit.fake.deferred!]) {
        read.complete();
      }
      await tester.pumpAndSettle();
      expect(kit.applied(.turnIntoText), hasLength(1));
      expectNone(find.byType(CodeBlock));
    },
  );

  testWidgets(
    '↓ from the title to a visible Code Block focuses it and the Page '
    'stays where it is',
    (tester) async {
      await kit.show(tester, [
        const TablePart([]),
        const CodePart('x = 1'),
        for (var table = 0; table < 120; table++) const TablePart([]),
      ]);
      final page = Scrollable.of(
        tester.element(find.byKey(const Key('page-title'))),
      ).position;
      await tap(tester, find.byKey(const Key('page-title')));
      final before = page.pixels;

      await tester.sendKeyEvent(.arrowDown);
      for (var frame = 0; frame < 5; frame++) {
        await tester.pump();
        expect(page.pixels, before, reason: 'frame $frame');
      }

      expect(linesIn(tester, code).widget.focusNode.hasFocus, isTrue);
    },
  );

  testWidgets('a caret at either end of a Code Block taller than the viewport '
      'stays in view', (tester) async {
    await kit.show(tester, [
      CodePart([for (var line = 0; line < 60; line++) 'line $line'].join('\n')),
    ]);
    await kit.expectCaretInViewAtBothEnds(tester, code, .code);
  });

  testWidgets('a key in a long Code Block lays out a bounded number of lines', (
    tester,
  ) async {
    await kit.show(tester, [
      CodePart(
        [for (var line = 0; line < 5000; line++) 'let v$line = $line;']
            .join('\n'),
      ),
    ]);
    await tester.tap(code);
    await tester.pumpAndSettle();
    expect(linesIn(tester, code).linesLaidOut, lessThan(200));
    for (final line in [3, 4990]) {
      expect(await linesLaidOutByKey(tester, code, line, 'a'), lessThan(4));
      expect(await linesLaidOutByKey(tester, code, line, '/*'), lessThan(80));
    }
  });
}
