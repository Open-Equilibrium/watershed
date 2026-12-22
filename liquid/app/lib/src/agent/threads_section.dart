import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart';
import '../session/thread_selection.dart';
import 'side_row.dart';
import 'thread_card.dart';
import 'ticking.dart';
import 'thread_list.dart';
import 'thread_scope.dart';

final _noPage = ValueNotifier<OpenPage?>(null);

List<HostThread> sidebarThreads(SessionState state) =>
    partitionThreads(visibleThreads(state), state.clock()).ordered;

const _settledInitialCount = 10;
const _settledPageCount = 25;

class ThreadsSection extends StatefulWidget {
  const ThreadsSection({
    super.key,
    required this.state,
    required this.workspace,
    required this.onShow,
    this.onMove,
  });

  final SessionState state;
  final WorkspaceState? workspace;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

  @override
  State<ThreadsSection> createState() => _ThreadsSectionState();
}

class _ThreadsSectionState extends State<ThreadsSection> {
  final _collapsed = {
    ThreadSection.working,
    ThreadSection.snoozed,
    ThreadSection.settled,
  };
  var _settledShown = _settledInitialCount;
  final _selection = ThreadSelection();

  @override
  void initState() {
    super.initState();
    widget.state.sidebar.addListener(_selection.clear);
  }

  @override
  void dispose() {
    widget.state.sidebar.removeListener(_selection.clear);
    _selection.dispose();
    super.dispose();
  }

  void _toggle(ThreadSection section) => setState(() {
    if (!_collapsed.remove(section)) _collapsed.add(section);
  });

  @override
  Widget build(BuildContext context) => Ticking(
    every: const Duration(minutes: 1),
    builder: (context) => ListenableBuilder(
      listenable: Listenable.merge([
        widget.state.recent,
        widget.state.thread.sessionTitle,
        widget.state.thread.sessionBuiltIn,
        widget.state.thread.status,
        widget.state.thread.request,
        widget.state.agents.list,
        widget.state.sidebar,
        widget.state.snoozePresets,
        _selection,
        widget.workspace?.open ?? _noPage,
      ]),
      builder: (context, _) {
        final visible = visibleThreads(widget.state);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (visible.isEmpty)
              _noThreads(any: false)
            else
              ..._sections(visible),
          ],
        );
      },
    ),
  );

  Widget _noThreads({required bool any}) {
    final names = scopedNames(widget.state);
    final where = names.length == 1 ? names.single : 'these projects';
    return _NoThreads(
      names.isEmpty
          ? 'No threads yet'
          : any
          ? 'No active threads in $where'
          : 'No threads in $where yet',
      onShowAll: names.isEmpty
          ? null
          : () => unawaited(widget.state.sidebar.showProjects(const [])),
    );
  }

  List<Widget> _sections(List<HostThread> visible) {
    final state = widget.state;
    final now = state.clock();
    final list = partitionThreads(visible, now);
    final open = widget.workspace?.open.value == null;
    final shown = <HostThread>[];
    _selection
      ..order = shown
      ..open = !open ? null : visible.where(state.isOpenThread).firstOrNull;
    Widget card(HostThread listed) {
      shown.add(listed);
      return ThreadCard(
        state: state,
        selection: _selection,
        listed: listed,
        now: now,
        selected: open && state.isOpenThread(listed),
        onShow: widget.onShow,
        onMove: widget.onMove,
      );
    }

    Widget header(ThreadSection section, String label, int count) =>
        _ShelfHeader(
          key: Key('shelf-${section.name}'),
          label: label,
          count: count,
          expanded: !_collapsed.contains(section),
          onTap: () => _toggle(section),
        );
    List<Widget> shelf(
      ThreadSection section,
      List<HostThread> rows, {
      int? limit,
    }) {
      final shown = _collapsed.contains(section) ? 0 : limit ?? rows.length;
      return [
        for (final (index, listed) in rows.indexed)
          if (index < shown || state.isOpenThread(listed))
            section == ThreadSection.working
                ? card(listed)
                : _dragSource(listed, card(listed)),
      ];
    }

    final settled = shelf(
      ThreadSection.settled,
      list.settled,
      limit: _settledShown,
    );
    final hidden = list.settled.length - settled.length;
    return [
      if (scopedNames(state).isNotEmpty &&
          list.pinned.isEmpty &&
          list.active.isEmpty &&
          list.working.isEmpty)
        _noThreads(any: true),
      for (final (index, listed) in list.pinned.indexed)
        _dragRow(listed, card(listed), list.pinned, index, pinned: true),
      for (final (index, listed) in list.active.indexed)
        _dragRow(listed, card(listed), list.active, index, pinned: false),
      for (final (section, label, rows) in [
        (ThreadSection.working, 'Working', list.working),
        (ThreadSection.snoozed, 'Snoozed', list.snoozed),
      ])
        if (rows.isNotEmpty) ...[
          header(section, label, rows.length),
          ...shelf(section, rows),
        ],
      const Spacer(),
      DragTarget<HostThread>(
        onWillAcceptWithDetails: (details) =>
            !details.data.thread.placement.settled,
        onAcceptWithDetails: (details) => unawaited(
          state.changeThread(details.data, BridgeThreadChange.settle),
        ),
        builder: (context, candidates, _) => _DropLine(
          shown: candidates.isNotEmpty,
          child: header(ThreadSection.settled, 'Settled', list.settled.length),
        ),
      ),
      ...settled,
      if (hidden > 0 && !_collapsed.contains(ThreadSection.settled))
        SideLine(
          onTap: () => setState(() => _settledShown += _settledPageCount),
          children: [
            Text(
              'Show ${math.min(hidden, _settledPageCount)} more',
              style: smallStyle(context.ws.textMuted),
            ),
          ],
        ),
    ];
  }

  String _keyOf(HostThread listed, {required bool pinned}) => pinned
      ? listed.thread.placement.pinOrderKey ?? ''
      : listed.thread.placement.activeOrderKey;

  Future<void> _drop(
    HostThread dragged,
    List<HostThread> rows,
    int index, {
    required bool pinned,
  }) async {
    final others = [
      for (final row in rows)
        if (row.thread.id != dragged.thread.id ||
            row.address != dragged.address)
          row,
    ];
    final target = rows[index];
    final at = others.indexOf(target);
    final before = at > 0 ? _keyOf(others[at - 1], pinned: pinned) : null;
    final after = _keyOf(target, pinned: pinned);
    final placement = dragged.thread.placement;
    final steps = [
      if (placement.settled) BridgeThreadChange.unsettle,
      if (isSnoozed(placement, widget.state.clock()))
        BridgeThreadChange.unsnooze,
      if (pinned != placement.pinned)
        pinned ? BridgeThreadChange.pin : BridgeThreadChange.unpin,
    ];
    for (final step in steps) {
      if (!await widget.state.changeThread(dragged, step, undoable: false)) {
        return;
      }
    }
    await widget.state.reorderThread(
      dragged,
      pinned: pinned,
      before: before == '' ? null : before,
      after: after == '' ? null : after,
    );
  }

  Widget _dragSource(HostThread listed, Widget card, {Widget? child}) =>
      Draggable<HostThread>(
        key: ValueKey((listed.address, listed.thread.id)),
        data: listed,
        affinity: Axis.vertical,
        feedback: Material(
          color: Colors.transparent,
          child: SizedBox(
            width: 240,
            child: Opacity(opacity: 0.85, child: card),
          ),
        ),
        childWhenDragging: Opacity(opacity: 0.4, child: card),
        child: child ?? card,
      );

  Widget _dragRow(
    HostThread listed,
    Widget card,
    List<HostThread> rows,
    int index, {
    required bool pinned,
  }) => _dragSource(
    listed,
    card,
    child: DragTarget<HostThread>(
      onWillAcceptWithDetails: (details) =>
          details.data.thread.id != listed.thread.id ||
          details.data.address != listed.address,
      onAcceptWithDetails: (details) =>
          unawaited(_drop(details.data, rows, index, pinned: pinned)),
      builder: (context, candidates, _) =>
          _DropLine(shown: candidates.isNotEmpty, child: card),
    ),
  );
}

class _NoThreads extends StatelessWidget {
  const _NoThreads(this.text, {this.onShowAll});

  final String text;
  final VoidCallback? onShowAll;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: sideInset,
          vertical: WsMetrics.space2,
        ),
        child: Text(text, style: smallStyle(context.ws.textFaint)),
      ),
      if (onShowAll case final onShowAll?)
        SideLine(
          onTap: onShowAll,
          children: [
            Expanded(
              child: Text(
                'Show all projects',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: smallStyle(context.ws.textMuted),
              ),
            ),
          ],
        ),
    ],
  );
}

class _DropLine extends StatelessWidget {
  const _DropLine({required this.shown, required this.child});

  final bool shown;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: Border(
        top: BorderSide(
          color: shown ? context.ws.accent : Colors.transparent,
          width: 2,
        ),
      ),
    ),
    child: child,
  );
}

class _ShelfHeader extends StatelessWidget {
  const _ShelfHeader({
    super.key,
    required this.label,
    required this.count,
    required this.expanded,
    required this.onTap,
  });

  final String label;
  final int count;
  final bool expanded;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return SideLine(
      onTap: onTap,
      children: [
        Icon(
          expanded ? LucideIcons.chevronDown : LucideIcons.chevronRight,
          size: 12,
          color: ws.textMuted,
        ),
        const SizedBox(width: WsMetrics.space2),
        Text(label, style: smallStyle(ws.textMuted, WsMetrics.fwSemibold)),
        const Spacer(),
        Text('$count', style: smallStyle(ws.textFaint)),
      ],
    );
  }
}
