import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/page_views.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final code = find.descendant(
    of: find.byType(CodeBlock),
    matching: find.byKey(const Key('code')),
  );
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

  testWidgets('the language picker filters and sets it', (tester) async {
    await kit.show(tester, [const CodePart('let x = 1;')]);
    await tester.tap(find.text('Plain text'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('language search')), 'type');
    await tester.pumpAndSettle();
    expect(find.text('TypeScript'), findsOneWidget);
    expect(find.text('Rust'), findsNothing);
    await key(tester, LogicalKeyboardKey.enter);

    final block = kit.fake.views[kit.page]![0].block;
    expect(kit.fake.languages[block], 'typescript');
    expect(find.byKey(const Key('language search')), findsNothing);
    expect(find.text('TypeScript'), findsOneWidget, reason: 'in the header');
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
    expect(find.byType(CodeBlock), findsNothing);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
  });

  testWidgets(
    'a click while the Section above is read cancels a ⌫ that makes the Code Block a Section',
    (tester) async {
      await kit.show(tester, [const TextPart('Intro'), const CodePart('')]);
      await caretInCode(tester, 0);
      kit.fake.deferredKinds = {BridgeQueryKind.section};
      kit.fake.deferred = [];
      await key(tester, LogicalKeyboardKey.backspace);
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.pump();
      for (final read in [...kit.fake.deferred!]) {
        read.complete();
      }
      await tester.pumpAndSettle();
      expect(kit.applied(BridgeMutationKind.turnIntoText), isEmpty);
      expect(find.byType(CodeBlock), findsOneWidget);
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
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.pumpAndSettle();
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
    final views = kit.workspace.currentPage.value!;
    final view = views.at(0)!.id;
    bool visible() {
      final field = find.descendant(
        of: code,
        matching: find.byType(EditableText),
      );
      final editable = tester.state<EditableTextState>(field).renderEditable;
      final at = tester
          .widget<EditableText>(field)
          .controller
          .selection
          .extentOffset;
      final local = editable.getLocalRectForCaret(TextPosition(offset: at));
      final shown = Rect.fromPoints(
        editable.localToGlobal(local.topLeft),
        editable.localToGlobal(local.bottomRight),
      );
      final bounds = tester.getRect(
        find.byWidgetPredicate(
          (widget) => widget is CustomScrollView && widget.controller != null,
        ),
      );
      return shown.top >= bounds.top && shown.bottom <= bounds.bottom;
    }

    views.moveCaret(Caret(view, caretEnd, kind: BridgeBlockKind.code));
    await tester.pumpAndSettle();
    expect(visible(), isTrue);
    views.moveCaret(Caret(view, 0, kind: BridgeBlockKind.code));
    await tester.pumpAndSettle();
    expect(visible(), isTrue);
  });
}
