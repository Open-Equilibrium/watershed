import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show joinedWithAnd;
import '../rust/api/history.dart';
import '../theme/theme.dart';
import 'history_dialog.dart' show actorName;
import 'workspace_state.dart';

String _nameOf(BridgeWork work) =>
    'the ${switch (work.what) {
      .field => 'field',
      .kind => 'kind of the field',
      .option => 'option',
      .row => 'row',
      .table => 'Table',
      .block => 'Block',
      .view => 'View',
      .tab => 'tab',
      .app => 'App',
      .page => 'Page',
      .area => 'area',
    }}${work.name.isEmpty ? '' : ' “${work.name}”'}';

String workedOnText(WorkspaceState state, BridgeWork work, String by) {
  final people = joinedWithAnd(
    {for (final actor in work.by) actorName(state, actor, const [])}.toList(),
  );
  final values = work.values == 1 ? '1 value' : '${work.values} values';
  final (did, goes) = switch (work.what) {
    .field when work.values > 0 => (
      'filled in $values',
      'They leave the Table with the field.',
    ),
    .field => ('worked on it', 'That leaves the Table with the field.'),
    .kind => (
      work.values > 0 ? 'filled in $values' : 'worked on it',
      'The field keeps only what fits its earlier kind.',
    ),
    .option when work.values > 0 => (
      'chose it in ${work.values == 1 ? '1 row' : '${work.values} rows'}',
      'Those values go empty.',
    ),
    .option => ('worked on it', 'That goes with the option.'),
    .row => ('worked on it', 'That leaves the Table with the row.'),
    .table => ('worked on it', 'That goes with the Table.'),
    .block => ('worked on it', 'That leaves the Page with the Block.'),
    .view => ('worked on it', 'That leaves the Page with the View.'),
    .tab => ('worked on it', 'That leaves the View with the tab.'),
    .app => ('worked on it', 'That leaves the Page with the App.'),
    .page => ('worked on it', 'That goes with the Page.'),
    .area => ('worked on it', 'That goes with the area.'),
  };
  final own = work.values > 0 || work.shaped;
  final used = work.uses == 1 ? '1 place' : '${work.uses} places';
  final all = [if (own) did, if (work.uses > 0) 'used it in $used'];
  final lost = [
    if (own) goes,
    if (work.uses > 0)
      work.uses == 1 ? 'That place loses it.' : 'Those places lose it.',
  ];
  final done = work.what == .kind ? 'changed' : 'added';
  return '$people ${all.join(' and ')} since $by $done it. ${lost.join(' ')}';
}

class const _RevertOfWork({
  required final WorkspaceState state,
  required final List<String> actions,
  required final String by,
}) extends StatefulWidget {
  @override
  State<_RevertOfWork> createState() => _RevertOfWorkState();
}

class _RevertOfWorkState() extends State<_RevertOfWork> {
  BridgeWorkTaken? _taken;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final read = await widget.state.workRevertedWith(widget.actions);
    if (!mounted) return;
    switch (read) {
      case null:
        Navigator.of(context).pop();
      case (taken: null):
        unawaited(_revert());
      case (:final taken?):
        setState(() => _taken = taken);
    }
  }

  Future<void> _revert() async {
    final told = _taken?.mark;
    setState(() => _taken = null);
    final reverted = await widget.state.revertChanges(
      widget.actions,
      told: told,
    );
    if (!mounted) return;
    if (reverted?.work case final taken?) {
      setState(() => _taken = taken);
    } else {
      Navigator.of(context).pop(reverted);
    }
  }

  @override
  Widget build(BuildContext context) {
    final shown = _taken?.work ?? const <BridgeWork>[];
    if (shown.isEmpty) return const SizedBox.shrink();
    final [first, ...rest] = shown;
    final text = DangerDialog.text(context);
    String told(BridgeWork work) => workedOnText(widget.state, work, widget.by);
    return Stack(
      children: [
        Positioned.fill(
          child: IgnorePointer(child: ColoredBox(color: context.ws.scrim)),
        ),
        ActionDialog(
          title: rest.isEmpty
              ? 'Revert ${_nameOf(first)}?'
              : 'Revert ${shown.length} things people worked on?',
          actions: [
            DangerButton(
              label: 'Revert',
              onPressed: () => unawaited(_revert()),
            ),
          ],
          children: [
            for (final work in shown.take(5))
              Text(
                rest.isEmpty ? told(work) : '${_nameOf(work)}: ${told(work)}',
                style: text,
              ),
            if (shown.length > 5)
              Text('and ${shown.length - 5} more', style: text),
            Text('Undo brings it back.', style: text),
          ],
        ),
      ],
    );
  }
}

Future<BridgeReverted?> revertAsking(
  BuildContext context,
  WorkspaceState state,
  List<String> actions, {
  required String by,
}) => showDialog<BridgeReverted>(
  context: context,
  barrierColor: Colors.transparent,
  useSafeArea: false,
  builder: (_) => _RevertOfWork(state: state, actions: actions, by: by),
);
