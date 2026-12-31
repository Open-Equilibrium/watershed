import '../format.dart';
import '../rust/api/thread.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import 'chat_settings.dart';
import 'event_rows.dart';

typedef RowBreaks = ({int? before, Set<int> after});

List<List<ItemView>> groupRows(List<ItemView> items, RowBreaks breaks) {
  bool plain(ItemView item) =>
      isWork(item) &&
      item.turnEnd == null &&
      item.routine == null &&
      breaks.before != item.id;
  final rows = <List<ItemView>>[];
  for (final item in items) {
    if (rows.isNotEmpty &&
        plain(item) &&
        plain(rows.last.last) &&
        rows.last.last.turn == item.turn &&
        !breaks.after.contains(rows.last.last.id)) {
      rows.last.add(item);
    } else {
      rows.add([item]);
    }
  }
  return rows;
}

typedef Fold = ({String label, bool open});

({List<List<ItemView>> rows, Map<int, Fold> folds}) foldTurns(
  List<List<ItemView>> rows,
  RowBreaks breaks,
  List<BridgeTurn> turns,
  Set<int> unfolded,
) {
  final finished = {
    for (final turn in turns)
      if (turn.status == .completed || turn.status == .aborted)
        turn.number.toInt(): turn,
  };
  final lastReply = <int, int>{
    for (final row in rows)
      for (final item in row)
        if (item.kind == .assistantMessage && item.turnEnd == null)
          item.turn: item.id,
  };
  final lastCompaction = <int, int>{
    for (final row in rows)
      if (row.first.facts.value.event?.kind == .compaction)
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
        breaks.before != item.id &&
        !breaks.after.contains(last.id) &&
        (isWork(item) ||
            item.kind == .approvalRequest ||
            folds(item) ||
            (item.kind == .assistantMessage &&
                lastReply[item.turn] != item.id));
  }

  final working = {
    for (final row in rows)
      if (hidden(row) &&
          row.first.kind != .assistantMessage &&
          row.first.facts.value.event?.kind != .compaction)
        row.first.turn,
  };
  final opened = <int, Fold>{};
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
  return switch ((turn.status == .aborted, elapsed)) {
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
  .showAll => items,
  .hideSuccessful => [
    for (final item in items)
      if (!(isToolCall(item) && _succeeded(item))) item,
  ],
  .hideAll => [
    for (final item in items)
      if (!isToolCall(item)) item,
  ],
  .zen => [
    for (final item in items)
      if (!isWork(item) && !_isSubagent(item) && item.kind != .approvalRequest)
        item,
  ],
};

bool isWork(ItemView item) => isToolCall(item) || item.kind == .reasoning;

bool _succeeded(ItemView item) => item.state == .completed;

bool isToolCall(ItemView item) =>
    item.opening == .none &&
    item.render.value == null &&
    item.sent.value == null &&
    switch (item.kind) {
      .userMessage ||
      .assistantMessage ||
      .reasoning ||
      .error ||
      .systemNotice ||
      .taskList ||
      .event ||
      .approvalRequest ||
      .proposedPlan => false,
      _ => true,
    };

typedef ReplyPlace = ({bool last, bool alwaysVisible});

Map<int, ReplyPlace> replyPlaces(List<ItemView> items, Set<int> running) {
  final found = <int, ReplyPlace>{};
  final after = <int, ({bool reply, bool tools})>{};
  for (final item in items.reversed) {
    final tail = after[item.turn] ?? (reply: false, tools: false);
    final reply = item.kind == .assistantMessage && item.turnEnd == null;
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
    .takeWhile((event) => event?.kind == .subagent)
    .where((event) => !eventRests(event!))
    .length;

bool _isSubagent(ItemView item) => item.facts.value.event?.kind == .subagent;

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
          ChatEventState.failed,
          ChatEventState.waiting,
        }.contains(item.facts.value.event!.state));

bool onlyCompacts(List<ItemView> items, int turn) {
  final work = [
    for (final item in items)
      if (item.turn == turn &&
          item.turnEnd == null &&
          item.kind != .userMessage)
        item,
  ];
  return work.isNotEmpty && work.every(isCompacting);
}

bool isCompacting(ItemView item) => switch (item.facts.value.event) {
  final event? => event.kind == .compaction && !eventRests(event),
  null => false,
};

bool isWithdrawn(ItemView item) =>
    item.kind == .assistantMessage &&
    item.turnEnd == null &&
    item.outcome.value != null &&
    item.sent.value == null &&
    item.opening == .none &&
    item.text.value.trim().isEmpty;
