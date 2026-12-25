import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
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
      (
        r'\newcommand{\a}{\textcolor{#ff0000}{!}\textcolor{#0a0}{?}}\a',
        r'\textcolor{#ff0000}{!}\textcolor{#0a0}{?}',
      ),
      (r'\newcommand{\a}[9]{#9#1}\a 123456789', '91'),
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
      r'\newcommand{\a}[999999999]{x}\a',
      r'\newcommand{\a}[10]{x}',
      r'\renewcommand{\pi}[999999999]{x}\pi',
      r'\providecommand{\a}[999999999]{x}\a',
      r'\def\a#1{x}\a y',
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

  Future<int> drawn(WidgetTester tester, String source) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: SingleChildScrollView(
          child: SingleChildScrollView(
            scrollDirection: .horizontal,
            child: LatexView(
              source,
              instead: (problem) => Text('${problem?.message}'),
            ),
          ),
        ),
      ),
    );
    expect(tester.takeException(), isNull, reason: source);
    expectOne(find.byType(Math));
    return find.byType(RichText).evaluate().length;
  }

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

  test('large ordinary formulas stay within the limits', () {
    String matrix(int rows, int columns) => [
      for (var row = 0; row < rows; row++) List.filled(columns, 'a').join('&'),
    ].join(r'\\');
    for (final source in [
      '\\begin{pmatrix}${matrix(14, 14)}\\end{pmatrix}',
      '\\left\\{\\begin{array}{c|c}${matrix(40, 2)}\\end{array}\\right.',
      '\\begin{aligned}${r'f(x)&=\frac{a}{b}+\sqrt{c}\\[1em]' * 25}\\end{aligned}',
      '${r'1+\cfrac{1}{' * 15}x${'}' * 15}',
      '${r'\left(1+\frac{1}{' * 4}x${r'}\right)^2' * 4}',
      r'\overbrace{a\qquad b}^{n}\quad\Huge\left|\frac{\partial f}{\partial x}'
          r'\right|_{x=0}\hspace{3cm}\xrightarrow[n\to\infty]{\text{as it grows}}',
    ]) {
      expect(parts(source), lessThan(800), reason: source);
    }
  });

  test('a sparse matrix is refused before its empty cells are filled', () {
    const wide =
        r'\newcommand{\a}{&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&&}';
    const tall =
        r'\newcommand{\b}{\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr\cr}';
    final sparse =
        '$wide$tall\\begin{matrix}${r'\a' * 95}${r'\b' * 300}\\end{matrix}';
    final columns =
        '\\newcommand{\\c}{${'c' * 100}}$tall'
        '\\begin{array}{${r'\c' * 50}}${r'\b' * 40}\\end{array}';
    for (final source in [sparse, columns]) {
      final watch = Stopwatch()..start();
      expect(() => Latex.read(source), refused(tooLarge: true));
      final first = watch.elapsedMicroseconds;
      expect(first, lessThan(100000));
    }
    expect(
      parts('\\begin{matrix}${r'a&b&c\\' * 40}&&&&&&&&&&\\end{matrix}'),
      lessThan(800),
    );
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

  testWidgets('a drawn formula has no more pieces than parts', (tester) async {
    for (final source in [
      r'\left(\rule{0pt}{40em}\right)',
      r'\left\{\rule{0pt}{40em}\right.',
      r'\left\uparrow\begin{matrix}a\\[9em]b\\[9em]c\end{matrix}\right\Vert',
      r'\left(\frac{\left(\frac{a}{b}\right)}{\left[\frac{c}{d}\right]}\right)',
      r'\left(\raisebox{9em}{$\left(\raisebox{9em}{$\left(x\right)$}'
          r'\right)$}\right)',
      r'x^{x^{\left(\rule{0pt}{20em}{\Huge\begin{matrix}a\\b\\c\\d\\e'
          r'\end{matrix}}\right)}}',
      r'\left(\genfrac..{3em}{0}{a}{b}\right)',
      r'\left(\int_{\int_a^b x}^{\int_a^b x}\sqrt[{\int_a^b x}]{\int_a^b x}\right)',
    ]) {
      expect(
        await drawn(tester, source),
        lessThanOrEqualTo(parts(source)),
        reason: source,
      );
    }
  });

  testWidgets('roots, braces and arrows are drawn in the color of the text', (
    tester,
  ) async {
    for (final source in [
      r'\sqrt{\phantom{x}}',
      r'\sqrt{\rule{0pt}{20em}}',
      r'\overbrace{\phantom{xxxx}}',
      r'\overrightarrow{\phantom{xx}}',
      r'\vec{\phantom{x}}',
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: .ltr,
          child: Center(
            child: RepaintBoundary(
              key: const Key('formula'),
              child: Math.tex(
                source,
                textStyle: const TextStyle(
                  fontSize: 80,
                  color: Color(0xffcc2010),
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(const Key('formula')),
      );
      final drawn = await tester.runAsync(() async {
        final image = await boundary.toImage();
        final bytes = (await image.toByteData(format: .rawRgba))!;
        return bytes.buffer.asUint32List().where((at) => at == 0xff1020cc);
      });
      expect(drawn!.length, greaterThan(8), reason: source);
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
