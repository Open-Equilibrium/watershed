import 'package:flutter/material.dart';

import '../agent/composer_trigger.dart';
import '../agent/mention_menu.dart';
import '../owns.dart';
import '../rust/api/automation.dart';
import '../rust/api/comment.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'known_agents.dart';
import 'section/section_links.dart';
import 'workspace_state.dart';
import 'writing_mentions.dart';

class const MentionField({
  super.key,
  required final WorkspaceState state,
  required final TextEditingController text,
  required final Widget child,
  required final String group,
}) extends StatefulWidget {
  @override
  State<MentionField> createState() => _MentionFieldState();
}

class _MentionFieldState() extends State<MentionField> with Owns {
  late final _mentions = own(WritingMentions(widget.state, widget.text.text));

  @override
  void initState() {
    super.initState();
    listen(widget.text, _follow);
  }

  void _follow() {
    if (!widget.text.value.composing.isCollapsed) {
      return _mentions.clear(widget.text.text);
    }
    final trigger = _mentions.follow(widget.text.value, prose: true);
    final query = trigger?.query.toLowerCase();
    final known = widget.state.rowAgents?.known.value?.agents ?? const [];
    final wanted = known.any((a) => query?.startsWith('${a.name} ') ?? false)
        ? null
        : query;
    _mentions.offer(wanted, [
      if (wanted != null)
        for (final agent
            in widget.state.rowAgents?.known.value?.agents ??
                const <BridgeNamedAgent>[])
          if (matchesMention(wanted, agent.name))
            (
              name: agent.name,
              label: null,
              detail: 'Answers here',
              kind: MentionKind.agent,
              icon: '',
            ),
    ], context);
  }

  Future<void> _take(MentionChoice choice) async {
    final trigger = _mentions.trigger;
    if (trigger == null) return;
    var target = choice.name;
    final value = widget.text.value;
    _mentions.clear(value.text);
    if (target.isEmpty) {
      final box = context.findRenderObject()! as RenderBox;
      final date = await _mentions.pick(
        context,
        box.localToGlobal(box.size.bottomLeft(Offset.zero)),
        null,
        widget.group,
      );
      if (!mounted ||
          date == null ||
          date.isEmpty ||
          value.text != widget.text.text) {
        return;
      }
      target = date;
    }
    final link = target.replaceFirst(':', '/');
    final replaced = withTriggerReplaced(
      widget.text.value,
      trigger,
      choice.kind == .agent ? '@$target ' : 'liquid://$link ',
    );
    _mentions.ignore(replaced.text);
    widget.text.value = replaced;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) => _mentions.handle(event, _take),
    child: ListenableBuilder(
      listenable: _mentions,
      builder: (_, child) =>
          _mentions.anchor(_take, within: widget.group, child: child!),
      child: widget.child,
    ),
  );
}

final _links = RegExp(
  r'\[([^\]\n]+)\]\(([^\s)]+)\)|liquid://(?:page/[\w-]+(?:/[\w-]+)?|date/\d{4}-\d\d-\d\d)|https?://[^\s<>]+|@[\p{L}\p{M}\p{N}_-]+',
  unicode: true,
);

Widget commentText(
  BuildContext context,
  WorkspaceState state,
  String text,
  TextStyle style,
) {
  final names = mentionedNames(text: text);
  final parts = <InlineSpan>[];
  var at = 0;
  final ink = style.copyWith(color: context.ws.accent);
  for (final match in _links.allMatches(text)) {
    final url = match[2] ?? match[0]!;
    if (url.startsWith('@') && !names.contains(url.substring(1))) continue;
    if (at < match.start) {
      parts.add(TextSpan(text: text.substring(at, match.start)));
    }
    at = match.end;
    final reference = liquidReference(url);
    final day = url.startsWith('liquid://date/')
        ? DateTime.tryParse(url.substring(14))
        : null;
    if (url.startsWith('@')) {
      parts.add(TextSpan(text: url, style: ink));
    } else {
      final label = match[1];
      final target = reference != null
          ? 'page:${reference.page}'
          : day != null
          ? 'date:${url.substring(14)}'
          : null;
      final child = label == null && target != null
          ? MentionChip(state, target, style)
          : Text(label ?? url, style: ink);
      parts.add(
        WidgetSpan(
          alignment: PlaceholderAlignment.middle,
          child: day != null
              ? child
              : InkWell(
                  onTap: () async {
                    if (reference case (:final page, :final block?)) {
                      await state.openPassage(page, block, comment: false);
                    } else if (reference != null) {
                      await state.openPageById(reference.page);
                    } else {
                      await Links.open(url);
                    }
                  },
                  child: child,
                ),
        ),
      );
    }
  }
  if (parts.isEmpty) return SelectableText(text, style: style);
  return SelectionArea(
    child: Text.rich(
      TextSpan(
        children: [
          ...parts,
          TextSpan(text: text.substring(at)),
        ],
      ),
      style: style,
    ),
  );
}

class const UnknownAgent({
  super.key,
  required final KnownAgents known,
  required final TextEditingController text,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([known, text]),
    builder: (context, _) {
      final names = [for (final name in known.unknownIn(text.value)) '@$name'];
      if (names.isEmpty) return const SizedBox.shrink();
      final last = names.removeLast();
      final all = [if (names.isNotEmpty) names.join(', '), last].join(' or ');
      return Padding(
        padding: const .only(top: WsMetrics.space1),
        child: Text(
          'No agent called $all is known on this computer',
          style: smallStyle(context.ws.textFaint),
        ),
      );
    },
  );
}

class const AskedAgents({
  super.key,
  required final WorkspaceState state,
  required final BridgeComment comment,
  required final String title,
  required final bool Function(String agent) answered,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final agents = state.rowAgents;
    if (agents == null) return const SizedBox.shrink();
    return ListenableBuilder(
      listenable: agents,
      builder: (context, _) {
        final asked = <String, BridgeWorker?>{
          for (final start in state.starts.value)
            if (start.comment?.comment == comment.id) start.to.agent!.id: null,
          for (final worker in comment.asked) worker.agent!.id: worker,
        };
        final shown = [
          for (final MapEntry(key: agent, value: worker) in asked.entries)
            if (agents.of(comment.id, agent, worker) case final work?
                when work.start != null || work.busy || !answered(agent))
              (agent, worker),
        ];
        if (shown.isEmpty) return const SizedBox.shrink();
        return Padding(
          padding: const .only(top: WsMetrics.space1),
          child: Wrap(
            spacing: WsMetrics.space4,
            runSpacing: WsMetrics.space1,
            children: [
              for (final (agent, worker) in shown)
                AgentCell(
                  key: ValueKey('asked $agent ${comment.id}'),
                  state: state,
                  table: comment.id,
                  row: agent,
                  title: title,
                  worker: worker,
                  fields: const [],
                ),
            ],
          ),
        );
      },
    );
  }
}
