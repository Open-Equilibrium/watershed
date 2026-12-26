import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/composer_trigger.dart';
import '../agent/mention_menu.dart';
import '../menu.dart';
import '../rust/api/automation.dart';
import '../rust/api/comment.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'known_agents.dart';
import 'row_agents.dart';
import 'workspace_state.dart';

class const MentionField({
  super.key,
  required final RowAgents? agents,
  required final TextEditingController text,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<MentionField> createState() => _MentionFieldState();
}

class _MentionFieldState() extends State<MentionField> {
  final _menu = OverlayPortalController();
  var _choices = const <MentionChoice>[];
  var _chosen = 0;
  ComposerTrigger? _trigger;
  ComposerTrigger? _dismissed;
  late var _seen = widget.text.text;

  @override
  void initState() {
    super.initState();
    widget.text.addListener(_follow);
  }

  @override
  void dispose() {
    widget.text.removeListener(_follow);
    super.dispose();
  }

  void _follow() {
    final value = widget.text.value;
    final next = composerTriggerAt(value);
    final edited = value.text != _seen;
    _seen = value.text;
    final dismissed = sameTrigger(_dismissed, next);
    if (!dismissed) _dismissed = null;
    _offer(
      next?.sign == '@' && !dismissed && (edited || sameTrigger(_trigger, next))
          ? next
          : null,
    );
  }

  void _offer(ComposerTrigger? trigger) {
    final wanted = trigger?.query.toLowerCase();
    final offered = [
      if (wanted != null)
        for (final agent
            in widget.agents?.known.value?.agents ?? const <BridgeNamedAgent>[])
          if (agent.name.toLowerCase().contains(wanted))
            (
              name: agent.name,
              label: null,
              detail: 'Answers here',
              kind: MentionKind.agent,
              icon: '',
            ),
    ];
    if (offered.isEmpty && _choices.isEmpty) return;
    setState(() {
      _trigger = trigger;
      if (offered.length != _choices.length) _chosen = 0;
      _choices = offered;
    });
    offered.isEmpty ? _menu.hide() : _menu.show();
  }

  void _take(MentionChoice choice) {
    final trigger = _trigger;
    if (trigger == null) return;
    widget.text.value = withTriggerReplaced(
      widget.text.value,
      trigger,
      '@${choice.name} ',
    );
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (!_menu.isShowing ||
        event is KeyUpEvent ||
        !widget.text.value.composing.isCollapsed) {
      return .ignored;
    }
    if (event.logicalKey == .tab) {
      _take(_choices[_chosen]);
      return .handled;
    }
    if (event.logicalKey == .escape) {
      _dismissed = _trigger;
      _offer(null);
      return .handled;
    }
    return Picker(
      field: widget.text,
      count: _choices.length,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (index) => _take(_choices[index]),
    ).key(event);
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _key,
    child: AnchoredMenu(
      controller: _menu,
      height: MentionMenu.heightFor(_choices),
      menu: (context) => MentionMenu(
        choices: _choices,
        chosen: _chosen,
        onChoose: _take,
        onHover: (index) => setState(() => _chosen = index),
      ),
      child: widget.child,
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
