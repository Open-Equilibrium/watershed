import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../addressed_text.dart';
import '../after_build.dart';
import '../controls.dart';
import '../editing/line_field.dart' show inTextField;
import '../menu.dart';
import '../rust/api/files.dart' show BridgeTextSpan;
import '../rust/api/history.dart';
import '../rust/api/moving.dart';
import '../rust/api/section.dart' show BridgeMark;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import '../session/agents_state.dart' show HostAgent;
import 'confirm_danger.dart';
import 'host_names.dart';
import 'lookup.dart';
import 'moved_rows.dart';
import 'page_icon.dart';
import 'roles.dart' show otherAgents;
import 'section/section_paragraph.dart' show markedStyle;
import 'test_plan.dart' show skippedSteps;
import 'revert_work.dart' show workedOnText;
import 'value_change.dart';
import 'workspace_state.dart';
import '../format.dart';

const historyWidth = 1060.0;
const _limit = 60;

String dayOf(DateTime at, DateTime now) =>
    switch (calendarDay(now) - calendarDay(at)) {
      0 => 'Today',
      1 => 'Yesterday',
      _ when at.year == now.year => DateFormat.MMMd('en_US').format(at),
      _ => DateFormat.yMMMd('en_US').format(at),
    };

String whenOf(int at) {
  final time = DateTime.fromMillisecondsSinceEpoch(at);
  return '${dayOf(time, .now())} ${formatClock(time)}';
}

DateTime timeOf(BridgeEntry entry) =>
    .fromMillisecondsSinceEpoch(entry.at.toInt());

String actorName(
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) => switch (actor.kind) {
  .person => 'You',
  .automation =>
    state.automations.value
            .where((automation) => automation.id == actor.id)
            .firstOrNull
            ?.setup
            .name ??
        'An Automation',
  .agent => '${agentName(state, actor, agents)} for you',
};

(String, Color) authorShown(
  BuildContext context,
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) {
  final ws = context.ws;
  return switch (actor.kind) {
    .person => ('You', ws.person),
    .agent => (
      agentName(state, actor, agents),
      actor.id == state.builtInAgent ? ws.tide : ws.text,
    ),
    .automation => (actorName(state, actor, agents), ws.text),
  };
}

String agentName(
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) {
  final host = actor.host;
  final name = switch (actor.id) {
    final id when id == state.builtInAgent => 'Tide',
    otherAgents => 'An agent',
    _ when host != null && _isLinked(state, host) => 'An agent',
    final id =>
      agents
              .where(
                (hosted) => hosted.address == null && hosted.agent.id == id,
              )
              .firstOrNull
              ?.name ??
          'An agent',
  };
  if (host == null || !_isLinked(state, host)) return name;
  return '$name on ${state.hostShown(host.id, host.name, ended: true)}';
}

bool _isLinked(WorkspaceState state, BridgeActorHost host) {
  final known = state.agentWork.knownHosts.value;
  return host.name.isNotEmpty ||
      host.id != known.thisComputer &&
          known.linked.any((linked) => linked.id == host.id);
}

String byLine(WorkspaceState state, BridgeEntry entry, List<HostAgent> agents) {
  final by = actorName(state, entry.actor, agents);
  final approver = entry.approver;
  if (approver == null) return by;
  return '$by, approved by ${_lowerFirst(actorName(state, approver, agents))}';
}

String _lowerFirst(String text) =>
    text.isEmpty ? text : '${text[0].toLowerCase()}${text.substring(1)}';

String originName(BridgeOrigin origin) => switch (origin) {
  .app => 'App',
  .api => 'API',
  .automation => 'Automation',
  .cli => 'CLI',
};

class const HistoryDialog({
  super.key,
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  required final VoidCallback onClose,
  final HistoryShown? block,
}) extends StatefulWidget {
  @override
  State<HistoryDialog> createState() => _HistoryDialogState();
}

class _HistoryDialogState() extends State<HistoryDialog> {
  final _entries = <BridgeEntry>[];
  BridgeEntry? _chosen;
  List<BridgeObjectChange> _changes = const [];
  int _changing = 0;
  late String? _page = widget.block?.page;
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
    _state.agentWork.knownHosts.addListener(_linksChanged);
    unawaited(_read(fresh: true));
    afterBuild(_root.requestFocus);
  }

  void _linksChanged() => setState(() {});

  @override
  void dispose() {
    _state.agentWork.knownHosts.removeListener(_linksChanged);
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
          before: fresh ? null : _entries.lastOrNull?.cursor,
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
      if (entry.page case final page? when _state.areaOfPage(page) == null) {
        await _state.rowPages.find(page);
      }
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
        by: agentName(_state, entry.actor, widget.agents),
        onDone: () {
          if (mounted) unawaited(_read(fresh: true));
        },
      ),
    );
    if (!mounted || outcome == null) return;
    if (outcome.action == 'restore') {
      _state.pageHistory.value = _page ?? outcome.on;
      widget.onClose();
    } else if (outcome.action == 'later') {
      _choose(
        _entries
                .where((shown) => shown.actions.contains(outcome.on))
                .firstOrNull ??
            _chosen,
      );
    }
  }

  Future<String> _staysBehind(String table) async {
    try {
      return await staysBehindText(_state, table);
    } on Object catch (error) {
      _state.readFailed(error);
      return '';
    }
  }

  Future<void> _purgeDeleted(BridgeEntry entry) async {
    final table = entry.deletedTable;
    final page = entry.deletedPage;
    final source = entry.deletedSource;
    if (table == null && page == null && source == null) return;
    final stays = table == null ? '' : await _staysBehind(table);
    if (!mounted) return;
    final confirmed = await confirmDanger(
      context,
      title: 'Delete it for good?',
      action: 'Delete for good',
      text: table != null
          ? 'The deleted Table’s rows, their Pages and every earlier version '
                'of it leave this device for good. Its deletion can no longer '
                'be reverted, and History keeps its entries as “a deleted '
                'Table”.$stays'
          : source != null
          ? 'The removed Source’s name and its path on this device leave '
                'this device for good. Its removal can no longer be '
                'reverted, and History keeps its entries without the '
                'name.'
          : 'The deleted Page’s versions and everything only they still '
                'hold leave this device for good. Its deletion can no '
                'longer be reverted, and History keeps its entries as “a '
                'deleted Page”.',
    );
    if (!confirmed || !mounted) return;
    await _state.purge('it for good', page: page, table: table, source: source);
    await _read(fresh: true);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LargeDialog(
      onClose: widget.onClose,
      child: Focus(
        focusNode: _root,
        child: FloatingPanel(
          key: const Key('history'),
          width: historyWidth,
          constraints: const .tightFor(height: 640),
          child: Material(
            type: .transparency,
            child: Column(
              crossAxisAlignment: .stretch,
              children: [
                DialogHeader(
                  title: const Text('History'),
                  actions: const [],
                  onClose: widget.onClose,
                ),
                Expanded(
                  child: Row(
                    crossAxisAlignment: .stretch,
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
        padding: const .symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        child: Row(
          mainAxisSize: .min,
          spacing: WsMetrics.space1,
          children: [
            Text(label, style: const TextStyle(fontSize: WsMetrics.fsCompact)),
            const Icon(LucideIcons.chevronDown, size: 12),
          ],
        ),
      ),
    );
    return Wrap(
      spacing: WsMetrics.space2,
      children: [
        filter(
          'page',
          switch (pages.byId(_page)) {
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
              if (automation.template == null)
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
    final gone = {
      for (final host in _state.agentWork.knownHosts.value.linked)
        if (!host.linked) host.id,
    };
    final rows = <Widget>[];
    String? day;
    for (final entry in _entries) {
      final at = timeOf(entry);
      final shown = dayOf(at, now);
      if (shown != day) {
        day = shown;
        rows.add(
          Padding(
            padding: const .fromLTRB(
              WsMetrics.space4,
              WsMetrics.space4,
              WsMetrics.space4,
              WsMetrics.space1,
            ),
            child: Text(shown, style: smallStyle(ws.textFaint)),
          ),
        );
      }
      rows.add(
        _EntryRow(
          entry: entry,
          chosen: entry == _chosen,
          by: [
            byLine(_state, entry, widget.agents),
            if (entry.quiet) 'started no Automation',
            if (entry.skipped.isNotEmpty) skippedSteps(entry.skipped.length),
          ].join(' · '),
          hostId: switch (entry.actor.host) {
            final host? when gone.contains(host.id) => host.id,
            _ => null,
          },
          review: _review(entry),
          onTap: () => _choose(entry),
        ),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const .all(WsMetrics.space3),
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
    final pageTitle = page == null || _state.areaOfPage(page) == null
        ? null
        : _state.titleOf(page);
    final facts = [
      (
        'By',
        '${byLine(_state, entry, widget.agents)}, ${switch (entry.origin) {
          .app => 'in the app',
          .api => 'through the API',
          .automation => 'as an Automation',
          .cli => 'from the CLI',
        }}',
      ),
      ('When', whenOf(entry.at.toInt())),
      ('Allowed by', entry.allowedBy),
      if (pageTitle != null) ('On', titled(pageTitle)),
      if (entry.quiet)
        (
          'Automations',
          'It started none. Only a person’s own change or click does.',
        ),
      if (entry.stopped case final reason?)
        ('Stopped', 'Its steps changed nothing: $reason'),
      if (entry.skipped.isNotEmpty)
        (
          'Skipped',
          [
            for (final skip in entry.skipped)
              'Step ${skip.step}, ${skip.what}: ${skip.reason}',
          ].join('\n'),
        ),
      if (_review(entry) case final review?) ('Review', review),
    ];
    return ListView(
      key: const Key('history detail'),
      padding: const .all(WsMetrics.space6),
      children: [
        Row(
          crossAxisAlignment: .start,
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
            padding: const .only(bottom: WsMetrics.space2),
            child: Row(
              children: [
                SizedBox(
                  width: 120,
                  child: Text(label, style: TextStyle(color: ws.textMuted)),
                ),
                Expanded(child: AddressedText(value)),
              ],
            ),
          ),
        if (_changes.isNotEmpty) ...[
          const SizedBox(height: WsMetrics.space4),
          for (final change in _changes.take(50)) changeRow(context, change),
          if (_changes.length > 50)
            Text('and ${_changes.length - 50} more changes'),
        ],
        if (entry.purged || (!entry.revertable && !entry.undone))
          Padding(
            padding: const .only(top: WsMetrics.space4),
            child: Text(
              entry.purged
                  ? 'Its content was deleted for good, so it cannot be reverted.'
                  : 'This entry cannot be reverted.',
              style: smallStyle(ws.textFaint),
            ),
          ),
        if (entry.undone)
          Padding(
            padding: const .only(top: WsMetrics.space4),
            child: Text(
              'Undone by a later entry.',
              style: smallStyle(ws.textFaint),
            ),
          ),
      ],
    );
  }
}

class const _EntryRow({
  required final BridgeEntry entry,
  required final bool chosen,
  required final String by,
  required final String? hostId,
  required final String? review,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = smallStyle(ws.textFaint);
    final by = AddressedText(
      '${this.by} · ${originName(entry.origin)}',
      maxLines: 1,
      overflow: .ellipsis,
      style: faint,
    );
    return InkWell(
      onTap: onTap,
      child: Container(
        padding: const .fromLTRB(
          WsMetrics.space4,
          WsMetrics.space2,
          WsMetrics.space3,
          WsMetrics.space2,
        ),
        decoration: ruledBox(ws, chosen ? ws.selected : null),
        child: Row(
          crossAxisAlignment: .start,
          children: [
            SizedBox(
              width: 48,
              child: Text(formatClock(timeOf(entry)), style: faint),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: .start,
                spacing: 2,
                children: [
                  Text(
                    entry.title,
                    maxLines: 2,
                    overflow: .ellipsis,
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
                        child: hostId == null
                            ? by
                            : Tooltip(message: 'Host ID: $hostId', child: by),
                      ),
                      if (entry.undone) Text('Undone', style: faint),
                      if (review case final review?)
                        Container(
                          padding: const .symmetric(horizontal: 6),
                          decoration: roundedBox(
                            entry.toReview ? ws.accentSubtle : ws.subtle,
                          ),
                          child: Text(
                            review,
                            style: smallStyle(
                              entry.toReview ? ws.accent : ws.textMuted,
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

class const UndoIntent() extends Intent;

class const RedoIntent() extends Intent;

TextSpan _told(BuildContext context, String text, List<BridgeTextSpan> values) {
  const value = BridgeMark(kind: .value);
  final style = markedStyle(
    const TextStyle(),
    const {.value: value},
    context.ws,
    context.look,
  );
  final spans = <TextSpan>[];
  var from = 0;
  for (final BridgeTextSpan(:start, :end) in values) {
    final shown = text.substring(start, end);
    spans.addAll([
      TextSpan(text: text.substring(from, start)),
      TextSpan(text: shown, style: style, semanticsLabel: '$shown, calculated'),
    ]);
    from = end;
  }
  return TextSpan(
    children: [
      ...spans,
      TextSpan(text: text.substring(from)),
    ],
  );
}

const _oneLine = 80;

Widget changeRow(
  BuildContext context,
  BridgeObjectChange change, {
  bool back = false,
}) {
  final ws = context.ws;
  final BridgeObjectChange(:before, :after) = change;
  final onOneLine = switch ((before, after)) {
    (final before?, final after?)
        when !back &&
            change.valuesBefore.isEmpty &&
            change.valuesAfter.isEmpty &&
            !'$before$after'.contains('\n') &&
            before.length + after.length < _oneLine =>
      ValueChange(before: before, after: after),
    _ => null,
  };
  return Padding(
    padding: const .only(bottom: WsMetrics.space2),
    child: Column(
      crossAxisAlignment: .start,
      children: [
        Text(change.kind, style: smallStyle(ws.textMuted)),
        if (onOneLine != null)
          onOneLine
        else ...[
          if (!back)
            Text.rich(_told(context, after ?? 'Deleted', change.valuesAfter)),
          Text.rich(
            TextSpan(
              children: before == null
                  ? [
                      TextSpan(
                        text: back
                            ? 'Goes away: it did not exist before'
                            : 'New',
                      ),
                    ]
                  : [
                      TextSpan(text: back ? 'Comes back: ' : 'Was: '),
                      _told(context, before, change.valuesBefore),
                    ],
            ),
            style: smallStyle(ws.textFaint),
          ),
        ],
      ],
    ),
  );
}

typedef _Reverting = ({String action, String on});

class const _RevertDialog({
  required final WorkspaceState state,
  required final BridgeEntry entry,
  required final List<BridgeObjectChange> changes,
  required final String by,
  required final VoidCallback onDone,
}) extends StatefulWidget {
  @override
  State<_RevertDialog> createState() => _RevertDialogState();
}

class _RevertDialogState() extends State<_RevertDialog> {
  Future<BridgeReverted?>? _reverting;
  late ({BridgeWorkTaken? taken})? _read = widget.entry.actor.kind == .agent
      ? null
      : (taken: null);

  @override
  void initState() {
    super.initState();
    unawaited(_readWork());
  }

  Future<void> _readWork() async {
    if (_read != null) return;
    final read = await widget.state.workRevertedWith(widget.entry.actions);
    if (!mounted) return;
    if (read == null) {
      Navigator.of(context).pop();
    } else {
      setState(() => _read = read);
    }
  }

  void _revert() {
    final reverting = widget.state.revertChanges(
      widget.entry.actions,
      told: _read?.taken?.mark,
      explain: false,
    );
    setState(() {
      _reverting = reverting;
    });
    unawaited(
      reverting.then((reverted) {
        if (reverted?.work case final taken?) {
          if (!mounted) return;
          setState(() {
            _read = (taken: taken);
            _reverting = null;
          });
          return;
        }
        if (reverted != null && !reverted.refused) widget.onDone();
        if (!mounted) {
          if (reverted case final refused? when refused.refused) {
            widget.state.reportConflict(refused);
          }
        } else if (reverted == null || !reverted.refused) {
          Navigator.of(context).pop();
        }
      }),
    );
  }

  Widget _movedSince(BridgeMovedSince since) => ActionDialog(
    title: 'Revert “${widget.entry.title}”?',
    actions: [
      if (since.back case final back?)
        PrimaryButton(
          label: 'Move back…',
          onPressed: () {
            final page = Navigator.of(context).context;
            Navigator.of(context).pop();
            unawaited(moveBack(page, widget.state, back));
          },
        ),
    ],
    children: [
      Text(
        movedSinceText(widget.state, since),
        style: DangerDialog.text(context),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final entry = widget.entry;
    final title = 'Revert “${entry.title}”?';
    final reverting = _reverting;
    if (reverting == null) {
      final changes = widget.changes;
      return ActionDialog(
        title: title,
        actions: [
          PrimaryButton(
            label: 'Revert',
            onPressed: _read == null ? null : _revert,
            disabledReason: 'Still checking what people worked on.',
          ),
        ],
        children: [
          for (final change in changes.take(8))
            changeRow(context, change, back: true),
          if (changes.length > 8)
            Text('and ${changes.length - 8} more changes'),
          for (final work in _read?.taken?.work ?? const <BridgeWork>[])
            Text(
              workedOnText(widget.state, work, widget.by),
              style: DangerDialog.text(context),
            ),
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
        if (reverted == null || !reverted.refused) {
          return ActionDialog(
            title: title,
            actions: const [],
            children: const [LoadingRow()],
          );
        }
        if (reverted.moved case final since?) return _movedSince(since);
        final page = reverted.page;
        final later = reverted.laterAction;
        return ActionDialog(
          title: title,
          actions: [
            if (page != null)
              PrimaryButton(
                label: 'Restore version…',
                onPressed: () =>
                    Navigator.of(context).pop((action: 'restore', on: page)),
              ),
            if (later != null)
              SecondaryButton(
                label: 'Show the later change',
                onPressed: () =>
                    Navigator.of(context).pop((action: 'later', on: later)),
              ),
          ],
          children: [
            Text(
              [
                conflictOf(reverted),
                if (page != null)
                  'Restore version returns the Page to how it was, and the '
                      'later change stays in History.',
              ].join(' '),
              style: DangerDialog.text(context),
            ),
          ],
        );
      },
    );
  }
}

class LiveFocusNode({super.debugLabel, super.onKeyEvent}) extends FocusNode;

class _HistoryAction<T extends Intent>(
  final Future<void> Function() run,
  final bool Function() active,
) extends Action<T> {
  @override
  bool isEnabled(T intent) {
    if (!active()) return false;
    final focus = primaryFocus;
    return !inTextField(focus?.context) || focus is LiveFocusNode;
  }

  @override
  Object? invoke(T intent) {
    unawaited(run());
    return null;
  }
}

class const UndoScope({
  super.key,
  required final WorkspaceState? state,
  required final bool Function() active,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final state = this.state;
    if (state == null) return child;
    bool paged() => active() && state.open.value != null;
    return Shortcuts(
      shortcuts: const {
        SingleActivator(.keyZ, meta: true): UndoIntent(),
        SingleActivator(.keyZ, meta: true, shift: true): RedoIntent(),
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
