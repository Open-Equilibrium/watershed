import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const issueReactionKinds = [
  ('thumbs-up', '👍', 'thumbs up'),
  ('thumbs-down', '👎', 'thumbs down'),
  ('laugh', '😄', 'laugh'),
  ('hooray', '🎉', 'hooray'),
  ('confused', '😕', 'confused'),
  ('heart', '❤️', 'heart'),
  ('rocket', '🚀', 'rocket'),
  ('eyes', '👀', 'eyes'),
];

String _emoji(String content) =>
    issueReactionKinds.where((kind) => kind.$1 == content).firstOrNull?.$2 ??
    content;

String _name(String content) =>
    issueReactionKinds.where((kind) => kind.$1 == content).firstOrNull?.$3 ??
    content;

String _list(List<String> names) => switch (names) {
  [] => '',
  [final only] => only,
  [final first, final last] => '$first and $last',
  _ => '${names.sublist(0, names.length - 1).join(', ')}, and ${names.last}',
};

String issueReactionTooltip(BridgeIssueReaction reaction) {
  final named = [
    if (reaction.mine && reaction.actors.length < reaction.count) 'You',
    ...reaction.actors,
  ].take(reaction.count < 3 ? reaction.count : 3).toList();
  final rest = reaction.count - named.length;
  final others = named.isEmpty
      ? (rest == 1 ? '1 person' : '$rest people')
      : (rest == 1 ? '1 other' : '$rest others');
  return '${_list([...named, if (rest > 0) others])} reacted with '
      '${_name(reaction.content)} emoji';
}

class IssueReactionBar extends StatefulWidget {
  const IssueReactionBar({
    super.key,
    required this.reactions,
    required this.canReact,
    required this.onReact,
  });

  final List<BridgeIssueReaction> reactions;
  final bool canReact;
  final Future<bool> Function(String content, bool reacted) onReact;

  @override
  State<IssueReactionBar> createState() => _IssueReactionBarState();
}

class _IssueReactionBarState extends State<IssueReactionBar> {
  final _pending = <String, bool>{};

  @override
  void didUpdateWidget(IssueReactionBar old) {
    super.didUpdateWidget(old);
    if (identical(old.reactions, widget.reactions)) return;
    _pending.removeWhere(
      (content, reacted) =>
          widget.reactions.any((r) => r.content == content && r.mine) ==
          reacted,
    );
  }

  List<BridgeIssueReaction> get _shown {
    final held = {
      for (final reaction in widget.reactions) reaction.content: reaction,
    };
    for (final MapEntry(key: content, value: reacted) in _pending.entries) {
      final reaction = held[content];
      if (reaction == null) {
        if (reacted) {
          held[content] = BridgeIssueReaction(
            content: content,
            count: 1,
            actors: const [],
            mine: true,
          );
        }
        continue;
      }
      if (reaction.mine == reacted) continue;
      final count = reaction.count + (reacted ? 1 : -1);
      if (count <= 0) {
        held.remove(content);
      } else {
        held[content] = BridgeIssueReaction(
          content: content,
          count: count,
          actors: reaction.actors,
          mine: reacted,
        );
      }
    }
    return [for (final (content, _, _) in issueReactionKinds) ?held[content]];
  }

  Future<void> _toggle(String content, bool reacted) async {
    setState(() => _pending[content] = reacted);
    final saved = await widget.onReact(content, reacted);
    if (!saved && mounted && _pending[content] == reacted) {
      setState(() => _pending.remove(content));
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = _shown;
    if (shown.isEmpty && !widget.canReact) return const SizedBox.shrink();
    return Wrap(
      spacing: WsMetrics.space1,
      runSpacing: WsMetrics.space1,
      children: [
        for (final reaction in shown)
          Tooltip(
            message: issueReactionTooltip(reaction),
            child: Semantics(
              button: true,
              toggled: reaction.mine,
              label: '${_name(reaction.content)}, ${reaction.count}',
              excludeSemantics: true,
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
                onTap: widget.canReact
                    ? () => unawaited(_toggle(reaction.content, !reaction.mine))
                    : null,
                child: Container(
                  height: 24,
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space2,
                  ),
                  decoration: BoxDecoration(
                    color: reaction.mine ? ws.accentSubtle : ws.hover,
                    border: Border.all(
                      color: reaction.mine ? ws.accent : ws.border,
                    ),
                    borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: WsMetrics.space1,
                    children: [
                      Text(_emoji(reaction.content)),
                      Text(
                        '${reaction.count}',
                        style: TextStyle(
                          fontSize: WsMetrics.fsSmall,
                          color: reaction.mine ? ws.text : ws.textMuted,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        if (widget.canReact)
          MenuButton<String>(
            tooltip: 'Add a reaction',
            trigger: (open) => LiquidIconButton(
              icon: LucideIcons.plus,
              tooltip: 'Add a reaction',
              onPressed: open,
            ),
            onSelected: (content) => unawaited(
              _toggle(
                content,
                !shown.any((r) => r.content == content && r.mine),
              ),
            ),
            entries: (choose) => [
              MenuWidget(
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    for (final (content, emoji, name) in issueReactionKinds)
                      Semantics(
                        button: true,
                        label: name,
                        toggled: shown.any(
                          (r) => r.content == content && r.mine,
                        ),
                        excludeSemantics: true,
                        child: InkWell(
                          onTap: () => choose(content),
                          child: Padding(
                            padding: const EdgeInsets.all(WsMetrics.space1),
                            child: Text(emoji),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
      ],
    );
  }
}
