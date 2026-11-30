import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/inline_math.dart';
import 'package:liquid/src/workspace/math_block.dart';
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

  testWidgets('/math turns an empty line into a Math Block that sets its '
      'LaTeX as it is typed', (tester) async {
    await kit.show(tester, [const TextPart('Roots'), const TextPart('')]);
    await tester.tap(section(1));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'math');
    expect(find.byKey(const ValueKey('choice Math')), findsOneWidget);
    await key(tester, LogicalKeyboardKey.enter);

    expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.math]);
    expect(tester.widget<TextField>(source).focusNode!.hasFocus, isTrue);
    await type(tester, r'\frac{a}{b}');
    expect(latexOf(1), r'\frac{a}{b}');
    expect(
      find.descendant(of: find.byType(MathBlock), matching: find.byType(Math)),
      findsOneWidget,
    );

    await key(tester, LogicalKeyboardKey.escape);
    expect(source, findsNothing, reason: 'esc closes the LaTeX');
    await tester.tap(find.byType(MathBlock));
    await tester.pumpAndSettle();
    expect(source, findsOneWidget, reason: 'a click opens it again');
  });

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

  test('dollars open math as Pandoc reads them', () {
    for (final (text, math) in [
      (r'The area is $A = \pi r^2$.', [r'A = \pi r^2']),
      (r'Tickets cost $5 and $10.', <String>[]),
      (r'$ x$ and $x $', <String>[]),
      (r'\$x$ and $$x$$', <String>[]),
      (r'$a$5', <String>[]),
      (r'$a$ and $b\$c$', ['a', r'b\$c']),
    ]) {
      expect(
        [for (final match in inlineMath.allMatches(text)) match[1]],
        math,
        reason: text,
      );
    }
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

  testWidgets('↓ from the Section above opens a Math Block', (tester) async {
    await kit.show(tester, [
      const TextPart('Roots'),
      const TextPart('x'),
      const TextPart('Below'),
    ]);
    await turnIntoMath(tester, 1);
    await tester.tap(section(0));
    await tester.pump();
    await place(tester, 0, (para: 0, offset: 5));
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(tester.widget<TextField>(source).focusNode!.hasFocus, isTrue);
    expect(
      tester.widget<TextField>(source).controller!.selection.baseOffset,
      0,
      reason: 'arriving from above, the caret starts the LaTeX',
    );
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(editorOf(tester, 1).focus.hasFocus, isTrue, reason: 'and leaves');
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

  testWidgets('a Math Block source opens only after its LaTeX has loaded', (
    tester,
  ) async {
    await kit.show(tester, [TextPart(r'\frac{a}{b}')]);
    kit.fake.deferredKinds = {BridgeQueryKind.math};
    kit.fake.deferred = [];
    await turnIntoMath(tester, 0);
    await tester.tap(find.byType(MathBlock));
    await type(tester, 'x');
    expect(source, findsNothing, reason: 'nothing is typed before the load');
    kit.fake.deferredKinds = {};
    for (final release in [...kit.fake.deferred!]) {
      release.complete();
    }
    await tester.pumpAndSettle();
    await tester.tap(find.byType(MathBlock));
    await tester.pumpAndSettle();
    expect(source, findsOneWidget);
  });

  testWidgets('arrow keys stay in the LaTeX while an IME composes', (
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
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(source, findsOneWidget, reason: 'the IME keeps the arrow keys');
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
}
