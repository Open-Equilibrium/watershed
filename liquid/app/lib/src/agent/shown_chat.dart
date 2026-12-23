import 'package:flutter/foundation.dart';

import '../rust/api/agents.dart';
import '../rust/api/events.dart';
import '../rust/api/thread.dart';
import '../session/chat_log.dart';
import '../session/session_state.dart';
import 'chat_rows.dart';
import 'chat_settings.dart';

class ShownChat {
  factory ShownChat.read(
    ShownChat? before, {
    required List<List<ItemView>> spans,
    required ToolCallVisibility visibility,
    required Set<int> limited,
    required List<BridgeTurn> turns,
    required Set<int> unfolded,
    required List<BridgeMention> mentions,
    int? visited,
  }) {
    final filtered =
        before != null &&
        before._visibility == visibility &&
        setEquals(before._limited, limited);
    final contents = [
      for (final (index, span) in spans.indexed)
        switch (before?.parts.elementAtOrNull(index)?.contents) {
          final known? when filtered && identical(known.span, span) => known,
          _ => PartContents(span, visibility, limited),
        },
    ];
    final byNumber = before != null && identical(before._turns, turns)
        ? before._byNumber
        : {for (final turn in turns) turn.number: turn};
    final divider = visited == null
        ? null
        : _firstSince(contents, byNumber, visited);
    final mentionsAfter = <int, List<BridgeMention>>{};
    final mentioned = <int, Set<int>>{};
    for (final mention in mentions) {
      final anchor = _anchor(contents, byNumber, mention.createdMs);
      if (anchor == null) break;
      (mentionsAfter[anchor.item.id] ??= []).add(mention);
      (mentioned[anchor.part] ??= {}).add(anchor.item.id);
    }
    return ShownChat._(
      [
        for (final (index, part) in contents.indexed)
          ShownPart.read(
            before?.parts.elementAtOrNull(index),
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
      visibility: visibility,
      limited: limited,
      turns: turns,
      byNumber: byNumber,
    );
  }

  ShownChat._(
    this.parts, {
    required this.divider,
    required this.mentionsAfter,
    required this._visibility,
    required this._limited,
    required this._turns,
    required this._byNumber,
  });

  final List<ShownPart> parts;
  final int? divider;
  final Map<int, List<BridgeMention>> mentionsAfter;
  final ToolCallVisibility _visibility;
  final Set<int> _limited;
  final List<BridgeTurn> _turns;
  final Map<int, BridgeTurn> _byNumber;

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
                mentionsAfter.containsKey(row.last.id))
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
    int visited,
  ) {
    ItemView? first;
    for (final part in contents) {
      for (final prompt in part.prompts) {
        if ((turns[prompt.turn]?.startedMs ?? 0) > visited) {
          first ??= contents.expand((part) => part.items).first;
          return identical(prompt, first) ? null : prompt;
        }
      }
    }
    return null;
  }

  static ({int part, ItemView item})? _anchor(
    List<PartContents> contents,
    Map<int, BridgeTurn> turns,
    int createdMs,
  ) {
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
    return first;
  }
}

class PartContents {
  PartContents(this.span, ToolCallVisibility visibility, Set<int> limited)
    : items = [
        for (final item in shownItems(span, visibility))
          if (item.kind != BridgeItemKind.approvalRequest &&
              !limited.contains(item.id) &&
              !isWithdrawn(item))
            item,
      ];

  final List<ItemView> span;
  final List<ItemView> items;
  late final prompts = [
    for (final item in items)
      if (item.kind == BridgeItemKind.userMessage) item,
  ];
  late final compacting = items.any(isCompacting);
  late final ends = [
    for (final (index, item) in items.indexed)
      if (index == items.length - 1 || items[index + 1].turn != item.turn) item,
  ];
}

class ShownPart {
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
    return ShownPart._(
      contents,
      rows: rows,
      folds: folds,
      lastOfTurn: lastOfTurn,
      replies: replyPlaces(contents.items, {
        for (final turn in turns)
          if (turn.status == BridgeTurnStatus.running) turn.number,
      }),
      turns: turns,
      unfolded: unfolded,
      divider: divider,
      mentioned: mentioned,
    );
  }

  ShownPart._(
    this.contents, {
    required this.rows,
    required this.folds,
    required this.lastOfTurn,
    required this.replies,
    required this._turns,
    required this._unfolded,
    required this._divider,
    required this._mentioned,
  });

  final PartContents contents;
  final List<List<ItemView>> rows;
  final Map<int, Fold> folds;
  final Set<int> lastOfTurn;
  final Map<int, ReplyPlace> replies;
  final List<BridgeTurn> _turns;
  final Set<int> _unfolded;
  final int? _divider;
  final Set<int> _mentioned;
}
