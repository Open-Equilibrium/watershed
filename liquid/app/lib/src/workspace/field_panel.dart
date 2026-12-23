import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'row_id.dart';

const addableFields = [
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.select,
  BridgeFieldKind.date,
  BridgeFieldKind.checkbox,
  BridgeFieldKind.file,
  BridgeFieldKind.formula,
  BridgeFieldKind.button,
  BridgeFieldKind.link,
];

String fieldKindName(BridgeFieldKind kind) => switch (kind) {
  .text => 'Text',
  .number => 'Number',
  .select => 'Select',
  .date => 'Date',
  .checkbox => 'Checkbox',
  .file => 'File',
  .formula => 'Formula',
  .button => 'Button',
  .link => 'Link',
  .agent => 'Agent',
  .id => 'ID',
};

IconData fieldKindIcon(BridgeFieldKind kind) => switch (kind) {
  .text => LucideIcons.text,
  .number => LucideIcons.hash,
  .select => LucideIcons.circleChevronDown,
  .date => LucideIcons.calendar,
  .checkbox => LucideIcons.squareCheck,
  .file => LucideIcons.paperclip,
  .formula => LucideIcons.functionSquare,
  .link => LucideIcons.link,
  .button => LucideIcons.mousePointerClick,
  .agent => LucideIcons.bot,
  .id => LucideIcons.barcode,
};

class const FieldPanel({
  super.key,
  required final Future<void> Function(String name, BridgeFieldKind kind) onAdd,
  required final VoidCallback onClose,
  final NewId? ids,
}) extends StatefulWidget {
  static const _rowHeight = WsMetrics.rowMenu;
  static const _labelHeight = 22.0;

  static double get height =>
      2 * WsMetrics.space1 +
      _rowHeight +
      2 * WsMetrics.space1 +
      _labelHeight +
      (addableFields.length + 1) * _rowHeight;

  @override
  State<FieldPanel> createState() => _FieldPanelState();
}

class _FieldPanelState() extends State<FieldPanel> {
  final _name = TextEditingController();
  late final _focus = FocusNode(
    debugLabel: 'Field name',
    onKeyEvent: (_, event) => _picker.key(event),
  );
  var _kind = BridgeFieldKind.text;

  var _adding = false;
  var _numbering = false;

  List<BridgeFieldKind> get _kinds => [
    ...addableFields,
    if (widget.ids != null) .id,
  ];

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _add(BridgeFieldKind kind) async {
    if (kind == .id) return setState(() => _numbering = true);
    if (_adding) return;
    _adding = true;
    final name = _name.text.trim();
    try {
      await widget.onAdd(name.isEmpty ? fieldKindName(kind) : name, kind);
    } on Object catch (_) {
    } finally {
      _adding = false;
    }
  }

  Picker get _picker => Picker(
    count: _kinds.length,
    chosen: _kinds.indexOf(_kind),
    onChoose: (index) => setState(() => _kind = _kinds[index]),
    onTake: (index) => unawaited(_add(_kinds[index])),
    field: _name,
    onEscape: widget.onClose,
    width: 250,
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kinds = _kinds;
    if (widget.ids case final ids? when _numbering) {
      final name = _name.text.trim();
      return IdForm(
        id: ids,
        name: name.isEmpty ? fieldKindName(.id) : name,
        onKind: () {
          setState(() => _numbering = false);
          afterBuild(_focus.requestFocus);
        },
        onClose: widget.onClose,
      );
    }
    return KeyedSubtree(
      key: const Key('field panel'),
      child: _picker.menu(
        framed: true,
        (index, take) => MenuRow(
          icon: fieldKindIcon(kinds[index]),
          label: fieldKindName(kinds[index]),
          onTap: take,
        ),
        top: [
          MenuWidget(
            Container(
              height: FieldPanel._rowHeight,
              margin: const .all(WsMetrics.space1),
              padding: const .symmetric(horizontal: WsMetrics.space3),
              alignment: .centerLeft,
              decoration: roundedBox(
                ws.card,
                border: ws.focus,
                width: WsMetrics.focusWidth,
              ),
              child: TextField(
                controller: _name,
                focusNode: _focus,
                selectAllOnFocus: false,
                style: uiStyle(ws.text),
                decoration: .collapsed(
                  hintText: 'Field name',
                  hintStyle: TextStyle(color: ws.textFaint),
                ),
              ),
            ),
          ),
          const MenuHeading('Kind'),
        ],
      ),
    );
  }
}

class const FieldPanelPortal({
  super.key,
  required final OverlayPortalController panel,
  required final LayerLink plus,
  required final Rect? anchor,
  required final Future<void> Function(String name, BridgeFieldKind kind) onAdd,
  required final NewId? Function() ids,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => OverlayPortal.overlayChildLayoutBuilder(
    controller: panel,
    overlayChildBuilder: (context, info) {
      final at = anchor;
      if (at == null) return const SizedBox.shrink();
      const gap = WsMetrics.space1;
      final room = menuRoom(at, info.overlaySize, FieldPanel.height, gap: gap);
      final up = room.up;
      return Align(
        alignment: .topLeft,
        child: CompositedTransformFollower(
          link: plus,
          showWhenUnlinked: false,
          targetAnchor: up ? .topRight : .bottomRight,
          followerAnchor: up ? .bottomRight : .topRight,
          offset: Offset(0, up ? -gap : gap),
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: math.max(0, up ? room.above : room.below),
            ),
            child: TapRegion(
              groupId: panel,
              onTapOutside: (_) => panel.hide(),
              child: TextFieldTapRegion(
                child: FieldPanel(
                  onAdd: onAdd,
                  onClose: panel.hide,
                  ids: ids(),
                ),
              ),
            ),
          ),
        ),
      );
    },
    child: child,
  );
}

class const AddField({
  super.key,
  required final LayerLink plus,
  required final OverlayPortalController panel,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CompositedTransformTarget(
    link: plus,
    child: TapRegion(
      groupId: panel,
      child: Semantics(
        button: true,
        label: 'Add field',
        child: GestureDetector(
          key: const Key('add field'),
          behavior: .opaque,
          onTap: onTap,
          child: Center(
            child: Icon(
              LucideIcons.plus,
              size: 14,
              color: context.ws.textMuted,
            ),
          ),
        ),
      ),
    ),
  );
}
