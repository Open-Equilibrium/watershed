import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart' show DateFormat;

import '../addressed_text.dart';
import '../after_build.dart';
import '../agent/model_picker.dart';
import '../controls.dart';
import '../text.dart';
import '../menu.dart' show narrowWindow;
import '../rust/api/agents.dart' show BridgeAgent;
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../rust/api/hosts.dart' show BridgeHostAccess;
import '../rust/api/session.dart' show BridgeModelChoice, BridgeModelFavorite;
import '../rust/api/workspace.dart';
import '../session/model_names.dart' show permissionName;
import '../session/projects.dart' show projectName;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'assign_dialogs.dart';
import 'cell_values.dart';
import 'choice_anchor.dart';
import 'condition_editor.dart';
import 'automation_role.dart';
import 'automation_tokens.dart';
import 'automations.dart';
import 'fill_dialogs.dart';
import 'fill_trial.dart';
import 'follow.dart';
import 'host_names.dart';
import 'local_model.dart';
import 'local_model_status.dart';
import 'field_rules.dart';
import 'lookup.dart';
import 'model_offer.dart';
import 'pending_setup.dart';
import 'region.dart';
import 'table_cells.dart' show typedText;
import 'assign_choices.dart';
import 'row_agents.dart';
import 'same_content.dart';
import 'stored_name.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'template_parts.dart' show missingText;
import 'task_field.dart';
import 'test_plan.dart';
import 'workspace_state.dart';
import '../format.dart';
import '../owns.dart';
import '../rust/third_party/liquid_core.dart';

part 'automation_assign.dart';
part 'automation_cells.dart';
part 'automation_change_rows.dart';
part 'automation_fill.dart';
part 'automation_only_if.dart';
part 'automation_sentence.dart';
part 'automation_values.dart';
part 'automation_widgets.dart';

class const AutomationEditor({
  super.key,
  required final WorkspaceState state,
  required final String automation,
  required final VoidCallback onBack,
  required final VoidCallback onClose,
  final BridgeTriggerKind? starts,
}) extends StatefulWidget {
  @override
  State<AutomationEditor> createState() => _AutomationEditorState();
}

class _AutomationEditorState() extends State<AutomationEditor> with Owns {
  final _databases = <String, BridgeDatabase>{};
  final _reading = <String>{};
  final _follows = <String, StreamSubscription<BridgeChange>>{};
  final _texts = <String, SetupText>{};
  final _onlyIf = <int, GlobalKey<ConditionsState>>{};
  final _saves = <Future<bool>>{};
  final _hostChoices = <String, HostChoices>{};
  final _choicesRead = <String>{};
  Object? _switchFailure;
  late final _role = own(AutomationRole(_state)..addListener(_roleRead));
  late BridgeTriggerKind? _kind = widget.starts;
  String? _table;
  String? _field;
  String? _testRow;
  (BridgeLastRun, String)? _tested;
  BridgeAutomationSetup? _draft;
  BridgeAutomationSetup? _base;
  BridgeAutomationSetup? _renaming;
  bool _choosingTrigger = false;
  bool get _editing => _draft != null || _choosingTrigger;
  BridgeTrigger? _stored;
  int? _minute;
  BridgeRepeat? _repeat;
  int? _onDay;

  late final _hosts = _state.rowAgents;

  WorkspaceState get _state => widget.state;

  BridgeWorkspaceAutomation? get _automation => _state.automations.value
      .where((kept) => kept.id == widget.automation)
      .firstOrNull;

  PendingSetup<BridgeAutomationSetup> get _pending {
    final (state, id) = (_state, widget.automation);
    final setup = _automation?.setup ?? newAutomation;
    return PendingSetup(
      state,
      'automation/$id',
      setup,
      setup,
      () async => (await state.automationNow(id)).setup,
    );
  }

  BridgeAutomationSetup get _setup => _draft ?? _pending.value;

  BridgeDatabase? get _database => _databases[_table];

  late final _trial = own(FillTrial(_state));

  void _update(VoidCallback change) => mounted ? setState(change) : null;

  void _refresh() => setState(() {});

  @override
  void initState() {
    super.initState();
    listen(_state.automations, _changed);
    listen(_state.tables, _changed);
    listen(_state.localModel, _refresh);
    listen(_trial, _refresh);
    listen(_hosts, _changed);
    _sync();
  }

  BridgeWorkspaceAutomation? _seen;
  bool _lostConditions = false;

  void _roleRead() => setState(() {});

  void _changed() {
    if (_automation == null && _seen != null) return widget.onBack();
    _sync();
    if (mounted) setState(() {});
  }

  void _sync() {
    final automation = _automation;
    if (automation == null) return;
    if (automation.on_) {
      _switchFailure = null;
      _lostConditions = false;
    } else if (_seen case BridgeWorkspaceAutomation(on_: true, :final setup)) {
      _lostConditions =
          setup.trigger?.table != automation.setup.trigger?.table &&
          (setup.conditions.isNotEmpty ||
              setup.steps.any((step) => step.onlyIf.isNotEmpty));
    }
    _seen = automation;
    _role.follow(automation);
    _showTrigger();
    for (final table in {
      ?_table,
      for (final step in automation.setup.steps) ?step.table,
    }) {
      _need(table);
    }
  }

  void _showTrigger() {
    final trigger = _setup.trigger;
    final left = _stored;
    if (trigger == left) return;
    _choosingTrigger = false;
    _stored = trigger;
    _testRow = null;
    if (trigger != null) {
      _kind = trigger.kind;
      _table = trigger.table;
      _field = trigger.field;
      _minute = trigger.minute;
      _repeat = trigger.repeat?.$1;
      _onDay = trigger.repeat?.$2;
    } else if ((_kind, _table, _field) ==
        (left!.kind, left.table, left.field)) {
      _field == null ? _table = null : _field = null;
    }
  }

  void _need(String table) {
    _follows.putIfAbsent(
      table,
      () => own(
        follow(
          _state.workspace,
          BridgeResource(kind: .table, block: table),
        ).listen((_) => _read(table), onError: _state.readFailed),
      ),
    );
    _read(table);
  }

  void _read(String table) {
    if (!_reading.add(table)) return;
    final asked = query(.database, block: table);
    unawaited(() async {
      try {
        final answer = await _state.read(asked);
        if (!mounted) return;
        setState(() {
          _databases[table] =
              answer.database ?? const BridgeDatabase(name: '', fields: []);
        });
        if (table == _table && _kind != .timeComes && !_previewsTest) {
          String? title;
          try {
            title = (await _state.workspace.testPlan(
              automation: widget.automation,
            )).title;
          } on Object {
            title = null;
          }
          if (mounted && table == _table && title != _testRow) {
            setState(() => _testRow = title);
          }
        }
      } on Object catch (error) {
        if (mounted) _state.readFailedFor(asked, error);
      } finally {
        _reading.remove(table);
      }
    }());
  }

  void _mutate(BridgeMutation change) => _state.apply(change).ignore();

  Future<void> _write(
    BridgeAutomationSetup Function(BridgeAutomationSetup now) change, {
    bool rename = false,
  }) {
    final automation = _automation;
    if (automation == null) return Future.value();
    final pending = _pending;
    final now = pending.value;
    if (_base != null &&
        !identical(_renaming, now) &&
        !sameContent(_base, now)) {
      _base = _draft = null;
      _state.report(
        'This Automation changed elsewhere. Reopen it to edit it again.',
      );
      _update(_sync);
      return Future.value();
    }
    final next = change(_draft ?? now);
    final BridgeAutomationSetup toSave;
    if (_choosingTrigger ||
        next.steps.any(_noRow) ||
        unfinishedAutomation(setup: next, on_: automation.on_)) {
      _base ??= now;
      _update(() => _draft = next);
      for (final step in next.steps) {
        if (step.table case final table? when !_follows.containsKey(table)) {
          _need(table);
        }
      }
      if (!rename) return Future.value();
      toSave = change(now);
      _renaming = toSave;
    } else {
      _base = _draft = null;
      toSave = next;
    }
    final saved = pending.edit(
      (_) => toSave,
      (next) =>
          () => _state.apply(
            mutation(
              .setAutomation,
              automation: widget.automation,
              automationSetup: next,
            ),
            inTurn: true,
            shouldReport: unreported,
          ),
    );
    final stored = saved.then((_) {
      if (_draft != null && rename) _base = toSave;
      return true;
    }, onError: (Object _) => false);
    _saves.add(stored);
    unawaited(
      stored.whenComplete(() {
        if (identical(_renaming, toSave)) _renaming = null;
        _saves.remove(stored);
        _update(_showTrigger);
      }),
    );
    _update(() {});
    return saved;
  }

  List<Choice> _actions(BridgeAutomationSetup setup) {
    Choice step(String label, BridgeStepKind kind) => (
      label,
      false,
      () => _editStep(setup.steps.length)(
        (_) => BridgeStep(
          kind: kind,
          row: kind == .createPage && _kind != .timeComes,
          cells: const [],
          message: kind == .notify ? '' : null,
        ),
      ),
    );
    return [
      if (_canFill)
        ('fill in fields with AI', false, () => unawaited(_addFill())),
      step('set a field', .set_),
      if (_fields(_holdsSeveral).any((field) => field.options.isNotEmpty))
        step('add or remove values', .change),
      step('add a row', .addRow),
      step('change rows', .changeRows),
      if (_agents != null && !setup.steps.any((step) => step.assign != null))
        ('assign to an agent', false, () => unawaited(_addAssign())),
      if (_state.templates.usableIn(_automation?.template).isNotEmpty)
        step('create a Page', .createPage),
      step('show a notification', .notify),
    ];
  }

  final _focused = <String, VoidCallback>{};
  final _onBlur = <String, VoidCallback>{};

  ValueChanged<bool> _saveOnBlur(String key, VoidCallback save) {
    void commit() {
      if (_texts[key]!.take(_state)) save();
    }

    _onBlur[key] = commit;
    return (focused) {
      _focused.remove(key)?.call();
      if (focused) {
        _focused[key] = _state.finishing.add(() => _onBlur[key]!());
      } else {
        commit();
      }
    };
  }

  @override
  void dispose() {
    for (final remove in _focused.values) {
      remove();
    }
    super.dispose();
  }

  final _asked = <ConditionsState>{};

  void _whenAsked(Future<void> Function() act) => unawaited(() async {
    if (!_asked.toList().every((conditions) => conditions.settle())) return;
    final stored = await Future.wait(_saves);
    await _state.settled;
    if (mounted && !_editing && !stored.contains(false)) await act();
  }());

  Widget? _askAbout(BridgeWorkspaceAutomation automation, String reason) =>
      switch (_state.askAnswering) {
        final ask? when automation.template == null && !_editing =>
          SecondaryButton(
            key: const Key('automation ask'),
            label: 'Ask an agent',
            icon: LucideIcons.bot,
            onPressed: () {
              widget.onClose();
              ask(_repairRequest(automation, reason));
            },
          ),
        _ => null,
      };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final automation = _automation;
    if (automation == null) return const SizedBox.shrink();
    final setup = _setup;
    final BridgeWorkspaceAutomation(:attention, :missing, :template, :last) =
        automation;
    final off = attention == null ? null : attentionText(attention);
    final refused = off == null ? refusedStart(_state, automation.id) : null;
    final failed = off == null && refused == null ? last?.stopped : null;
    final stays = _editing
        ? automation.on_
              ? '$_finishEdit The saved Automation still runs.'
              : '$_finishEdit Closing discards unfinished edits.'
        : _lostConditions
        ? 'Changing the Table removed conditions and switched this Automation '
              'off. Check the conditions before switching it on.'
        : template != null
        ? 'This Automation belongs to a template. Each Page made from it gets '
              'its own, which you can switch on there.'
        : missing.isEmpty
        ? null
        : 'Choose ${missingText(missing)} before you switch this on.';
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [
        DialogHeader(
          onBack: widget.onBack,
          onClose: widget.onClose,
          title: Row(
            children: [
              if (!narrowWindow(context)) ...[
                Text(
                  'Automations ›',
                  style: TextStyle(
                    fontWeight: WsMetrics.fwRegular,
                    color: ws.textMuted,
                  ),
                ),
                const SizedBox(width: WsMetrics.space2),
              ],
              Expanded(
                child: NameField(
                  field: const Key('automation name'),
                  owner: _state,
                  stored: automation.setup.name,
                  live: false,
                  rename: (_, name) =>
                      _write((now) => _with(now, name: name), rename: true),
                ),
              ),
            ],
          ),
          actions: [
            TapRegion(
              groupId: _asked,
              child: switch (_fillNow) {
                final fill? when template == null && !_editing => _tryIt(fill),
                _ => SecondaryButton(
                  label: 'Test',
                  icon: LucideIcons.play,
                  onPressed:
                      template != null ||
                          _editing ||
                          automation.setup.trigger == null ||
                          missing.isNotEmpty
                      ? null
                      : () => _whenAsked(_test),
                  disabledReason: template != null || _editing
                      ? stays
                      : missing.isEmpty
                      ? 'Choose a trigger first'
                      : 'Choose ${missingText(missing)} first',
                ),
              },
            ),
            Text(
              automation.on_ ? 'On' : 'Off',
              style: TextStyle(color: ws.textMuted),
            ),
            TapRegion(
              groupId: _asked,
              child: SizedBox(
                width: 36,
                height: 24,
                child: FittedBox(
                  child: Tooltip(
                    message: automation.on_ || stays != null
                        ? ''
                        : _notYet ?? '',
                    child: Switch(
                      key: const Key('automation on'),
                      value: automation.on_,
                      onChanged:
                          automation.on_ ||
                              stays == null &&
                                  _role.known &&
                                  _role.lacks == null &&
                                  _notYet == null
                          ? (on) => on
                                ? _whenAsked(() => _switch(on))
                                : unawaited(_switch(on))
                          : null,
                    ),
                  ),
                ),
              ),
            ),
            MoreMenu(
              key: const Key('automation actions'),
              width: _fillNow == null ? 220 : 300,
              plain: _fillActions,
              items: [
                (
                  LucideIcons.trash,
                  'Delete Automation',
                  () => _mutate(
                    mutation(.removeAutomation, automation: widget.automation),
                  ),
                ),
              ],
            ),
          ],
        ),
        Expanded(
          child: SingleChildScrollView(
            padding: const .fromLTRB(
              WsMetrics.space7,
              WsMetrics.space6,
              WsMetrics.space7,
              WsMetrics.space7,
            ),
            child: Column(
              crossAxisAlignment: .stretch,
              spacing: WsMetrics.space4,
              children: [
                if (off ?? refused case final reason?)
                  WarningNotice(
                    off ?? 'Failed: $reason',
                    actions: [?_askAbout(automation, reason)],
                  ),
                if (stays != null)
                  WarningNotice(
                    key: const Key('stays off'),
                    stays,
                    info: template != null,
                  ),
                if (_switchFailure case final error?)
                  retryNotice(
                    'Liquid could not recheck this Automation before switching it on. $error',
                    () => _whenAsked(() => _switch(true)),
                  ),
                if (_role.lacks case (final capability, final scope)?)
                  WarningNotice(
                    key: const Key('role too narrow'),
                    'This Automation cannot '
                    '${capability == 'Read'
                        ? 'read'
                        : setup.steps.any((step) => step.kind == .createPage && !step.row)
                        ? 'make changes in'
                        : 'change rows in'} '
                    '“$scope” until you choose a Role that can under '
                    '“Runs as”.',
                  ),
                _when(),
                if (setup.trigger != null) ...[
                  _conditions(
                    table: _table,
                    keyword: 'If',
                    conditions: setup.conditions,
                    edit: (change) => _write(
                      (now) => _with(now, conditions: change(now.conditions)),
                    ),
                    frame: (lines) => Column(
                      crossAxisAlignment: .stretch,
                      spacing: WsMetrics.space4,
                      children: lines,
                    ),
                  ),
                  for (final (index, step) in setup.steps.indexed) ...[
                    Column(
                      crossAxisAlignment: .stretch,
                      children: [_step(index, step), _onlyIfLines(index, step)],
                    ),
                  ],
                  _Line(
                    keyword: setup.steps.isEmpty ? 'Then' : 'and',
                    children: [
                      Token(
                        name: 'add action',
                        label: 'action',
                        add: true,
                        choices: _actions(setup),
                      ),
                    ],
                  ),
                  if (_offered case final fields?)
                    ModelOffer(
                      state: _state,
                      place: .automation,
                      text:
                          'AI can fill in ${namesOf(_database, fields)} of '
                          'each new row, on $thisComputer.',
                      action: 'Add step',
                      onAction: () => unawaited(_addFill()),
                    ),
                ],
                const SizedBox(height: WsMetrics.space2),
                _Facts(
                  facts: [
                    (
                      'Runs as',
                      RunsAs(
                        state: _state,
                        automation: automation,
                        role: _role,
                      ),
                    ),
                    (
                      'Started by',
                      Text(
                        [
                          switch (setup.trigger?.kind) {
                            .timeComes => 'The time it names',
                            .dateComes =>
                              'A date a person entered, never an agent',
                            _ => 'A person’s change or click, never an agent’s',
                          },
                          if (_testRow case final title?
                              when title.isNotEmpty &&
                                  !_previewsTest &&
                                  _kind != .timeComes)
                            'Test runs on the real row “$title”.',
                        ].join(' · '),
                      ),
                    ),
                    (
                      'Belongs to',
                      Text(switch (automation.owner) {
                        final owner? =>
                          '${tableName(_state, owner)} · deleted together with it',
                        null =>
                          'Workspace · stays when Tables it uses are deleted',
                      }),
                    ),
                    (
                      'Last run',
                      Wrap(
                        spacing: WsMetrics.space3,
                        runSpacing: WsMetrics.space2,
                        crossAxisAlignment: .center,
                        children: [
                          Text(
                            [
                              ...runResult(last),
                              if (_tested case (final result, final title)
                                  when result == last)
                                '“$title”',
                            ].join(' · '),
                          ),
                          if (failed != null) ?_askAbout(automation, failed),
                        ],
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
