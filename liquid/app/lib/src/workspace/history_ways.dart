import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../rust/api/history.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'history_line.dart';
import 'history_words.dart';
import 'lookup.dart';
import 'moved_rows.dart';
import 'undo_notice.dart';
import 'workspace_state.dart';

const _changeLimit = 8;
typedef _RestoreList = ({
  BridgeRestoring told,
  List<String> notices,
  Map<String, int> elsewhere,
  bool changed,
});

Widget _moreChanges(int more, VoidCallback show) =>
    GhostButton(label: 'Show ${plural(more, 'more change')}', onPressed: show);

class const RefusedNotice({
  super.key,
  required final WorkspaceState state,
  required final HistoryLine line,
  required final BridgeReverted refused,
  required final ValueChanged<String> onLater,
  required final ValueChanged<String> onRestore,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final BridgeReverted(:page, :moved, laterAction: later) = refused;
    final text = [
      line.folded
          ? 'These changes cannot be reverted alone.'
          : 'This change cannot be reverted alone.',
      switch ((moved, refused.laterTitle)) {
        (final since?, _) => movedSinceText(state, since),
        (_, final title?) => 'A later change touched the same thing: $title.',
        _ => 'A later change touched the same thing.',
      },
      if (page != null) 'Restore version shows what would change. The later change stays in History.',
    ].join(' ');
    return Told(
      text,
      child: WarningNotice(
        text,
        actions: [
          if (moved?.back case final back?)
            SecondaryButton(
              label: 'Move back…',
              onPressed: () => unawaited(moveBack(context, state, back)),
            ),
          if (page != null)
            SecondaryButton(
              label: 'Restore version…',
              onPressed: () => onRestore(page),
            ),
          if (later != null)
            SecondaryButton(
              label: 'Show the later change',
              onPressed: () => onLater(later),
            ),
        ],
      ),
    );
  }
}

class const RevertedNotice({
  super.key,
  required final BridgeReverted reverted,
  required final VoidCallback onUndo,
}) extends StatelessWidget {
  static String _what(BridgeStays stays) =>
      stays.what.isEmpty ? plural(stays.count, 'change') : stays.what;

  static String _why(BridgeStays stays) => switch (stays.why) {
    .changed => 'changed since',
    .rewritten => 'rewritten since',
    .addedTo => 'others added to it',
    .moved => 'its rows were moved or changed since',
    .filled => 'its fields were filled since',
    .purged =>
      'deleted for good, so ${stays.count == 1 ? 'it' : 'they'} '
          'cannot be reverted',
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final BridgeReverted(:left, :went, :stays) = reverted;
    Widget row(String what, String? why) => Text.rich(
      TextSpan(
        children: [
          TextSpan(text: what),
          if (why != null)
            TextSpan(
              text: ': $why',
              style: TextStyle(color: ws.textMuted),
            ),
        ],
      ),
      style: compactStyle(ws.text),
    );
    List<Widget> part(String title, List<Widget> rows) => [
      if (rows.isNotEmpty)
        Padding(
          padding: const .only(top: WsMetrics.space2),
          child: Text(title, style: compactStyle(ws.text, .w600)),
        ),
      ...rows,
    ];
    return Padding(
      padding: const .only(bottom: WsMetrics.space4),
      child: Told(
        [
          'Reverted.',
          if (stays.isNotEmpty) 'Stays:',
          for (final kept in stays) '${_what(kept)}: ${_why(kept)}.',
        ].join(' '),
        child: Container(
          key: const Key('reverted'),
          padding: const .symmetric(
            horizontal: WsMetrics.space4,
            vertical: WsMetrics.space3,
          ),
          decoration: roundedBox(ws.subtle),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space1,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      'Reverted',
                      style: compactStyle(ws.text, .w600),
                    ),
                  ),
                  ActionLink('Undo', onTap: onUndo),
                ],
              ),
              ...part('Stays', [
                for (final kept in stays) row(_what(kept), _why(kept)),
              ]),
              ...part('Gone with it', [
                for (final gone in went)
                  row(
                    gone.byOthers ? '${gone.title} (by others)' : gone.title,
                    gone.words,
                  ),
              ]),
              if (left != null)
                if (undoNotice(left, listed: true) case final more?)
                  Text(more, style: compactStyle(ws.textMuted)),
            ],
          ),
        ),
      ),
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

  static bool _differs(BridgeRestored result) =>
      result.asks!.changes.isNotEmpty || result.asks!.arranged;

  Future<BridgeRestored> _ask({bool fields = false}) =>
      _state.workspace.restore(page: widget.page, to: _to, fields: fields);

  Future<_RestoreList> _placed(
    BridgeRestored result, {
    bool changed = false,
  }) async {
    final told = result.asks!;
    final tables = {
      for (final change in told.changes)
        if (_state.tables.value.byId(change.place.block) case final table?)
          table.id,
    };
    final elsewhere = <String, int>{};
    for (final table in tables) {
      final shown = await _state.read(
        query(.tableViews, page: widget.page, block: table),
      );
      if (shown.count > 0) elsewhere[table] = shown.count;
    }
    return (
      told: told,
      notices: result.left?.notices ?? const [],
      elsewhere: elsewhere,
      changed: changed,
    );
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
      if (restored.asks != null) {
        return await _placed(restored, changed: true);
      }
      _state.tellLeft(restored.left);
      if (mounted) Navigator.of(context).pop(true);
    } on Object catch (error) {
      _state.report('Liquid did not restore this version: $error');
      if (mounted) Navigator.of(context).pop();
    } finally {
      _saving = false;
    }
    return list;
  }

  static String _nothing(_RestoreList list) => list.notices.isEmpty
      ? 'Nothing differs from now'
      : 'Nothing else would change';

  List<Widget> _shown(_RestoreList list) {
    final (:told, :notices, :elsewhere, :changed) = list;
    final text = DangerDialog.text(context);
    final more = told.changes.length - _changeLimit;
    final tables = <String>{};
    Widget? also(BridgeObjectChange change) {
      final block = change.place.block;
      final count = elsewhere[block];
      if (count == null || !tables.add(block!)) return null;
      return Text(
        '“${titled(_state.tables.value.byId(block)?.name)}” also changes on ${plural(count, 'other Page')}.',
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
      for (final notice in notices) Text(notice, style: text),
      if (told.mark.isEmpty)
        Text('${_nothing(list)}.', style: text)
      else
        Text(
          [
            if (_both != true && !_fields && notices.isEmpty)
              'The whole Page returns to this time.',
            'This adds a new entry. Later changes stay in History.',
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
                : _nothing(list),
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
    child: Told(
      text,
      child: Column(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          Text(text, style: compactStyle(context.ws.textMuted)),
          SecondaryButton(label: label, onPressed: again),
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
            'their own versions; delete those in their menu.\n\n'
            '$filesOverwrittenLater',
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
