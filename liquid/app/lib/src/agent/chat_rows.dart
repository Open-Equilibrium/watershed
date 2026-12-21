import '../format.dart';
import '../rust/api/events.dart';
import '../rust/api/thread.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import 'chat_settings.dart';
import 'agent_chat.dart';
import 'event_rows.dart';

List<List<ItemView>> groupRows(List<ItemView> items, AgentExtras extras) {
  bool plain(ItemView item) =>
      isWork(item) &&
      item.turnEnd == null &&
      item.routine == null &&
      !extras.divider.contains(item.id);
  bool endsWithExtras(ItemView item) =>
      extras.lastOfTurn.contains(item.id) ||
      (extras.mentionsAfter[item.id]?.isNotEmpty ?? false);
  final rows = <List<ItemView>>[];
  for (final item in items) {
    if (rows.isNotEmpty &&
        plain(item) &&
        plain(rows.last.last) &&
        rows.last.last.turn == item.turn &&
        !endsWithExtras(rows.last.last)) {
      rows.last.add(item);
    } else {
      rows.add([item]);
    }
  }
  return rows;
}

typedef _Fold = ({String label, bool open});

({List<List<ItemView>> rows, Map<int, _Fold> folds}) foldTurns(
  List<List<ItemView>> rows,
  AgentExtras extras,
  List<BridgeTurn> turns,
  Set<int> unfolded,
) {
  final finished = {
    for (final turn in turns)
      if (turn.status == BridgeTurnStatus.completed ||
          turn.status == BridgeTurnStatus.aborted)
        turn.number.toInt(): turn,
  };
  final lastReply = <int, int>{
    for (final row in rows)
      for (final item in row)
        if (item.kind == BridgeItemKind.assistantMessage &&
            item.turnEnd == null)
          item.turn: item.id,
  };
  final lastCompaction = <int, int>{
    for (final row in rows)
      if (row.first.facts.value.event?.kind == BridgeChatEventKind.compaction)
        row.first.turn: row.first.id,
  };
  bool folds(ItemView item) => switch (item.facts.value.event) {
    final event? => !eventStays(event) && lastCompaction[item.turn] != item.id,
    null => false,
  };
  bool hidden(List<ItemView> row) {
    final item = row.first;
    final last = row.last;
    return finished.containsKey(item.turn) &&
        item.turnEnd == null &&
        item.routine == null &&
        !extras.divider.contains(item.id) &&
        !extras.lastOfTurn.contains(last.id) &&
        (extras.mentionsAfter[last.id]?.isEmpty ?? true) &&
        (isWork(item) ||
            folds(item) ||
            (item.kind == BridgeItemKind.assistantMessage &&
                lastReply[item.turn] != item.id));
  }

  final working = {
    for (final row in rows)
      if (hidden(row) &&
          row.first.kind != BridgeItemKind.assistantMessage &&
          row.first.facts.value.event?.kind != BridgeChatEventKind.compaction)
        row.first.turn,
  };
  final opened = <int, _Fold>{};
  final kept = <List<ItemView>>[];
  final started = <int>{};
  for (final row in rows) {
    final turn = row.first.turn;
    if (!working.contains(turn) || !hidden(row)) {
      kept.add(row);
    } else if (started.add(turn)) {
      opened[row.first.id] = (
        label: _foldLabel(finished[turn]!),
        open: unfolded.contains(turn),
      );
      kept.add(row);
    } else if (unfolded.contains(turn)) {
      kept.add(row);
    }
  }
  return (rows: kept, folds: opened);
}

String _foldLabel(BridgeTurn turn) {
  final started = turn.startedMs;
  final ended = turn.endedMs;
  final elapsed = started == null || ended == null
      ? null
      : formatElapsed((ended - started).toInt());
  return switch ((turn.status == BridgeTurnStatus.aborted, elapsed)) {
    (true, null) => 'You stopped this response',
    (true, final time?) => 'You stopped after $time',
    (false, null) => 'Worked',
    (false, final time?) => 'Worked for $time',
  };
}

List<ItemView> shownItems(
  List<ItemView> items,
  ToolCallVisibility visibility,
) => switch (visibility) {
  ToolCallVisibility.showAll => items,
  ToolCallVisibility.hideSuccessful => [
    for (final item in items)
      if (!(isToolCall(item) && _succeeded(item))) item,
  ],
  ToolCallVisibility.hideAll => [
    for (final item in items)
      if (!isToolCall(item)) item,
  ],
  ToolCallVisibility.zen => [
    for (final item in items)
      if (!isWork(item) && !_isSubagent(item)) item,
  ],
};

bool isWork(ItemView item) =>
    isToolCall(item) || item.kind == BridgeItemKind.reasoning;

bool _succeeded(ItemView item) => item.state == StepStatus.completed;

bool isToolCall(ItemView item) =>
    item.opening == BridgeOpening.none &&
    item.render.value == null &&
    item.sent.value == null &&
    switch (item.kind) {
      BridgeItemKind.userMessage ||
      BridgeItemKind.assistantMessage ||
      BridgeItemKind.reasoning ||
      BridgeItemKind.error ||
      BridgeItemKind.systemNotice ||
      BridgeItemKind.taskList ||
      BridgeItemKind.event ||
      BridgeItemKind.proposedPlan => false,
      _ => true,
    };

Map<int, ({bool last, bool alwaysVisible})> replyPlaces(
  List<ItemView> items,
  Set<int> running,
) {
  final found = <int, ({bool last, bool alwaysVisible})>{};
  final after = <int, ({bool reply, bool tools})>{};
  for (final item in items.reversed) {
    final tail = after[item.turn] ?? (reply: false, tools: false);
    final reply =
        item.kind == BridgeItemKind.assistantMessage && item.turnEnd == null;
    if (reply && !running.contains(item.turn)) {
      found[item.id] = (
        last: !tail.reply,
        alwaysVisible: !tail.reply && tail.tools,
      );
    }
    after[item.turn] = (
      reply: tail.reply || reply,
      tools: tail.tools || isToolCall(item),
    );
  }
  return found;
}

int subagentsAtTail(List<ItemView> items) => items.reversed
    .where((item) => item.turnEnd == null)
    .map((item) => item.facts.value.event)
    .takeWhile((event) => event?.kind == BridgeChatEventKind.subagent)
    .where((event) => !eventRests(event!))
    .length;

bool _isSubagent(ItemView item) =>
    item.facts.value.event?.kind == BridgeChatEventKind.subagent;

int? activeAgents(List<ItemView> items, int turn) {
  final agents = [
    for (final item in items)
      if (item.turn == turn && _isSubagent(item)) item.facts.value.event!,
  ];
  return agents.isEmpty
      ? null
      : agents.where((event) => !eventRests(event)).length;
}

bool foldsWithAgents(ItemView item) =>
    isWork(item) ||
    (_isSubagent(item) &&
        !const {
          BridgeChatEventState.failed,
          BridgeChatEventState.waiting,
        }.contains(item.facts.value.event!.state));

bool onlyCompacts(List<ItemView> items, int turn) {
  final work = [
    for (final item in items)
      if (item.turn == turn &&
          item.turnEnd == null &&
          item.kind != BridgeItemKind.userMessage)
        item,
  ];
  return work.isNotEmpty && work.every(isCompacting);
}

bool isCompacting(ItemView item) => switch (item.facts.value.event) {
  final event? =>
    event.kind == BridgeChatEventKind.compaction && !eventRests(event),
  null => false,
};

bool isWithdrawn(ItemView item) =>
    item.kind == BridgeItemKind.assistantMessage &&
    item.turnEnd == null &&
    item.outcome.value != null &&
    item.sent.value == null &&
    item.opening == BridgeOpening.none &&
    item.text.value.trim().isEmpty;
