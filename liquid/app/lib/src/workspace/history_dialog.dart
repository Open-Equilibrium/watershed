import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/history.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import '../session/agents_state.dart' show HostAgent;
import 'explorer.dart' show untitled;
import 'page_icon.dart';
import 'workspace_state.dart';

const historyWidth = 1060.0;
const _limit = 60;

String dayOf(DateTime at, DateTime now) {
  final today = DateUtils.dateOnly(now);
  final day = DateUtils.dateOnly(at);
  if (day == today) return 'Today';
  if (day == today.subtract(const Duration(days: 1))) return 'Yesterday';
  return DateFormat.yMMMd('en_US').format(at);
}

String whenOf(int at) {
  final time = DateTime.fromMillisecondsSinceEpoch(at);
  return '${dayOf(time, DateTime.now())} ${DateFormat.Hm('en_US').format(time)}';
}

DateTime timeOf(BridgeEntry entry) =>
    DateTime.fromMillisecondsSinceEpoch(entry.at.toInt());

String actorName(
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) => switch (actor.kind) {
  BridgeActorKind.person => 'You',
  BridgeActorKind.automation =>
    state.automations.value
            .where((automation) => automation.id == actor.id)
            .firstOrNull
            ?.setup
            .name ??
        'An Automation',
  BridgeActorKind.agent => '${agentName(state, actor, agents)} for you',
};

String agentName(
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) => actor.id == state.builtInAgent
    ? 'Liquid AI'
    : agents.where((hosted) => hosted.agent.id == actor.id).firstOrNull?.name ??
          'An agent';

String byLine(WorkspaceState state, BridgeEntry entry, List<HostAgent> agents) {
  final by = actorName(state, entry.actor, agents);
  final approver = entry.approver;
  if (approver == null) return by;
  return '$by, approved by ${_lowerFirst(actorName(state, approver, agents))}';
}

String _lowerFirst(String text) =>
    text.isEmpty ? text : '${text[0].toLowerCase()}${text.substring(1)}';

String originName(BridgeOrigin origin) => switch (origin) {
  BridgeOrigin.app => 'App',
  BridgeOrigin.api => 'API',
  BridgeOrigin.automation => 'Automation',
  BridgeOrigin.cli => 'CLI',
};

class HistoryDialog extends StatefulWidget {
  const HistoryDialog({
    super.key,
    required this.state,
    required this.agents,
    required this.onClose,
    this.block,
  });

  final WorkspaceState state;
  final List<HostAgent> agents;
  final VoidCallback onClose;
  final HistoryShown? block;

  @override
  State<HistoryDialog> createState() => _HistoryDialogState();
}

class _HistoryDialogState extends State<HistoryDialog> {
  final _entries = <BridgeEntry>[];
  BridgeEntry? _chosen;
  List<BridgeObjectChange> _changes = const [];
  int _changing = 0;
  String? _page;
  String? _automation;
  bool _agents = false;
  bool _toReview = false;
  BridgeOrigin? _origin;
  late HistoryShown? _block = widget.block?.block == null ? null : widget.block;
  bool _more = true;
  bool _reading = false;
  int _reads = 0;

  WorkspaceState get _state => widget.state;

  final _root = FocusNode(debugLabel: 'History');

  @override
  void initState() {
    super.initState();
    unawaited(_read(fresh: true));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _root.requestFocus();
    });
  }

  @override
  void dispose() {
    _root.dispose();
    super.dispose();
  }

  Future<void> _read({bool fresh = false}) async {
    if (_reading && !fresh) return;
    final read = ++_reads;
    _reading = true;
    try {
      final page = await _state.workspace.history(
        asked: BridgeEntryQuery(
          page: _page,
          automation: _automation,
          origin: _origin,
          block: _block?.block,
          agents: _agents,
          toReview: _toReview,
          before: fresh ? null : _entries.lastOrNull?.actions.last,
          limit: _limit,
        ),
      );
      if (!mounted || read != _reads) return;
      final before = _chosen;
      setState(() {
        if (fresh) _entries.clear();
        _entries.addAll(page.entries);
        _more = page.more;
      });
      final chosen = fresh
          ? _entries.firstOrNull
          : _chosen ?? _entries.firstOrNull;
      if (chosen != before || fresh) _choose(chosen);
    } on Object catch (error) {
      _state.readFailed(error);
    } finally {
      if (read == _reads) _reading = false;
    }
  }

  void _choose(BridgeEntry? entry) {
    setState(() {
      _chosen = entry;
      _changes = const [];
    });
    if (entry != null) unawaited(_readChanges(entry));
  }

  Future<void> _readChanges(BridgeEntry entry) async {
    final read = ++_changing;
    try {
      final changes = await _state.workspace.entryChanges(
        actions: entry.actions,
      );
      if (mounted && read == _changing) setState(() => _changes = changes);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<void> _revert(BridgeEntry entry) async {
    final changes = _chosen == entry ? _changes : const <BridgeObjectChange>[];
    final outcome = await showDialog<_Reverting>(
      context: context,
      builder: (_) => _RevertDialog(
        state: _state,
        entry: entry,
        changes: changes,
        onDone: () {
          if (mounted) unawaited(_read(fresh: true));
        },
      ),
    );
    if (!mounted || outcome == null) return;
    final page = entry.page;
    if (outcome.action == 'restore' && page != null) {
      _state.pageHistory.value = (page: page, request: null);
      widget.onClose();
    } else if (outcome.action == 'later') {
      _choose(
        _entries
                .where((shown) => shown.actions.contains(outcome.later))
                .firstOrNull ??
            _chosen,
      );
    }
  }

  Future<void> _purgeDeleted(BridgeEntry entry) async {
    final table = entry.deletedTable;
    final page = entry.deletedPage;
    final source = entry.deletedSource;
    if (table == null && page == null && source == null) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => DangerDialog(
        title: 'Delete it for good?',
        action: 'Delete for good',
        children: [
          Text(
            table != null
                ? 'The deleted Table’s rows and every earlier version of it '
                      'leave this device for good. Its deletion can no longer '
                      'be reverted, and History keeps its entries as “a deleted '
                      'Table”.'
                : source != null
                ? 'The removed Source’s name and its path on this device leave '
                      'this device for good. Its removal can no longer be '
                      'reverted, and History keeps its entries without the '
                      'name.'
                : 'The deleted Page’s versions and everything only they still '
                      'hold leave this device for good. Its deletion can no '
                      'longer be reverted, and History keeps its entries as “a '
                      'deleted Page”.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    try {
      await _state.workspace.purge(page: page, table: table, source: source);
    } on Object catch (error) {
      _state.report('Liquid did not delete it for good: $error');
    }
    await _read(fresh: true);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LargeDialog(
      onClose: widget.onClose,
      child: Focus(
        focusNode: _root,
        child: Container(
          key: const Key('history'),
          width: historyWidth,
          height: 640,
          decoration: BoxDecoration(
            color: ws.surface,
            borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
            boxShadow: ws.shadow,
          ),
          clipBehavior: Clip.antiAlias,
          child: Material(
            type: MaterialType.transparency,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                DialogHeader(
                  title: const Text('History'),
                  actions: const [],
                  onClose: widget.onClose,
                ),
                Expanded(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      SizedBox(width: 430, child: _list(context)),
                      VerticalDivider(width: 1, color: ws.border),
                      Expanded(child: _detail(context)),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _filters(BuildContext context) {
    final pages = [
      for (final area in _state.areas.value)
        for (final page in _state.pages(area.id).value) page,
    ];
    Widget filter(
      String name,
      String label,
      List<(Widget, VoidCallback)> choices,
    ) => MenuButton<VoidCallback>(
      key: Key('filter $name'),
      onSelected: (choose) {
        choose();
        unawaited(_read(fresh: true));
      },
      entries: (pick) => [
        for (final (child, choose) in choices)
          MenuRow.custom(child: child, onTap: () => pick(choose)),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Text(label, style: const TextStyle(fontSize: WsMetrics.fsCompact)),
            const Icon(LucideIcons.chevronDown, size: 12),
          ],
        ),
      ),
    );
    String titled(String title) => title.isEmpty ? untitled : title;
    return Wrap(
      spacing: WsMetrics.space2,
      children: [
        filter(
          'page',
          switch (pages.where((page) => page.id == _page).firstOrNull) {
            final page? => titled(page.title),
            null => 'All Pages',
          },
          [
            (const Text('All Pages'), () => _page = null),
            for (final page in pages)
              (
                Row(
                  spacing: WsMetrics.space2,
                  children: [PageIcon(page.icon), Text(titled(page.title))],
                ),
                () => _page = page.id,
              ),
          ],
        ),
        filter(
          'actor',
          _agents
              ? 'Agents'
              : switch (_state.automations.value
                    .where((automation) => automation.id == _automation)
                    .firstOrNull) {
                  final automation? => automation.setup.name,
                  null => 'Anyone',
                },
          [
            (
              const Text('Anyone'),
              () {
                _automation = null;
                _agents = false;
              },
            ),
            (
              const Text('Agents'),
              () {
                _automation = null;
                _agents = true;
              },
            ),
            for (final automation in _state.automations.value)
              (
                Text(automation.setup.name),
                () {
                  _automation = automation.id;
                  _agents = false;
                },
              ),
          ],
        ),
        GhostButton(
          key: const Key('filter to review'),
          label: 'To review',
          on: _toReview,
          onPressed: () {
            setState(() => _toReview = !_toReview);
            unawaited(_read(fresh: true));
          },
        ),
        filter(
          'origin',
          _origin == null ? 'Any origin' : originName(_origin!),
          [
            (const Text('Any origin'), () => _origin = null),
            for (final origin in BridgeOrigin.values)
              (Text(originName(origin)), () => _origin = origin),
          ],
        ),
        if (_block case final block?)
          GhostButton(
            key: const Key('filter block'),
            label: 'Only “${titled(block.name)}”',
            icon: LucideIcons.x,
            on: true,
            onPressed: () {
              setState(() => _block = null);
              unawaited(_read(fresh: true));
            },
          ),
      ],
    );
  }

  Widget _list(BuildContext context) {
    final ws = context.ws;
    final now = DateTime.now();
    final rows = <Widget>[];
    String? day;
    for (final entry in _entries) {
      final at = timeOf(entry);
      final shown = dayOf(at, now);
      if (shown != day) {
        day = shown;
        rows.add(
          Padding(
            padding: const EdgeInsets.fromLTRB(
              WsMetrics.space4,
              WsMetrics.space4,
              WsMetrics.space4,
              WsMetrics.space1,
            ),
            child: Text(
              shown,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textFaint,
              ),
            ),
          ),
        );
      }
      rows.add(
        _EntryRow(
          entry: entry,
          chosen: entry == _chosen,
          by: byLine(_state, entry, widget.agents),
          review: _review(entry),
          onTap: () => _choose(entry),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(WsMetrics.space3),
          child: _filters(context),
        ),
        Divider(height: 1, color: ws.border),
        Expanded(
          child: NotificationListener<ScrollNotification>(
            onNotification: (scroll) {
              if (_more &&
                  scroll.metrics.pixels >=
                      scroll.metrics.maxScrollExtent - 200) {
                unawaited(_read());
              }
              return false;
            },
            child: ListView(children: rows),
          ),
        ),
      ],
    );
  }

  String? _review(BridgeEntry entry) => entry.toReview
      ? 'To review'
      : switch (entry.keptBy) {
          final by? =>
            'Kept by ${_lowerFirst(actorName(_state, by, widget.agents))}',
          null => null,
        };

  Future<void> _keep(BridgeEntry entry) async {
    await _state.keep(entry.actions);
    if (mounted) await _read(fresh: true);
  }

  Widget _detail(BuildContext context) {
    final ws = context.ws;
    final entry = _chosen;
    if (entry == null) {
      return Center(
        child: Text('No changes yet', style: TextStyle(color: ws.textFaint)),
      );
    }
    final page = entry.page;
    final pageTitle = page == null
        ? null
        : [
            for (final area in _state.areas.value)
              for (final shown in _state.pages(area.id).value)
                if (shown.id == page) shown.title,
          ].firstOrNull;
    final at = timeOf(entry);
    final facts = [
      (
        'By',
        '${byLine(_state, entry, widget.agents)}, ${switch (entry.origin) {
          BridgeOrigin.app => 'in the app',
          BridgeOrigin.api => 'through the API',
          BridgeOrigin.automation => 'as an Automation',
          BridgeOrigin.cli => 'from the CLI',
        }}',
      ),
      (
        'When',
        '${dayOf(at, DateTime.now())} ${DateFormat.Hm('en_US').format(at)}',
      ),
      ('Allowed by', entry.allowedBy),
      if (pageTitle != null) ('On', pageTitle.isEmpty ? untitled : pageTitle),
      if (_review(entry) case final review?) ('Review', review),
    ];
    return ListView(
      key: const Key('history detail'),
      padding: const EdgeInsets.all(WsMetrics.space6),
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: WsMetrics.space3,
          children: [
            Expanded(
              child: Text(
                entry.title,
                style: TextStyle(
                  fontSize: WsMetrics.fsH3,
                  fontWeight: WsMetrics.fwSemibold,
                  color: ws.text,
                ),
              ),
            ),
            if (entry.deletedTable != null ||
                entry.deletedPage != null ||
                entry.deletedSource != null)
              DangerButton(
                label: 'Delete for good…',
                onPressed: () => unawaited(_purgeDeleted(entry)),
              ),
            SecondaryButton(
              label: 'Revert…',
              icon: LucideIcons.undo2,
              onPressed: entry.revertable
                  ? () => unawaited(_revert(entry))
                  : null,
              disabledReason: 'This change cannot be reverted',
            ),
            if (entry.toReview)
              PrimaryButton(
                key: const Key('history keep'),
                label: 'Keep',
                onPressed: () => unawaited(_keep(entry)),
              ),
          ],
        ),
        const SizedBox(height: WsMetrics.space5),
        for (final (label, value) in facts)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space2),
            child: Row(
              children: [
                SizedBox(
                  width: 120,
                  child: Text(label, style: TextStyle(color: ws.textMuted)),
                ),
                Expanded(child: Text(value)),
              ],
            ),
          ),
        if (_changes.isNotEmpty) ...[
          const SizedBox(height: WsMetrics.space4),
          for (final change in _changes.take(50)) changeRow(context, change),
        ],
        if (entry.purged || (!entry.revertable && !entry.undone))
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space4),
            child: Text(
              entry.purged
                  ? 'Its content was deleted for good, so it cannot be reverted.'
                  : 'This entry cannot be reverted.',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textFaint,
              ),
            ),
          ),
        if (entry.undone)
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space4),
            child: Text(
              'Undone by a later entry.',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textFaint,
              ),
            ),
          ),
      ],
    );
  }
}

class _EntryRow extends StatelessWidget {
  const _EntryRow({
    required this.entry,
    required this.chosen,
    required this.by,
    required this.review,
    required this.onTap,
  });

  final BridgeEntry entry;
  final bool chosen;
  final String by;
  final String? review;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint);
    return InkWell(
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.fromLTRB(
          WsMetrics.space4,
          WsMetrics.space2,
          WsMetrics.space3,
          WsMetrics.space2,
        ),
        decoration: BoxDecoration(
          color: chosen ? ws.selected : null,
          border: Border(bottom: BorderSide(color: ws.border)),
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: 48,
              child: Text(
                DateFormat.Hm('en_US').format(timeOf(entry)),
                style: faint,
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 2,
                children: [
                  Text(
                    entry.title,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: entry.purged || entry.undone
                          ? ws.textFaint
                          : ws.text,
                    ),
                  ),
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      Flexible(
                        child: Text(
                          '$by · ${originName(entry.origin)}',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: faint,
                        ),
                      ),
                      if (entry.undone) Text('Undone', style: faint),
                      if (review case final review?)
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 6),
                          decoration: BoxDecoration(
                            color: entry.toReview ? ws.accentSubtle : ws.subtle,
                            borderRadius: BorderRadius.circular(
                              WsMetrics.radiusSm,
                            ),
                          ),
                          child: Text(
                            review,
                            style: TextStyle(
                              fontSize: WsMetrics.fsSmall,
                              color: entry.toReview ? ws.accent : ws.textMuted,
                            ),
                          ),
                        ),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class UndoIntent extends Intent {
  const UndoIntent();
}

class RedoIntent extends Intent {
  const RedoIntent();
}

Widget changeRow(
  BuildContext context,
  BridgeObjectChange change, {
  bool back = false,
}) {
  final ws = context.ws;
  final before = change.before;
  return Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space2),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          change.kind,
          style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted),
        ),
        if (!back) Text(change.after ?? 'Deleted'),
        Text(
          before == null
              ? (back ? 'Goes away: it did not exist before' : 'New')
              : back
              ? 'Comes back: $before'
              : 'Was: $before',
          style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint),
        ),
      ],
    ),
  );
}

typedef _Reverting = ({String action, String? later});

class _RevertDialog extends StatefulWidget {
  const _RevertDialog({
    required this.state,
    required this.entry,
    required this.changes,
    required this.onDone,
  });

  final WorkspaceState state;
  final BridgeEntry entry;
  final List<BridgeObjectChange> changes;
  final VoidCallback onDone;

  @override
  State<_RevertDialog> createState() => _RevertDialogState();
}

class _RevertDialogState extends State<_RevertDialog> {
  Future<BridgeReverted?>? _reverting;

  void _revert() {
    final reverting = widget.state.revertChanges(
      widget.entry.actions,
      explain: false,
    );
    setState(() {
      _reverting = reverting;
    });
    unawaited(
      reverting.then((reverted) {
        if (reverted != null && !reverted.conflict) widget.onDone();
        if (!mounted) {
          if (reverted case final refused? when refused.conflict) {
            widget.state.reportConflict(refused);
          }
        } else if (reverted == null || !reverted.conflict) {
          Navigator.of(context).pop();
        }
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final entry = widget.entry;
    final title = 'Revert “${entry.title}”?';
    final reverting = _reverting;
    if (reverting == null) {
      final changes = widget.changes;
      return ActionDialog(
        title: title,
        actions: [PrimaryButton(label: 'Revert', onPressed: _revert)],
        children: [
          for (final change in changes.take(8))
            changeRow(context, change, back: true),
          if (changes.length > 8)
            Text('and ${changes.length - 8} more changes'),
          Text(
            'This adds a new Action that undoes it. The original stays in '
            'History.',
            style: DangerDialog.text(context),
          ),
        ],
      );
    }
    return FutureBuilder<BridgeReverted?>(
      future: reverting,
      builder: (context, snapshot) {
        final reverted = snapshot.data;
        if (reverted == null || !reverted.conflict) {
          return ActionDialog(
            title: title,
            actions: const [],
            children: const [LoadingRow()],
          );
        }
        final page = entry.page;
        final later = reverted.laterAction;
        return ActionDialog(
          title: title,
          actions: [
            if (page != null)
              PrimaryButton(
                label: 'Restore version…',
                onPressed: () =>
                    Navigator.of(context).pop((action: 'restore', later: null)),
              ),
            if (later != null)
              SecondaryButton(
                label: 'Show the later change',
                onPressed: () =>
                    Navigator.of(context).pop((action: 'later', later: later)),
              ),
          ],
          children: [
            Text(switch (reverted.laterTitle) {
              final title? =>
                'It cannot be reverted cleanly: “$title” changed it later. '
                    'Restore version returns the Page to how it was, and the '
                    'later change stays in History.',
              null =>
                'It cannot be reverted cleanly: a later change touched the '
                    'same thing. Restore version returns the Page to how it '
                    'was, and the later change stays in History.',
            }, style: DangerDialog.text(context)),
          ],
        );
      },
    );
  }
}

class LiveFocusNode extends FocusNode {
  LiveFocusNode({super.debugLabel, super.onKeyEvent});
}

class _HistoryAction<T extends Intent> extends Action<T> {
  _HistoryAction(this.run, this.active);

  final Future<void> Function() run;
  final bool Function() active;

  @override
  bool isEnabled(T intent) {
    if (!active()) return false;
    final focus = primaryFocus;
    final typing =
        focus?.context?.findAncestorWidgetOfExactType<EditableText>() != null;
    return !typing || focus is LiveFocusNode;
  }

  @override
  Object? invoke(T intent) {
    unawaited(run());
    return null;
  }
}

class UndoScope extends StatelessWidget {
  const UndoScope({
    super.key,
    required this.state,
    required this.active,
    required this.child,
  });

  final WorkspaceState? state;
  final bool Function() active;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final state = this.state;
    if (state == null) return child;
    bool paged() => active() && state.open.value != null;
    return Shortcuts(
      shortcuts: const {
        SingleActivator(LogicalKeyboardKey.keyZ, meta: true): UndoIntent(),
        SingleActivator(LogicalKeyboardKey.keyZ, meta: true, shift: true):
            RedoIntent(),
      },
      child: Actions(
        actions: {
          UndoIntent: _HistoryAction<UndoIntent>(state.undo, paged),
          RedoIntent: _HistoryAction<RedoIntent>(state.redo, paged),
        },
        child: child,
      ),
    );
  }
}
