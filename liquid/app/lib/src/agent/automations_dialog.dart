import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../confirm.dart';
import '../controls.dart';
import '../format.dart' show plural;
import '../hidden_characters.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../owns.dart';
import '../rust/api/automation.dart';
import '../search_menu.dart';
import '../rust/api/database.dart';
import '../rust/api/scheduled_tasks.dart';
import '../rust/api/workspace.dart';
import '../session/scheduled_tasks.dart';
import '../session/session_state.dart';
import '../session/task_setup.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/automation_editor.dart';
import '../workspace/automations.dart';
import '../workspace/fill_dialogs.dart' show asksToSwitchOn;
import '../workspace/workspace_state.dart';
import 'agent_cards.dart';
import 'automation_entry.dart';
import 'restricted_automations.dart';
import 'routine_dialog.dart';
import 'webhook_deliveries.dart';
import 'webhook_fields.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../told.dart';

class const AutomationsDialog({
  super.key,
  required final WorkspaceState? workspace,
  required final SessionState? state,
  required final VoidCallback onClose,
  required final VoidCallback onHosts,
  final AgentCards? cards,
  final String? first,
}) extends StatefulWidget {
  @override
  State<AutomationsDialog> createState() => _AutomationsDialogState();
}

class _AutomationsDialogState() extends State<AutomationsDialog> with Owns {
  final _databases = <String, BridgeDatabase>{};
  final _placed = <Object, AutomationSection>{};
  late final _search = own(TextEditingController());
  late final _root = own(FocusNode(debugLabel: 'Automations'));
  late String? _open = widget.first;
  BridgeTriggerKind? _starts;
  final _filter = <Facet>{};
  TaskAsked? _asked;
  TaskAsked? _away;

  WorkspaceState? get _workspace => widget.workspace;

  SessionState get _state => widget.state!;

  ScheduledTasks? get _tasks => widget.state?.scheduledTasks;

  late final _shown = Listenable.merge([
    _workspace?.automations,
    _workspace?.starts,
    _workspace?.tables,
    _tasks,
    widget.state?.agents.list,
    widget.state?.recent,
    widget.cards?.changes,
    _search,
  ]);

  @override
  void initState() {
    super.initState();
    listen(_shown, _changed);
    _asked = widget.state?.taskAsked.value;
    widget.state?.taskAsked.value = null;
    _readDatabases();
    afterBuild(() {
      _root.requestFocus();
      _openAsked();
    });
  }

  void _changed() {
    setState(() {});
    _readDatabases();
    _openAsked();
  }

  void _readDatabases() {
    for (final rule in _workspace?.automations.value ?? const []) {
      final table = rule.setup.trigger?.table;
      if (table == null || _databases.containsKey(table)) continue;
      unawaited(_readDatabase(table));
    }
  }

  Future<void> _readDatabase(String table) async {
    final workspace = _workspace!;
    try {
      final answer = await workspace.read(query(.database, block: table));
      if (!mounted) return;
      if (answer.database case final database?) {
        setState(() => _databases[table] = database);
      }
    } on Object catch (error) {
      workspace.readFailed(error);
    }
  }

  void _openAsked() {
    final asked = _asked;
    final host = _tasks?.hosts
        .where((host) => host.address == asked?.address)
        .firstOrNull;
    if (!mounted || asked == null || host?.tasks == null) return;
    _asked = null;
    final entry = _entries
        .where((entry) => entry.host == host && entry.id == asked.task)
        .firstOrNull;
    if (entry == null) return setState(() => _away = asked);
    final free = ModalRoute.of(context)?.isCurrent ?? true;
    if (_open == null && free) _openEntry(entry);
  }

  List<AutomationEntry> get _entries =>
      automationEntries(_workspace, widget.state, _databases);

  void _openEntry(AutomationEntry entry) {
    if (entry.rule case final rule?) return setState(() => _open = rule.id);
    entry.waits ? _thread(entry)?.call() : _openTask(entry);
  }

  void _openTask(AutomationEntry entry) =>
      unawaited(entry.limit == null ? _edit(entry) : _show(entry));

  Future<void> _create(BridgeTriggerKind starts) async {
    final BridgeApplied created;
    try {
      created = await _workspace!.apply(
        mutation(.createAutomation, automationSetup: newAutomation),
      );
    } on Object {
      return;
    }
    if (!mounted) return;
    setState(() {
      _starts = starts;
      _open = created.automation;
    });
  }

  Future<void> _addTask(Runs runs) {
    final hosts = _tasks!.hosts;
    final on = hosts.firstWhere(
      (host) => host.address == _state.startHostAddress,
      orElse: () => hosts.first,
    );
    late final TaskSetupDraft setup;
    return showOwnedDialog<void>(
      context: context,
      builder: (_) => RoutineDialog(
        title: 'New Automation',
        action: 'Create Automation',
        runs: runs,
        setup: () => setup = TaskSetupDraft(_state, on),
        save: (id, task) => _tasks!.add(setup.on, id, task),
      ),
    );
  }

  Future<void> _edit(AutomationEntry entry) {
    final AutomationEntry(host: on!, task: task!) = entry;
    return showOwnedDialog<void>(
      context: context,
      builder: (_) => RoutineDialog(
        title: 'Edit Automation',
        timeZone: on.timeZone,
        action: 'Save',
        task: task,
        setup: task.setup == null || entry.agent != null
            ? null
            : () => TaskSetupDraft(_state, on, task: task),
        address: task.automation.schedule.kind == .webhook
            ? SavedWebhookAddress(
                read: () async =>
                    _tasks!.current(on).host.taskWebhook(entry.id),
                rotate: () => _tasks!.renewWebhook(on, task.automation),
              )
            : null,
        save: (_, edit) => _tasks!.edit(on, task.automation, edit),
      ),
    );
  }

  Future<void> _show(AutomationEntry entry) => showOwnedDialog<void>(
    context: context,
    builder: (context) => ActionDialog(
      title: escapeHidden(entry.name),
      dismiss: 'Close',
      actions: const [],
      children: [
        WarningNotice(
          'Liquid can only switch this off or delete it. '
          '${entry.limit!.refused}.',
          info: true,
        ),
        SelectableText(
          spelledOut(entry.task!.prompt),
          style: DangerDialog.text(context),
        ),
      ],
    ),
  );

  Future<void> _setOn(AutomationEntry entry, bool on) async {
    final AutomationEntry(:rule, :limit, :host, :task) = entry;
    if (rule != null) {
      if (on && asksToSwitchOn(rule.setup)) return _openEntry(entry);
      return _workspace!
          .apply(mutation(.setAutomationOn, automation: rule.id, on: on))
          .then((done) {
            if (on && done.action.isEmpty && mounted) _openEntry(entry);
          })
          .ignore();
    }
    final automation = task!.automation;
    if (limit != null &&
        !await confirmPauseForGood(
          context,
          automation,
          limit: limit,
          host: entry.runsOn,
        )) {
      return;
    }
    await _tasks!.setEnabled(host!, automation, enabled: on);
  }

  Future<void> _delete(AutomationEntry entry) async {
    final AutomationEntry(:rule, :limit, :host, :task) = entry;
    if (rule != null) {
      return _workspace!
          .apply(mutation(.removeAutomation, automation: rule.id))
          .ignore();
    }
    final automation = task!.automation;
    final sure = limit == null
        ? await confirmDanger(
            context,
            cancelFirst: true,
            title: 'Delete “${escapeHidden(entry.name)}”?',
            action: 'Delete',
            text: 'This cannot be undone.',
          )
        : await confirmDeleteForGood(context, automation, host: entry.runsOn);
    if (sure) await _tasks!.delete(host!, automation);
  }

  VoidCallback? _thread(AutomationEntry entry) {
    final AutomationEntry(:host, :agent, :task) = entry;
    final id = task?.thread ?? agent?.agent.thread;
    if (host == null || id == null) return null;
    final root = agent?.agent.root ?? _state.listedThread(id, host.host)?.root;
    if (root == null) return null;
    return () {
      widget.onClose();
      unawaited(
        _state.openThread(
          id,
          host: host.host,
          address: host.address,
          root: root,
        ),
      );
    };
  }

  @override
  Widget build(BuildContext context) => LargeDialog(
    onClose: widget.onClose,
    child: Focus(
      focusNode: _root,
      child: FloatingPanel(
        dialog: true,
        key: const Key('automations'),
        width: automationsWidth,
        constraints: const BoxConstraints(maxHeight: 640),
        child: Material(
          type: .transparency,
          child: switch (_open) {
            final open? => AutomationEditor(
              key: ValueKey(open),
              state: _workspace!,
              automation: open,
              starts: _starts,
              onBack: () => setState(() => _open = _starts = null),
              onClose: widget.onClose,
            ),
            null => _list(context),
          },
        ),
      ),
    ),
  );

  Widget _list(BuildContext context) {
    final entries = _entries;
    final unseen = _unseen();
    final outside = _outside();
    final typed = _search.text.trim().toLowerCase();
    final found = [
      for (final entry in entries)
        if (entry.matches(typed) && entry.facets.containsAll(_filter)) entry,
    ]..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
    final sections = {
      for (final section in AutomationSection.values)
        section: [
          for (final entry in found)
            if ((_placed[entry.identity] ??= entry.section) == section) entry,
        ],
    };
    final rows = [
      if (_away case final away?
          when !entries.any(
            (entry) =>
                entry.host?.address == away.address && entry.id == away.task,
          ))
        _note(taskUnavailable()),
      ...?widget.cards?.withoutChat,
      for (final MapEntry(key: section, value: inside) in sections.entries)
        if (inside.isNotEmpty) ...[
          _heading(
            section == .needsYou
                ? '${section.title} ${inside.length}'
                : section.title,
          ),
          for (final entry in inside) _row(entry),
        ],
      if (found.isEmpty)
        if (entries.isNotEmpty)
          _note('No Automation matches your search or filter.')
        else if (unseen.isEmpty)
          _note(
            'No Automations yet. Something starts each one: a time, a '
            'webhook, a change in a Table or a click.',
          ),
      if (unseen.isNotEmpty || outside.isNotEmpty) ...[
        _heading('Not in this list'),
        ...unseen,
        ...outside,
      ],
    ];
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [
        DialogHeader(
          title: const Text('Automations'),
          actions: [_new()],
          onClose: widget.onClose,
        ),
        if (entries.isNotEmpty) ...[
          _finding(entries),
          if (!_narrow)
            Padding(
              padding: const .symmetric(horizontal: WsMetrics.space7),
              child: _line(
                _columns([
                  for (final head in ['Name', 'Starts', 'Runs on', 'Last run'])
                    Text(head, style: smallStyle(context.ws.textMuted)),
                ]),
              ),
            ),
        ],
        Flexible(
          child: ListView.builder(
            shrinkWrap: true,
            padding: const .fromLTRB(
              WsMetrics.space7,
              0,
              WsMetrics.space7,
              WsMetrics.space6,
            ),
            itemCount: rows.length,
            itemBuilder: (_, index) => rows[index],
          ),
        ),
      ],
    );
  }

  Widget _new() => MenuButton<VoidCallback>(
    end: true,
    width: 280,
    onSelected: (run) => run(),
    trigger: (open) => PrimaryButton(label: 'New Automation', onPressed: open),
    entries: (choose) {
      final agents = widget.state?.agents.list.value ?? const [];
      final several = {for (final agent in agents) agent.address}.length > 1;
      return [
        const MenuHeading('What starts it?'),
        if (_tasks case final tasks?)
          for (final (icon, label, runs) in const [
            (LucideIcons.calendarClock, 'At a time', Runs.atTime),
            (LucideIcons.webhook, 'On a webhook', Runs.webhook),
          ])
            MenuRow(
              icon: icon,
              label: label,
              wrap: tasks.hosts.isEmpty && runs == Runs.atTime,
              description: 'Needs a connected agent host',
              disabledReason: tasks.hosts.isEmpty
                  ? 'Liquid is not connected to an agent host'
                  : null,
              onTap: tasks.hosts.isEmpty
                  ? null
                  : () => choose(() => unawaited(_addTask(runs))),
            ),
        if (_workspace != null)
          for (final (icon, label, starts) in const [
            (LucideIcons.table, 'A row changes', BridgeTriggerKind.rowAdded),
            (
              LucideIcons.mousePointerClick,
              'A button is clicked',
              BridgeTriggerKind.clicked,
            ),
          ])
            MenuRow(
              icon: icon,
              label: label,
              onTap: () => choose(() => unawaited(_create(starts))),
            ),
        if (agents.isNotEmpty) const MenuHeading('For a persistent agent'),
        for (final hosted in agents)
          MenuRow(
            label: hosted.title,
            detail: several ? _state.hostNameOf(hosted.address) : null,
            onTap: () => choose(
              () => unawaited(showAddRoutine(context, _state, hosted)),
            ),
          ),
      ];
    },
  );

  Widget _finding(List<AutomationEntry> entries) {
    final facets = <String, Set<Facet>>{};
    for (final facet in entries.expand((entry) => entry.facets)) {
      (facets[facet.kind] ??= {}).add(facet);
    }
    return Padding(
      padding: const .fromLTRB(
        WsMetrics.space7,
        WsMetrics.space4,
        WsMetrics.space7,
        WsMetrics.space2,
      ),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Expanded(
            child: SearchField(
              field: const Key('automations search'),
              hint: 'Search Automations',
              controller: _search,
            ),
          ),
          if (_filter.isNotEmpty)
            Flexible(
              child: ChipRow(
                items: _filter.toList(),
                label: (facet) => facet.label,
                removeTooltip: 'Remove filter',
                onRemove: (facet) => setState(() => _filter.remove(facet)),
              ),
            ),
          MenuButton<Facet>(
            end: true,
            onSelected: (facet) => setState(() {
              final chosen = _filter.contains(facet);
              _filter.removeWhere((other) => other.kind == facet.kind);
              if (!chosen) _filter.add(facet);
            }),
            entries: (choose) => [
              for (final MapEntry(key: kind, value: choices) in facets.entries)
                MenuRow.submenu(
                  label: kind,
                  submenu: [
                    for (final facet in choices)
                      MenuRow(
                        label: facet.label,
                        checked: _filter.contains(facet),
                        onTap: () => choose(facet),
                      ),
                  ],
                ),
            ],
            trigger: (open) => GhostButton(
              label: 'Filter',
              icon: LucideIcons.listFilter,
              onPressed: open!,
            ),
          ),
        ],
      ),
    );
  }

  bool get _narrow => MediaQuery.sizeOf(context).width < 760;

  Widget _line(Widget cells, [Widget? end]) => DecoratedBox(
    decoration: ruledBox(context.ws),
    child: Row(
      children: [
        Expanded(child: cells),
        SizedBox(width: 84, child: end),
      ],
    ),
  );

  Widget _columns(List<Widget> cells) => Padding(
    padding: const .symmetric(vertical: WsMetrics.space2),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        for (final (index, cell) in cells.indexed)
          Expanded(flex: const [7, 5, 3, 5][index], child: cell),
      ],
    ),
  );

  Widget _row(AutomationEntry entry) {
    final ws = context.ws;
    final AutomationEntry(:name, :starts, :next, :run, :ran) = entry;
    final muted = smallStyle(ws.textMuted);
    final told = smallStyle(
      entry.failed
          ? ws.danger
          : entry.needsYou
          ? ws.warning
          : ws.textMuted,
    );
    Widget lines(List<Widget> lines) =>
        Column(mainAxisSize: .min, crossAxisAlignment: .start, children: lines);
    final named = [
      Row(
        spacing: WsMetrics.space2,
        children: [
          SmallIcon(entry.icon, ws.textMuted),
          Flexible(child: OneLine(name, uiStyle(ws.text, WsMetrics.fwMedium))),
          if (entry.limit != null) SmallIcon(LucideIcons.lock, ws.textMuted),
        ],
      ),
      OneLine(entry.does, muted),
    ];
    return KeyedSubtree(
      key: ValueKey(entry.identity),
      child: _line(
        Semantics(
          container: true,
          button: true,
          label: entry.spoken,
          onTap: () => _openEntry(entry),
          excludeSemantics: true,
          child: InkWell(
            key: Key('automation ${entry.id}'),
            onTap: () => _openEntry(entry),
            child: _narrow
                ? _columns([
                    lines([
                      ...named,
                      Text(
                        [starts, ?next, entry.runsOn].join(' · '),
                        style: muted,
                      ),
                      Text([run, ?ran].join(' · '), style: told),
                    ]),
                  ])
                : _columns([
                    lines(named),
                    lines([
                      OneLine(starts, muted),
                      if (next != null) Text(next, style: muted),
                    ]),
                    OneLine(entry.runsOn, muted),
                    lines([
                      OneLine(run, told),
                      if (ran != null) Text(ran, style: muted),
                    ]),
                  ]),
          ),
        ),
        entry.waits && entry.task == null ? null : _acts(entry),
      ),
    );
  }

  Widget _acts(AutomationEntry entry) {
    final AutomationEntry(:name, :on, :staysOff, :rule, :host, :task) = entry;
    final running = task?.automation.lastRun == .running;
    return Row(
      mainAxisAlignment: .end,
      children: [
        if (!entry.waits)
          SizedBox(
            width: 36,
            height: 24,
            child: FittedBox(
              child: Tooltip(
                message: on ? '' : staysOff ?? '',
                child: Semantics(
                  label: name,
                  child: Switch(
                    value: on,
                    onChanged: !on && staysOff != null
                        ? null
                        : (on) => unawaited(_setOn(entry, on)),
                  ),
                ),
              ),
            ),
          ),
        Semantics(
          container: true,
          child: MenuButton<VoidCallback>(
            icon: LucideIcons.ellipsis,
            tooltip: 'Actions',
            semanticsLabel: 'Actions for $name',
            end: true,
            onSelected: (run) => run(),
            entries: (choose) {
              MenuRow row(
                String label,
                VoidCallback run, {
                String? refused,
                bool danger = false,
              }) => MenuRow(
                label: label,
                danger: danger,
                disabledReason: refused,
                onTap: refused == null ? () => choose(run) : null,
              );
              return [
                if (entry.waits)
                  row(entry.limit == null ? 'Edit' : 'Open', () {
                    _openTask(entry);
                  })
                else
                  row('Open', () => _openEntry(entry)),
                if (rule?.setup.trigger?.table case final table?)
                  row('Open Table', () {
                    widget.onClose();
                    _workspace!.openTable(table);
                  }),
                if (task?.automation case final automation? when !entry.waits)
                  automation.schedule.kind == .webhook
                      ? row(
                          'Deliveries',
                          () => unawaited(
                            showOwnedDialog<void>(
                              context: context,
                              builder: (_) => WebhookDeliveriesDialog(
                                host: host!.host,
                                task: entry.id,
                                title: name,
                              ),
                            ),
                          ),
                        )
                      : row(
                          'Run now',
                          () => unawaited(_tasks!.run(host!, automation)),
                          refused: running ? 'Already running' : staysOff,
                        ),
                if (_thread(entry) case final open?) row('Open thread', open),
                const MenuDivider(),
                row(
                  rule == null ? 'Delete…' : 'Delete',
                  () => unawaited(_delete(entry)),
                  danger: true,
                ),
              ];
            },
          ),
        ),
      ],
    );
  }

  Widget _heading(String text) => Padding(
    padding: const .only(top: WsMetrics.space5),
    child: Semantics(header: true, child: SettingsSectionTitle(text)),
  );

  Widget _note(String text, [Widget? action]) => Padding(
    padding: const .symmetric(vertical: WsMetrics.space2),
    child: Row(
      children: [
        Expanded(
          child: Told(
            text,
            child: Text(text, style: compactStyle(context.ws.textMuted)),
          ),
        ),
        ?action,
      ],
    ),
  );

  List<Widget> _unseen() {
    final tasks = _tasks;
    if (tasks == null) return const [];
    final name = _state.hostNameOf;
    return [
      for (final on in tasks.hosts)
        if (on.problem case final problem?)
          _note(
            'Could not load the Automations on ${name(on.address)}: $problem',
            GhostButton(label: 'Try again', onPressed: () => tasks.retry(on)),
          )
        else if (on.tasks == null)
          _note('Loading the Automations on ${name(on.address)}…'),
      for (final address in tasks.unconnected)
        _note(
          '${name(address)} is not connected. Its Automations may still run '
          'there.',
          GhostButton(label: 'Agent hosts', onPressed: widget.onHosts),
        ),
      for (final on in tasks.hosts) ?_missing(on.mayMiss),
    ];
  }

  List<Widget> _outside() => [
    for (final HostTasks(:address, :outside) in _tasks?.hosts ?? const [])
      if (outside > 0)
        _note(
          '${_state.hostNameOf(address)}: '
          '${plural(outside, 'scheduled task')} made outside Liquid. T3 Code '
          'shows ${outside == 1 ? 'it' : 'them'} there.',
        ),
  ];

  Widget? _missing(List<MissingRoutines> mayMiss) {
    final whose = switch (mayMiss) {
      [] => null,
      [final one] => one.title,
      [final one, final other] => '${one.title} and ${other.title}',
      _ => '${mayMiss.length} agents',
    };
    if (whose == null) return null;
    final unfinished = switch (mayMiss) {
      [MissingRoutines(unfinished: true)] =>
        ' Its change to a new thread is not finished.',
      _ => '',
    };
    return _note(
      'Automations of $whose may be missing from this list.$unfinished',
    );
  }
}
