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
      .option => 'option',
      .row => 'row',
      .table => 'Table',
      .block => 'Block',
      .page => 'Page',
    }}${work.name.isEmpty ? '' : ' “${work.name}”'}';

String workText(WorkspaceState state, BridgeWork work, String by) {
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
    .option when work.values > 0 => (
      'chose it in ${work.values == 1 ? '1 row' : '${work.values} rows'}',
      'Those values go empty.',
    ),
    .option => ('worked on it', 'That goes with the option.'),
    .row => ('worked on it', 'That leaves the Table with the row.'),
    .table => ('worked on it', 'That goes with the Table.'),
    .block => ('worked on it', 'That leaves the Page with the Block.'),
    .page => ('worked on it', 'That goes with the Page.'),
  };
  return '$people $did since $by added it. $goes';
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
  var _work = const <BridgeWork>[];

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final work = await widget.state.workRevertedWith(widget.actions);
    if (!mounted) return;
    if (work == null || work.isEmpty) {
      Navigator.of(context).pop(work != null);
    } else {
      setState(() => _work = work);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_work.isEmpty) return const SizedBox.shrink();
    final [first, ...rest] = _work;
    final text = DangerDialog.text(context);
    String told(BridgeWork work) => workText(widget.state, work, widget.by);
    return Stack(
      children: [
        Positioned.fill(
          child: IgnorePointer(child: ColoredBox(color: context.ws.scrim)),
        ),
        DangerDialog(
          title: rest.isEmpty
              ? 'Revert ${_nameOf(first)}?'
              : 'Revert ${_work.length} things people worked on?',
          action: 'Revert',
          children: [
            for (final work in _work.take(5))
              Text(
                rest.isEmpty ? told(work) : '${_nameOf(work)}: ${told(work)}',
                style: text,
              ),
            if (_work.length > 5)
              Text('and ${_work.length - 5} more', style: text),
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
}) async {
  final agreed = await showDialog<bool>(
    context: context,
    barrierColor: Colors.transparent,
    useSafeArea: false,
    builder: (_) => _RevertOfWork(state: state, actions: actions, by: by),
  );
  return agreed ?? false ? await state.revertChanges(actions) : null;
}
