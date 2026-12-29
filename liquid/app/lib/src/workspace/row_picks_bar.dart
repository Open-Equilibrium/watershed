import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/automation.dart' show BridgeWorker;
import '../rust/api/database.dart';
import '../rust/api/several_rows.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'choice_anchor.dart';
import 'lookup.dart';
import 'move_rows.dart';
import 'page_rect.dart';
import 'reread.dart';
import 'row_delete.dart';
import 'row_picks.dart';
import 'set_field_menu.dart';
import 'several_rows.dart';
import 'table_data.dart';
import 'table_view_parts.dart' show touchFirst;
import 'workspace_state.dart';

const _compactBelow = 480.0;
const _barHeight = 28.0;

typedef _Action = ({
  Key key,
  IconData icon,
  String label,
  VoidCallback? onTap,
  String? reason,
  bool danger,
});

Future<void> deletePicked(
  BuildContext context,
  WorkspaceState state,
  String table,
  RowPicks picks,
) async {
  try {
    await picks.act(once: #delete, (picked) async {
      final rows = [for (final row in picked.rows) row.row];
      final held = await state.workspace.heldInRows(table: table, rows: rows);
      if (!context.mounted) return;
      final deleted = await deleteRows(
        context,
        state,
        table,
        rows,
        pages: held.pages.toInt(),
        shown: picked.shown,
      );
      if (deleted) picks.clear();
    });
  } on Object catch (error) {
    state.report('Liquid did not delete the rows: $error');
  }
}

class const RowPicksBar({
  super.key,
  required final TableData data,
  required final RowPicks picks,
  required final int revision,
  required final BuildContext owner,
}) extends StatefulWidget {
  @override
  State<RowPicksBar> createState() => _RowPicksBarState();
}

enum _Sheet() {
  actions,
  more,
  field,
}

class _RowPicksBarState() extends State<RowPicksBar> {
  static const _afterTicks = Duration(milliseconds: 600);

  BridgeHeldInRows? _held;
  var _workers = const <String, BridgeWorker>{};
  Object? _readFor;
  late final _read = Reread(_readHeld);
  final _sheet = OverlayPortalController();
  var _stage = _Sheet.actions;
  Timer? _announcing;

  WorkspaceState get _state => widget.data.views.state;
  RowPicks get _picks => widget.picks;
  String get _table => widget.data.block;

  @override
  void initState() {
    super.initState();
    _picks.addListener(_changed);
    unawaited(_read());
    _announce();
  }

  @override
  void didUpdateWidget(RowPicksBar old) {
    super.didUpdateWidget(old);
    if (old.revision != widget.revision) unawaited(_read());
  }

  @override
  void dispose() {
    _picks.removeListener(_changed);
    _announcing?.cancel();
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    setState(() {});
    if (!identical(_readFor, _picks.rows)) unawaited(_read());
    _announce();
  }

  void _announce() {
    _announcing?.cancel();
    if (!SemanticsBinding.instance.semanticsEnabled) return;
    _announcing = Timer(_afterTicks, () {
      if (!mounted || !_picks.active) return;
      unawaited(
        SemanticsService.sendAnnouncement(
          View.of(context),
          '${counted(_picks.count, 'row')} selected',
          Directionality.of(context),
        ),
      );
    });
  }

  Future<void> _readHeld() async {
    _readFor = _picks.rows;
    final rows = [
      for (final row in _picks.rows)
        if (row.table == _table) row.row,
    ];
    if (rows.isEmpty) return;
    try {
      final held = await _state.workspace.heldInRows(table: _table, rows: rows);
      if (!mounted) return;
      setState(() {
        _held = held;
        _workers = {for (final on in held.workers) on.row: on.worker};
      });
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<void> _act(
    Future<void> Function(List<String> rows, NowShown shown) run, {
    Object? once,
  }) async {
    final state = _state;
    try {
      await _picks.act(
        once: once,
        (picked) => run([for (final row in picked.rows) row.row], picked.shown),
      );
    } on Object catch (error) {
      state.report('Liquid could not read the selected rows: $error');
    }
  }

  void _set(SetInRows set) {
    final (state, table, owner) = (_state, _table, widget.owner);
    unawaited(
      _act((rows, shown) async {
        await editRows(
          owner,
          state,
          BridgeRowsEdit(
            table: table,
            rows: [
              BridgeRowsChange(rows: rows, changes: [set.change]),
            ],
            placed: false,
            carried: false,
          ),
          shown,
          told: (rows) => '${set.told} on $rows',
        );
      }),
    );
  }

  bool _assigns(BridgeField button) => _state.automations.value.any(
    (automation) =>
        automation.on_ &&
        automation.setup.trigger?.kind == .clicked &&
        automation.setup.trigger?.table == _table &&
        automation.setup.trigger?.field == button.id &&
        automation.setup.steps.any((step) => step.kind == .assign),
  );

  Set<String> get _busy => {
    for (final (table: _, :row) in _picks.rows)
      if (_state.rowAgents?.of(_table, row, _workers[row])?.busy ?? false) row,
  };

  Future<void> _press(BridgeField button) {
    final (state, table, owner) = (_state, _table, widget.owner);
    final busy = _assigns(button) ? _busy : const <String>{};
    return _act(
      (rows, shown) => pressRows(
        owner,
        state,
        BridgeRowsPress(
          table: table,
          rows: [
            for (final row in rows)
              if (!busy.contains(row)) row,
          ],
          field: button.id,
        ),
        shown,
        button: button.name,
      ),
    );
  }

  String? _refusal(BridgeField button, int busy) {
    if (_held?.withheld.toInt() case final held? when held > 0) {
      return '${plural(held, 'row')} from outside '
          '${held == 1 ? 'is' : 'are'} held back';
    }
    if (busy == _picks.count && _assigns(button)) {
      return _picks.count == 1
          ? 'An agent already works on it'
          : 'Agents already work on all of them';
    }
    return null;
  }

  Future<void> _move() {
    final (state, table, owner) = (_state, _table, widget.owner);
    return _act(once: #move, (rows, shown) async {
      if (owner.mounted) {
        await moveRows(owner, state, table, rows, shown: shown);
      }
    });
  }

  Future<void> _delete() => deletePicked(widget.owner, _state, _table, _picks);

  List<_Action> get _buttons {
    final buttons = widget.data.database.fields.where(
      (field) => field.kind == .button,
    );
    final busy = buttons.any(_assigns) ? _busy.length : 0;
    return [
      for (final field in buttons)
        switch (_refusal(field, busy)) {
          final reason => (
            key: ValueKey('press ${field.id}'),
            icon: LucideIcons.mousePointerClick,
            label: titled(field.name),
            onTap: reason == null ? () => unawaited(_press(field)) : null,
            reason: reason,
            danger: false,
          ),
        },
    ];
  }

  _Action get _moving => (
    key: const Key('move picked'),
    icon: LucideIcons.arrowRightLeft,
    label: 'Move to…',
    onTap: () => unawaited(_move()),
    reason: null,
    danger: false,
  );

  _Action get _deleting => (
    key: const Key('delete picked'),
    icon: LucideIcons.trash,
    label: 'Delete',
    onTap: () => unawaited(_delete()),
    reason: null,
    danger: true,
  );

  static MenuRow _entry(_Action action, ValueChanged<VoidCallback> choose) =>
      MenuRow(
        key: action.key,
        icon: action.icon,
        label: action.label,
        danger: action.danger,
        disabledReason: action.reason,
        detail: action.reason,
        onTap: switch (action.onTap) {
          final onTap? => () => choose(onTap),
          null => null,
        },
      );

  Widget _setField(
    VoidCallback close, {
    double width = 240,
    bool tall = false,
  }) => switch (_held) {
    final held? => SetFieldMenu(
      data: widget.data,
      held: held,
      width: width,
      tall: tall,
      onClose: close,
      onSet: (set) {
        if (!set.stays) close();
        _set(set);
      },
    ),
    null => const SizedBox.shrink(),
  };

  Widget _wide(double room) {
    final buttons = _buttons;
    final style = compactStyle(context.ws.text, WsMetrics.fwMedium);
    double widthOf(String text, [TextStyle? set]) => (TextPainter(
      text: TextSpan(text: text, style: set ?? style),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
      maxLines: 1,
    )..layout()).width;
    double action(String label) =>
        widthOf(label) +
        WsMetrics.iconMd +
        WsMetrics.space2 +
        2 * buttonPadding;
    var left =
        room -
        widthOf(
          _picks.text,
          compactStyle(context.ws.text, WsMetrics.fwSemibold),
        ) -
        WsMetrics.space3 -
        action('Set field') -
        2 * 32;
    bool fits(_Action it) {
      left -= action(it.label);
      return left >= 0;
    }

    final deletes = fits(_deleting);
    final moves = fits(_moving);
    final shown = buttons.takeWhile(fits).toList();
    final rest = [
      ...buttons.skip(shown.length),
      if (!moves) _moving,
      if (!deletes) _deleting,
    ];
    return Row(
      children: [
        Expanded(
          child: Row(
            children: [
              Flexible(child: _count()),
              const SizedBox(width: WsMetrics.space3),
              QueryAnchor(
                group: _sheet,
                anchor: (toggle, open) => _button((
                  key: const Key('set field'),
                  icon: LucideIcons.pencil,
                  label: 'Set field',
                  onTap: toggle,
                  reason: null,
                  danger: false,
                ), open: open),
                menu: _setField,
              ),
              for (final button in shown) _button(button),
              if (moves) _button(_moving),
              if (deletes) _button(_deleting),
              if (rest.isNotEmpty)
                MenuButton<VoidCallback>(
                  key: const Key('more for picked'),
                  icon: LucideIcons.ellipsis,
                  tooltip: 'More actions',
                  onSelected: (run) => run(),
                  entries: (choose) => [
                    for (final action in rest) _entry(action, choose),
                  ],
                ),
            ],
          ),
        ),
        _end(),
      ],
    );
  }

  Widget _button(_Action action, {bool open = false, bool tall = false}) =>
      SecondaryButton(
        key: action.key,
        label: action.label,
        icon: action.icon,
        color: action.danger ? context.ws.danger : context.ws.text,
        background: open ? context.ws.accentSubtle : null,
        height: tall ? touchTarget : WsMetrics.sizeButton,
        onPressed: action.onTap,
        disabledReason: action.reason,
        focusable: true,
      );

  Widget _count() => Text(
    _picks.text,
    maxLines: 1,
    overflow: .ellipsis,
    style: compactStyle(context.ws.text, WsMetrics.fwSemibold),
  );

  Widget _end() => LiquidIconButton(
    key: const Key('end selection'),
    icon: LucideIcons.x,
    tooltip: 'End selection',
    onPressed: _picks.clear,
  );

  Widget _compact() => Row(
    spacing: WsMetrics.space2,
    children: [
      _end(),
      Expanded(child: _count()),
      GhostButton(
        key: const Key('pick all shown'),
        label: 'All',
        onPressed: () => unawaited(_picks.all()),
      ),
    ],
  );

  void _show(_Sheet stage) {
    if (mounted) setState(() => _stage = stage);
  }

  Widget _sheetView(BuildContext context) {
    final page = pageRect(this.context, context);
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final safe = MediaQuery.viewPaddingOf(context).bottom;
    final width = page.width - 2 * WsMetrics.space3;
    final below = [
      MediaQuery.sizeOf(context).height - page.bottom,
      keyboard,
      safe,
    ].reduce((one, other) => one > other ? one : other);
    void back() => _show(.actions);
    final shown = switch (_stage) {
      .actions => _sheetActions(),
      .more => Menu(
        key: const Key('more for picked'),
        tall: true,
        entries: [
          for (final action in _rest)
            _entry(action, (run) {
              back();
              run();
            }),
        ],
      ),
      .field => _setField(back, width: width, tall: true),
    };
    return Positioned(
      left: page.left + WsMetrics.space3,
      width: width,
      bottom: below + WsMetrics.space3,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: page.height * 0.6),
        child: Material(
          type: .transparency,
          child: TapRegion(
            groupId: _sheet,
            onTapOutside: _stage == .actions ? null : (_) => back(),
            child: Align(
              alignment: .bottomCenter,
              heightFactor: 1,
              child: KeyedSubtree(
                key: const Key('row picks sheet'),
                child: shown,
              ),
            ),
          ),
        ),
      ),
    );
  }

  List<_Action> get _rest => [..._buttons.skip(1), _moving, _deleting];

  Widget _sheetActions() => FloatingPanel(
    padding: const .symmetric(horizontal: WsMetrics.space2),
    child: Row(
      children: [
        Expanded(
          child: Row(
            children: [
              Flexible(
                child: _button((
                  key: const Key('set field'),
                  icon: LucideIcons.pencil,
                  label: 'Set field',
                  onTap: () => _show(.field),
                  reason: null,
                  danger: false,
                ), tall: true),
              ),
              if (_buttons.firstOrNull case final button?)
                Flexible(child: _button(button, tall: true)),
            ],
          ),
        ),
        SizedBox.square(
          dimension: touchTarget,
          child: LiquidIconButton(
            key: const Key('more for picked'),
            icon: LucideIcons.ellipsis,
            tooltip: 'More actions',
            onPressed: () => _show(.more),
          ),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final compact =
          touchFirst || MediaQuery.sizeOf(context).width < _compactBelow;
      if (compact != _sheet.isShowing) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) compact ? _sheet.show() : _sheet.hide();
        });
      }
      return ListenableBuilder(
        listenable: .merge([_state.automations, _state.rowAgents]),
        builder: (context, _) => OverlayPortal(
          controller: _sheet,
          overlayChildBuilder: _sheetView,
          child: Focus(
            focusNode: _picks.tools,
            canRequestFocus: false,
            onKeyEvent: _picks.inTools,
            child: SizedBox(
              key: const Key('row picks'),
              height: _barHeight,
              child: compact ? _compact() : _wide(room.maxWidth),
            ),
          ),
        ),
      );
    },
  );
}
