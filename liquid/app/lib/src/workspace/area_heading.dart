import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../agent/side_row.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'start_choices.dart';
import 'workspace_general.dart' show storeAreaName;

class const AreaHeading({
  super.key,
  required final BridgeArea area,
  required final AreaAdditions adds,
  required final bool folded,
  required final VoidCallback onNewPage,
  final bool dropping = false,
  final bool underRow = false,
}) extends StatefulWidget {
  @override
  State<AreaHeading> createState() => _AreaHeadingState();
}

class _AreaHeadingState() extends State<AreaHeading> {
  static const _reach = 4.0;
  static const _height = WsMetrics.lhSmall + 2 * _reach;
  static const _foldWidth = 24.0;

  final _heading = FocusNode(debugLabel: 'Area heading');
  late final _field = FocusNode(
    debugLabel: 'Area name',
    onKeyEvent: (_, event) => _fieldKey(event),
  )..addListener(_fieldLeft);
  final _name = TextEditingController();
  String? _naming;
  var _editing = false;
  var _hovered = false;
  var _foldHovered = false;
  var _focused = false;

  @override
  void didUpdateWidget(AreaHeading old) {
    super.didUpdateWidget(old);
    if (old.area.name != widget.area.name) _naming = null;
  }

  @override
  void dispose() {
    _heading.dispose();
    _field.dispose();
    _name.dispose();
    super.dispose();
  }

  String get _shown => _naming ?? widget.area.name;

  void _fold() => widget.adds.state.toggleFold(widget.area.id);

  void _rename() {
    _name.value = TextEditingValue(
      text: _shown,
      selection: TextSelection(baseOffset: 0, extentOffset: _shown.length),
    );
    setState(() => _editing = true);
    afterBuild(_field.requestFocus);
  }

  void _fieldLeft() {
    if (!_field.hasFocus) _finish(keep: true);
  }

  void _finish({required bool keep}) {
    if (!_editing) return;
    final name = _name.text.trim();
    final changed = keep && name.isNotEmpty && name != widget.area.name;
    setState(() {
      _editing = false;
      _naming = changed ? name : null;
    });
    if (changed) unawaited(_store(name));
  }

  Future<void> _store(String name) async {
    if (await storeAreaName(widget.adds.state, widget.area.id, name)) return;
    if (mounted) setState(() => _naming = null);
  }

  void _finishByKey({required bool keep}) {
    _finish(keep: keep);
    afterBuild(_heading.requestFocus);
  }

  KeyEventResult _fieldKey(KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != .escape ||
        !_name.value.composing.isCollapsed) {
      return .ignored;
    }
    _finishByKey(keep: false);
    return .handled;
  }

  KeyEventResult _headingKey(KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    final VoidCallback? run = switch (event.logicalKey) {
      .enter || .numpadEnter || .space => _fold,
      .arrowLeft when !widget.folded => _fold,
      .arrowRight when widget.folded => _fold,
      .f2 => _rename,
      .f10 when shift => _menuBelow,
      .contextMenu => _menuBelow,
      _ => null,
    };
    if (run == null) return .ignored;
    run();
    return .handled;
  }

  void _menuBelow() {
    final box = context.findRenderObject()! as RenderBox;
    unawaited(
      _menu(box.localToGlobal(box.size.bottomLeft(const Offset(sideInset, 0)))),
    );
  }

  Future<void> _menu(Offset at) async {
    final adds = widget.adds;
    final faint = smallStyle(context.ws.textFaint);
    Widget keys(String text) => Text(text, style: faint);
    final chosen = await showContextMenu<Future<void> Function()>(
      context,
      at,
      (choose) => [
        MenuRow(
          key: const Key('new page'),
          icon: LucideIcons.filePlus,
          label: 'New Page',
          trailing: keys(Keymap.of(context).label(.newPage)),
          onTap: () => choose(() async => widget.onNewPage()),
        ),
        MenuRow(
          icon: LucideIcons.table,
          label: 'New Table',
          onTap: () => choose(
            () => adds.state.newTable(widget.area.id).catchError((_) {}),
          ),
        ),
        MenuRow(
          key: const Key('from template'),
          icon: LucideIcons.layoutGrid,
          label: 'From template…',
          onTap: () => choose(() => adds.template(context)),
        ),
        MenuRow.submenu(
          key: const Key('add source'),
          icon: LucideIcons.folder,
          label: 'Add Source',
          submenu: adds.sources(context, choose),
        ),
        MenuRow(
          key: const Key('import files'),
          icon: LucideIcons.upload,
          label: 'Import…',
          onTap: () => choose(() => adds.import(context)),
        ),
        const MenuDivider(),
        MenuRow(
          key: const Key('rename area'),
          icon: LucideIcons.pencil,
          label: 'Rename',
          trailing: keys('F2'),
          onTap: () => choose(() async => _rename()),
        ),
      ],
    );
    if (mounted) await chosen?.call();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: .opaque,
        excludeFromSemantics: true,
        onSecondaryTapUp: _editing
            ? null
            : (details) => unawaited(_menu(details.globalPosition)),
        child: Padding(
          padding: .fromSTEB(
            sideInset - _reach,
            (widget.underRow ? 10 : 14) - _reach,
            3,
            0,
          ),
          child: DecoratedBox(
            position: .foreground,
            decoration: BoxDecoration(
              border: widget.dropping ? .all(color: ws.accent) : null,
              borderRadius: .circular(WsMetrics.radius),
            ),
            child: SizedBox(
              height: _height,
              child: _editing ? _edited(ws) : _row(ws),
            ),
          ),
        ),
      ),
    );
  }

  TextStyle _style(Color color) => TextStyle(
    color: color,
    fontSize: WsMetrics.fsSmall,
    height: WsMetrics.lhSmall / WsMetrics.fsSmall,
    fontWeight: WsMetrics.fwSemibold,
  );

  Widget _row(WsPalette ws) => Row(
    children: [
      Expanded(child: _nameAndFold(ws)),
      SizedBox(
        width: 24,
        child: HeadingButton(
          tooltip: 'Add to Area',
          shown: _hovered,
          onPressed: _menuBelow,
        ),
      ),
    ],
  );

  Widget _nameAndFold(WsPalette ws) => Semantics(
    button: true,
    expanded: !widget.folded,
    label: '${widget.folded ? 'Unfold' : 'Fold'} $_shown',
    onTap: _fold,
    customSemanticsActions: {
      const CustomSemanticsAction(label: 'Rename'): _rename,
      const CustomSemanticsAction(label: 'Show menu'): _menuBelow,
    },
    child: Focus(
      focusNode: _heading,
      onKeyEvent: (_, event) => _headingKey(event),
      onFocusChange: (focused) => setState(() => _focused = focused),
      child: ExcludeSemantics(
        child: FocusRing(
          shown: _focused,
          shape: const RoundedRectangleBorder(
            borderRadius: .all(.circular(WsMetrics.radius)),
          ),
          child: LayoutBuilder(
            builder: (context, room) => Row(
              children: [
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: math.max(0, room.maxWidth - _foldWidth),
                  ),
                  child: GestureDetector(
                    key: Key('name $_shown'),
                    behavior: .opaque,
                    onTapDown: (_) => _heading.requestFocus(),
                    onDoubleTap: _rename,
                    child: Container(
                      height: _height,
                      padding: const EdgeInsetsDirectional.only(
                        start: _reach,
                        end: WsMetrics.space1 / 2,
                      ),
                      child: Align(
                        widthFactor: 1,
                        alignment: .centerStart,
                        child: OneLine(_shown, _style(ws.textMuted)),
                      ),
                    ),
                  ),
                ),
                Expanded(child: _foldSpace(ws)),
              ],
            ),
          ),
        ),
      ),
    ),
  );

  Widget _foldSpace(WsPalette ws) => MouseRegion(
    cursor: SystemMouseCursors.click,
    onEnter: (_) => setState(() => _foldHovered = true),
    onExit: (_) => setState(() => _foldHovered = false),
    child: GestureDetector(
      behavior: .opaque,
      onTap: _fold,
      child: Container(
        key: Key('fold $_shown'),
        height: _height,
        alignment: .centerStart,
        padding: const EdgeInsetsDirectional.only(start: WsMetrics.space1 / 2),
        decoration: BoxDecoration(
          color: _foldHovered ? ws.hover : null,
          borderRadius: .circular(WsMetrics.radius),
        ),
        child: Icon(
          widget.folded ? LucideIcons.chevronRight : LucideIcons.chevronDown,
          size: 11,
          color: _focused ? ws.text : ws.textMuted,
        ),
      ),
    ),
  );

  Widget _edited(WsPalette ws) => Container(
    margin: const EdgeInsetsDirectional.only(end: WsMetrics.space1),
    alignment: .centerStart,
    padding: const .symmetric(horizontal: _reach),
    decoration: BoxDecoration(
      color: ws.card,
      borderRadius: .circular(WsMetrics.radius),
      border: .all(color: ws.focus, width: WsMetrics.focusWidth),
    ),
    child: TextField(
      key: const Key('area name'),
      controller: _name,
      focusNode: _field,
      style: _style(ws.text),
      onSubmitted: (_) => _finishByKey(keep: true),
      decoration: const .collapsed(hintText: 'Area name'),
    ),
  );
}
