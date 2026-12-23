import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../owned_subtree.dart';
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../rust/api/local_model.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'assign_dialogs.dart' show assignedTo;
import 'automation_tokens.dart';
import 'automations.dart' show tableName;
import 'lookup.dart';
import 'local_model.dart';
import 'workspace_state.dart';

const unsureChoices = [
  (BridgeUnsure.fillAll, 'Fill in every row'),
  (BridgeUnsure.below60, 'Leave open below 60 %'),
  (BridgeUnsure.below90, 'Leave open below 90 %'),
];

bool fillableField(BridgeField field) =>
    field.kind == .select && !field.several && field.options.isNotEmpty ||
    field.kind == .checkbox;

bool readableField(BridgeField field) => switch (field.kind) {
  .button || .agent || .file => false,
  _ => true,
};

List<String> firstSources(BridgeDatabase database, Iterable<String> fill) {
  final usable = database.fields.where(
    (field) => readableField(field) && !fill.contains(field.id),
  );
  final texts = [
    for (final field in usable)
      if (field.kind == .text) field.id,
  ];
  return texts.isEmpty ? [?usable.firstOrNull?.id] : texts;
}

List<String> firstFills(BridgeDatabase database) {
  final usable = database.fields.where(fillableField);
  final selects = [
    for (final field in usable)
      if (field.kind == .select) field.id,
  ];
  return selects.isEmpty ? [?usable.firstOrNull?.id] : selects.take(2).toList();
}

String namesOf(BridgeDatabase? database, Iterable<String> ids) {
  final names = [
    for (final id in ids) database?.fields.byId(id)?.name ?? 'a removed field',
  ];
  return switch (names) {
    [] => 'no field',
    [final one] => one,
    [...final rest, final last] => '${rest.join(', ')} and $last',
  };
}

Future<int?> askManyFills(
  BuildContext context,
  WorkspaceState state,
  ManyFills many,
) => showOwnedDialog<int>(
  context: context,
  builder: (context) {
    final count = many.rows.length;
    final first = many.rows.first;
    final setup = state.automations.value
        .where((automation) => automation.id == first.automation)
        .firstOrNull
        ?.setup;
    final assign = setup?.steps.map((step) => step.assign).nonNulls.firstOrNull;
    void pick(int count) => Navigator.of(context).pop(count);
    return ActionDialog(
      title: 'Let AI fill in ${plural(count, 'row')} at once?',
      actions: [
        PrimaryButton(
          label: 'Fill in the first ${LocalModelState.askAbove}',
          onPressed: () => pick(LocalModelState.askAbove),
        ),
        SecondaryButton(
          label: 'Fill in all $count',
          onPressed: () => pick(count),
        ),
      ],
      children: [
        Text(
          [
            'One change of yours reached ${plural(count, 'row')} of '
                '${tableName(state, first.table)}. “${titled(first.name)}” '
                'would fill them in one after the other.',
            if (assign != null)
              'Each row then goes on by itself to ${assignedTo(assign)}.',
            'Your change itself is saved.',
          ].join(' '),
          style: DangerDialog.text(context),
        ),
        Text(
          [
            for (final row in many.rows.take(3)) titled(row.title),
            if (count > 3) 'and ${count - 3} more',
          ].join('\n'),
          style: compactStyle(context.ws.text),
        ),
      ],
    );
  },
);

class const Ticked({
  super.key,
  required final bool on,
  required final ValueChanged<bool> onChanged,
  required final String label,
  final String? note,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: InkWell(
      borderRadius: .circular(WsMetrics.radius),
      onTap: () => onChanged(!on),
      child: Row(
        crossAxisAlignment: note == null ? .center : .start,
        mainAxisSize: .min,
        children: [
          Checkbox(value: on, onChanged: (on) => onChanged(on ?? false)),
          Flexible(
            child: Column(
              crossAxisAlignment: .start,
              children: [
                Text(label),
                if (note case final note?)
                  Text(note, style: compactStyle(context.ws.textMuted)),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}

class const _Facts(final List<(String, String)> facts) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    spacing: WsMetrics.space2,
    children: [
      for (final (label, text) in facts)
        Row(
          crossAxisAlignment: .start,
          children: [
            SizedBox(
              width: 90,
              child: Text(label, style: TextStyle(color: context.ws.textMuted)),
            ),
            Expanded(child: Text(text)),
          ],
        ),
    ],
  );
}

String outsideRisk(BridgeAssign assign) =>
    'Anyone who can write to you could then set '
    '${assign.agent?.name ?? 'an agent'} to work'
    '${switch (assign.thread?.project) {
      null || '' => '',
      final project => ' in $project',
    }}, and the check for suspicious text does not find everything.';

Future<bool> askOutside(BuildContext context, BridgeAssign assign) async =>
    await showOwnedDialog<bool>(
      context: context,
      builder: (context) => ActionDialog(
        title: 'Agents may work on rows from outside?',
        actions: [
          PrimaryButton(
            label: 'Allow',
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ],
        children: [
          Text(outsideRisk(assign), style: DangerDialog.text(context)),
        ],
      ),
    ) ??
    false;

Future<({bool outside})?> askSwitchOnFill(
  BuildContext context, {
  required BridgeAutomationSetup setup,
  required BridgeDatabase? database,
}) => showOwnedDialog<({bool outside})>(
  context: context,
  builder: (context) {
    var outside = setup.outside;
    final fill = fillOf(setup)!;
    final assign = setup.steps.map((step) => step.assign).nonNulls.firstOrNull;
    return StatefulBuilder(
      builder: (context, setState) => ActionDialog(
        title: 'Switch on “${titled(setup.name)}” on $thisComputer?',
        actions: [
          PrimaryButton(
            label: 'Switch on',
            onPressed: () => Navigator.of(context).pop((outside: outside)),
          ),
        ],
        children: [
          _Facts([
            (
              'Reads',
              '${namesOf(database, fill.read)} of each '
                  '${setup.trigger?.kind == .rowAdded ? 'new row' : 'row it runs for'}',
            ),
            (
              'Sends',
              'Nothing. The local model does the work on $thisComputer.',
            ),
            (
              'Runs',
              'While Liquid is open on $thisComputer. Otherwise rows wait.',
            ),
          ]),
          if (assign != null)
            Ticked(
              key: const Key('agents on rows from outside'),
              on: outside,
              onChanged: (on) => setState(() => outside = on),
              label: 'Agents may work on rows from outside',
              note: outsideRisk(assign),
            ),
        ],
      ),
    );
  },
);

const mostRows = 1000;

typedef FillSetup = ({
  BridgeFill fill,
  bool emptyNow,
  bool everyNew,
  bool start,
});

typedef OfferedFill = ({
  BridgeDatabase database,
  List<String> fill,
  Future<int> Function(List<String> fields) emptyRows,
});

Future<FillSetup?> askFillSetup(
  BuildContext context,
  OfferedFill offered,
  BridgeLocalModel model,
) => showOwnedDialog<FillSetup>(
  context: context,
  builder: (_) => _FillSetupDialog(offered, model),
);

class const _FillSetupDialog(
  final OfferedFill offered,
  final BridgeLocalModel model,
) extends StatefulWidget {
  @override
  State<_FillSetupDialog> createState() => _FillSetupDialogState();
}

class _FillSetupDialogState() extends State<_FillSetupDialog> {
  late var _fill = widget.offered.fill;
  late var _read = firstSources(widget.offered.database, _fill);
  var _unsure = BridgeUnsure.below60;
  var _emptyNow = true;
  var _everyNew = true;
  int? _count;
  var _counts = 0;

  @override
  void initState() {
    super.initState();
    _recount();
  }

  Future<void> _recount() async {
    final at = ++_counts;
    try {
      final count = await widget.offered.emptyRows(_fill);
      if (mounted && at == _counts) setState(() => _count = count);
    } on Object {
      if (mounted && at == _counts) setState(() => _count = null);
    }
  }

  void _done(bool start) => Navigator.of(context).pop((
    fill: BridgeFill(
      read: _read,
      fill: _fill,
      instruction: '',
      like: 10,
      unsure: _unsure,
    ),
    emptyNow: _emptyNow,
    everyNew: _everyNew,
    start: start,
  ));

  String? get _missing => _fill.isEmpty || _read.isEmpty
      ? 'Choose a field first'
      : !_emptyNow && !_everyNew
      ? 'Choose which rows first'
      : null;

  @override
  Widget build(BuildContext context) {
    final database = widget.offered.database;
    final ready = widget.model.ready;
    final missing = _missing;
    return ActionDialog(
      title: 'Fill in fields with AI',
      actions: [
        PrimaryButton(
          label: ready ? 'Start' : 'Download and start',
          onPressed: missing == null ? () => _done(true) : null,
          disabledReason: missing,
        ),
        GhostButton(label: 'More settings', onPressed: () => _done(false)),
      ],
      children: [
        _Row(
          'fill in',
          FieldTokens(
            name: 'setup fill',
            fields: database.fields.where(fillableField).toList(),
            chosen: _fill,
            except: _read,
            onChanged: (fields) {
              setState(() => _fill = fields);
              _recount();
            },
          ),
        ),
        _Row(
          'from',
          FieldTokens(
            name: 'setup read',
            fields: database.fields.where(readableField).toList(),
            chosen: _read,
            except: _fill,
            onChanged: (fields) => setState(() => _read = fields),
          ),
        ),
        _Row(
          'rows',
          Column(
            crossAxisAlignment: .start,
            children: [
              Ticked(
                on: _emptyNow,
                onChanged: (on) => setState(() => _emptyNow = on),
                label: switch (_count) {
                  null => 'The empty ones now',
                  > mostRows => 'The first $mostRows empty ones now',
                  1 => 'The empty one now',
                  final count => 'The $count empty ones now',
                },
              ),
              Ticked(
                on: _everyNew,
                onChanged: (on) => setState(() => _everyNew = on),
                label: 'Every new one',
              ),
            ],
          ),
        ),
        _Row(
          'not sure',
          UnsureToken(
            name: 'setup unsure',
            unsure: _unsure,
            onChanged: (unsure) => setState(() => _unsure = unsure),
          ),
        ),
        if (!ready)
          Text(
            'Downloads the local model once, ${gigabytes(widget.model.bytes)}. '
            'It needs about ${memoryOf(widget.model.memory)} of memory while '
            'it works, can be wrong, and sends your rows nowhere.',
            style: DangerDialog.text(context),
          ),
      ],
    );
  }
}

class const _Row(final String label, final Widget child)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: .start,
    children: [
      SizedBox(
        width: 72,
        height: 30,
        child: Align(
          alignment: .centerLeft,
          child: Text(
            label,
            style: TextStyle(
              color: context.ws.textMuted,
              fontWeight: WsMetrics.fwSemibold,
            ),
          ),
        ),
      ),
      Expanded(child: child),
    ],
  );
}

class const UnsureToken({
  super.key,
  required final String name,
  required final BridgeUnsure unsure,
  required final ValueChanged<BridgeUnsure> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Align(
    alignment: .centerLeft,
    child: Token(
      name: name,
      label: unsureChoices.firstWhere((choice) => choice.$1 == unsure).$2,
      choices: [
        for (final (choice, label) in unsureChoices)
          (label, choice == unsure, () => onChanged(choice)),
      ],
    ),
  );
}

class const FieldTokens({
  super.key,
  required final String name,
  required final List<BridgeField> fields,
  required final List<String> chosen,
  required final List<String> except,
  required final ValueChanged<List<String>> onChanged,
  final String? after,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final free = [
      for (final field in fields)
        if (!chosen.contains(field.id) && !except.contains(field.id)) field,
    ];
    return Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      crossAxisAlignment: .center,
      children: [
        for (final (at, id) in chosen.indexed)
          Token(
            name: '$name $at',
            label: fields.byId(id)?.name ?? 'a removed field',
            reference: true,
            danger: fields.byId(id) == null,
            choices: [
              for (final field in free)
                (
                  field.name,
                  false,
                  () => onChanged([...chosen]..[at] = field.id),
                ),
              if (chosen.length > 1)
                ('Remove', false, () => onChanged([...chosen]..removeAt(at))),
            ],
          ),
        if (free.isNotEmpty)
          Token(
            name: 'add $name',
            label: 'field',
            add: true,
            choices: [
              for (final field in free)
                (field.name, false, () => onChanged([...chosen, field.id])),
            ],
          ),
        if (after case final after?) Text(after),
      ],
    );
  }
}
