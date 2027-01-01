import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../owns.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../search_menu.dart';
import '../told.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'choice_anchor.dart';
import 'condition_text.dart';
import 'field_panel.dart';
import 'field_rules.dart';
import 'follow.dart';
import 'link_menu.dart' show LinkedTo, linkedTo;
import 'lookup.dart';
import 'pending_setup.dart';
import 'region.dart';
import 'same_content.dart';
import 'table_cells.dart';
import 'table_view_parts.dart' show touchFirst;
import 'workspace_state.dart';
import '../rust/third_party/liquid_core.dart';

part 'condition_line.dart';
part 'condition_value.dart';

sealed class const ConditionLook();

final class const ConditionMenu({
  required final Widget Function(VoidCallback toggle, String? said) anchor,
  final Object? group,
  final bool returnToButton = false,
}) extends ConditionLook;

final class const ConditionLines({
  required final String keyword,
  required final Widget Function(String keyword, Widget child) line,
  required final Widget Function(List<Widget> lines) frame,
  required final Set<ConditionsState> asked,
  final bool quiet = false,
}) extends ConditionLook;

typedef ConditionsEdit = List<BridgeFilter> Function(List<BridgeFilter> now);
typedef ConditionsWrite = Future<void> Function(ConditionsEdit change);

enum _Part() {
  field,
  test,
  value,
}

class _Draft(var BridgeFilter? original, var ConditionsWrite? write) {
  BridgeFilter? now = original;
  final bool added = original == null;
  var part = _Part.field;
  var last = false;
  var warned = false;
  var lost = false;
  var refused = false;
  String? problem;
  final typed = <bool>{};
  ({BridgeNumberFormat? format, NumberFormat numbers, String locale})? within;

  bool get pending => now != null && !sameContent(now, original);
}

const _changed = 'This was changed or removed meanwhile.';

String _notSaved(String problem) =>
    'Liquid did not save this condition: $problem';

const _panelWidth = 460.0;
const _editorHeight = 340.0;
const _rowHeight = 30.0;

class const Conditions({
  super.key,
  required final WorkspaceState state,
  required final String? table,
  required final List<BridgeField> known,
  required final List<BridgeField> offered,
  required final List<BridgeFilter> conditions,
  required final ConditionsWrite onEdit,
  required final ConditionLook look,
  required final bool Function(BridgeField field) offersThisRow,
  final String thisRow = 'whose Page this is',
}) extends StatefulWidget {
  @override
  State<Conditions> createState() => ConditionsState();
}

class ConditionsState() extends State<Conditions> with Owns {
  final _nodes = <String, FocusNode>{};
  final _results = <String, FieldKind>{};
  final _names = <String, String>{};
  late final _from = own(TextEditingController());
  late final _until = own(TextEditingController());
  late final _targets = own(
    FollowedSources(
      widget.state,
      changed: () => _nameRows(again: true),
      failed: widget.state.readFailed,
    ),
  );
  late NumberFormat _numbers;
  late String _locale;

  late final VoidCallback _finished;
  _Draft? _draft;
  var _above = false;
  final _rows = <(String, String), List<LinkedTo>>{};

  @override
  void initState() {
    super.initState();
    if (widget.look case final ConditionLines look) look.asked.add(this);
    _finished = widget.state.finishing.addFitting(
      () => _keep(back: false),
      values: () => [_draft?.now, _from.text, _until.text],
    );
    _nameRows();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _numbers = numbersIn(context);
    _locale = daysIn(context);
    _showTexts();
  }

  @override
  void didUpdateWidget(Conditions oldWidget) {
    super.didUpdateWidget(oldWidget);
    _nameRows();
    final draft = _draft;
    if (draft == null) return;
    if (_formulas(oldWidget) != _formulas(widget)) unawaited(_readResults());
    final original = draft.original;
    if (original != null && _indexOf(original) < 0) {
      final at = oldWidget.conditions.indexWhere(
        (held) => sameContent(held, original),
      );
      final now = widget.conditions.elementAtOrNull(math.max(at, 0));
      final follows =
          now != null &&
          now.field == original.field &&
          !oldWidget.conditions.any((held) => sameContent(held, now));
      final idle = !draft.pending && draft.typed.isEmpty;
      if (follows && (idle || _sentence(now) == _sentence(original))) {
        if (!draft.pending) draft.now = now;
        draft.original = now;
      } else if (idle) {
        _draft = null;
      } else {
        _lose(draft);
      }
    }
    _showTexts();
  }

  @override
  void dispose() {
    _finished();
    if (widget.look case final ConditionLines look) look.asked.remove(this);
    if (_draft case final draft?) {
      final (write, state) = (draft.write ?? widget.onEdit, widget.state);
      if (!draft.lost && _read() && draft.pending && _inForce(draft.now!)) {
        final (original, next) = (draft.original, draft.now);
        final lost = '${_sentence(next!)}. $_changed';
        scheduleMicrotask(() {
          final (:found, :saved) = _exchange(write, original, next);
          saved.ignore();
          if (!found) state.report(_notSaved(lost));
        });
      } else if (draft.problem case final problem?) {
        scheduleMicrotask(() => state.report(_notSaved(problem)));
      }
    }
    super.dispose();
  }

  FocusNode _node(String name) =>
      _nodes.putIfAbsent(name, () => own(FocusNode(debugLabel: name)));

  bool _shows(FocusNode? node) => node?.context?.mounted ?? false;

  void _focus(String name) => afterBuild(() {
    final node = _nodes[name];
    if (_shows(node)) node!.requestFocus();
  });

  BridgeField? get _field => widget.known.byId(_draft?.now?.field);

  FieldKind _kindOf(BridgeField field) =>
      _results[field.id] ?? field.kind.valueKind;

  int _indexOf(BridgeFilter condition) =>
      widget.conditions.indexWhere((held) => sameContent(held, condition));

  int get _openAt => switch (_draft) {
    _Draft(pending: false, :final original?) => _indexOf(original),
    _ => widget.conditions.length,
  };

  void _refresh([VoidCallback? change]) => setState(change ?? () {});

  void start() => _open(null, .field);

  void _open(BridgeFilter? condition, _Part part) {
    unawaited(_readResults());
    _rows.clear();
    setState(() {
      _draft = _Draft(condition, widget.onEdit);
      _above = _roomAbove();
      _show(_field == null ? .field : part);
    });
  }

  bool _roomAbove() {
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return false;
    final anchor = switch (_nodes['$_openAt field'] ?? _nodes['add']) {
      final node? when _shows(node) => node.rect,
      _ => box.localToGlobal(.zero) & box.size,
    };
    return menuRoom(anchor, MediaQuery.sizeOf(context), _editorHeight).up;
  }

  void _show(_Part part) {
    _draft!
      ..part = part
      ..problem = null
      ..warned = false
      ..last = false;
    _showTexts();
    _focus(_firstOf(part));
  }

  String _firstOf(_Part part) {
    final (field, now) = (_field, _draft?.now);
    if (part == .field || field == null || now == null) return 'search';
    if (part == .test || !_asksValue(now)) return 'test';
    if (_typesIn(field, now.matches) != null) return 'value';
    return now.matches != .moving && field.kind == .link ? 'row' : 'choice';
  }

  void _showTexts() {
    final now = _draft?.now;
    if (now == null || _draft!.typed.isNotEmpty) return;
    writeText(_from, textAtEnd(_boxText(now.value)));
    writeText(_until, textAtEnd(_boxText(dayOrNull(now.until))));
  }

  void _lose(_Draft draft) => draft
    ..original = null
    ..write = null
    ..lost = true
    ..problem = '$_changed Press ⏎ to add yours, or remove it.';

  bool _store() {
    final draft = _draft!..lost = false;
    final (original, next) = (draft.original, draft.now);
    if (draft.pending) {
      if (!_inForce(next!)) return true;
      draft.refused = false;
      final write = draft.write ??= widget.onEdit;
      final (:found, :saved) = _exchange(write, original, next);
      unawaited(
        saved.onError((Object error, _) => _refuse(draft, original, '$error')),
      );
      if (!found) {
        _lose(draft);
        return false;
      }
      draft.original = next;
    }
    draft.typed.clear();
    return true;
  }

  static ({bool found, Future<void> saved}) _exchange(
    ConditionsWrite write,
    BridgeFilter? from,
    BridgeFilter? to,
  ) {
    var found = false;
    final saved = write((now) {
      final changed = exchanged(now, from, to);
      found = changed != null;
      return changed ?? now;
    });
    return (found: found, saved: saved);
  }

  void _refuse(_Draft draft, BridgeFilter? original, String reason) {
    if (!mounted || draft.refused) return;
    _draft ??= draft..part = .value;
    if (!identical(_draft, draft)) return;
    setState(
      () => draft
        ..original = original
        ..refused = true
        ..problem = 'Not saved: $reason',
    );
    _showTexts();
  }

  bool _keep({bool back = true}) {
    final draft = _draft;
    if (draft == null || !draft.lost && _read() && _store()) return true;
    _refresh();
    if (back) _focus(draft.last ? 'until' : 'value');
    return false;
  }

  bool settle() {
    if (!_keep()) return false;
    if (!(_draft?.pending ?? false)) return _leave();
    setState(() => _draft!.problem = _unfinished);
    return false;
  }

  bool _leave({bool drop = false, bool back = true, String? to}) {
    final draft = _draft;
    if (draft == null) return true;
    if (!drop && !_keep(back: back)) return false;
    setState(() => _draft = null);
    if (to != null) _focus(draft.added || draft.original == null ? 'add' : to);
    return true;
  }

  void _done(_Part part) {
    final to = '$_openAt ${part.name}';
    _draft!.lost = false;
    _leave(to: to);
  }

  bool _leaveByTap({String? to, bool outside = false}) {
    final warned = _draft?.warned ?? false;
    if (_leave(drop: warned, back: !outside, to: to)) return true;
    _draft!.warned = true;
    return false;
  }

  bool _leaveWithin([String? to]) =>
      widget.look is ConditionMenu ? _leaveByTap(to: to) : _leave(to: to);

  void _tapped(int at, _Part part) {
    final open = _draft != null && at == _openAt;
    if (open && _draft!.part != part) {
      if (_keep()) setState(() => _show(part));
    } else if (_leaveWithin(open ? '$at ${part.name}' : null) && !open) {
      _open(widget.conditions[at], part);
    }
  }

  void _remove(int at) {
    final gone = widget.conditions.elementAtOrNull(at);
    if (at != _openAt && !_leaveWithin()) return;
    setState(() => _draft = null);
    if (gone != null) {
      _exchange(widget.onEdit, gone, null).saved.ignore();
    }
    _focus('add');
  }

  void _pickField(BridgeField field) {
    final draft = _draft!;
    if (field.id != draft.now?.field) {
      draft.now = _testsOf(field, fresh: true).tests.first;
      _store();
    }
    setState(() => _show(.value));
  }

  void _pickTest(BridgeFilter test) {
    final asks = _asksValue(test);
    if (!_read() && asks) return _refresh();
    final (field, was) = (_field!, _draft!.now!);
    if (!identical(test, was)) _draft!.now = _carried(field, was, test);
    if (!_store()) return _refresh();
    if (!asks) return _done(.test);
    setState(() => _show(.value));
  }

  void _pick(String id) {
    final (draft, field) = (_draft!, _field!);
    final was = draft.now!;
    final held = heldValues(was.value);
    final several = matchesSeveral(was.matches);
    final ids = !several
        ? [id]
        : [
            for (final known in {
              if (field.kind == .link) ...[
                ...held,
                id,
              ] else
                for (final option in field.options) option.id,
            })
              if (held.contains(known) != (known == id)) known,
          ];
    if (ids.isEmpty) {
      final what = field.kind == .link ? 'row' : 'option';
      return _refresh(() => draft.problem = 'Choose at least one $what.');
    }
    draft
      ..problem = null
      ..now = BridgeFilter(
        field: was.field,
        matches: was.matches,
        moving: was.matches == .moving ? .values.byName(id) : null,
        value: switch (field.kind) {
          _ when was.matches == .moving => null,
          .link => linksValue([
            for (final row in ids) BridgeLinkedRow(id: row, name: ''),
          ]),
          _ when several => optionsValue(ids),
          _ => textValue(.select, id),
        },
      );
    if (!_store() || several) return _refresh();
    _done(.value);
  }

  static String _formulas(Conditions of) =>
      [for (final field in of.known) '${field.id} ${field.formula}'].join(' ');

  Future<void> _readResults() async {
    final table = widget.table;
    if (table == null ||
        widget.known.every((field) => field.kind != .formula)) {
      return;
    }
    final asked = _formulas(widget);
    try {
      final read = await widget.state.read(query(.formulas, block: table));
      if (!mounted || asked != _formulas(widget)) return;
      setState(() {
        for (final last in read.formulas) {
          _results[last.field] = switch (last.kind) {
            .number => .number,
            .bool => .checkbox,
            .text => .text,
            _ => .formula,
          };
        }
      });
    } on Object catch (error) {
      widget.state.readFailed(error);
    }
  }

  Found _rowsOf(String table, String typed) {
    if (_rows[(table, typed)] case final rows?) {
      return Found([
        for (final row in rows)
          _choice(row.id, titled(row.name), lead: row.shownId),
      ]);
    }
    return .later(() async {
      final rows = await linkedTo(widget.state.read, table, typed);
      if (!mounted) return const Found([]);
      _rows[(table, typed)] = rows;
      for (final row in rows) {
        _names[row.id] = _rowName(row);
      }
      return _rowsOf(table, typed);
    });
  }

  void _nameRows({bool again = false}) {
    final linked = {
      for (final condition in widget.conditions)
        if (widget.known.byId(condition.field)?.link case final table?)
          if (condition.value?.kind == .links)
            for (final row in heldValues(condition.value)) row: table,
    };
    _targets.sync([
      for (final table in linked.values.toSet())
        BridgeResource(kind: .table, block: table),
    ]);
    for (final MapEntry(key: row, value: table) in linked.entries) {
      if (again || !_names.containsKey(row)) unawaited(_nameRow(table, row));
    }
  }

  Future<void> _nameRow(String table, String row) async {
    _names[row] ??= '';
    try {
      final rows = await linkedTo(widget.state.read, table, '', row: row);
      if (!mounted) return;
      setState(
        () => _names[row] = rows.isEmpty
            ? 'a row no longer in '
                  '${titled(widget.state.tables.value.byId(table)?.name)}'
            : _rowName(rows.first),
      );
    } on Object catch (error) {
      widget.state.readFailed(error);
    }
  }

  String _rowName(LinkedTo row) => [?row.shownId, titled(row.name)].join(' ');

  BridgeConditionSaid _asked(BridgeFilter condition) => conditionsSaid(
    field: widget.known.byId(condition.field),
    conditions: [condition],
    rule: widget.look is ConditionLines,
  ).single;

  bool _inForce(BridgeFilter condition) => _asked(condition).inForce;

  _Line _said(BridgeFilter condition, {bool pending = false}) {
    final field = widget.known.byId(condition.field);
    final said = _asked(condition);
    final held = heldValues(condition.value);
    final names = condition.value?.kind == .links && field != null
        ? [for (final row in held) _names[row] ?? '']
        : const <String>[];
    final gone =
        !said.inForce ||
        field?.kind == .select &&
            held.isNotEmpty &&
            held.every((id) => field!.options.byId(id) == null);
    return (
      field: field?.name ?? 'a removed field',
      test: said.test,
      value: said.value.isEmpty && pending
          ? _hint(field, condition)
          : names.isNotEmpty && names.every((name) => name.isNotEmpty)
          ? names.join(', ')
          : saidText(said.value, _numbers, _locale),
      gone: !pending && gone,
      note: pending
          ? 'not in force yet'
          : said.inForce
          ? null
          : widget.look is ConditionLines
          ? 'stops this Automation'
          : 'not in force',
    );
  }

  String _wordsOf(_Line said) => [
    [said.field, said.test, if (said.value.isNotEmpty) said.value].join(' '),
    ?said.note,
  ].join(', ');

  String _sentence(BridgeFilter condition) => _wordsOf(_said(condition));

  String? get _summary {
    final conditions = widget.conditions;
    final asked = conditions.where(_inForce).length;
    return switch (conditions) {
      [] => null,
      [final only] => _sentence(only),
      _ when asked == conditions.length => '$asked filters',
      _ => '$asked of ${conditions.length} filters in force',
    };
  }

  void _opened() {
    switch (widget.conditions) {
      case []:
        start();
      case [final only]:
        _open(only, .value);
      default:
        _focus('add');
    }
  }

  KeyEventResult _escaped(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent || event.logicalKey != .escape) return .ignored;
    if (_draft case final draft?) {
      if (widget.look is ConditionMenu && _adding && _shown.isEmpty) {
        return .ignored;
      }
      final kept = draft.original;
      final part = kept == null || _said(kept).value.isEmpty ? 'test' : 'value';
      _leave(drop: true, to: '${kept == null ? 0 : _indexOf(kept)} $part');
    } else {
      return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) => _escapable(switch (widget.look) {
    final ConditionMenu look => _asMenu(look),
    final ConditionLines look => _asLines(look),
  });

  Widget _escapable(Widget child) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _escaped,
    child: child,
  );

  Widget _panel(Widget child, [EdgeInsets? padding]) => _escapable(
    FloatingPanel(
      key: const Key('conditions'),
      width: _width,
      padding: padding,
      child: SingleChildScrollView(child: child),
    ),
  );

  List<(int, BridgeFilter)> get _shown {
    final draft = _draft;
    final pending = [
      if (draft != null && draft.pending)
        (widget.conditions.length, draft.now!),
    ];
    final replaced = switch (draft?.original) {
      final original? => _indexOf(original),
      null => -1,
    };
    return [
      for (final (index, kept) in widget.conditions.indexed) ...[
        if (index == replaced && pending.isNotEmpty)
          ...pending
        else
          (index, kept),
      ],
      if (replaced < 0) ...pending,
    ];
  }

  bool get _adding => _draft != null && _draft!.now == null;

  double get _width =>
      math.min(_panelWidth, MediaQuery.sizeOf(context).width - 16);

  Widget _asMenu(ConditionMenu look) {
    final shown = _shown;
    return QueryAnchor(
      group: look.group,
      returnToButton: look.returnToButton,
      height: null,
      width: _width + 8,
      onOpen: _opened,
      mayClose: ({required outside}) =>
          outside ? _leaveByTap(outside: true) : _leave(),
      menu: (_) => _panel(
        Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          children: [
            for (final (index, condition) in shown) ...[
              _line(index, condition, framed: false),
              if (_draft != null && index == _openAt) _boxed(_editor()),
            ],
            if (_adding)
              _boxed(_editor())
            else ...[
              if (shown.isNotEmpty)
                Divider(
                  height: 2 * WsMetrics.space2,
                  thickness: 1,
                  color: context.ws.border,
                ),
              _add(),
            ],
          ],
        ),
        const .all(WsMetrics.space2),
      ),
      anchor: (toggle, _) => _escapable(look.anchor(toggle, _summary)),
    );
  }

  Widget _boxed(Widget editor) => Container(
    margin: const .only(top: 3, bottom: WsMetrics.space2),
    decoration: roundedBox(context.ws.card, border: context.ws.border),
    child: editor,
  );

  Widget _asLines(ConditionLines look) {
    final shown = _shown;
    if (look.quiet && shown.isEmpty && !_adding) return const SizedBox.shrink();
    Widget anchored(Widget child, {required bool open}) => !open
        ? child
        : AnchoredMenu(
            gap: WsMetrics.space1,
            width: _width + 8,
            above: _above,
            group: look.asked,
            onClose: () => _leaveByTap(outside: true),
            menu: (context) => _panel(_editor()),
            child: child,
          );
    return look.frame([
      for (final (at, (index, condition)) in shown.indexed)
        look.line(
          at == 0 ? look.keyword : 'and',
          anchored(
            _line(index, condition),
            open: _draft != null && index == _openAt,
          ),
        ),
      look.line(
        shown.isEmpty ? look.keyword : 'and',
        anchored(_add(), open: _adding),
      ),
    ]);
  }
}
