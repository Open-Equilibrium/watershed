import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/shown_chat.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/session/chat_log.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

final _looked = <int>{};

class _Watched({required super.id, required super.kind, required super.turn})
    extends ItemView {
  @override
  BridgeItemKind get kind {
    _looked.add(turn);
    return super.kind;
  }
}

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
}) => ShownChat.read(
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
  test('an event in a long thread looks at the items of its own turn', () {
    final turns = [
      for (var turn = 1; turn <= 50; turn++)
        turnOf(
          turn,
          status: turn == 50 ? .running : .completed,
          startedMs: turn * 10,
          endedMs: turn * 10 + 5,
          checkpoint: turn < 50,
        ),
    ];
    final views = [
      for (final turn in turns)
        for (var index = 0; index < 40; index++)
          _Watched(
            id: turn.number * 100 + index,
            kind: index == 0 ? .userMessage : .commandExecution,
            turn: turn.number,
          ),
    ];
    final log = ChatLog(views, turns);
    final before = _read(null, log, turns);
    expect(_looked, hasLength(50));

    _looked.clear();
    log.touch(views.last);
    final touched = _read(before, log, turns);
    expect(_looked, {50});

    _looked.clear();
    log.add(_Watched(id: 9000, kind: .commandExecution, turn: 50));
    final added = _read(touched, log, turns);
    expect(_looked, {50});
    expect(added.items, hasLength(before.items.length + 1));
  });

  test('a thread kept through any events shows what a whole read shows', () {
    for (var seed = 0; seed < 400; seed++) {
      _random(Random(seed), 'seed $seed');
    }
  });

  test('earlier items read in pages stand where a whole read has them', () {
    final dice = Random(3);
    for (var round = 0; round < 300; round++) {
      final views = <ItemView>[];
      for (var turn = 1; turn <= 8; turn++) {
        final strayed = max(1, turn - dice.nextInt(12) ~/ 9);
        for (var index = dice.nextInt(4); index >= 0; index--) {
          views.add(
            ItemView(
              id: views.length + 1,
              kind: .assistantMessage,
              turn: strayed,
            ),
          );
        }
      }
      final turns = [for (var turn = 1; turn <= 8; turn++) turnOf(turn)];
      final cuts = [
        for (var cut = 0; cut < 3; cut++) dice.nextInt(views.length + 1),
      ]..sort();
      final log = ChatLog(views.sublist(cuts.last), turns);
      for (final (page, cut) in [
        0,
        ...cuts.take(2),
      ].indexed.toList().reversed) {
        log.addEarlier(views.sublist(cut, cuts[page]));
      }
      List<int> ids(ChatLog log) => [for (final item in log.items) item.id];
      expect(ids(log), ids(ChatLog(views, turns)), reason: 'round $round');
    }
  });

  test('a late item stands where a whole read has it', () {
    final dice = Random(5);
    List<int> ids(ChatLog log) => [for (final item in log.items) item.id];
    final turns = [for (var turn = 1; turn <= 8; turn++) turnOf(turn)];
    for (var round = 0; round < 300; round++) {
      final views = [
        for (var place = -3; place < 30; place++)
          ItemView(
            id: place + 4,
            kind: .assistantMessage,
            turn: max(1, place ~/ 4 - dice.nextInt(12) ~/ 9),
            place: place < 0 ? null : place,
          ),
      ];
      final late = [
        for (final view in views.skip(3))
          if (dice.nextInt(3) == 0) view,
      ]..shuffle(dice);
      final read = views.where((view) => !late.contains(view)).toList();
      final log = ChatLog(read, turns);
      late.forEach(log.add);
      final whole = ids(ChatLog(views, turns));
      expect(ids(log), whole, reason: 'round $round');
      final again = ChatLog([...read, ...late], turns);
      expect(ids(again), whole, reason: 'round $round');
    }
  });

  test('a window marks the last visit and places mentions only in what is '
      'read', () {
    final turns = [
      for (var turn = 1; turn <= 6; turn++) turnOf(turn, startedMs: turn * 10),
    ];
    final log = ChatLog([
      for (var turn = 3; turn <= 6; turn++) ...[
        ItemView(id: turn * 10 + 1, kind: .userMessage, turn: turn),
        ItemView(id: turn * 10 + 2, kind: .assistantMessage, turn: turn),
      ],
    ]);
    ShownChat read(int visited, {bool isWindow = true}) => _read(
      null,
      log,
      turns,
      visited: visited,
      isWindow: isWindow,
      mentions: [_mention(25), _mention(45)],
    );
    expect(read(45).divider, 51);
    expect(read(25).divider, 31);
    expect(read(25, isWindow: false).divider, isNull);
    expect(read(15).divider, isNull);
    expect(read(45).mentionsAfter.keys, [42]);
    expect(read(45, isWindow: false).mentionsAfter.keys, [31, 42]);
  });

  test('an unchanged turn keeps its row at the end', () {
    final turns = [turnOf(1, checkpoint: true, endedMs: 5)];
    final log = ChatLog([ItemView(id: 1, kind: .userMessage, turn: 1)], turns);
    final end = log.items.last;
    expect(end.turnEnd, turns.single);
    log.showTurns([turnOf(1, checkpoint: true, endedMs: 5)]);
    expect(log.items.last, same(end));
    log.showTurns([turnOf(1, checkpoint: false, endedMs: 5)]);
    expect(log.items.single.id, 1);
  });
}

void _random(Random random, String reason) {
  const kinds = [
    BridgeItemKind.userMessage,
    BridgeItemKind.assistantMessage,
    BridgeItemKind.commandExecution,
    BridgeItemKind.commandExecution,
    BridgeItemKind.reasoning,
    BridgeItemKind.event,
    BridgeItemKind.approvalRequest,
  ];
  BridgeTurn turn(int number, BridgeTurnStatus status) => turnOf(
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
                      BridgeChatEventState.values[random.nextInt(
                        BridgeChatEventState.values.length,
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
