import 'dart:convert';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart'
    show ExternalLibrary;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import '../test/mac_input.dart';
import 'measuring.dart';

const _keystrokes = 300;

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('typing in a long Page and in a long Section', (tester) async {
    preventAppNap();
    tester.testTextInput.register();
    final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
    await RustLib.init(
      externalLibrary: ExternalLibrary.open(
        '@executable_path/../Frameworks/$stem.framework/$stem',
      ),
    );
    final report = [
      for (final (sections, paragraphs) in [(1000, 1), (1, 5), (1, 5000)])
        await _typed(tester, sections, paragraphs),
    ];
    binding.reportData = {'typing': report};
    stdout.writeln('TYPING ${jsonEncode(report)}');
  });
}

List<BridgeSectionEdit> _filled(int paragraphs) {
  final edits = <BridgeSectionEdit>[];
  final model = SectionModel(const [], send: edits.addAll);
  for (var index = 0; index < paragraphs; index++) {
    if (index > 0) model.split(model.end(index - 1));
    model.insert(
      (para: index, offset: 0),
      'Paragraph $index of a long Page, written to fill it.',
      const {},
    );
  }
  return edits;
}

Future<Map<String, Object>> _typed(
  WidgetTester tester,
  int sections,
  int paragraphs,
) async {
  final dir = Directory.systemTemp.createTempSync('liquid-typing-');
  final workspace = await LiquidWorkspace.open(dir: dir.path);
  final state = WorkspaceState(workspace);
  final open = (await state.start())!;
  state.open.value = open;
  String? after;
  for (var index = 0; index < sections; index++) {
    final added = await state.apply(
      mutation(
        BridgeMutationKind.addSection,
        page: open.page,
        after: after,
        text: '',
      ),
    );
    after = added.view;
    await state.apply(
      mutation(
        BridgeMutationKind.editSection,
        page: open.page,
        block: added.block,
        edits: _filled(paragraphs),
      ),
    );
  }
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: WorkspacePage(state: state, open: open),
      ),
    ),
  );
  final shown = Stopwatch()..start();
  while (find.byType(SectionEditor).evaluate().isEmpty) {
    if (shown.elapsed > const Duration(minutes: 1)) {
      fail('No Section is shown.');
    }
    await tester.pump(const Duration(milliseconds: 100));
  }
  await tester.pumpAndSettle();
  final editor = tester.state<SectionEditorState>(
    find.byType(SectionEditor).first,
  );
  final para = paragraphs ~/ 2;
  editor.focus.requestFocus();
  await tester.pumpAndSettle();
  editor.place(editor.model.end(para));
  await tester.pumpAndSettle();
  expect(tester.testTextInput.hasAnyClients, isTrue);
  final text = editor.model.paras[para].text;
  expect(text, startsWith('Paragraph $para '));

  final timings = <FrameTiming>[];
  SchedulerBinding.instance.addTimingsCallback(timings.addAll);
  final toBuilt = <double>[];
  final applied = <double>[];
  final system = MacInput(tester);
  for (var index = 0; index < _keystrokes; index++) {
    system.hear();
    final watch = Stopwatch()..start();
    await system.type('a');
    applied.add(watch.elapsedMicroseconds / 1000);
    await SchedulerBinding.instance.endOfFrame;
    toBuilt.add(watch.elapsedMicroseconds / 1000);
    await Future<void>.delayed(const Duration(milliseconds: 30));
  }
  await Future<void>.delayed(const Duration(seconds: 2));
  SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
  expect(editor.model.paras[para].text, text + 'a' * _keystrokes);
  final report = {
    'sections': sections,
    'paragraphs': paragraphs,
    'keystrokes': _keystrokes,
    'edit_ms': spread(applied),
    'event_to_frame_built_ms': spread(toBuilt),
    'build_ms': spread([
      for (final timing in timings) timing.buildDuration.inMicroseconds / 1000,
    ]),
    'vsync_to_build_ms': frameStarts(timings),
    'raster_ms': spread([
      for (final timing in timings) timing.rasterDuration.inMicroseconds / 1000,
    ]),
  };
  stdout.writeln('TYPED ${jsonEncode(report)}');
  await tester.pumpWidget(const SizedBox.shrink());
  await state.settled;
  await state.dispose();
  workspace.dispose();
  dir.deleteSync(recursive: true);
  return report;
}
