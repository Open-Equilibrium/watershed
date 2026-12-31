import 'dart:async';

import 'package:flutter/material.dart';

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
import 'automation_role.dart';
import 'automation_tokens.dart';
import 'automations.dart';
import 'explorer.dart' show untitled;
import 'fill_dialogs.dart';
import 'fill_trial.dart';
import 'follow.dart';
import 'host_names.dart';
import 'local_model.dart';
import 'local_model_status.dart';
import 'lookup.dart';
import 'model_offer.dart';
import 'pending_setup.dart';
import 'assign_choices.dart';
import 'row_agents.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'template_parts.dart' show missingText;
import 'task_field.dart';
import 'test_plan.dart';
import 'workspace_state.dart';
import '../format.dart';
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
}) extends StatefulWidget {
  @override
  State<AutomationEditor> createState() => _AutomationEditorState();
}

class _AutomationEditorState() extends State<AutomationEditor> {
  final _databases = <String, BridgeDatabase>{};
  final _formulaLast = <String, Map<String, BridgeComputed>>{};
  final _reading = <String>{};
  final _follows = <String, StreamSubscription<BridgeChange>>{};
  final _texts = <String, TextEditingController>{};
  final _hostChoices = <String, HostChoices>{};
  final _choicesRead = <String>{};
  late final _role = AutomationRole(_state)..addListener(_roleRead);
  var _name = TextEditingController();
  String _named = '';
  BridgeTriggerKind? _kind;
  String? _table;
  String? _field;
  BridgeTrigger? _stored;

  late final _hosts = _state.rowAgents;

  WorkspaceState get _state => widget.state;

  BridgeWorkspaceAutomation? get _automation => _state.automations.value
      .where((kept) => kept.id == widget.automation)
      .firstOrNull;

  PendingSetup<BridgeAutomationSetup> get _pending {
    final (state, id) = (_state, widget.automation);
    final setup = _automation?.setup ?? newAutomation;
    return PendingSetup(state, 'automation/$id', setup, setup, () async {
      final read = await state.read(query(.automations));
      return read.automations.firstWhere((kept) => kept.id == id).setup;
    });
  }

  BridgeAutomationSetup get _setup => _pending.value;

  BridgeDatabase? get _database => _databases[_table];

  Map<String, BridgeComputed> get _lastResults =>
      _formulaLast[_table] ?? const {};

  late final _trial = FillTrial(_state);

  void _update(VoidCallback change) => setState(change);

  void _refresh() => setState(() {});

  @override
  void initState() {
    super.initState();
    _state.automations.addListener(_changed);
    _state.tables.addListener(_changed);
    _state.localModel.addListener(_refresh);
    _trial.addListener(_refresh);
    _hosts?.addListener(_changed);
    _sync();
  }

  @override
  void dispose() {
    _state.automations.removeListener(_changed);
    _state.tables.removeListener(_changed);
    _state.localModel.removeListener(_refresh);
    _trial.dispose();
    _hosts?.removeListener(_changed);
    _role.dispose();
    _name.dispose();
    for (final follow in _follows.values) {
      unawaited(follow.cancel());
    }
    for (final text in _texts.values) {
      text.dispose();
    }
    super.dispose();
  }

  bool _seen = false;

  void _roleRead() => setState(() {});

  void _changed() {
    if (_automation == null && _seen) return widget.onBack();
    _sync();
    if (mounted) setState(() {});
  }

  void _sync() {
    final automation = _automation;
    if (automation == null) return;
    _seen = true;
    _role.follow(automation);
    _showName();
    _showTrigger();
    for (final table in {
      ?_table,
      for (final step in automation.setup.steps) ?step.table,
    }) {
      _need(table);
    }
  }

  void _showName() {
    final name = _setup.name;
    if (_name.text != _named || name == _named) return;
    _named = name;
    writeText(_name, TextEditingValue(text: name));
  }

  void _showTrigger() {
    final trigger = _setup.trigger;
    final left = _stored;
    if (trigger == left) return;
    _stored = trigger;
    if (trigger != null) {
      _kind = trigger.kind;
      _table = trigger.table;
      _field = trigger.field;
    } else if ((_kind, _table, _field) ==
        (left!.kind, left.table, left.field)) {
      _field == null ? _table = null : _field = null;
    }
  }

  void _need(String table) {
    _follows.putIfAbsent(
      table,
      () => follow(
        _state.workspace,
        BridgeResource(kind: .table, block: table),
      ).listen((_) => _read(table), onError: _state.readFailed),
    );
    _read(table);
  }

  void _read(String table) {
    if (!_reading.add(table)) return;
    unawaited(() async {
      try {
        final answer = await _state.read(query(.database, block: table));
        final formulas = await _state.read(query(.formulas, block: table));
        if (!mounted) return;
        setState(() {
          _databases[table] =
              answer.database ?? const BridgeDatabase(name: '', fields: []);
          _formulaLast[table] = {
            for (final kept in formulas.formulas) kept.field: kept,
          };
        });
      } on Object catch (error) {
        _state.readFailed(error);
      } finally {
        _reading.remove(table);
      }
    }());
  }

  void _mutate(BridgeMutation change) => _state.apply(change).ignore();

  void _write(
    BridgeAutomationSetup Function(BridgeAutomationSetup now) change, {
    VoidCallback? refused,
  }) {
    _pending
        .edit(
          change,
          (next) => _state.apply(
            mutation(
              .setAutomation,
              automation: widget.automation,
              automationSetup: next,
            ),
            shouldReport: unreported,
          ),
        )
        .onError((Object _, _) => refused?.call())
        .whenComplete(() {
          if (mounted) _update(_showTrigger);
        });
    _update(() {});
  }

  void _rename(String name) {
    if (name == _named) return _showName();
    _named = name;
    _write(
      (now) => _with(now, name: name),
      refused: () {
        if (!mounted) return;
        _named = _setup.name;
        if (_name.text != name) return;
        _name = adoptController(
          _name,
          create: (_) => TextEditingController(text: _setup.name),
        );
      },
    );
  }

  final _focused = <String>{};

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final automation = _automation;
    if (automation == null) return const SizedBox.shrink();
    final setup = _setup;
    final BridgeWorkspaceAutomation(:attention, :missing, :template) =
        automation;
    final stays = template != null
        ? 'This Automation belongs to a template. Each Page made from it gets '
              'its own, which you can switch on there.'
        : missing.isEmpty
        ? null
        : 'Choose ${missingText(missing)} before you switch this on.';
    void addStep(BridgeStep step) => _editStep(setup.steps.length)((_) => step);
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
                child: Focus(
                  onFocusChange: (focused) {
                    if (!focused) _rename(_name.text);
                  },
                  child: TextField(
                    key: const Key('automation name'),
                    controller: _name,
                    onSubmitted: _rename,
                    decoration: .collapsed(
                      hintText: untitled,
                      hintStyle: TextStyle(color: ws.textFaint),
                    ),
                  ),
                ),
              ),
            ],
          ),
          actions: [
            if (_fillNow case final fill? when template == null)
              _tryIt(fill)
            else
              SecondaryButton(
                label: 'Test',
                icon: LucideIcons.play,
                onPressed:
                    template != null ||
                        automation.setup.trigger == null ||
                        missing.isNotEmpty
                    ? null
                    : () => unawaited(_test()),
                disabledReason: template != null
                    ? stays
                    : missing.isEmpty
                    ? 'Choose a trigger first'
                    : 'Choose ${missingText(missing)} first',
              ),
            Text(
              automation.on_ ? 'On' : 'Off',
              style: TextStyle(color: ws.textMuted),
            ),
            SizedBox(
              width: 36,
              height: 24,
              child: FittedBox(
                child: Tooltip(
                  message: automation.on_ || stays != null ? '' : _notYet ?? '',
                  child: Switch(
                    key: const Key('automation on'),
                    value: automation.on_,
                    onChanged:
                        automation.on_ || stays == null && _notYet == null
                        ? (on) => unawaited(_switch(on))
                        : null,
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
        Flexible(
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
                if (attention != null) _Attention(attention: attention),
                if (stays != null)
                  WarningNotice(
                    key: const Key('stays off'),
                    stays,
                    info: template != null,
                  ),
                if (_role.lacks case (:final capability, :final table)?)
                  WarningNotice(
                    key: const Key('role too narrow'),
                    'This Automation cannot '
                    '${capability == 'Read' ? 'read' : 'change rows in'} '
                    '“$table” until you choose a Role that can under '
                    '“Runs as”.',
                  ),
                _when(),
                if (setup.trigger != null) ...[
                  for (final (index, condition) in setup.conditions.indexed)
                    _condition(
                      condition,
                      _editCondition(index),
                      keyword: index == 0 ? 'If' : 'and',
                      at: '$index',
                    ),
                  _Line(
                    keyword: setup.conditions.isEmpty ? 'If' : 'and',
                    children: [
                      Token(
                        name: 'add condition',
                        label: 'and',
                        add: true,
                        choices: _fieldChoices(
                          _fields(_conditionable),
                          null,
                          (field) => _editCondition(setup.conditions.length)(
                            (_) => _firstCondition(field),
                          ),
                        ),
                      ),
                    ],
                  ),
                  for (final (index, step) in setup.steps.indexed) ...[
                    _step(index, step),
                    if (step.onlyIf.isNotEmpty) _onlyIfLines(index, step),
                  ],
                  _Line(
                    keyword: setup.steps.isEmpty ? 'Then' : 'and',
                    children: [
                      Token(
                        name: 'add action',
                        label: 'action',
                        add: true,
                        choices: [
                          if (_canFill)
                            (
                              'fill in fields with AI',
                              false,
                              () => unawaited(_addFill()),
                            ),
                          (
                            'set a field',
                            false,
                            () {
                              final field = _fields(
                                (field) => _settable.contains(field.kind),
                              ).firstOrNull;
                              if (field == null) return;
                              addStep(
                                BridgeStep(
                                  kind: .set_,
                                  field: field.id,
                                  value: emptyValue,
                                  cells: const [],
                                ),
                              );
                            },
                          ),
                          if (_fields(
                                (field) =>
                                    _holdsSeveral(field) &&
                                    field.options.isNotEmpty,
                              ).firstOrNull
                              case final field?)
                            (
                              'add or remove values',
                              false,
                              () => addStep(
                                BridgeStep(
                                  kind: .change,
                                  field: field.id,
                                  value: _firstValue(field),
                                  remove: emptyValue,
                                  cells: const [],
                                ),
                              ),
                            ),
                          (
                            'add a row',
                            false,
                            () => addStep(
                              BridgeStep(
                                kind: .addRow,
                                table: _table,
                                cells: const [],
                              ),
                            ),
                          ),
                          (
                            'change rows',
                            false,
                            () => addStep(
                              BridgeStep(
                                kind: .changeRows,
                                table: _table,
                                cells: const [],
                              ),
                            ),
                          ),
                          if (_agents != null &&
                              !setup.steps.any((step) => step.assign != null))
                            (
                              'assign to an agent',
                              false,
                              () => unawaited(_addAssign()),
                            ),
                          if (_state.templates.listed.firstOrNull
                              case final template?)
                            (
                              'create a Page',
                              false,
                              () => addStep(
                                BridgeStep(
                                  kind: .createPage,
                                  template: template.id,
                                  area: template.area ?? _state.shownArea,
                                  row: true,
                                  cells: const [],
                                ),
                              ),
                            ),
                          (
                            'show a notification',
                            false,
                            () => addStep(
                              const BridgeStep(
                                kind: .notify,
                                cells: [],
                                message: '',
                              ),
                            ),
                          ),
                        ],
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
                      const Text(
                        'A person’s change or click, never an agent’s',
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
                    ('Last run', Text(lastRun(automation.last))),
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
