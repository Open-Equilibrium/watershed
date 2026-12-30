import 'package:flutter/material.dart';
import 'package:flutter_math_fork/flutter_math.dart';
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

  test('sizes are limited, each and together', () {
    const huge = [
      '100000000pt',
      '-100000000pt',
      '9999em',
      '99999ex',
      '999999mu',
      '99999999lp',
      '99999cm',
      '99999px',
    ];
    for (final size in huge) {
      for (final source in [
        '\\rule{0pt}{$size}',
        '\\rule[$size]{0pt}{0pt}',
        '\\rule{$size}{0pt}',
        '\\kern$size x',
        '\\hskip$size x',
        '\\hspace{$size}',
        '\\raisebox{$size}{x}',
        '\\genfrac(){$size}{0}{a}{b}',
        '{a\\above{$size}b}',
        '\\begin{pmatrix}a\\\\[$size]b\\end{pmatrix}',
        '\\begin{aligned}a\\\\[$size]b\\end{aligned}',
        '\\phantom{\\rule{0pt}{$size}}',
        '\\left(\\rule{0pt}{$size}\\right)',
      ]) {
        expect(
          () => Latex.read(source),
          refused(tooLarge: true),
          reason: source,
        );
      }
    }
    for (final stretch in ['100000', '9' * 99, '1e300', 'Infinity', 'NaN']) {
      for (final environment in ['matrix', 'cases']) {
        final source =
            '\\newcommand{\\arraystretch}{$stretch}'
            '\\begin{$environment}a\\\\b\\end{$environment}';
        expect(
          () => Latex.read(source),
          refused(tooLarge: true),
          reason: source,
        );
      }
    }
    for (final source in [
      r'\left(\rule{0pt}{40em}\right)',
      r'\begin{pmatrix}a\\[20em]b\end{pmatrix}',
      r'\begin{array}{:c}\rule{0pt}{90em}\end{array}',
      '\\begin{pmatrix}${List.filled(14, 'a&' * 13).join(r'a\\')}a'
          '\\end{pmatrix}',
    ]) {
      expect(parts(source), lessThan(800), reason: source);
    }
    for (final source in [
      '\\left(${r'\frac{\rule{0pt}{40em}}{' * 20}x${'}' * 20}\\right)',
      '\\begin{pmatrix}${r'a\\[20em]' * 40}b\\end{pmatrix}',
      '\\begin{matrix}${r'\rule{0pt}{40em}\\' * 40}b\\end{matrix}',
      r'\kern99em' * 90,
    ]) {
      expect(() => Latex.read(source), refused(tooLarge: true), reason: source);
    }
    expect(() => Latex.read(r'\fracc{1}{2}'), refused(tooLarge: false));
  });

  test('what grows with a size counts as parts', () {
    String within(String open, String close, int deep) =>
        '${open * deep}x${close * deep}';
    String column(int rows) =>
        '\\begin{matrix}${List.filled(rows, 'x').join(r'\\')}\\end{matrix}';
    for (final source in [
      within(r'\left(x^{', r'}\right)', 12),
      within(r'\left(\frac{', r'}{x}\right)', 12),
      '\\left(${within(r'\left\langle ', r'\right\rangle ', 9)}'
              '\\right)'
          .replaceFirst('x', r'\rule{0pt}{3em}'),
      '\\left(\\rule{0pt}{3em}${r'\middle/' * 20}\\right)',
      '\\left(${column(100)}${r'\middle|' * 100}\\right)',
      '\\begin{array}{${':c' * 30}}\\rule{0pt}{90em}\\end{array}',
      '\\begin{matrix}${r'\hdashline\rule{20em}{0pt}\\' * 60}\\end{matrix}',
      '\\phantom{${'x' * 801}}',
      within(r'\phantom{', '}', 60),
      'x${'\u0302' * 900}',
      '\\text{e${'\u0301' * 60}}',
    ]) {
      expect(
        () => Latex.read(source),
        refused(tooLarge: true),
        reason: source.length > 80 ? source.substring(0, 80) : source,
      );
    }
    for (final source in [
      within(r'\left(', r'\right)', 20),
      within(r'\left(x^{', r'}\right)', 3),
      '\\left(${column(20)}\\middle|${column(20)}\\right)',
      '\\begin{array}{:c:c:}\\hdashline a&b\\\\\\hdashline\\end{array}',
      r'\phantom{x}\hphantom{y}\vphantom{\frac{a}{b}}',
      'x\u0302+\\text{e\u0301}',
    ]) {
      expect(parts(source), lessThan(400), reason: source);
    }
  });

  test('a sparse matrix is refused before its empty cells are filled', () {
    final wide = '\\newcommand{\\a}{${'&' * 50}}';
    final tall = '\\newcommand{\\b}{${r'\cr' * 16}}';
    final sparse =
        '$wide$tall\\begin{matrix}${r'\a' * 95}${r'\b' * 300}\\end{matrix}';
    final columns =
        '\\newcommand{\\c}{${'c' * 100}}$tall'
        '\\begin{array}{${r'\c' * 50}}${r'\b' * 40}\\end{array}';
    for (final source in [sparse, columns]) {
      final watch = Stopwatch()..start();
      expect(() => Latex.read(source), refused(tooLarge: true));
      expect(watch.elapsedMicroseconds, lessThan(100000));
    }
  });

  testWidgets('only the formulas near the window are typeset', (tester) async {
    final formula = List.filled(25, r'\frac{x}{y}').join('+');
    await read(tester, List.filled(50, '\$\$$formula\$\$').join('\n\n'));
    await tester.pumpAndSettle();
    expect(find.byType(Math).evaluate().length, inInclusiveRange(5, 40));
  });

  testWidgets('a formula follows its text style', (tester) async {
    Future<Size> sizeAt(double size) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Center(
            child: LatexView(
              'x',
              textStyle: TextStyle(fontSize: size),
              instead: (_) => const SizedBox(),
            ),
          ),
        ),
      );
      return tester.getSize(find.byType(Math));
    }

    final small = await sizeAt(10);
    expect(await sizeAt(20), small * 2);
  });

  test('a size of many digits is refused before it is read', () {
    for (final source in [
      '\\kern${'1' * 4000}pt',
      '\\rule{${'1' * 4000}pt}{1pt}',
      '\\textcolor{${'a' * 4000}}{x}',
    ]) {
      expect(() => Latex.read(source), refused(tooLarge: true));
    }
    expect(parts(r'\kern 1.23456789 em x\rule{ 1.5 em }{ -2.25 pt }'), 4);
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
  }
}
