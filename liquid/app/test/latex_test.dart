import 'package:flutter/material.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_math_fork/tex.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/latex.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'core_kit.dart';
import 'core_library.dart';
import 'focus_kit.dart';

String multiplied(int levels, {String define = r'\newcommand'}) => [
  for (var level = 0; level < levels; level++)
    '$define{\\m${_letter(level)}}[1]'
        '{${level == 0 ? '' : '\\m${_letter(level - 1)}'}{${'#1' * 10}}}',
  '\\m${_letter(levels - 1)}{x}',
].join();

String _letter(int at) => .fromCharCode(97 + at);

void main() {
  final kit = CoreKit();
  setUpAll(() => CoreLibrary.instance);
  final tooLarge = find.text('This formula is too large to show.');

  Future<void> read(WidgetTester tester, String markdown) => tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(
        body: SingleChildScrollView(
          child: MarkdownView(text: markdown, chat: true),
        ),
      ),
    ),
  );

  int parts(String source) => Latex.read(source).parts;

  Matcher refused({required bool tooLarge}) => throwsA(
    isA<LatexProblem>().having(
      (problem) => problem.tooLarge,
      'too large',
      tooLarge,
    ),
  );

  test('macros a person defines work', () {
    for (final (source, same) in [
      (
        r'\newcommand{\up}[1]{\mathbf{#1}}\up{x}+\up y',
        r'\mathbf{x}+\mathbf{y}',
      ),
      (r'\newcommand\two[2]{#2 #1}\two{a}{\two bc}', 'c b a'),
      (r'\renewcommand{\pi}{p}\providecommand{\e}{e}\pi\e', 'pe'),
      (r'\newcommand{\a}{x}\newcommand{\b}{\a\a}\b', 'xx'),
      (r'{\newcommand{\a}{x}\a}\newcommand{\a}{y}\a', '{x}y'),
    ]) {
      expect(
        Latex.read(source).tree.greenRoot.encodeTeX(),
        Latex.read(same).tree.greenRoot.encodeTeX(),
        reason: source,
      );
    }
  });

  test('a formula that cannot be read is not called too large', () {
    for (final source in [
      r'\fracc{1}{2}',
      r'\newcommand{\pi}{p}\pi',
      r'\renewcommand{\none}{p}\none',
      r'\newcommand{ab}{p}',
      r'\newcommand{\a}[1]{#2}\a x',
      r'\newcommand{\a}[1]{#1#}\a x',
      r'{\newcommand{\a}{x}}\a',
      '{x',
    ]) {
      expect(
        () => Latex.read(source),
        refused(tooLarge: false),
        reason: source,
      );
    }
  });

  test('length, depth, parts and what macros write are limited', () {
    String roots(int deep) => '${r'\sqrt{' * deep}x${'}' * deep}';
    expect(parts('x' * 790), inInclusiveRange(790, 800));
    expect(parts(roots(15)), lessThan(100));
    for (final source in [
      'x' * 801,
      ' ' * 5001,
      roots(60),
      '${'{x' * 1200}${'}' * 1200}',
      multiplied(3),
      multiplied(12),
      multiplied(12, define: r'\providecommand'),
      r'\newcommand{\a}{\a\a}\a',
      r'\newcommand{\a}[1]{\a{#1#1}}\a{x}',
    ]) {
      expect(
        () => Latex.read(source),
        refused(tooLarge: true),
        reason: source.length > 80 ? source.substring(0, 80) : source,
      );
    }
  });

  testWidgets('a message with many formulas sets a few per frame and only '
      'those near the window', (tester) async {
    final formula = List.filled(25, r'\frac{x}{y}').join('+');
    await read(
      tester,
      [for (var n = 0; n < 200; n++) '\$\$$formula\$\$'].join('\n\n'),
    );
    int typeset() => find.byType(Math).evaluate().length;
    final first = typeset();
    expect(first, inInclusiveRange(1, 3));
    await tester.pump();
    expect(typeset(), inInclusiveRange(first + 1, first + 3));
    await tester.pumpAndSettle();
    final near = typeset();
    expect(near, inInclusiveRange(5, 40));
    expect(find.text(formula).hitTestable(), findsNothing);
    await tester.drag(
      find.byType(SingleChildScrollView).first,
      const Offset(0, -500),
    );
    await tester.pumpAndSettle();
    expect(typeset(), greaterThan(near));
    expect(find.text(formula).hitTestable(), findsNothing);
  });

  testWidgets('a formula follows its source and style', (tester) async {
    Future<void> show(String source, double size) => tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Center(
          child: LatexView(
            source,
            textStyle: TextStyle(fontSize: size),
            instead: (problem) => Text('${problem?.message}'),
          ),
        ),
      ),
    );
    await show('x', 10);
    final small = tester.getSize(find.byType(Math));
    await show('x', 20);
    expect(tester.getSize(find.byType(Math)), small * 2);
    await show(r'\nope', 20);
    expectOne(find.textContaining('nope'));
    await show('xx', 20);
    expect(
      tester.getSize(find.byType(Math)).width,
      greaterThan(small.width * 2),
    );
  });

  for (final levels in [3, 9]) {
    final formula = multiplied(levels);

    testWidgets('a message with a formula of $levels multiplying macros '
        'shows its source', (tester) async {
      await read(tester, 'Before\n\n\$\$\n$formula\n\$\$\n\nAfter');
      await tester.pumpAndSettle();
      expectOne(tooLarge);
      expectOne(find.text(formula));
      expect(find.byType(Math), findsNothing);
      expectOne(find.text('After'));
    });

    testWidgets('a Math Block with a formula of $levels multiplying macros '
        'shows its source', (tester) async {
      await kit.show(tester, [TextPart(formula)]);
      await kit.workspace.apply(
        mutation(.turnIntoMath, page: kit.page, view: kit.views.first.id),
      );
      await tester.pumpAndSettle();
      expectOne(tooLarge);
      expect(find.byType(Math), findsNothing);
    });

    testWidgets('a sentence with a formula of $levels multiplying macros '
        'shows its source', (tester) async {
      await kit.show(tester, [TextPart('So \$$formula\$ holds')]);
      await tester.pumpAndSettle();
      expectOne(find.text('\$$formula\$'));
      expect(find.byType(Math), findsNothing);
    });
  }
}
