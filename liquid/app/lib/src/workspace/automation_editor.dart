import 'dart:async';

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
import 'explorer.dart' show untitled;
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
}) extends StatefulWidget {
  @override
  State<AutomationEditor> createState() => _AutomationEditorState();
}

class _AutomationEditorState() extends State<AutomationEditor> with Owns {
  final _databases = <String, BridgeDatabase>{};
  final _reading = <String>{};
  final _follows = <String, StreamSubscription<BridgeChange>>{};
  final _texts = <String, TextEditingController>{};
  final _onlyIf = <int, GlobalKey<ConditionsState>>{};
  final _saves = <Future<bool>>{};
  final _hostChoices = <String, HostChoices>{};
  final _choicesRead = <String>{};
  late final _role = own(AutomationRole(_state)..addListener(_roleRead));
  var _name = TextEditingController();
  String _named = '';
  BridgeTriggerKind? _kind;
  String? _table;
  String? _field;
  bool _choosingField = false;
  BridgeTrigger? _stored;
  int _minute = 540;
  BridgeRepeat _repeat = .daily;
  int _onDay = 1;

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

  @override
  void dispose() {
    _name.dispose();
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
      _minute = trigger.minute ?? 540;
      _repeat = trigger.repeat?.$1 ?? .daily;
      _onDay = trigger.repeat?.$2 ?? 1;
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
    unawaited(() async {
      try {
        final answer = await _state.read(query(.database, block: table));
        if (!mounted) return;
        setState(() {
          _databases[table] =
              answer.database ?? const BridgeDatabase(name: '', fields: []);
        });
      } on Object catch (error) {
        _state.readFailed(error);
      } finally {
        _reading.remove(table);
      }
    }());
  }

  void _mutate(BridgeMutation change) => _state.apply(change).ignore();

  Future<void> _write(
    BridgeAutomationSetup Function(BridgeAutomationSetup now) change, {
    VoidCallback? refused,
  }) {
    final (state, automation) = (_state, widget.automation);
    final saved = _pending.edit(
      change,
      (next) =>
          () => state.apply(
            mutation(
              .setAutomation,
              automation: automation,
              automationSetup: next,
            ),
            inTurn: true,
            shouldReport: unreported,
          ),
    );
    final stored = saved.then(
      (_) => true,
      onError: (Object _) {
        refused?.call();
        return false;
      },
    );
    _saves.add(stored);
    unawaited(
      stored.whenComplete(() {
        _saves.remove(stored);
        if (mounted) _update(_showTrigger);
      }),
    );
    _update(() {});
    return saved;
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

  List<Choice> _actions(BridgeAutomationSetup setup) {
    Choice step(String label, BridgeStep? Function() make) => (
      label,
      false,
      () {
        final next = make();
        if (next != null) _editStep(setup.steps.length)((_) => next);
      },
    );
    return [
      if (_canFill)
        ('fill in fields with AI', false, () => unawaited(_addFill())),
      ('set a field', false, () => setState(() => _choosingField = true)),
      if (_fields((field) => _holdsSeveral(field) && field.options.isNotEmpty)
              .firstOrNull
          case final field?)
        step(
          'add or remove values',
          () => BridgeStep(
            kind: .change,
            field: field.id,
            value: _firstValue(field),
            remove: emptyValue,
            cells: const [],
          ),
        ),
      for (final (label, kind) in const [
        ('add a row', BridgeStepKind.addRow),
        ('change rows', BridgeStepKind.changeRows),
      ])
        step(
          label,
          () => BridgeStep(kind: kind, table: _table, cells: const []),
        ),
      if (_agents != null && !setup.steps.any((step) => step.assign != null))
        ('assign to an agent', false, () => unawaited(_addAssign())),
      if (_state.templates.listed.firstOrNull case final template?)
        step(
          'create a Page',
          () => BridgeStep(
            kind: .createPage,
            template: template.id,
            area: template.area ?? _state.shownArea,
            row: true,
            cells: const [],
          ),
        ),
      step(
        'show a notification',
        () => const BridgeStep(kind: .notify, cells: [], message: ''),
      ),
    ];
  }

  final _focused = <String>{};
  final _asked = <ConditionsState>{};

  void _whenAsked(Future<void> Function() act) => unawaited(() async {
    if (!_asked.toList().every((conditions) => conditions.settle())) return;
    final stored = await Future.wait(_saves);
    await _state.settled;
    if (mounted && !stored.contains(false)) await act();
  }());

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final automation = _automation;
    if (automation == null) return const SizedBox.shrink();
    final setup = _setup;
    final BridgeWorkspaceAutomation(:attention, :missing, :template) =
        automation;
    final stays = _choosingField
        ? 'Choose a field first.'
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
            TapRegion(
              groupId: _asked,
              child: switch (_fillNow) {
                final fill? when template == null => _tryIt(fill),
                _ => SecondaryButton(
                  label: 'Test',
                  icon: LucideIcons.play,
                  onPressed:
                      template != null ||
                          _choosingField ||
                          automation.setup.trigger == null ||
                          missing.isNotEmpty
                      ? null
                      : () => _whenAsked(_test),
                  disabledReason: template != null || _choosingField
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
                          automation.on_ || stays == null && _notYet == null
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
                    onRemove: _choosingField
                        ? () => setState(() => _choosingField = false)
                        : null,
                    children: [
                      if (_choosingField)
                        _setField(setup.steps.length, null)
                      else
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
