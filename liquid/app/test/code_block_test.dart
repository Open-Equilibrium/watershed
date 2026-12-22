import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final code = inside(find.byType(CodeBlock), find.byKey(const Key('code')));
  TextField codeField(WidgetTester tester) => tester.widget<TextField>(code);

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];
  String codeOf(int index) =>
      kit.fake.texts[kit.fake.views[kit.page]![index].block]!;

  TextEditingValue valueOf(String text, [int? offset]) => TextEditingValue(
    text: text,
    selection: TextSelection.collapsed(offset: offset ?? text.length),
  );

  Future<void> input(WidgetTester tester, TextEditingValue value) async {
    tester.testTextInput.updateEditingValue(value);
    await tester.pumpAndSettle();
  }

  Future<void> caretInCode(WidgetTester tester, int offset) async {
    await tester.tap(code);
    await tester.pump();
    codeField(tester).controller!.selection = TextSelection.collapsed(
      offset: offset,
    );
    await tester.pump();
  }

  testWidgets('⏎ keeps the indentation; ⇥ and ⇧⇥ indent lines', (tester) async {
    await kit.show(tester, [const CodePart('if (total) {\n  return 0;')]);
    await caretInCode(tester, 24);

    await key(tester, LogicalKeyboardKey.enter);
    expect(codeOf(0), 'if (total) {\n  return 0;\n  ');
    await input(tester, valueOf('if (total) {\n  return 0;\n  }', 28));
    expect(codeOf(0), 'if (total) {\n  return 0;\n  }');

    codeField(tester).controller!.selection = const TextSelection(
      baseOffset: 16,
      extentOffset: 28,
    );
    await tester.pump();
    await key(tester, LogicalKeyboardKey.tab);
    expect(codeOf(0), 'if (total) {\n    return 0;\n    }');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await key(tester, LogicalKeyboardKey.tab);
    await key(tester, LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    expect(codeOf(0), 'if (total) {\nreturn 0;\n}');
    expect(codeField(tester).focusNode!.hasFocus, isTrue, reason: 'no move');
  });

  testWidgets('a caret move keeps the colored code, and new text or another '
      'language colors it again', (tester) async {
    await kit.show(tester, [const CodePart('let x = 1;')]);
    await caretInCode(tester, 0);
    TextSpan colored() =>
        codeField(tester).controller!
            .buildTextSpan(context: tester.element(code), withComposing: false);
    final plain = colored();
    await caretInCode(tester, 4);
    expect(colored(), same(plain));

    await input(tester, valueOf('let xy = 1;', 6));
    final typed = colored();
    expect(typed.toPlainText(), 'let xy = 1;');
    expect(typed.children, hasLength(1));

    await tap(tester, find.text('Plain text'));
    await typeInto(tester, find.byKey(const Key('language search')), 'rust');
    await key(tester, LogicalKeyboardKey.enter);
    expect(colored().children!.length, greaterThan(1));
  });

  testWidgets('the language picker filters and sets it', (tester) async {
    await kit.show(tester, [const CodePart('let x = 1;')]);
    await tap(tester, find.text('Plain text'));
    await typeInto(tester, find.byKey(const Key('language search')), 'type');
    expectOne(find.text('TypeScript'));
    expectNone(find.text('Rust'));
    await key(tester, LogicalKeyboardKey.enter);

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
      await key(tester, LogicalKeyboardKey.arrowRight);
      expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.code]);

      await key(tester, LogicalKeyboardKey.arrowDown);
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
    await key(tester, LogicalKeyboardKey.backspace);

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
      kit.fake.deferReads(BridgeQueryKind.section);
      await key(tester, LogicalKeyboardKey.backspace);
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.pump();
      for (final read in [...kit.fake.deferred!]) {
        read.complete();
      }
      await tester.pumpAndSettle();
      expect(kit.applied(BridgeMutationKind.turnIntoText), hasLength(1));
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

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      for (var frame = 0; frame < 5; frame++) {
        await tester.pump();
        expect(page.pixels, before, reason: 'frame $frame');
      }

      expect(codeField(tester).focusNode!.hasFocus, isTrue);
    },
  );

  testWidgets('a caret at either end of a Code Block taller than the viewport '
      'stays in view', (tester) async {
    await kit.show(tester, [
      CodePart([for (var line = 0; line < 60; line++) 'line $line'].join('\n')),
    ]);
    await kit.expectCaretInViewAtBothEnds(tester, code, BridgeBlockKind.code);
  });
}
