import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/latex.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'measuring.dart';

const _runs = 10;

String _nested(String open, String close, int deep) =>
    '${open * deep}x${close * deep}';

final _terms = {
  'letters': 'x+',
  'bold': r'\mathbf{x}',
  'fractions': r'\frac{x_1^2}{y}+',
  'scripts': 'x_1^2',
  'brackets': r'\left(x\right)',
  'operators': r'\sum_a^b',
  'accents': r'\widehat{xy}',
  'braces': r'\overbrace{x}',
  'matrix': r'\begin{matrix}x&y&z\\a&b&c\end{matrix}',
  for (final deep in [5, 10, 15, 22]) ...{
    'roots $deep deep': _nested(r'\sqrt{', '}', deep),
    'fractions $deep deep': _nested(r'\frac{', '}{y}', deep),
    'brackets $deep deep': _nested(r'\left(', r'\right)', deep),
    'scripts $deep deep': _nested('x^{', '}', deep),
  },
};

String _written(String term, int times) {
  final each = 300 ~/ term.length + 1;
  return '\\newcommand{\\a}{${term * each}}'
      '${r'\a' * (times ~/ each)} ${term * (times % each)}';
}

bool _fits(String source) {
  try {
    Latex.read(source);
    return true;
  } on LatexProblem {
    return false;
  }
}

String _longest(String term) {
  var (fitting, refused) = (0, 1100);
  while (refused - fitting > 1) {
    final middle = (fitting + refused) ~/ 2;
    _fits(_written(term, middle)) ? fitting = middle : refused = middle;
  }
  return _written(term, fitting);
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = .fullyLive;
  final reports = <String, Object>{};

  setUpAll(() async {
    preventAppNap();
    final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
    await RustLib.init(
      externalLibrary: .open(
        '@executable_path/../Frameworks/$stem.framework/$stem',
      ),
    );
  });

  Future<List<double>> frames(Future<void> Function() work) async {
    final timings = <FrameTiming>[];
    SchedulerBinding.instance.addTimingsCallback(timings.addAll);
    await work();
    await Future<void>.delayed(const Duration(milliseconds: 1200));
    SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
    return [
      for (final timing in timings) timing.buildDuration.inMicroseconds / 1000,
    ];
  }

  Widget page(Widget child) => MaterialApp(
    theme: liquidTheme(.light),
    home: Scaffold(body: SingleChildScrollView(child: child)),
  );

  testWidgets('the longest formula of each shape', (tester) async {
    for (final MapEntry(key: name, value: term) in _terms.entries) {
      final source = _longest(term);
      final built = await frames(() async {
        for (var run = 0; run < _runs; run++) {
          await tester.pumpWidget(page(const SizedBox.shrink()));
          await tester.pumpWidget(
            page(
              SingleChildScrollView(
                scrollDirection: .horizontal,
                child: LatexView(
                  source,
                  key: ValueKey(run),
                  instead: (problem) => Text('$problem'),
                ),
              ),
            ),
          );
        }
      });
      built.sort();
      reports[name] = {
        'parts': Latex.read(source).parts,
        'frame_ms': spread(built.sublist(built.length - _runs)),
      };
      stdout.writeln('LATEX $name ${jsonEncode(reports[name])}');
    }
    binding.reportData = reports;
  }, timeout: const Timeout(Duration(minutes: 10)));

  testWidgets('a message of 200 dense formulas', (tester) async {
    final source = _longest(r'\left(x\right)');
    final small = r'\frac{x_1^2}{y}+z';
    for (final (name, formula, fence) in [
      ('dense', source, r'$$'),
      ('small', small, r'$$'),
      ('small as code', small, '```'),
    ]) {
      final text = [for (var at = 0; at < 200; at++) '$fence\n$formula\n$fence']
          .join('\n\n');
      final opened = await frames(
        () => tester.pumpWidget(page(MarkdownView(text: text, chat: true))),
      );
      final list = tester.state<ScrollableState>(find.byType(Scrollable).first);
      final scrolled = await frames(
        () => list.position.animateTo(
          6000,
          duration: const Duration(seconds: 3),
          curve: Curves.linear,
        ),
      );
      reports['message $name'] = {
        'opened_build_ms': spread(opened),
        'scrolled_build_ms': spread(scrolled),
      };
      stdout.writeln(
        'LATEX message $name ${jsonEncode(reports['message $name'])}',
      );
      await tester.pumpWidget(const SizedBox.shrink());
    }
    binding.reportData = reports;
  }, timeout: const Timeout(Duration(minutes: 5)));
}
