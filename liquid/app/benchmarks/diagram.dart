import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/agent/diagram_picture.dart';
import 'package:liquid/src/agent/formula_picture.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/theme/theme.dart';

import '../test/fake_backend.dart';
import '../test/preview_kit.dart';
import 'diagrams.dart';
import 'measuring.dart';

const _diagrams = 20;
const _wheelEvents = 300;
const _wheelDelta = 60.0;
const _formulas = 64;
const _size = 16.0;
const _runs = 10;

const _text =
    'The reader keeps its **contract** while it moves the parsing into '
    '`reader.rs`, so every caller sees the same `Outcome` as before.\n';

const _terms = {
  'fractions': r'\frac{x_1^2}{y}+',
  'roots': r'\sqrt{x_1^2+y}+',
  'letters': 'x',
  'scripts': 'x_1^2',
  'braces': r'\overbrace{x}',
};

String _page(String fence) => [
  for (var at = 0; at < _diagrams; at++) ...[
    '## Step $at\n',
    for (var line = 0; line < 4; line++) _text,
    diagram(fence, at),
  ],
].join('\n');

String _formula(String term, int times, int number) =>
    '${term * times}${number + 10}';

Future<bool> _fits(String term, int times, int count) async {
  final pictures = FormulaPictures();
  try {
    for (var at = 0; at < count; at++) {
      if (await pictures.draw(_formula(term, times, at), _size) == null) {
        return false;
      }
    }
    return true;
  } on FormulasTooLarge {
    return false;
  }
}

Future<int> _most(String term, int count) async {
  var (fitting, refused) = (0, 1000);
  while (refused - fitting > 1) {
    final middle = (fitting + refused) ~/ 2;
    await _fits(term, middle, count) ? fitting = middle : refused = middle;
  }
  return fitting;
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = .fullyLive;
  final reports = <String, Object>{};

  void report(String name, Map<String, Object> measured) {
    reports[name] = measured;
    binding.reportData = reports;
    stdout.writeln('${name.toUpperCase()} ${jsonEncode(measured)}');
  }

  setUpAll(() async {
    preventAppNap();
    final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
    await RustLib.init(
      externalLibrary: .open(
        '@executable_path/../Frameworks/$stem.framework/$stem',
      ),
    );
  });

  for (final fence in ['text', 'mermaid']) {
    testWidgets('scrolling a Markdown file with diagrams as $fence', (
      tester,
    ) async {
      final session = FakeSession()..files['plan.md'] = _page(fence);
      await openFile(tester, session, 'plan.md');
      final list = find.byWidgetPredicate(
        (widget) =>
            widget is Scrollable &&
            axisDirectionToAxis(widget.axisDirection) == .vertical,
      );
      final seen = <String>{};
      final measured = await wheeled(
        tester,
        list.first,
        events: _wheelEvents,
        delta: _wheelDelta,
        after: (_) => seen.addAll(drawnDiagrams()),
      );
      report('file_scroll_$fence', {...measured, 'diagrams': seen.length});
      if (fence == 'mermaid') expect(seen, hasLength(_diagrams));
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('formulas at the limit of a diagram', (tester) async {
    for (final MapEntry(key: name, value: term) in _terms.entries) {
      for (final count in [1, _formulas]) {
        final times = await _most(term, count);
        final held = <double>[];
        for (var run = 0; run < _runs; run++) {
          final pictures = FormulaPictures();
          for (var at = 0; at < count; at++) {
            final watch = Stopwatch()..start();
            final drawing = pictures.draw(_formula(term, times, at), _size);
            held.add(watch.elapsedMicroseconds / 1000);
            await drawing;
          }
        }
        DiagramPage.shared.close();
        DiagramPage.shared = DiagramPage();
        final timings = <FrameTiming>[];
        SchedulerBinding.instance.addTimingsCallback(timings.addAll);
        await tester.pumpWidget(
          MaterialApp(
            theme: liquidTheme(.light),
            home: Column(
              children: [
                const LinearProgressIndicator(),
                Expanded(
                  child: SingleChildScrollView(
                    child: DiagramPicture(
                      source: [
                        'flowchart LR',
                        for (var at = 0; at < count; at++)
                          '  A$at["\$\$${_formula(term, times, at)}\$\$"]',
                      ].join('\n'),
                      code: const Text('code'),
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
        final refusal = find.textContaining('Unable to render diagram');
        final watch = Stopwatch()..start();
        while (drawnDiagrams().isEmpty &&
            refusal.evaluate().isEmpty &&
            watch.elapsed < const Duration(seconds: 12)) {
          await Future<void>.delayed(const Duration(milliseconds: 20));
        }
        final took = watch.elapsedMilliseconds;
        await Future<void>.delayed(const Duration(seconds: 2));
        SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
        report('formulas_${name}_$count', {
          'terms': times,
          'length': _formula(term, times, 0).length,
          'held_ms': spread(held),
          'shown_after_ms': took,
          'longest_frame_ms': spread([
            for (final timing in timings)
              timing.totalSpan.inMicroseconds / 1000,
          ]),
          ...frameReport(timings),
          'refused': [for (final text in refusal.evaluate()) '${text.widget}'],
        });
        await tester.pumpWidget(const SizedBox.shrink());
      }
    }
  }, timeout: const Timeout(Duration(minutes: 10)));
}
