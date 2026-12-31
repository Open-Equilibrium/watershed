import 'package:flutter/foundation.dart';

import '../rust/api/agents.dart';
import '../rust/api/thread.dart';
import '../session/chat_log.dart';
import '../session/session_state.dart';
import 'chat_rows.dart';
import 'chat_settings.dart';

extension ShownChange on BridgeAgentChange {
  int? get shownTurn => shownIn == thread ? turn : null;

  String get closed => !held
      ? 'Undone'
      : switch (outcome) {
          .dismissed => 'Dismissed',
          .discarded => 'Discarded',
          null => 'No longer waiting',
        };
}

class ShownChat._(
  final List<ShownPart> parts, {
  required final int? divider,
  required final Map<int, List<BridgeMention>> mentionsAfter,
  required final Map<int, List<BridgeAgentChange>> changesAfter,
  required final ToolCallVisibility _visibility,
  required final Set<int> _limited,
  required final List<BridgeTurn> _turns,
  required final Map<int, BridgeTurn> _byNumber,
}) {
  factory ShownChat.read(
    ShownChat? before, {
    required List<List<ItemView>> spans,
    required ToolCallVisibility visibility,
    required Set<int> limited,
    required bool linked,
    required bool whole,
    required List<BridgeTurn> turns,
    required Set<int> unfolded,
    required List<BridgeMention> mentions,
    List<BridgeAgentChange> changes = const [],
    int? visited,
  }) {
    final filtered =
        before != null &&
        before._visibility == visibility &&
        setEquals(before._limited, limited);
    final known = Map<List<ItemView>, ShownPart>.identity()
      ..addAll({
        if (filtered)
          for (final part in before.parts) part.contents.span: part,
      });
    final contents = [
      for (final span in spans)
        known[span]?.contents ??
            PartContents(span, visibility, limited, linked: linked),
    ];
    final byNumber = before != null && identical(before._turns, turns)
        ? before._byNumber
        : {for (final turn in turns) turn.number: turn};
    final divider = visited == null
        ? null
        : _firstSince(contents, byNumber, visited, whole: whole);
    final mentionsAfter = <int, List<BridgeMention>>{};
    final mentioned = <int, Set<int>>{};
    int? place(int createdMs) {
      final anchor = _anchor(contents, byNumber, createdMs, whole: whole);
      if (anchor == null) return null;
      (mentioned[anchor.part] ??= {}).add(anchor.item.id);
      return anchor.item.id;
    }

    for (final mention in mentions) {
      if (place(mention.createdMs) case final item?) {
        (mentionsAfter[item] ??= []).add(mention);
      }
    }
    final changesAfter = <int, List<BridgeAgentChange>>{};
    for (final change in changes) {
      if (change.shownTurn != null) continue;
      if (place(change.createdMs) case final item?) {
        (changesAfter[item] ??= []).add(change);
      }
    }
    return ._(
      [
        for (final (index, part) in contents.indexed)
          .read(
            known[part.span],
            part,
            turns: [for (final end in part.ends) ?byNumber[end.turn]],
            unfolded: {
              for (final end in part.ends)
                if (unfolded.contains(end.turn)) end.turn,
            },
            divider: part.prompts.contains(divider) ? divider!.id : null,
            mentioned: mentioned[index] ?? const {},
          ),
      ],
      divider: divider?.id,
      mentionsAfter: mentionsAfter,
      changesAfter: changesAfter,
      visibility: visibility,
      limited: limited,
      turns: turns,
      byNumber: byNumber,
    );
  }

  late final items = Joined(parts.map((part) => part.contents.items));
  late final prompts = Joined(parts.map((part) => part.contents.prompts));
  late final rows = Joined(parts.map((part) => part.rows));
  late final _partOfTurn = {
    for (final (index, part) in parts.indexed)
      for (final end in part.contents.ends) end.turn: index,
  };

  bool get compacting => parts.any((part) => part.contents.compacting);

  List<ItemView> itemsAround(int turn) => switch (_partOfTurn[turn]) {
    final part? => parts[part].contents.items,
    null => const [],
  };

  Joined<List<ItemView>> rowsFoldingAgents(int turn) => Joined([
    for (final (index, part) in parts.indexed)
      if (index == _partOfTurn[turn])
        [
          for (final row in part.rows)
            if (row.first.turn != turn ||
                !foldsWithAgents(row.first) ||
                mentionsAfter.containsKey(row.last.id) ||
                changesAfter.containsKey(row.last.id))
              row,
        ]
      else
        part.rows,
  ]);

  int? rowOf(ItemView item, Joined<List<ItemView>> rows) {
    final part = _partOfTurn[item.turn];
    if (part == null) return null;
    final at = rows.parts[part].indexWhere((row) => row.first.id == item.id);
    return at < 0 ? null : rows.startOf(part) + at;
  }

  static ItemView? _firstSince(
    List<PartContents> contents,
    Map<int, BridgeTurn> turns,
    int visited, {
    required bool whole,
  }) {
    bool isNew(int turn) => (turns[turn]?.startedMs ?? 0) > visited;
    final first = contents.expand((part) => part.items).firstOrNull;
    if (first == null) return null;
    for (final part in contents) {
      for (final prompt in part.prompts) {
        if (!isNew(prompt.turn)) continue;
        if (whole) return identical(prompt, first) ? null : prompt;
        final startsBefore = turns.keys.any(
          (turn) => turn <= first.turn && turn != prompt.turn && isNew(turn),
        );
        return startsBefore ? null : prompt;
      }
    }
    return null;
  }

  static ({int part, ItemView item})? _anchor(
    List<PartContents> contents,
    Map<int, BridgeTurn> turns,
    int createdMs, {
    required bool whole,
  }) {
    ({int part, ItemView item})? first;
    for (var part = contents.length - 1; part >= 0; part--) {
      for (final end in contents[part].ends.reversed) {
        final at = turns[end.turn]?.startedMs;
        if (at == null || at <= createdMs) return (part: part, item: end);
      }
      if (contents[part].items.firstOrNull case final item?) {
        first = (part: part, item: item);
      }
    }
    return whole ? first : null;
  }
}

class PartContents(
  final List<ItemView> span,
  ToolCallVisibility visibility,
  Set<int> limited, {
  required bool linked,
}) {
  this
    : items = [
        for (final item in shownItems(span, visibility))
          if ((item.kind != .approvalRequest || item.outcome.value != null) &&
              !limited.contains(item.id) &&
              !isWithdrawn(item) &&
              (!linked || item.turnEnd == null))
            item,
      ];

  final List<ItemView> items;
  late final prompts = [
    for (final item in items)
      if (item.kind == .userMessage) item,
  ];
  late final compacting = items.any(isCompacting);
  late final ends = [
    for (final (index, item) in items.indexed)
      if (index == items.length - 1 || items[index + 1].turn != item.turn) item,
  ];
}

class ShownPart._(
  final PartContents contents, {
  required final List<List<ItemView>> rows,
  required final Map<int, Fold> folds,
  required final Set<int> lastOfTurn,
  required final Map<int, ReplyPlace> replies,
  required final List<BridgeTurn> _turns,
  required final Set<int> _unfolded,
  required final int? _divider,
  required final Set<int> _mentioned,
}) {
  factory ShownPart.read(
    ShownPart? before,
    PartContents contents, {
    required List<BridgeTurn> turns,
    required Set<int> unfolded,
    required int? divider,
    required Set<int> mentioned,
  }) {
    if (before != null &&
        identical(before.contents, contents) &&
        before._divider == divider &&
        listEquals(before._turns, turns) &&
        setEquals(before._unfolded, unfolded) &&
        setEquals(before._mentioned, mentioned)) {
      return before;
    }
    final lastOfTurn = {for (final end in contents.ends) end.id};
    final breaks = (before: divider, after: {...lastOfTurn, ...mentioned});
    final (:rows, :folds) = foldTurns(
      groupRows(contents.items, breaks),
      breaks,
      turns,
      unfolded,
    );
    return ._(
      contents,
      rows: rows,
      folds: folds,
      lastOfTurn: lastOfTurn,
      replies: replyPlaces(contents.items, {
        for (final turn in turns)
          if (turn.status == .running) turn.number,
      }),
      turns: turns,
      unfolded: unfolded,
      divider: divider,
      mentioned: mentioned,
    );
  }
}
