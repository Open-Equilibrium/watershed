import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/shown_chat.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/chat_log.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

ShownChat _read(
  ShownChat? before,
  ChatLog log,
  List<BridgeTurn> turns, {
  ToolCallVisibility visibility = .showAll,
  Set<int> limited = const {},
  Set<int> unfolded = const {},
  List<BridgeMention> mentions = const [],
  int? visited,
  bool whole = false,
  bool isWindow = false,
}) => .read(
  before,
  spans: whole
      ? [
          [...log.items],
        ]
      : log.items.parts,
  visibility: visibility,
  limited: limited,
  linked: false,
  whole: !isWindow,
  turns: turns,
  unfolded: unfolded,
  mentions: mentions,
  visited: visited,
);

BridgeMention _mention(int createdMs) => BridgeMention(
  agent: 'news-bot',
  name: 'news-bot',
  title: 'News',
  icon: '',
  thread: 'thread-1',
  message: 'm$createdMs',
  text: '',
  createdMs: createdMs,
  answered: true,
  answer: '',
);

Object _said(ShownChat shown, int turn) => (
  items: [for (final item in shown.items) item.id].join(' '),
  prompts: [for (final item in shown.prompts) item.id].join(' '),
  rows: _ids(shown.rows),
  folded: _ids(shown.rowsFoldingAgents(turn)),
  around: [
    for (final item in shown.itemsAround(turn))
      if (item.turn == turn) item.id,
  ].join(' '),
  folds: _joined(shown, (part) => part.folds),
  replies: _joined(shown, (part) => part.replies),
  ends: [for (final part in shown.parts) ...part.lastOfTurn].join(' '),
  divider: shown.divider,
  compacting: shown.compacting,
  mentions:
      '${shown.mentionsAfter.map((item, mentions) => MapEntry(item, [for (final m in mentions) m.message]))}',
);

String _ids(List<List<ItemView>> rows) => [
  for (final row in rows) [for (final item in row) item.id].join(','),
].join(' ');

String _joined(ShownChat shown, Map<int, Object> Function(ShownPart) of) {
  final all = [for (final part in shown.parts) ...of(part).entries]
    ..sort((a, b) => a.key.compareTo(b.key));
  return '$all';
}

void main() {
  test('a thread kept through any events shows what a whole read shows', () {
    for (var seed = 0; seed < 400; seed++) {
      _random(Random(seed), 'seed $seed');
    }
  });

  test('a window places no mention from before what is read', () {
    final turns = [
      for (var turn = 1; turn <= 6; turn++) turnOf(turn, startedMs: turn * 10),
    ];
    final log = ChatLog([
      for (var turn = 3; turn <= 6; turn++) ...[
        ItemView(id: turn * 10 + 1, kind: .userMessage, turn: turn),
        ItemView(id: turn * 10 + 2, kind: .assistantMessage, turn: turn),
      ],
    ]);
    final shown = _read(
      null,
      log,
      turns,
      isWindow: true,
      mentions: [_mention(25), _mention(45)],
    );
    expect(shown.mentionsAfter.keys, [42]);
  });

  test('a turn split between two pages ends once, after its last item', () {
    ItemView said(int id, int turn) =>
        ItemView(id: id, kind: .assistantMessage, turn: turn);
    final log = ChatLog([said(3, 2)], [turnOf(1), turnOf(2)]);
    log.addEarlier([said(1, 1), said(2, 2)]);
    expect([for (final item in log.items) item.id], [1, -1, 2, 3, -2]);
  });
}

void _random(Random random, String reason) {
  const kinds = [
    ItemKind.userMessage,
    ItemKind.assistantMessage,
    ItemKind.commandExecution,
    ItemKind.commandExecution,
    ItemKind.reasoning,
    ItemKind.event,
    ItemKind.approvalRequest,
  ];
  BridgeTurn turn(int number, TurnStatus status) => turnOf(
    number,
    status: status,
    startedMs: random.nextInt(8) == 0 ? null : number * 10,
    endedMs: number * 10 + random.nextInt(9),
    checkpoint: random.nextBool(),
  );
  var turns = [turn(1, .running)];
  var visibility = ToolCallVisibility.showAll;
  var limited = <int>{};
  var mentions = <BridgeMention>[];
  int? visited;
  final unfolded = <int>{};
  final views = <ItemView>[];
  final log = ChatLog(const [], turns);
  ShownChat? shown;
  for (var step = 0; step < 60; step++) {
    switch (random.nextInt(12)) {
      case < 5:
        final view = ItemView(
          id: views.length + 1,
          kind: kinds[random.nextInt(kinds.length)],
          turn: random.nextInt(12) == 0
              ? random.nextInt(turns.length + 1)
              : turns.last.number,
        );
        views.add(view);
        log.add(view);
      case < 8 when views.isNotEmpty:
        final view =
            views[max(0, views.length - 1 - random.nextInt(views.length))];
        final part = BridgeItem(
          id: view.id,
          kind: view.kind,
          ended: true,
          failed: random.nextBool(),
          stopped: false,
          declined: false,
          files: const [],
          sizes: const [],
          steps: const [],
          opening: .none,
          warning: false,
          event: view.kind != .event
              ? null
              : BridgeChatEvent(
                  kind: random.nextBool() ? .subagent : .compaction,
                  state:
                      .values[random.nextInt(
                        ChatEventState.values.length,
                      )],
                  from: const [],
                ),
        );
        view.update(part);
        if (random.nextBool()) {
          view
            ..end(part)
            ..text.value = random.nextBool() ? 'Done.' : '';
        }
        log.touch(view);
      case 8:
        turns = [
          for (final before in turns)
            random.nextInt(4) == 0
                ? turn(before.number, before.status)
                : before,
        ];
        turns.last = turn(
          turns.length,
          random.nextBool() ? .completed : .aborted,
        );
        turns.add(turn(turns.length + 1, .running));
        log.showTurns(turns);
      case 9:
        final number = 1 + random.nextInt(turns.length);
        if (!unfolded.remove(number)) unfolded.add(number);
      case 10:
        mentions = [
          for (var count = random.nextInt(3); count > 0; count--)
            _mention(random.nextInt(turns.length * 10 + 20)),
        ];
        visited = random.nextBool() ? null : random.nextInt(turns.length * 10);
      case _:
        if (random.nextInt(4) == 0) {
          visibility = ToolCallVisibility
              .values[random.nextInt(ToolCallVisibility.values.length)];
        }
        limited = {if (views.isNotEmpty) 1 + random.nextInt(views.length)};
    }
    expect(
      [for (final item in log.items) (item.id, item.turnEnd)],
      _wholeLog(views, turns),
      reason: reason,
    );
    ShownChat read(ShownChat? before, {required bool whole}) => _read(
      before,
      log,
      turns,
      visibility: visibility,
      limited: limited,
      unfolded: unfolded,
      mentions: mentions,
      visited: visited,
      whole: whole,
    );
    shown = read(shown, whole: false);
    expect(
      _said(shown, turns.last.number),
      _said(read(null, whole: true), turns.last.number),
      reason: '$reason, step $step',
    );
    for (final (index, row) in shown.rows.indexed) {
      expect(shown.rowOf(row.first, shown.rows), index, reason: reason);
    }
  }
}

List<(int, BridgeTurn?)> _wholeLog(
  List<ItemView> views,
  List<BridgeTurn> turns,
) => [
  for (final (index, view) in views.indexed) ...[
    (view.id, null),
    if (views.lastIndexWhere((other) => other.turn == view.turn) == index)
      for (final turn in turns)
        if (turn.checkpoint && turn.number == view.turn) (-turn.number, turn),
  ],
];
