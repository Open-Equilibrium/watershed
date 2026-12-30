import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/session.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../while_shown.dart';
import '../workspace/explorer.dart';
import '../workspace/open_aside.dart';
import '../workspace/page_icon.dart';
import 'agent_dialogs.dart';
import 'session_menus.dart';
import 'side_row.dart';
import 'thread_card.dart';

class const AgentsSection({
  super.key,
  required final SessionState state,
  final VoidCallback? onShow,
  final void Function(HostThread listed)? onMove,
  final bool underRow = false,
}) extends StatefulWidget {
  @override
  State<AgentsSection> createState() => _AgentsSectionState();
}

class _AgentsSectionState() extends State<AgentsSection> {
  var _hovered = false;

  AgentsState get agents => widget.state.agents;

  @override
  Widget build(BuildContext context) {
    return WhileShown(
      listenable: .merge([
        agents.list,
        agents.open,
        agents.composing,
        widget.state.current,
        widget.state.recent,
        widget.state.thread.status,
      ]),
      builder: (context) => Column(
        crossAxisAlignment: .stretch,
        children: [
          MouseRegion(
            onEnter: (_) => setState(() => _hovered = true),
            onExit: (_) => setState(() => _hovered = false),
            child: SidebarHeading(
              'Agents',
              underRow: widget.underRow,
              trailing: HeadingButton(
                key: const Key('new-agent'),
                tooltip: 'New agent',
                shown: _hovered,
                onPressed: () {
                  agents.compose();
                  widget.onShow?.call();
                },
              ),
            ),
          ),
          if (agents.composing.value || widget.state.thread.newAgent)
            const _AgentRow.composing(),
          for (final hosted in agents.list.value)
            _AgentRow(
              state: widget.state,
              hosted: hosted,
              onShow: widget.onShow,
              onMove: widget.onMove,
            ),
        ],
      ),
    );
  }
}

class _AgentRow extends StatelessWidget {
  const _AgentRow({
    required this.state,
    required this.hosted,
    this.onShow,
    this.onMove,
  }) : composing = false;

  const _AgentRow.composing()
    : state = null,
      hosted = null,
      onShow = null,
      onMove = null,
      composing = true;

  final SessionState? state;
  final HostAgent? hosted;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;
  final bool composing;

  (String, Color, {bool next})? _label(
    BuildContext context,
    BridgeThreadSummary? thread,
    bool selected,
  ) {
    final status = selected
        ? state!.thread.status.value
        : thread?.running == true
        ? RunStatus.running
        : RunStatus.idle;
    if (status != RunStatus.idle) {
      final (text, color) = statusLabel(context, status);
      return (text, color, next: false);
    }
    if (hosted!.agent.nextRunMs case final next?) {
      return (
        'Liquid ${nextRun(next, .now())}',
        context.ws.textFaint,
        next: true,
      );
    }
    return null;
  }

  bool _unread(BridgeThreadSummary? thread) {
    final updated = thread?.updatedMs;
    final visited = thread?.visitedMs;
    return updated != null && (visited == null || updated > visited);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (composing) {
      return _Row(
        selected: true,
        leading: const AgentIcon(),
        name: 'New agent',
        trailing: const SizedBox.shrink(),
      );
    }
    final state = this.state!;
    final hosted = this.hosted!;
    final agent = hosted.agent;
    final selected =
        state.agents.isOpen(hosted) && !state.agents.composing.value;
    final listed = state.listedThread(agent.thread, hosted.host);
    final label = _label(context, listed?.thread, selected);
    final unread = !selected && _unread(listed?.thread);
    void open() {
      if (!state.agents.isOpen(hosted) ||
          state.thread.session?.id != agent.thread) {
        unawaited(state.agents.show(hosted));
      }
      onShow?.call();
    }

    return RowMenu(
      actions: [
        openInNewTab(context, open),
        null,
        RowAction(
          'Continue on another agent host…',
          () => onMove?.call(listed!),
          enabled: listed != null && onMove != null,
        ),
        null,
        RowAction(
          'Rename…',
          () => unawaited(showRenameAgent(context, state.agents, hosted)),
        ),
        RowAction(
          'Change icon…',
          () => unawaited(showAgentIcon(context, state.agents, hosted)),
        ),
        null,
        RowAction(
          'Remove agent…',
          () => unawaited(confirmRemoveAgent(context, state, hosted)),
          danger: true,
        ),
      ],
      builder: (context, menu, shown) => Semantics(
        selected: selected,
        child: SideTap(
          key: Key('agent-${agent.id}'),
          onTap: open,
          child: _Row(
            selected: selected,
            leading: AgentIcon(
              title: agent.named ? agent.title : null,
              icon: agent.named ? agent.icon : '',
            ),
            name: agent.named ? agent.title : 'New agent',
            trailing: Stack(
              alignment: .centerRight,
              children: [
                Opacity(
                  opacity: shown ? 0 : 1,
                  child: unread
                      ? ColourDot(
                          ws.accent,
                          size: 7,
                          key: const Key('agent-unread'),
                        )
                      : switch (label) {
                          null => const SizedBox.shrink(),
                          (final text, final color, next: true) => _NextRun(
                            text,
                            smallStyle(color),
                          ),
                          (final text, final color, next: _) => Text(
                            text,
                            style: smallStyle(color),
                          ),
                        },
                ),
                menu,
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class const _Row({
  required final bool selected,
  required final Widget leading,
  required final String name,
  required final Widget trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Ink(
      height: WsMetrics.rowSide,
      decoration: ShapeDecoration(
        color: selected ? ws.hover : null,
        shape: sideRowShape,
      ),
      padding: const .symmetric(horizontal: sideInset),
      child: Row(
        children: [
          SizedBox.square(
            dimension: sideIcon,
            child: Center(child: leading),
          ),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: OneLine(
              name,
              TextStyle(color: selected ? ws.text : ws.textMuted),
            ),
          ),
          trailing,
        ],
      ),
    );
  }
}

class const _NextRun(final String text, final TextStyle style)
    extends StatefulWidget {
  @override
  State<_NextRun> createState() => _NextRunState();
}

class _NextRunState() extends State<_NextRun> {
  final _tip = GlobalKey<TooltipState>();
  var _focused = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final focused = Focus.maybeOf(context)?.hasPrimaryFocus ?? false;
    if (focused && !_focused) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _focused) _tip.currentState?.ensureTooltipVisible();
      });
    }
    _focused = focused;
  }

  @override
  Widget build(BuildContext context) => Tooltip(
    key: _tip,
    message: 'Next task created in Liquid. Others may run sooner.',
    child: Text(widget.text, style: widget.style),
  );
}

AgentIcon? agentFace(List<HostAgent> agents, String id, {double size = 20}) {
  for (final HostAgent(:agent) in agents) {
    if (agent.id == id && agent.named) {
      return AgentIcon(title: agent.title, icon: agent.icon, size: size);
    }
  }
  return null;
}

class const AgentIcon({
  super.key,
  final String? title,
  final String icon = '',
  final double size = 20,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final emoji = icon.isNotEmpty;
    return Container(
      width: size,
      height: size,
      alignment: .center,
      decoration: BoxDecoration(
        color: emoji ? ws.accentSubtle : ws.accent,
        shape: .circle,
      ),
      child: emoji
          ? PageIcon(icon, size: WsMetrics.fsSmall * size / 20)
          : Text(
              switch (title) {
                final name? when name.isNotEmpty =>
                  name.characters.first.toUpperCase(),
                _ => '?',
              },
              style: TextStyle(
                color: ws.onAccent,
                fontSize: WsMetrics.fsCaption * size / 20,
                fontWeight: WsMetrics.fwSemibold,
                height: 1,
              ),
            ),
    );
  }
}

String nextRun(int at, DateTime now) {
  final time = DateTime.fromMillisecondsSinceEpoch(at);
  final clock = formatClock(time);
  final days = calendarDay(time) - calendarDay(now);
  if (days <= 0) return clock;
  if (days == 1) return 'tomorrow $clock';
  const names = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
  return '${names[time.weekday - 1]} $clock';
}

Future<void> confirmRemoveAgent(
  BuildContext context,
  SessionState state,
  HostAgent hosted,
) => showOwnedDialog<void>(
  context: context,
  builder: (context) => DangerDialog(
    title: 'Remove agent “${hosted.name}”?',
    action: 'Remove agent',
    onConfirm: () => unawaited(state.agents.remove(hosted)),
    children: [
      Text(
        'Only its scheduled tasks managed by Liquid end. Tasks created '
        'directly in T3 Code may continue. Its memory folder stays on the '
        'agent host, and its threads stay in the list of threads.',
        style: DangerDialog.text(context),
      ),
    ],
  ),
);
