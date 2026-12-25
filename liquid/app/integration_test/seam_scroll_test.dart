import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/theme/light_seam.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import '../test/page_kit.dart' show expenseFields;
import 'measuring.dart';

const things = 500;
const wheelEvents = 400;
const wheelDelta = 60.0;
const levels = 60;
const _change = 'a1';

class _Marking() extends BaseHandler {
  List<BridgeReviewMark> marks = const [];

  @override
  Future<S> executeNormal<S, E extends Object>(NormalTask<S, E> task) async =>
      switch (task.constMeta.debugName) {
        'LiquidWorkspace_review_marks' =>
          BridgeReviewMarks(created: null, marks: marks) as S,
        _ => await super.executeNormal(task),
      };
}

void main() {
  final marking = _Marking();
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = .fullyLive;
  final reports = <String, Object>{};
  final afterFrame = <double>[];
  setUpAll(() async {
    preventAppNap();
    final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
    await RustLib.init(
      handler: marking,
      externalLibrary: .open(
        '@executable_path/../Frameworks/$stem.framework/$stem',
      ),
    );
    SchedulerBinding.instance.addPersistentFrameCallback((_) {
      final watch = Stopwatch()..start();
      scheduleMicrotask(() => afterFrame.add(watch.elapsedMicroseconds / 1000));
    });
  });

  Future<void> showPage(
    WidgetTester tester, {
    required bool table,
    required bool marked,
  }) async {
    marking.marks = const [];
    final folder = Directory.systemTemp.createTempSync('liquid-seams-');
    final workspace = WorkspaceState(
      await LiquidWorkspace.open(dir: folder.path, weekBegins: 0),
    );
    final open = (await workspace.start())!;
    final places = <BridgeReviewMark>[];
    Future<BridgeApplied> write(BridgeMutation change) =>
        workspace.workspace.apply(mutation: change);
    if (table) {
      final added = await write(
        mutation(.addDatabaseBlock, page: open.page, text: 'Expenses'),
      );
      final block = added.block!;
      final database = await workspace.read(query(.database, block: block));
      final name = database.database!.fields.first.id;
      for (final field in expenseFields.skip(1)) {
        await write(
          mutation(
            .addField,
            block: block,
            last: true,
            text: field.name,
            fieldKind: field.kind,
          ),
        );
      }
      for (var at = 0; at < things; at++) {
        final row = await write(mutation(.addRow, block: block, last: true));
        await write(
          mutation(
            .setCell,
            block: block,
            row: row.row,
            field: name,
            cell: textValue(.text, 'Row $at'),
          ),
        );
        places.add(
          BridgeReviewMark(
            kind: .cell,
            action: _change,
            block: block,
            row: row.row,
            field: name,
          ),
        );
      }
    } else {
      String? after;
      for (var at = 0; at < things; at++) {
        final added = await write(
          mutation(
            .addSection,
            page: open.page,
            after: after,
            text: 'Line $at keeps its place while others move past.',
          ),
        );
        after = added.view;
        places.add(
          BridgeReviewMark(kind: .block, action: _change, block: added.block!),
        );
      }
    }
    if (marked) {
      marking.marks = places;
      workspace.reviews.value = [
        BridgePending(
          action: _change,
          at: DateTime.now().millisecondsSinceEpoch,
          actor: const BridgeActor(kind: .agent, id: 'agent-scribe'),
          title: 'Changed',
          pages: [open.page],
        ),
      ];
    }
    workspace.open.value = open;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: AgentShell(state: null, workspace: workspace),
      ),
    );
    final shown = table ? find.text('Row 0') : find.byType(SectionEditor);
    final waited = Stopwatch()..start();
    while (shown.evaluate().isEmpty) {
      if (waited.elapsed > const Duration(minutes: 1)) {
        fail('The Page does not show.');
      }
      await tester.pump(const Duration(milliseconds: 100));
    }
    await tester.pumpAndSettle();
    expect(find.byType(LightSeam), marked ? findsWidgets : findsNothing);
  }

  Future<void> measure(WidgetTester tester, String name) async {
    final list = find.byWidgetPredicate(
      (widget) => widget is Scrollable && widget.axisDirection == .down,
    );
    final scrollable = [
      for (final element in list.evaluate())
        tester.state<ScrollableState>(find.byWidget(element.widget)),
    ].reduce((a, b) => a.position.extentTotal > b.position.extentTotal ? a : b);
    final at = tester.getCenter(find.byWidget(scrollable.widget));
    await Future<void>.delayed(const Duration(seconds: 3));
    afterFrame.clear();
    final timings = <FrameTiming>[];
    SchedulerBinding.instance.addTimingsCallback(timings.addAll);
    final toBuilt = <double>[];
    var farthest = 0.0;
    for (var index = 0; index < wheelEvents; index++) {
      final wheel = index < wheelEvents / 2 ? wheelDelta : -wheelDelta;
      final watch = Stopwatch()..start();
      await tester.sendEventToBinding(
        PointerScrollEvent(
          position: at,
          scrollDelta: Offset(0, wheel),
          kind: .mouse,
        ),
      );
      await SchedulerBinding.instance.endOfFrame;
      toBuilt.add(watch.elapsedMicroseconds / 1000);
      if (scrollable.position.pixels > farthest) {
        farthest = scrollable.position.pixels;
      }
      await Future<void>.delayed(const Duration(milliseconds: 16));
    }
    await Future<void>.delayed(const Duration(seconds: 2));
    SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
    expect(farthest, greaterThan(wheelEvents / 4 * wheelDelta));
    reports[name] = {
      'things': things,
      'wheel_events': wheelEvents,
      'wheel_delta_px': wheelDelta,
      'farthest_px': farthest,
      'event_to_frame_built_ms': spread(toBuilt),
      'vsync_to_build_ms': frameStarts(timings),
      'build_ms': spread([
        for (final timing in timings)
          timing.buildDuration.inMicroseconds / 1000,
      ]),
      'raster_ms': spread([
        for (final timing in timings)
          timing.rasterDuration.inMicroseconds / 1000,
      ]),
      'after_frame_ms': spread(afterFrame),
      'frames': timings.length,
    };
    binding.reportData = reports;
    stdout.writeln('SEAM_SCROLL ${jsonEncode({name: reports[name]})}');
    await tester.pumpWidget(const SizedBox.shrink());
  }

  for (final table in [false, true]) {
    for (final marked in [false, true]) {
      final name = '${table ? 'table' : 'page'}_${marked ? 'marked' : 'plain'}';
      testWidgets('scrolling $things things: $name', (tester) async {
        await showPage(tester, table: table, marked: marked);
        await measure(tester, name);
      });
    }
  }

  for (final waiting in [false, true]) {
    final name = 'below_${waiting ? 'waiting' : 'seen'}';
    testWidgets('scrolling above $things things: $name', (tester) async {
      final lights = SeamLights(
        read: () async => '{"until":${waiting ? 0 : things},"seen":{}}',
        write: (_) async {},
      );
      await lights.load();
      Widget content = Column(
        children: [
          for (var line = 0; line < things; line++)
            SizedBox(height: 28, child: Text('Line $line')),
          for (var at = 1; at <= things; at++)
            Padding(
              padding: const .all(8),
              child: LightSeam(
                lights: lights,
                change: (id: '$at', at: at),
                child: SizedBox(height: 28, child: Text('Changed $at')),
              ),
            ),
        ],
      );
      for (var level = 0; level < levels; level++) {
        content = Padding(padding: .zero, child: content);
      }
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Scaffold(body: SingleChildScrollView(child: content)),
        ),
      );
      await tester.pumpAndSettle();
      await measure(tester, name);
    });
  }
}
