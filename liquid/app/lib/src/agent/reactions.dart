import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const reactionKinds = [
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
    reactionKinds.where((kind) => kind.$1 == content).firstOrNull?.$2 ??
    content;

String _name(String content) =>
    reactionKinds.where((kind) => kind.$1 == content).firstOrNull?.$3 ??
    content;

String _list(List<String> names) => switch (names) {
  [] => '',
  [final only] => only,
  [final first, final last] => '$first and $last',
  _ => '${names.sublist(0, names.length - 1).join(', ')}, and ${names.last}',
};

String reactionTooltip(Reaction reaction) {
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

class const ReactionBar({
  super.key,
  required final List<Reaction> reactions,
  required final Future<bool> Function(String content, bool reacted)? onReact,
}) extends StatefulWidget {
  @override
  State<ReactionBar> createState() => _ReactionBarState();
}

class _ReactionBarState() extends State<ReactionBar> {
  final _pending = <String, bool>{};

  @override
  void didUpdateWidget(ReactionBar old) {
    super.didUpdateWidget(old);
    if (identical(old.reactions, widget.reactions)) return;
    _pending.removeWhere(
      (content, reacted) =>
          widget.reactions.any((r) => r.content == content && r.mine) ==
          reacted,
    );
  }

  List<Reaction> get _shown {
    final held = {
      for (final reaction in widget.reactions) reaction.content: reaction,
    };
    for (final MapEntry(key: content, value: reacted) in _pending.entries) {
      final reaction = held[content];
      if ((reaction?.mine ?? false) == reacted) continue;
      final count = (reaction?.count ?? 0) + (reacted ? 1 : -1);
      if (count <= 0) {
        held.remove(content);
      } else {
        held[content] = Reaction(
          content: content,
          count: count,
          actors: reaction?.actors ?? const [],
          mine: reacted,
        );
      }
    }
    return [for (final (content, _, _) in reactionKinds) ?held[content]];
  }

  Future<void> _toggle(String content, bool reacted) async {
    setState(() => _pending[content] = reacted);
    final saved = await widget.onReact!(content, reacted);
    if (!saved && mounted && _pending[content] == reacted) {
      setState(() => _pending.remove(content));
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = _shown;
    bool mine(String content) =>
        shown.any((r) => r.content == content && r.mine);
    if (shown.isEmpty && widget.onReact == null) return const SizedBox.shrink();
    return Wrap(
      spacing: WsMetrics.space1,
      runSpacing: WsMetrics.space1,
      children: [
        for (final reaction in shown)
          Tooltip(
            message: reactionTooltip(reaction),
            child: Semantics(
              button: widget.onReact != null,
              toggled: reaction.mine,
              label: '${_name(reaction.content)}, ${reaction.count}',
              child: InkWell(
                borderRadius: .circular(WsMetrics.radiusRound),
                onTap: widget.onReact != null
                    ? () => unawaited(_toggle(reaction.content, !reaction.mine))
                    : null,
                child: ExcludeSemantics(
                  child: Container(
                    height: 24,
                    padding: const .symmetric(horizontal: WsMetrics.space2),
                    decoration: BoxDecoration(
                      color: reaction.mine ? ws.accentSubtle : ws.hover,
                      border: .all(
                        color: reaction.mine ? ws.accent : ws.border,
                      ),
                      borderRadius: .circular(WsMetrics.radiusRound),
                    ),
                    child: Row(
                      mainAxisSize: .min,
                      spacing: WsMetrics.space1,
                      children: [
                        Text(_emoji(reaction.content)),
                        Text(
                          '${reaction.count}',
                          style: smallStyle(
                            reaction.mine ? ws.text : ws.textMuted,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        if (widget.onReact != null)
          MenuButton<String>(
            tooltip: 'Add a reaction',
            trigger: (open) => LiquidIconButton(
              icon: LucideIcons.plus,
              tooltip: 'Add a reaction',
              onPressed: open,
            ),
            onSelected: (content) =>
                unawaited(_toggle(content, !mine(content))),
            entries: (choose) => [
              MenuWidget(
                Row(
                  mainAxisSize: .min,
                  children: [
                    for (final (content, emoji, name) in reactionKinds)
                      Semantics(
                        button: true,
                        label: name,
                        toggled: mine(content),
                        child: InkWell(
                          onTap: () => choose(content),
                          child: Padding(
                            padding: const .all(WsMetrics.space1),
                            child: ExcludeSemantics(child: Text(emoji)),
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
