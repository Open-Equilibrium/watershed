import 'dart:convert';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/agent/citation_text.dart';
import 'package:liquid/src/agent/pasted_key_chips.dart';
import 'package:liquid/src/agent/rich_text/rich_field.dart';
import 'package:liquid/src/editing/line_history.dart';
import 'package:liquid/src/theme/theme.dart';

import 'measuring.dart';

const _keystrokes = 300;
const _part = [
  '## Part',
  r'Some **bold** text with `code`, @lib/main.dart and $review here.',
  '- one',
  '  - [x] two',
  '1. three',
  '> quoted *text*',
  '```dart',
  'final a = 1;',
  '```',
  '',
];

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('typing in a prompt of 2,000 lines', (tester) async {
    preventAppNap();
    tester.testTextInput.register();
    final prompt = [for (var at = 0; at < 200; at++) ..._part].join('\n');
    final keys = PromptFormatter(onKeys: (_) {}, fillSecret: (_) => false);
    final report = <String, Object>{'lines': 2000, 'keystrokes': _keystrokes};
    for (final rich in [true, false]) {
      var caret = prompt.indexOf('Some', prompt.length ~/ 2) + 4;
      final text = CitationText.fromValue(
        TextEditingValue(
          text: prompt,
          selection: TextSelection.collapsed(offset: caret),
        ),
        onOpen: (_) {},
      );
      final focus = FocusNode();
      const style = TextStyle(fontSize: 14, height: 1.5);
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 700,
                height: 300,
                child: rich
                    ? RichField(
                        controller: text,
                        focusNode: focus,
                        keys: keys,
                        history: LineHistory(),
                        chip: (chip, _, {required leads}) => Text(chip.value),
                        isSkill: (name) => name == 'review',
                        style: style,
                      )
                    : TextField(
                        controller: text,
                        focusNode: focus,
                        inputFormatters: [keys],
                        maxLines: null,
                        style: style,
                      ),
              ),
            ),
          ),
        ),
      );
      focus.requestFocus();
      await tester.pumpAndSettle();
      expect(tester.testTextInput.hasAnyClients, isTrue);
      final timings = <FrameTiming>[];
      SchedulerBinding.instance.addTimingsCallback(timings.addAll);
      final edits = <double>[];
      for (var index = 0; index < _keystrokes; index++) {
        final typed = text.text.replaceRange(caret, caret, 'x');
        caret++;
        final watch = Stopwatch()..start();
        tester.testTextInput.updateEditingValue(
          TextEditingValue(
            text: typed,
            selection: TextSelection.collapsed(offset: caret),
          ),
        );
        edits.add(watch.elapsedMicroseconds / 1000);
        await SchedulerBinding.instance.endOfFrame;
        await Future<void>.delayed(const Duration(milliseconds: 30));
      }
      await Future<void>.delayed(const Duration(seconds: 2));
      SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
      expect(text.text.length, prompt.length + _keystrokes);
      report[rich ? 'rich' : 'plain'] = {
        'edit_ms': spread(edits),
        'build_ms': spread([
          for (final timing in timings)
            timing.buildDuration.inMicroseconds / 1000,
        ]),
        'vsync_to_build_ms': frameStarts(timings),
        'raster_ms': spread([
          for (final timing in timings)
            timing.rasterDuration.inMicroseconds / 1000,
        ]),
      };
      await tester.pumpWidget(const SizedBox.shrink());
      text.dispose();
      focus.dispose();
    }
    binding.reportData = {'composer_typing': report};
    stdout.writeln('COMPOSER ${jsonEncode(report)}');
  });
}
