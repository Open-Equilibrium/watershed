import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/agent/file_editor.dart';
import 'package:liquid/src/agent/file_find.dart';
import 'package:liquid/src/theme/theme.dart';

import 'measuring.dart';

const _sizes = {500: 60, 5000: 60, 50000: 6};

String _file(int lines) => [
  for (var line = 0; line < lines; line++)
    line % 10 == 9
        ? ''
        : '  final value$line = compute($line, "text"); // note',
].join('\n');

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('typing in a file', (tester) async {
    preventAppNap();
    tester.testTextInput.register();
    final timings = <FrameTiming>[];
    SchedulerBinding.instance.addTimingsCallback(timings.addAll);
    final report = <String, Object>{};
    for (final wrap in [false, true]) {
      for (final MapEntry(key: lines, value: keys) in _sizes.entries) {
        final find = FileFind();
        final unsaved = ValueNotifier(false);
        OpenEditor? open;
        await tester.pumpWidget(
          MaterialApp(
            theme: liquidTheme(Brightness.light),
            home: Scaffold(
              body: SizedBox(
                width: 600,
                height: 600,
                child: FileEditor(
                  key: ValueKey((wrap, lines)),
                  path: 'a.dart',
                  text: _file(lines),
                  line: null,
                  opens: 0,
                  write: (text, baseline) async => (written: true, disk: null),
                  unsaved: unsaved,
                  register: (editor) => open = editor,
                  unregister: (_) {},
                  find: find,
                  wrap: wrap,
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        await tester.tapAt(const Offset(300, 190));
        await tester.pumpAndSettle();
        await Future<void>.delayed(const Duration(seconds: 1));
        timings.clear();
        final events = <double>[];
        var known = tester.testTextInput.editingState!;
        var value = TextEditingValue.fromJSON(known);
        for (var key = 0; key < keys; key++) {
          if (!identical(known, tester.testTextInput.editingState)) {
            known = tester.testTextInput.editingState!;
            value = TextEditingValue.fromJSON(known);
          }
          final at = value.selection.extentOffset;
          value = TextEditingValue(
            text: value.text.replaceRange(at, at, 'a'),
            selection: TextSelection.collapsed(offset: at + 1),
          );
          final watch = Stopwatch()..start();
          tester.testTextInput.updateEditingValue(value);
          events.add(watch.elapsedMicroseconds / 1000);
          await SchedulerBinding.instance.endOfFrame;
          await Future<void>.delayed(const Duration(milliseconds: 30));
        }
        await Future<void>.delayed(const Duration(seconds: 2));
        expect(open!.text(), contains('a' * keys));
        final builds = [
          for (final timing in timings)
            timing.buildDuration.inMicroseconds / 1000,
        ]..sort();
        final heavy = builds.sublist(builds.length - keys);
        final name = '${wrap ? 'wrap' : 'flat'} $lines';
        report[name] = {
          'event_ms': spread(events),
          'frame_ms': spread(heavy),
          'frames': builds.length,
        };
        stdout.writeln('FILE TYPING $name ${jsonEncode(report[name])}');
        await tester.pumpWidget(const SizedBox.shrink());
        find.dispose();
        unsaved.dispose();
      }
    }
    binding.reportData = {'file typing': report};
  });
}
