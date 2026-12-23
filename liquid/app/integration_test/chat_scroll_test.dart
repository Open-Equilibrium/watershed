import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:liquid/src/agent/chat_item.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';

import '../test/fake_backend.dart';
import 'diagrams.dart';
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

List<BridgeTranscriptItem> transcript(String? fence) {
  final items = <BridgeTranscriptItem>[];
  var id = 0;
  for (var turn = 1; turn <= turns; turn++) {
    items.add(
      chatItem(
        item(++id, .userMessage, ended: true),
        turn,
        'Please continue with step $turn and explain what changed.',
      ),
    );
    items.add(
      chatItem(
        item(++id, .reasoning, ended: true),
        turn,
        'Looking at the reader module and its callers before step $turn.',
      ),
    );
    for (var tool = 0; tool < 5; tool++) {
      items.add(
        chatItem(
          item(
            ++id,
            .commandExecution,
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
        item(++id, .assistantMessage, ended: true, messageId: 'message-$turn'),
        turn,
        [
          answer.replaceAll('%', '$turn'),
          if (fence != null && turn > turns - diagramTurns)
            for (var n = 0; n < diagramsPerTurn; n++)
              diagram(fence, turn * diagramsPerTurn + n),
        ].join(),
      ),
    );
    if (turn % renderEvery == 0) {
      items.add(
        chatItem(
          item(
            ++id,
            .dynamicToolCall,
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
    final reply = item(id, .assistantMessage);
    yield event(.itemStarted, ++sequence, turn: turns, item: reply);
    for (var count = 0; count < deltasPerReply; count++) {
      yield event(.contentDelta, ++sequence, item: reply, text: delta);
    }
    yield event(.itemCompleted, ++sequence, item: reply);
    final command = item(
      id + 1,
      .commandExecution,
      tool: 'Ran',
      target: 'cargo test -p reader',
    );
    yield event(.itemStarted, ++sequence, turn: turns, item: command);
    yield event(.itemCompleted, ++sequence, item: command);
  }
}

Map<Element, double> rowTops() => {
  for (final element in find.byType(ItemTile).evaluate())
    element: (element.renderObject! as RenderBox).localToGlobal(.zero).dy,
};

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

  for (final (streaming, fence) in [
    (false, null),
    (true, null),
    (false, 'text'),
    (false, 'mermaid'),
  ]) {
    testWidgets('scrolling a long agent thread'
        '${streaming ? ' while a turn streams' : ''}'
        '${fence == null ? '' : ' with diagrams as $fence'}', (tester) async {
      final host = FakeAgentHost();
      final turnList = [
        for (var turn = 1; turn <= turns; turn++)
          turnOf(
            turn,
            status: streaming && turn == turns ? .running : .completed,
          ),
      ];
      host.session
        ..current = snapshotOf(transcript: transcript(fence), turns: turnList)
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
          theme: liquidTheme(.light),
          home: AgentShell(state: state, parseDiff: parsePatch),
        ),
      );
      await tester.pumpAndSettle();
      final list = find.descendant(
        of: find.byType(ChatView),
        matching: find.byType(Scrollable),
      );
      final scrollable = tester.state<ScrollableState>(list.first);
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
      final drift = <double>[];
      final seen = <String>{};
      var before = <Element, double>{};
      final measured = await wheeled(
        tester,
        list.first,
        events: wheelEvents,
        delta: -wheelDelta,
        before: () => before = rowTops(),
        after: (wheel) {
          final after = rowTops();
          seen.addAll(drawnDiagrams());
          final kept = before.keys.where(after.containsKey);
          if (kept.isNotEmpty && scrollable.position.pixels > wheelDelta) {
            drift.add((after[kept.first]! - before[kept.first]! + wheel).abs());
          }
        },
        done: () => stream?.cancel(),
      );
      final name = [
        'chat_scroll',
        if (streaming) 'streaming',
        if (fence == 'text') 'diagrams_as_code',
        if (fence == 'mermaid') 'diagrams',
      ].join('_');
      reports[name] = {
        'turns': turns,
        'items': items,
        'html_renders': turns ~/ renderEvery,
        'stream_events': sent,
        ...measured,
        'row_drift_px': {
          ...spread(drift),
          'moved_events': drift.where((moved) => moved > 0.5).length,
        },
        'rss_mb': [memory >> 20, ProcessInfo.currentRss >> 20],
        if (fence == 'mermaid') 'diagrams': seen.length,
      };
      binding.reportData = reports;
      stdout.writeln('${name.toUpperCase()} ${jsonEncode(reports[name])}');
      if (fence == 'mermaid') {
        expect(seen.length, greaterThanOrEqualTo(diagramsShown));
      }
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
}
