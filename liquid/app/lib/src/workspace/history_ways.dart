import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../rust/api/history.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../waits.dart';
import 'history_line.dart';
import 'history_words.dart';
import 'lookup.dart';
import 'moved_rows.dart';
import 'workspace_state.dart';

const _changeLimit = 8;
typedef _RestoreList = ({
  BridgeRestoring told,
  Map<String, int> elsewhere,
  bool changed,
});

typedef WayOn = ({String? later, String? restore});

Widget _moreChanges(int more, VoidCallback show) => GhostButton(
  label: 'Show ${plural(more, 'more change')}',
  focusable: true,
  onPressed: show,
);

class const RevertDialog({
  super.key,
  required final WorkspaceState state,
  required final HistoryLine line,
  required final List<BridgeObjectChange> changes,
  required final VoidCallback onDone,
}) extends StatefulWidget {
  @override
  State<RevertDialog> createState() => _RevertDialogState();
}

class _RevertDialogState() extends State<RevertDialog> with Waits {
  BridgeReverted? _refused;
  var _all = false;

  List<String> get _actions => widget.line.actions;

  Future<void> _revert() async {
    if (waiting) return;
    BridgeReverted? answer;
    await waitFor(
      () async =>
          answer = await widget.state.revertChanges(_actions, explain: false),
    );
    final reverted = answer;
    final refused = reverted != null && reverted.refused;
    if (reverted != null && !refused) widget.onDone();
    if (!mounted) {
      if (refused) widget.state.reportConflict(reverted);
    } else if (!refused) {
      Navigator.of(context).pop();
    } else {
      setState(() => _refused = reverted);
    }
  }

  @override
  Widget build(BuildContext context) {
    final line = widget.line;
    final changes = widget.changes;
    final more = changes.length - _changeLimit;
    final text = DangerDialog.text(context);
    if (_refused case final refused?) return _refusedDialog(refused, text);
    return ActionDialog(
      title: line.folded
          ? 'Revert these ${line.entries.length} changes?'
          : 'Revert this change?',
      actions: [
        if (!waiting)
          PrimaryButton(label: 'Revert', onPressed: () => unawaited(_revert())),
      ],
      children: [
        if (waiting)
          const LoadingRow()
        else ...[
          Text(line.title),
          for (final change in _all ? changes : changes.take(_changeLimit))
            changeRow(context, change, back: true),
          if (!_all && more > 0)
            _moreChanges(more, () => setState(() => _all = true)),
          Text(
            'This adds a new entry that undoes it. The original stays in '
            'History.',
            style: text,
          ),
        ],
      ],
    );
  }

  Widget _refusedDialog(BridgeReverted refused, TextStyle text) {
    final BridgeReverted(:page, :moved, laterAction: later) = refused;
    void close([WayOn? way]) => Navigator.of(context).pop(way);
    return ActionDialog(
      title: widget.line.folded
          ? 'These changes cannot be reverted alone'
          : 'This change cannot be reverted alone',
      actions: [
        if (moved?.back case final back?)
          PrimaryButton(
            label: 'Move back…',
            onPressed: () {
              final page = Navigator.of(context).context;
              close();
              unawaited(moveBack(page, widget.state, back));
            },
          ),
        if (page != null)
          PrimaryButton(
            label: 'Restore version…',
            onPressed: () => close((later: null, restore: page)),
          ),
        if (later != null)
          SecondaryButton(
            label: 'Show the later change',
            onPressed: () => close((later: later, restore: null)),
          ),
      ],
      children: [
        Text(widget.line.title),
        Text(switch ((moved, refused.laterTitle)) {
          (final since?, _) => movedSinceText(widget.state, since),
          (_, final title?) => 'A later change touched the same thing: $title.',
          _ => 'A later change touched the same thing.',
        }, style: text),
        if (page != null)
          Text(
            'Restore version returns the whole Page to how it was. The '
            'later change stays in History.',
            style: text,
          ),
      ],
    );
  }
}

class const RestoreDialog({
  super.key,
  required final WorkspaceState state,
  required final String page,
  required final HistoryLine line,
}) extends StatefulWidget {
  @override
  State<RestoreDialog> createState() => _RestoreDialogState();
}

class _RestoreDialogState() extends State<RestoreDialog> {
  late var _list = _read();
  bool? _both;
  var _fields = false;
  var _saving = false;
  var _all = false;

  WorkspaceState get _state => widget.state;

  String get _to => widget.line.actions.first;

  Future<_RestoreList> _read() async {
    await _state.settled;
    if (_both == null && _state.rowPages[widget.page] != null) {
      final (text, fields) = (await _ask(), await _ask(fields: true));
      _both = _differs(text) && _differs(fields);
      _fields = _differs(fields) && !_differs(text);
    }
    return _placed(await _ask(fields: _fields));
  }

  static bool _differs(BridgeRestoring told) =>
      told.changes.isNotEmpty || told.arranged;

  Future<BridgeRestoring> _ask({bool fields = false}) async {
    final workspace = _state.workspace;
    final page = widget.page;
    return (await workspace.restore(page: page, to: _to, fields: fields)).asks!;
  }

  Future<_RestoreList> _placed(
    BridgeRestoring told, {
    bool changed = false,
  }) async {
    final tables = {
      for (final change in told.changes)
        if (_state.tables.value.byId(change.place.block) case final table?)
          table.id,
    };
    final elsewhere = <String, int>{};
    for (final table in tables) {
      final shown = await _state.read(
        query(.tableViews, block: table, limit: 50),
      );
      final pages = {for (final place in shown.shown) place.page}
        ..remove(widget.page);
      if (pages.isNotEmpty) elsewhere[table] = pages.length;
    }
    return (told: told, elsewhere: elsewhere, changed: changed);
  }

  Future<_RestoreList> _restore(_RestoreList list) async {
    _saving = true;
    try {
      final restored = await _state.direct(
        (workspace) => workspace.restore(
          page: widget.page,
          to: _to,
          fields: _fields,
          told: list.told.mark,
        ),
        (_) => null,
      );
      _state.tellLeft(restored.left);
      if (restored.asks case final asks?) {
        return await _placed(asks, changed: true);
      }
      if (mounted) Navigator.of(context).pop(true);
    } on Object catch (error) {
      _state.report('Liquid did not restore this version: $error');
      if (mounted) Navigator.of(context).pop();
    } finally {
      _saving = false;
    }
    return list;
  }

  List<Widget> _shown(_RestoreList list) {
    final (:told, :elsewhere, :changed) = list;
    final text = DangerDialog.text(context);
    final more = told.changes.length - _changeLimit;
    final tables = <String>{};
    Widget? also(BridgeObjectChange change) {
      final block = change.place.block;
      final count = elsewhere[block];
      if (count == null || !tables.add(block!)) return null;
      return Text(
        'Also on ${plural(count, 'other Page')}, changes there too',
        style: text,
      );
    }

    return [
      if (changed)
        const WarningNotice('Something changed since. This is the new list.'),
      for (final (at, change) in told.changes.indexed) ...[
        if (_all || at < _changeLimit)
          changeRow(context, change, restored: true),
        ?also(change),
      ],
      if (!_all && more > 0)
        _moreChanges(more, () => setState(() => _all = true)),
      if (told.arranged)
        Text('Order, layout or formatting changes back.', style: text),
      if (told.mark.isEmpty) Text('Nothing differs from now.', style: text),
      Text(
        [
          if (_both != true && !_fields) 'The whole Page returns to this time.',
          'This adds a new entry; later changes stay in History.',
        ].join(' '),
        style: text,
      ),
    ];
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _list,
    builder: (context, read) {
      final source = _list;
      final done = read.connectionState == .done;
      final list = done ? read.data : null;
      final both = _both ?? false;
      return ActionDialog(
        dismissible: !_saving,
        dismissReason: 'Wait until the version is restored',
        title:
            'Restore “${titled(_state.titleOf(widget.page))}” from '
            '${whenOf(widget.line.first.at.toInt())}?',
        actions: [
          PrimaryButton(
            label: !both
                ? 'Restore version'
                : _fields
                ? 'Restore fields'
                : 'Restore text',
            onPressed: list == null || list.told.mark.isEmpty
                ? null
                : () => setState(() {
                    if (source == _list) _list = _restore(list);
                  }),
            disabledReason: list == null
                ? 'Wait until the list is read'
                : 'Nothing differs from now',
          ),
        ],
        children: [
          if (both) ...[
            Align(
              alignment: .centerStart,
              child: Segments(
                options: const [(false, 'Text'), (true, 'Fields')],
                selected: _fields,
                onSelect: (fields) => setState(() {
                  if (_saving || source != _list) return;
                  _fields = fields;
                  _list = _read();
                }),
              ),
            ),
            Text(
              'Both have changed since. The other stays as it is.',
              style: DangerDialog.text(context),
            ),
          ],
          if (list != null)
            ..._shown(list)
          else if (done)
            HistoryProblem(
              'Liquid could not read this version.',
              again: () => setState(() {
                _list = _read();
              }),
            )
          else
            const LoadingRow(),
        ],
      );
    },
  );
}

class const HistoryProblem(
  final String text, {
  super.key,
  required final VoidCallback again,
  final String label = 'Try again',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Center(
    child: Semantics(
      liveRegion: true,
      child: Column(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          Text(text, style: compactStyle(context.ws.textMuted)),
          SecondaryButton(label: label, focusable: true, onPressed: again),
        ],
      ),
    ),
  );
}

Future<bool> deleteEarlierVersions(
  BuildContext context,
  WorkspaceState state,
  String page,
) async {
  final title =
      'Delete the earlier versions of “${titled(state.titleOf(page))}”?';
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => LoadedDialog(
      onError: state.readFailed,
      title: title,
      load: state.workspace.versionsSince(page: page),
      builder: (context, since) => DangerDialog(
        cancelFirst: true,
        title: title,
        action: 'Delete earlier versions',
        children: [
          Text(
            'The Page stays as it is now. Its earlier versions'
            '${since == null ? '' : ' since ${whenOf(since)}'}, and everything '
            'only they still hold, such as deleted text, leave this device '
            'for good. History keeps its entries without their content, and '
            'none of them can be reverted afterwards. Tables it shows keep '
            'their own versions; delete those in their menu.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    ),
  );
  if (confirmed != true) return false;
  await state.purge('the earlier versions', page: page);
  return true;
}
