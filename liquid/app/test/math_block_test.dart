import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/math_block.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/text_edit.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();
  final source = find.byKey(const Key('math source'));

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];
  String latexOf(int index) =>
      kit.fake.texts[kit.fake.views[kit.page]![index].block]!;

  Future<void> type(WidgetTester tester, String text) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> turnIntoMath(WidgetTester tester, int view) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.turnIntoMath,
        page: kit.page,
        view: kit.fake.views[kit.page]![view].id,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> math(WidgetTester tester, String latex) async {
    await kit.show(tester, [TextPart(latex)]);
    await turnIntoMath(tester, 0);
  }

  testWidgets(r'$$ at the start of an empty Section turns it into math', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('')]);
    await tester.tap(section(0));
    await tester.pump();
    await typeIn(tester, r'$');
    await typeIn(tester, r'$');
    expect(kinds(), [BridgeBlockKind.math]);
    expect(latexOf(0), '');
  });

  testWidgets('LaTeX that cannot be set shows as written with the reason; '
      '⌫ in an empty Math Block turns it back into text', (tester) async {
    await math(tester, r'\fracc{1}{2}');
    expect(find.byKey(const Key('math error')), findsOneWidget);
    expect(find.textContaining(r'\fracc'), findsWidgets);

    await tester.tap(find.byType(MathBlock));
    await tester.pumpAndSettle();
    await type(tester, '');
    await key(tester, LogicalKeyboardKey.backspace);
    expect(kinds(), [BridgeBlockKind.section]);
  });

  testWidgets('math in a sentence is set until the caret enters it', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart(r'The area is $A = \pi r^2$, so')]);
    final inText = find.descendant(
      of: find.byType(SectionEditor),
      matching: find.byType(Math),
    );
    expect(inText, findsOneWidget);
    await tester.tap(section(0));
    await tester.pump();
    await place(tester, 0, (para: 0, offset: 16));
    await tester.pumpAndSettle();
    expect(inText, findsNothing, reason: 'the LaTeX shows');
    await place(tester, 0, (para: 0, offset: 29));
    await tester.pumpAndSettle();
    expect(inText, findsOneWidget);
    expect(kit.texts, [r'The area is $A = \pi r^2$, so']);
  });

  testWidgets('↓ on a Math Block that ends the Page adds a Text Block', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Intro'),
      const TextPart(r'\frac{a}{b}'),
    ]);
    await turnIntoMath(tester, 1);
    await tester.tap(find.byType(MathBlock));
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(kinds(), [
      BridgeBlockKind.section,
      BridgeBlockKind.math,
      BridgeBlockKind.section,
    ]);
    expect(latexOf(1), r'\frac{a}{b}');
    expect(source, findsNothing, reason: 'the caret leaves the LaTeX');
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);
  });

  testWidgets('a remote edit during composition keeps the composed text', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Roots'),
      const TextPart('x'),
      const TextPart('Below'),
    ]);
    await turnIntoMath(tester, 1);
    await tester.tap(find.byType(MathBlock));
    await tester.pumpAndSettle();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'x+1',
        selection: TextSelection.collapsed(offset: 3),
        composing: TextRange(start: 0, end: 3),
      ),
    );
    await kit.workspace.apply(
      textEdit(kit.page, kit.fake.views[kit.page]![1].block, 'x', 'ax'),
    );
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(source).controller?.text, 'x+1ax');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'x+1ax',
        selection: TextSelection.collapsed(offset: 3),
      ),
    );
    await tester.pumpAndSettle();
    final block = kit.fake.views[kit.page]![1].block;
    expect(kit.fake.texts[block], 'x+1ax');
  });

  testWidgets(
    'a caret move onto a Math Block that a click cancels before the Block takes focus does not open the Block',
    (tester) async {
      await kit.show(tester, [
        const TablePart([]),
        const TextPart(r'\frac{a}{b}'),
      ]);
      await turnIntoMath(tester, 1);
      final views = kit.workspace.currentPage.value!;
      views.moveCaret(
        Caret(kit.fake.views[kit.page]![1].id, 0, kind: BridgeBlockKind.math),
      );
      await tester.tap(find.byKey(const Key('page-title')));
      kit.workspace.dropPendingPlacements();
      await tester.pumpAndSettle();
      expect(source, findsNothing);
    },
  );

  testWidgets(
    'a caret at either end of a Math source taller than the viewport stays in view',
    (tester) async {
      await math(tester, r'\frac{a}{b}');
      final block = kit.fake.views[kit.page]![0].block;
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.editText,
          page: kit.page,
          block: block,
          delete: kit.fake.texts[block]!.length,
          text: [for (var line = 0; line < 60; line++) 'x_{$line}'].join('\n'),
        ),
      );
      await tester.pumpAndSettle();
      final views = kit.workspace.currentPage.value!;
      final view = views.at(0)!.id;
      bool visible() {
        final field = find.descendant(
          of: source,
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

      views.moveCaret(Caret(view, caretEnd, kind: BridgeBlockKind.math));
      await tester.pumpAndSettle();
      expect(visible(), isTrue);
      views.moveCaret(Caret(view, 0, kind: BridgeBlockKind.math));
      await tester.pumpAndSettle();
      expect(visible(), isTrue);
    },
  );

  testWidgets('a later caret move onto a Math Block keeps its source open when '
      'an earlier move onto it lays out after', (tester) async {
    await math(tester, r'\frac{a}{b}');
    final views = kit.workspace.currentPage.value!;
    final view = views.at(0)!.id;
    views.moveCaret(Caret(view, 0, kind: BridgeBlockKind.math));
    views.moveCaret(Caret(view, caretEnd, kind: BridgeBlockKind.math));
    await tester.pumpAndSettle();
    expect(source, findsOneWidget);
    expect(
      tester
          .widget<EditableText>(
            find.descendant(of: source, matching: find.byType(EditableText)),
          )
          .focusNode
          .hasFocus,
      isTrue,
    );
  });
}
