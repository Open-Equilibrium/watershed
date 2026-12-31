import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../rust/api/history.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'history_line.dart';
import 'history_ways.dart' show HistoryProblem;
import 'history_words.dart';
import 'lookup.dart';
import 'workspace_state.dart';

const _shownChanges = 50;
const _inset = WsMetrics.iconSm + WsMetrics.space2;

class _Place(final BridgeEntryTurn at, {final bool purged = false}) {
  final actions = <String>[];
  var changes = 0;
  var made = false;

  int get rank => purged
      ? 3
      : at.page != null
      ? 0
      : at.table != null
      ? 1
      : 2;

  String get name => purged
      ? 'Deleted for good'
      : rank == 2
      ? 'Workspace'
      : titled(at.name);

  String? get note => purged
      ? 'cannot be reverted'
      : !made
      ? null
      : at.page != null
      ? 'New Page'
      : 'New Table';

  IconData get icon => switch (rank) {
    0 => LucideIcons.fileText,
    1 => LucideIcons.table,
    2 => LucideIcons.layers,
    _ => LucideIcons.trash,
  };
}

List<_Place> _placesOf(HistoryLine line) {
  final places = <Object, _Place>{};
  for (final entry in line.entries.reversed) {
    final turn = entry.turn!;
    final key = entry.purged ? true : (turn.page, turn.table);
    places.putIfAbsent(key, () => _Place(turn, purged: entry.purged))
      ..actions.insertAll(0, entry.actions)
      ..changes += 1
      ..made |= turn.made;
  }
  final found = places.values.toList();
  return [
    for (var rank = 0; rank < 4; rank++)
      ...found.where((place) => place.rank == rank),
  ];
}

String turnPlacesText(BridgeEntryTurn turn) {
  final BridgeEntryTurn(:pages, :tables) = turn;
  final told = [
    if (pages > 0) 'on ${plural(pages, 'Page')}',
    if (tables > 0) 'in ${plural(tables, 'Table')}',
  ];
  return 'These changes are ${told.join(' and ')}';
}

String? _elsewhereText(HistoryLine line, String by) {
  final turn = line.turn!;
  final more = turn.changes - line.entries.length;
  if (more <= 0) return null;
  final here = {
    for (final entry in line.entries) (entry.turn?.page, entry.turn?.table),
  };
  final pages = turn.pages - here.where((at) => at.$1 != null).length;
  final tables = turn.tables - here.where((at) => at.$2 != null).length;
  final places = [
    if (pages > 0) '$pages more ${pages == 1 ? 'Page' : 'Pages'}',
    if (tables > 0) plural(tables, 'Table'),
  ];
  final what = places.isEmpty
      ? plural(more, 'more change')
      : places.join(' and ');
  return '$by ${places.isEmpty ? 'made' : 'changed'} $what in the same turn.';
}

class const TurnChanges({
  super.key,
  required final WorkspaceState state,
  required final HistoryLine line,
  required final String by,
  final VoidCallback? onAll,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final places = _placesOf(line);
    final elsewhere = onAll == null ? null : _elsewhereText(line, by);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (elsewhere != null)
          Padding(
            padding: const .only(bottom: WsMetrics.space3),
            child: Wrap(
              crossAxisAlignment: .center,
              spacing: WsMetrics.space1,
              children: [
                Text(elsewhere, style: compactStyle(context.ws.textMuted)),
                GhostButton(
                  label: 'Show all ${line.turn!.changes} changes',
                  onPressed: onAll!,
                ),
              ],
            ),
          ),
        for (final (at, place) in places.indexed)
          _PlaceRow(
            key: ValueKey((line.turn!.id, at, place.name)),
            state: state,
            place: place,
            last: at == places.length - 1,
            open: places.length == 1 && !place.purged,
          ),
      ],
    );
  }
}

class const _PlaceRow({
  super.key,
  required final WorkspaceState state,
  required final _Place place,
  required final bool last,
  required final bool open,
}) extends StatefulWidget {
  @override
  State<_PlaceRow> createState() => _PlaceRowState();
}

class _PlaceRowState() extends State<_PlaceRow> {
  late var _open = widget.open;
  List<BridgeObjectChange>? _changes;
  Object? _problem;

  @override
  void initState() {
    super.initState();
    if (_open) unawaited(_read());
  }

  @override
  void didUpdateWidget(_PlaceRow old) {
    super.didUpdateWidget(old);
    if (old.place.actions.length != widget.place.actions.length) {
      _changes = null;
      if (_open) unawaited(_read());
    }
  }

  Future<void> _read() async {
    final actions = widget.place.actions;
    _problem = null;
    try {
      final found = await widget.state.workspace.entryChanges(actions: actions);
      if (!mounted || actions.length != widget.place.actions.length) return;
      setState(() => _changes = found);
    } on Object catch (error) {
      if (mounted) setState(() => _problem = error);
    }
  }

  void _toggle() {
    setState(() => _open = !_open);
    if (_open && _changes == null) unawaited(_read());
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final place = widget.place;
    final color = place.purged ? ws.textFaint : ws.text;
    final head = Padding(
      padding: const .symmetric(
        horizontal: WsMetrics.space2,
        vertical: WsMetrics.space2 + 2,
      ),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          SizedBox(
            width: WsMetrics.iconSm,
            child: place.purged
                ? null
                : SmallIcon(
                    _open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                    ws.textMuted,
                  ),
          ),
          SmallIcon(place.icon, ws.textMuted),
          Expanded(
            child: Text.rich(
              TextSpan(
                children: [
                  TextSpan(text: place.name),
                  if (place.note case final note?)
                    TextSpan(text: '  $note', style: smallStyle(ws.textFaint)),
                ],
              ),
              style: TextStyle(color: color),
            ),
          ),
          Text(
            plural(place.changes, 'change'),
            style: smallStyle(ws.textMuted),
          ),
        ],
      ),
    );
    return DecoratedBox(
      decoration: widget.last ? const BoxDecoration() : ruledBox(ws),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          if (place.purged)
            head
          else
            InkButton(
              expanded: _open,
              borderRadius: .circular(WsMetrics.radius),
              onTap: _toggle,
              child: head,
            ),
          if (_open)
            Padding(
              padding: const .fromLTRB(
                WsMetrics.space2 + 2 * _inset,
                WsMetrics.space1,
                0,
                WsMetrics.space2,
              ),
              child: _list(context),
            ),
        ],
      ),
    );
  }

  Widget _list(BuildContext context) {
    if (_problem case final problem?) {
      return HistoryProblem(
        'Liquid could not read this change: $problem',
        again: () => unawaited(_read()),
      );
    }
    final changes = _changes;
    if (changes == null) return const LoadingRow();
    final more = changes.length - _shownChanges;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        for (final change in changes.take(_shownChanges))
          changeRow(context, change),
        if (more > 0) Text('and ${plural(more, 'more change')}'),
      ],
    );
  }
}
