import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart' show plural;
import '../menu.dart';
import '../rust/api/moving.dart';
import '../rust/api/several_rows.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader, tableName;
import 'choice_anchor.dart';
import 'chooser.dart';
import 'field_panel.dart';
import 'joined_dialogs.dart' show framedDialog;
import 'lookup.dart';
import 'moved_rows.dart';
import 'page_icon.dart';
import 'row_picks.dart' show NowShown;
import 'several_rows.dart';
import 'table_cells.dart';
import 'workspace_state.dart';

const _width = 800.0;
const _nameWidth = 176.0;
const _choiceWidth = 312.0;
const _rowHeight = 40.0;

ShownKind _kind(BridgeOfferedField field) => .of(field.kind, field.address);

Future<void> moveRows(
  BuildContext context,
  WorkspaceState state,
  String from,
  List<String> rows, {
  String? to,
  NowShown? shown,
}) async {
  final into = to ?? await pickTarget(context, state, from);
  if (into == null || !context.mounted) return;
  final page = Navigator.of(context, rootNavigator: true).context;
  final moved = await showDialog<BridgeRowsMove>(
    context: context,
    barrierColor: context.ws.scrim,
    builder: (_) =>
        _MoveDialog(state: state, from: from, rows: rows, first: into),
  );
  if (moved == null || !page.mounted) return;
  await moveTogether(
    page,
    state,
    moved,
    shown ??
        () => BridgeRowsShown(
          query: query(.rows, block: from),
          groups: const [],
        ),
  );
}

Future<String?> pickTarget(
  BuildContext context,
  WorkspaceState state,
  String from,
) async {
  final tables = state.tables.value;
  final area = tables.byId(from)?.area;
  final choice = await chooseOne<BridgeTable>(
    context,
    dialogKey: const Key('move to'),
    searchKey: const Key('move to search'),
    search: 'Move to…',
    none: 'No other Table yet',
    items: [
      for (final table in tables)
        if (table.id != from && table.area == area) table,
      for (final table in tables)
        if (table.id != from && table.area != area) table,
    ],
    label: (table) => [
      titled(table?.name),
      if (table?.area != area)
        'in ${titled(state.areas.value.byId(table?.area)?.name)}',
    ].join(' '),
    icon: (table) => PageIcon(
      table?.icon ?? '',
      fallback: LucideIcons.table,
      size: WsMetrics.iconSm,
      color: context.ws.textFaint,
    ),
    rowKey: (table) => Key('move to ${table?.id}'),
  );
  return choice?.item?.id;
}

typedef _Loaded = ({BridgeMoveOffer offer, bool numbered});

class const _MoveDialog({
  required final WorkspaceState state,
  required final String from,
  required final List<String> rows,
  required final String first,
}) extends StatefulWidget {
  @override
  State<_MoveDialog> createState() => _MoveDialogState();
}

class _MoveDialogState() extends State<_MoveDialog> {
  late String _to = widget.first;
  _Loaded? _loaded;
  String? _problem;
  final _chosen = <String, BridgeFieldMove>{};
  var _along = true;
  int _reads = 0;
  final _root = FocusNode(debugLabel: 'Move rows');

  WorkspaceState get _state => widget.state;

  bool get _several => widget.rows.length > 1;

  String get _target => tableName(_state, _to);

  @override
  void initState() {
    super.initState();
    afterBuild(_root.requestFocus);
    unawaited(_read());
  }

  @override
  void dispose() {
    _root.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final offer = await _state.workspace.moveOffer(
        from: widget.from,
        rows: widget.rows,
        to: _to,
      );
      final database = (await _state.read(query(.database, block: widget.from)))
          .database;
      if (!mounted || read != _reads) return;
      setState(() {
        _problem = null;
        _loaded = (
          offer: offer,
          numbered: database?.fields.any((field) => field.kind == .id) ?? false,
        );
        _chosen
          ..clear()
          ..addAll({
            for (final field in offer.fields) field.how.field: field.how,
          });
      });
    } on Object catch (error) {
      if (mounted && read == _reads) setState(() => _problem = '$error');
    }
  }

  Future<void> _changeTable() async {
    final chosen = await pickTarget(context, _state, widget.from);
    if (chosen == null || chosen == _to || !mounted) return;
    setState(() {
      _to = chosen;
      _loaded = null;
    });
    _root.requestFocus();
    await _read();
  }

  void _choose(BridgeOfferedField field, BridgeFieldMove how) => setState(() {
    if (how.into case final into?) {
      for (final other in _chosen.values.toList()) {
        if (other.into == into) {
          _chosen[other.field] = _plain(other.field, .page);
        }
      }
    }
    _chosen[field.how.field] = how;
  });

  void _close() => Navigator.of(context).pop();

  VoidCallback? _move(_Loaded? loaded, bool works) {
    if (loaded == null || works || _state.tables.value.byId(_to) == null) {
      return null;
    }
    return () => Navigator.of(context).pop(
      BridgeRowsMove(
        table: widget.from,
        rows: widget.rows,
        to: _to,
        moves: [for (final field in loaded.offer.fields) _howOf(field)],
        apart: loaded.offer.entersArea != null && !_along,
      ),
    );
  }

  BridgeFieldMove _howOf(BridgeOfferedField field) =>
      _chosen[field.how.field] ?? field.how;

  @override
  Widget build(BuildContext context) => framedDialog(
    key: const Key('move rows'),
    width: _width,
    onClose: _close,
    child: ListenableBuilder(
      listenable: .merge([_state.tables, _state.rowAgents]),
      builder: (context, _) {
        final loaded = _loaded;
        final agents = _state.rowAgents;
        final work = workOn(
          agents,
          table: widget.from,
          rows: widget.rows,
          workers: loaded?.offer.workers ?? const [],
        );
        final move = _move(loaded, work != null);
        return Focus(
          focusNode: _root,
          onKeyEvent: (node, event) {
            if (move == null ||
                !node.hasPrimaryFocus ||
                event is! KeyDownEvent ||
                event.logicalKey != .enter) {
              return .ignored;
            }
            move();
            return .handled;
          },
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              DialogHeader(
                title: _title(context, loaded),
                actions: const [],
                onClose: _close,
              ),
              Flexible(
                child: SingleChildScrollView(
                  padding: const .fromLTRB(
                    WsMetrics.space5,
                    WsMetrics.space4,
                    WsMetrics.space5,
                    WsMetrics.space4,
                  ),
                  child: Column(
                    crossAxisAlignment: .stretch,
                    spacing: WsMetrics.space4,
                    children: [
                      if (_problem case final problem?)
                        WarningNotice(problem, danger: true)
                      else if (loaded == null)
                        const LoadingRow()
                      else ...[
                        _matching(context, loaded.offer),
                        _goesAlong(context, loaded),
                        ..._otherArea(context, loaded.offer),
                      ],
                      if (work != null)
                        WarningNotice(
                          workText(work),
                          actions: [
                            if (work.worker case final worker?)
                              GhostButton(
                                label: 'Open thread',
                                focusable: true,
                                onPressed: () {
                                  _close();
                                  unawaited(agents!.openWorker(worker));
                                },
                              ),
                          ],
                        ),
                    ],
                  ),
                ),
              ),
              Padding(
                padding: const .fromLTRB(
                  WsMetrics.space5,
                  0,
                  WsMetrics.space5,
                  WsMetrics.space5,
                ),
                child: Row(
                  mainAxisAlignment: .end,
                  spacing: WsMetrics.space3,
                  children: [
                    SecondaryButton(label: 'Cancel', onPressed: _close),
                    PrimaryButton(
                      label: 'Move',
                      onPressed: move,
                      disabledReason: work == null
                          ? 'The fields are being read'
                          : 'An agent works on it',
                    ),
                  ],
                ),
              ),
            ],
          ),
        );
      },
    ),
  );

  Widget _title(BuildContext context, _Loaded? loaded) {
    final ws = context.ws;
    final area = loaded?.offer.entersArea;
    return Row(
      spacing: WsMetrics.space3,
      children: [
        Flexible(
          child: cellText(
            'Move ${loaded?.offer.name ?? (_several ? '${widget.rows.length} rows' : 'the row')} to',
          ),
        ),
        _Picked(
          key: const Key('move target'),
          label: 'Table: $_target',
          icon: LucideIcons.table,
          open: false,
          onTap: () => unawaited(_changeTable()),
          children: [Flexible(child: cellText(_target))],
        ),
        if (area != null)
          Flexible(
            child: cellText(
              'in ${titled(area)}',
              style: compactStyle(ws.textMuted),
            ),
          ),
      ],
    );
  }

  Widget _line(Widget name, Widget value, Widget into, {bool ruled = true}) =>
      Container(
        constraints: BoxConstraints(minHeight: ruled ? _rowHeight : 28),
        decoration: ruledBox(context.ws),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            SizedBox(width: _nameWidth, child: name),
            Expanded(child: value),
            SizedBox(
              width: 14,
              child: ruled
                  ? Icon(
                      LucideIcons.arrowRight,
                      size: 14,
                      color: context.ws.textFaint,
                    )
                  : null,
            ),
            SizedBox(width: _choiceWidth, child: into),
          ],
        ),
      );

  Widget _name(IconData icon, String name) => Row(
    spacing: WsMetrics.space3,
    children: [
      Icon(icon, size: 14, color: context.ws.textFaint),
      Flexible(child: cellText(name, style: uiStyle(context.ws.text))),
    ],
  );

  Widget _matching(BuildContext context, BridgeMoveOffer offer) {
    final ws = context.ws;
    final BridgeOfferedTitle(:name, :shown, :into, :left, :lost) = offer.title;
    Widget head(String text) => cellText(text, style: smallStyle(ws.textFaint));
    Widget value(String text, int filled) => cellText(
      filled > 1 ? '${titled(text)}, and ${filled - 1} more' : titled(text),
      style: uiStyle(ws.text),
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _line(
          head('In ${tableName(_state, widget.from)}'),
          head(_several ? 'These rows' : 'This row'),
          head('In $_target'),
          ruled: false,
        ),
        _line(
          _name(LucideIcons.text, titled(name)),
          value(shown, widget.rows.length),
          Column(
            crossAxisAlignment: .start,
            mainAxisSize: .min,
            children: [
              Padding(
                padding: const .only(left: WsMetrics.space3),
                child: cellText(titled(into), style: uiStyle(ws.text)),
              ),
              if (lost > 0) _lost(context, left, lost),
            ],
          ),
        ),
        for (final field in offer.fields)
          if (field.filled > 0)
            _line(
              _name(_kind(field).icon, titled(field.name)),
              value(field.shown, field.filled),
              _choice(context, field),
            ),
      ],
    );
  }

  Widget _lost(BuildContext context, String left, int rows) => Padding(
    padding: const .only(left: WsMetrics.space3, bottom: WsMetrics.space2),
    child: Text(
      _several
          ? '${plural(rows, 'row')} with a value that has no place there: '
                'into the Page'
          : '“$left” has no place there: into the Page',
      style: smallStyle(context.ws.textMuted),
    ),
  );

  Widget _choice(BuildContext context, BridgeOfferedField field) {
    final ws = context.ws;
    final how = _howOf(field);
    final id = field.how.field;
    final name = titled(field.name);
    final landing = field.into
        .where((landing) => how.how == .into && landing.field == how.into)
        .firstOrNull;
    final add = 'Add “$name” to $_target';
    final (icon, label) = switch (how.how) {
      .into => (_kind(field).icon, titled(landing?.name)),
      .add => (LucideIcons.plus, add),
      .page => (LucideIcons.fileText, _intoPage),
      .leaveOut => (LucideIcons.x, 'Leave out'),
    };
    final BridgeLanding(:left, :lost) =
        landing ??
        const BridgeLanding(field: '', name: '', shown: '', left: '', lost: 0);
    return Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        QueryAnchor(
          menu: (close) {
            MenuRow row(IconData icon, String label, BridgeFieldMove choice) =>
                MenuRow(
                  icon: icon,
                  label: label,
                  checked: choice.how == how.how && choice.into == how.into,
                  onTap: () {
                    close();
                    _choose(field, choice);
                  },
                );
            return Menu(
              key: const Key('move field menu'),
              width: 300,
              entries: [
                for (final into in field.into)
                  row(
                    _kind(field).icon,
                    titled(into.name),
                    into.field == field.how.into
                        ? field.how
                        : _plain(id, .into, into.field),
                  ),
                if (field.into.isNotEmpty) const MenuDivider(),
                row(LucideIcons.fileText, _intoPage, _plain(id, .page)),
                row(LucideIcons.plus, add, _plain(id, .add)),
                row(LucideIcons.x, 'Leave out', _plain(id, .leaveOut)),
              ],
            );
          },
          anchor: (toggle, open) => _Picked(
            key: Key('move field $id'),
            label: '$name: $label',
            icon: icon,
            open: open,
            onTap: toggle,
            children: [
              Flexible(child: cellText(label)),
              if (landing case BridgeLanding(:final shown)
                  when !_several && shown.isNotEmpty && shown != field.shown)
                Flexible(
                  child: cellText(shown, style: compactStyle(ws.textMuted)),
                ),
            ],
          ),
        ),
        if (lost > 0) _lost(context, left, lost),
      ],
    );
  }

  Widget _goesAlong(BuildContext context, _Loaded loaded) {
    final ws = context.ws;
    final linking = loaded.offer.linking;
    Widget line(String strong, String rest) => Text.rich(
      TextSpan(
        text: strong,
        style: compactStyle(ws.text, WsMetrics.fwSemibold),
        children: [TextSpan(text: rest, style: compactStyle(ws.textMuted))],
      ),
    );
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space1,
      children: [
        line('Goes along: ', switch ((_several, loaded.numbered)) {
          (false, true) => 'the ID and the Page.',
          (false, false) => 'the Page.',
          (true, true) => 'the IDs and the Pages.',
          (true, false) => 'the Pages.',
        }),
        if (linking > 0)
          line(
            '${plural(linking, 'row')} ${linking == 1 ? 'links' : 'link'} to '
                '${_several ? 'them' : 'it'}',
            ' and ${linking == 1 ? 'keeps its' : 'keep their'} link.',
          ),
      ],
    );
  }

  List<Widget> _otherArea(BuildContext context, BridgeMoveOffer offer) {
    final ws = context.ws;
    final BridgeMoveOffer(:entersArea, :leavesArea, :comments) = offer;
    if (entersArea == null) return const [];
    final stay = comments == 0
        ? 'Earlier versions'
        : 'The ${plural(comments, 'comment')} and the earlier versions';
    return [
      WarningNotice(
        '${titled(entersArea)} is another Area. Everyone there can then read '
        '${_several ? 'these Pages' : 'this Page'}.',
      ),
      Semantics(
        checked: _along,
        child: InkWell(
          key: const Key('take history along'),
          onTap: () => setState(() => _along = !_along),
          borderRadius: .circular(WsMetrics.radius),
          child: Row(
            crossAxisAlignment: .start,
            spacing: WsMetrics.space3,
            children: [
              Padding(
                padding: const .only(top: 3),
                child: ExcludeSemantics(child: CellCheckbox(checked: _along)),
              ),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Text(
                      'Take comments and earlier versions along',
                      style: uiStyle(ws.text),
                    ),
                    Text(
                      'Without them, $_target gets today’s text and values. '
                      '$stay stay readable in ${titled(leavesArea)}.',
                      style: compactStyle(ws.textMuted),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    ];
  }
}

const _intoPage = 'Write into the row’s Page';

BridgeFieldMove _plain(String field, BridgeMoveHow how, [String? into]) =>
    BridgeFieldMove(field: field, how: how, into: into, options: const []);

class const _Picked({
  super.key,
  required final String label,
  required final IconData icon,
  required final bool open,
  required final VoidCallback onTap,
  required final List<Widget> children,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      label: label,
      child: InkWell(
        onTap: onTap,
        borderRadius: .circular(WsMetrics.radius),
        child: ExcludeSemantics(
          child: Container(
            height: 28,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            decoration: roundedBox(
              null,
              border: open ? ws.focus : ws.borderStrong,
            ),
            child: DefaultTextStyle.merge(
              style: uiStyle(ws.text, .normal),
              child: Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space2,
                children: [
                  Icon(icon, size: 14, color: ws.textFaint),
                  ...children,
                  Icon(LucideIcons.chevronDown, size: 14, color: ws.textFaint),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
