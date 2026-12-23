import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/theme/light_seam.dart';
import 'package:liquid/src/theme/theme.dart';

import '../test/agent_review_test.dart' show announce, pendingOf;
import '../test/page_kit.dart';
import 'measuring.dart';

const things = 500;
const wheelEvents = 400;
const wheelDelta = 60.0;
const levels = 60;

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final reports = <String, Object>{};
  final afterFrame = <double>[];
  setUpAll(() {
    preventAppNap();
    SchedulerBinding.instance.addPersistentFrameCallback((_) {
      final watch = Stopwatch()..start();
      scheduleMicrotask(() => afterFrame.add(watch.elapsedMicroseconds / 1000));
    });
  });

  Future<void> measure(WidgetTester tester, String name) async {
    final list = find.byWidgetPredicate(
      (widget) =>
          widget is Scrollable && widget.axisDirection == AxisDirection.down,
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
          kind: PointerDeviceKind.mouse,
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
        final kit = PageKit();
        await kit.show(tester, [
          if (table)
            TablePart([
              for (var row = 0; row < things; row++)
                expenseRow('r$row', 'Row $row', '2026-11-01', 'food', 1, true),
            ])
          else
            for (var line = 0; line < things; line++)
              TextPart('Line $line keeps its place while others move past.'),
        ]);
        if (marked) {
          final views = kit.fake.views[kit.page]!;
          kit.fake.pending.add(pendingOf(kit, 'a1', 'Changed'));
          kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
            created: null,
            marks: [
              for (var at = 0; at < things; at++)
                BridgeReviewMark(
                  kind: table ? .cell : .block,
                  action: 'a1',
                  block: table ? views.last.block : views[at].block,
                  row: table ? 'r$at' : null,
                  field: table ? 'name' : null,
                ),
            ],
          );
          await announce(tester, kit);
        }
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
              padding: const EdgeInsets.all(8),
              child: LightSeam(
                lights: lights,
                change: (id: '$at', at: at),
                child: SizedBox(height: 28, child: Text('Changed $at')),
              ),
            ),
        ],
      );
      for (var level = 0; level < levels; level++) {
        content = Padding(padding: EdgeInsets.zero, child: content);
      }
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(body: SingleChildScrollView(child: content)),
        ),
      );
      await tester.pumpAndSettle();
      await measure(tester, name);
    });
  }
}
