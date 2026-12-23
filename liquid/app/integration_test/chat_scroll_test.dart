import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart'
    show ExternalLibrary;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/agent/chat_item.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/diagram_picture.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';

import '../test/fake_backend.dart';
import 'measuring.dart';

const turns = 150;
const wheelEvents = 400;
const wheelDelta = 60.0;
const renderEvery = 3;
const diagramsPerTurn = 3;
const diagramTurns = 10;
const diagramsShown = 20;
const streamEvery = Duration(milliseconds: 50);
const deltasPerReply = 15;
const delta = 'The reader keeps its **contract** while more text arrives. ';

String forecast(int turn) =>
    '<!doctype html><html><head><style>'
    'body{font-family:sans-serif;margin:0;padding:16px}'
    '.day{display:flex;justify-content:space-between;padding:8px;'
    'border-bottom:1px solid #ddd}.bar{height:8px;border-radius:4px;'
    'background:linear-gradient(90deg,#0d9488,#d97706)}'
    '</style></head><body><h2>Forecast $turn</h2>'
    '${[for (var day = 0; day < 10; day++) '<div class="day"><span>Day $day</span><span>${12 + day}°</span><div class="bar" style="width:${40 + day * 5}%"></div></div>'].join()}'
    '</body></html>';

const answer = '''
## Result for step %

The change keeps the **public contract** and moves the parsing into `reader.rs`, so every caller sees the same `Outcome`.

- The reader now streams lines instead of buffering the whole file.
- Errors carry the line number and the [source](https://example.com/source).
- The old `parse_all` helper is gone.

```rust
pub fn read(input: &str) -> Result<Vec<Outcome>, ReadError> {
    let mut out = Vec::new();
    for (number, line) in input.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let outcome = Outcome::parse(trimmed)
            .map_err(|error| ReadError::at(number + 1, error))?;
        out.push(outcome);
    }
    Ok(out)
}
```

1. Run `cargo test -p reader`.
2. Check the snapshot in `tests/reader.rs`.

That is all for this step; the next one updates the callers.
''';

String diagram(int number) =>
    """

```mermaid
flowchart LR
  A[Reader $number] -->|lines| B(Parser)
  B --> C{Known?}
  C -->|yes| D[(Store)]
  C -->|no| E((Report))
  D --> F[Caller $number]
  E --> F
```
""";

List<BridgeTranscriptItem> transcript({bool diagrams = false}) {
  final items = <BridgeTranscriptItem>[];
  var id = 0;
  for (var turn = 1; turn <= turns; turn++) {
    items.add(
      chatItem(
        item(++id, BridgeItemKind.userMessage, ended: true),
        turn,
        'Please continue with step $turn and explain what changed.',
      ),
    );
    items.add(
      chatItem(
        item(++id, BridgeItemKind.reasoning, ended: true),
        turn,
        'Looking at the reader module and its callers before step $turn.',
      ),
    );
    for (var tool = 0; tool < 5; tool++) {
      items.add(
        chatItem(
          item(
            ++id,
            BridgeItemKind.commandExecution,
            tool: 'Ran',
            target: 'cargo test -p reader --test reader_$tool',
            ended: true,
            durationMs: 1200 + tool,
          ),
          turn,
          '',
        ),
      );
    }
    items.add(
      chatItem(
        item(
          ++id,
          BridgeItemKind.assistantMessage,
          ended: true,
          messageId: 'message-$turn',
        ),
        turn,
        [
          answer.replaceAll('%', '$turn'),
          if (diagrams && turn > turns - diagramTurns)
            for (var n = 0; n < diagramsPerTurn; n++)
              diagram(turn * diagramsPerTurn + n),
        ].join(),
      ),
    );
    if (turn % renderEvery == 0) {
      items.add(
        chatItem(
          item(
            ++id,
            BridgeItemKind.dynamicToolCall,
            ended: true,
            render: BridgeHtmlRender(
              attachmentId: 'render-$turn',
              title: 'Forecast $turn',
              height: 420,
              heights: const [],
            ),
          ),
          turn,
          '',
        ),
      );
    }
  }
  return items;
}

Iterable<BridgeEvent> streamed(int firstId) sync* {
  var sequence = 0;
  for (var id = firstId; ; id += 2) {
    final reply = item(id, BridgeItemKind.assistantMessage);
    yield event(
      BridgeEventKind.itemStarted,
      ++sequence,
      turn: turns,
      item: reply,
    );
    for (var count = 0; count < deltasPerReply; count++) {
      yield event(
        BridgeEventKind.contentDelta,
        ++sequence,
        item: reply,
        text: delta,
      );
    }
    yield event(BridgeEventKind.itemCompleted, ++sequence, item: reply);
    final command = item(
      id + 1,
      BridgeItemKind.commandExecution,
      tool: 'Ran',
      target: 'cargo test -p reader',
    );
    yield event(
      BridgeEventKind.itemStarted,
      ++sequence,
      turn: turns,
      item: command,
    );
    yield event(BridgeEventKind.itemCompleted, ++sequence, item: command);
  }
}

Map<Element, double> rowTops() => {
  for (final element in find.byType(ItemTile).evaluate())
    element: (element.renderObject! as RenderBox).localToGlobal(Offset.zero).dy,
};

Iterable<String> drawnDiagrams() => [
  for (final picture in find.byType(DiagramPicture).evaluate())
    if (find
        .descendant(
          of: find.byWidget(picture.widget),
          matching: find.byType(Image),
        )
        .evaluate()
        .isNotEmpty)
      (picture.widget as DiagramPicture).source,
];

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final reports = <String, Object>{};

  setUpAll(() async {
    preventAppNap();
    final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
    await RustLib.init(
      externalLibrary: ExternalLibrary.open(
        '@executable_path/../Frameworks/$stem.framework/$stem',
      ),
    );
  });

  for (final (streaming, diagrams) in [
    (false, false),
    (true, false),
    (false, true),
  ]) {
    testWidgets('scrolling a long agent thread'
        '${streaming ? ' while a turn streams' : ''}'
        '${diagrams ? ' with diagrams' : ''}', (tester) async {
      final host = FakeAgentHost();
      final turnList = [
        for (var turn = 1; turn <= turns; turn++)
          turnOf(
            turn,
            status: streaming && turn == turns
                ? BridgeTurnStatus.running
                : BridgeTurnStatus.completed,
          ),
      ];
      host.session
        ..current = snapshotOf(
          transcript: transcript(diagrams: diagrams),
          turns: turnList,
        )
        ..turnList = turnList
        ..chosen = choiceOf('claude-opus-5-5')
        ..sessionTitle = 'Long thread'
        ..renderPages.addAll({
          for (var turn = renderEvery; turn <= turns; turn += renderEvery)
            'render-$turn': forecast(turn),
        });
      final state = SessionState(host);
      await tester.pump();
      expect(await state.openThread('thread-1', root: acmeRoot), isTrue);
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: AgentShell(state: state, parseDiff: parsePatch),
        ),
      );
      await tester.pumpAndSettle();
      final list = find.descendant(
        of: find.byType(ChatView),
        matching: find.byType(Scrollable),
      );
      final scrollable = tester.state<ScrollableState>(list.first);
      final at = tester.getCenter(list.first);
      final items = host.session.current.transcript.length;
      final events = streamed(items + 1).iterator;
      var sent = 0;
      final stream = streaming
          ? Timer.periodic(streamEvery, (_) {
              events.moveNext();
              host.session.emit(events.current);
              sent++;
            })
          : null;

      final memory = ProcessInfo.currentRss;
      final timings = <FrameTiming>[];
      SchedulerBinding.instance.addTimingsCallback(timings.addAll);
      final toBuilt = <double>[];
      final drift = <double>[];
      final seen = <String>{};
      var farthest = 0.0;
      for (var index = 0; index < wheelEvents; index++) {
        final wheel = index < wheelEvents / 2 ? -wheelDelta : wheelDelta;
        final before = rowTops();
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
        final after = rowTops();
        seen.addAll(drawnDiagrams());
        final kept = before.keys.where(after.containsKey);
        if (kept.isNotEmpty && scrollable.position.pixels > wheelDelta) {
          drift.add((after[kept.first]! - before[kept.first]! + wheel).abs());
        }
      }
      stream?.cancel();
      await Future<void>.delayed(const Duration(seconds: 2));
      SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
      expect(farthest, greaterThan(wheelEvents / 4 * wheelDelta));
      final build = [
        for (final timing in timings)
          timing.buildDuration.inMicroseconds / 1000,
      ];
      final raster = [
        for (final timing in timings)
          timing.rasterDuration.inMicroseconds / 1000,
      ];
      final name = streaming
          ? 'chat_scroll_streaming'
          : diagrams
          ? 'chat_scroll_diagrams'
          : 'chat_scroll';
      reports[name] = {
        'turns': turns,
        'items': items,
        'html_renders': turns ~/ renderEvery,
        'wheel_events': wheelEvents,
        'wheel_delta_px': wheelDelta,
        'stream_events': sent,
        'farthest_px': farthest,
        'event_to_frame_built_ms': spread(toBuilt),
        'vsync_to_build_ms': frameStarts(timings),
        'build_ms': spread(build),
        'raster_ms': spread(raster),
        'row_drift_px': {
          ...spread(drift),
          'moved_events': drift.where((moved) => moved > 0.5).length,
        },
        'frames': timings.length,
        'rss_mb': [memory >> 20, ProcessInfo.currentRss >> 20],
        if (diagrams) 'diagrams': seen.length,
      };
      binding.reportData = reports;
      stdout.writeln('${name.toUpperCase()} ${jsonEncode(reports[name])}');
      if (diagrams) {
        expect(seen.length, greaterThanOrEqualTo(diagramsShown));
      }
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
}
