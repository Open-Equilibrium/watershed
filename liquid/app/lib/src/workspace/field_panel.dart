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

String fieldKindName(BridgeFieldKind kind) => switch (kind) {
  BridgeFieldKind.text => 'Text',
  BridgeFieldKind.number => 'Number',
  BridgeFieldKind.select => 'Select',
  BridgeFieldKind.date => 'Date',
  BridgeFieldKind.checkbox => 'Checkbox',
  BridgeFieldKind.file => 'File',
  BridgeFieldKind.formula => 'Formula',
  BridgeFieldKind.button => 'Button',
  BridgeFieldKind.link => 'Link',
  BridgeFieldKind.id => 'ID',
};

IconData fieldKindIcon(BridgeFieldKind kind) => switch (kind) {
  BridgeFieldKind.text => LucideIcons.text,
  BridgeFieldKind.number => LucideIcons.hash,
  BridgeFieldKind.select => LucideIcons.circleChevronDown,
  BridgeFieldKind.date => LucideIcons.calendar,
  BridgeFieldKind.checkbox => LucideIcons.squareCheck,
  BridgeFieldKind.file => LucideIcons.paperclip,
  BridgeFieldKind.formula => LucideIcons.functionSquare,
  BridgeFieldKind.link => LucideIcons.link,
  BridgeFieldKind.button => LucideIcons.mousePointerClick,
  BridgeFieldKind.id => LucideIcons.barcode,
};

class FieldPanel extends StatefulWidget {
  const FieldPanel({
    super.key,
    required this.onAdd,
    required this.onClose,
    this.ids,
  });

  static const _rowHeight = WsMetrics.rowMenu;
  static const _labelHeight = 22.0;

  static double get height =>
      2 * WsMetrics.space1 +
      _rowHeight +
      2 * WsMetrics.space1 +
      _labelHeight +
      BridgeFieldKind.values.length * _rowHeight;

  final Future<void> Function(String name, BridgeFieldKind kind) onAdd;
  final VoidCallback onClose;
  final IdOffer? ids;

  @override
  State<FieldPanel> createState() => _FieldPanelState();
}

class _FieldPanelState extends State<FieldPanel> {
  final _name = TextEditingController();
  late final _focus = FocusNode(
    debugLabel: 'Field name',
    onKeyEvent: (_, event) => _picker.key(event),
  );
  var _kind = BridgeFieldKind.text;

  var _adding = false;
  var _numbering = false;

  List<BridgeFieldKind> get _kinds => [
    for (final kind in BridgeFieldKind.values)
      if (kind != BridgeFieldKind.id || widget.ids != null) kind,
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
    if (kind == BridgeFieldKind.id) return setState(() => _numbering = true);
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
        offer: ids,
        name: name.isEmpty ? fieldKindName(BridgeFieldKind.id) : name,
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
              margin: const EdgeInsets.all(WsMetrics.space1),
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              alignment: Alignment.centerLeft,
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
                decoration: InputDecoration.collapsed(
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

class FieldPanelPortal extends StatelessWidget {
  const FieldPanelPortal({
    super.key,
    required this.panel,
    required this.plus,
    required this.anchor,
    required this.onAdd,
    required this.ids,
    required this.child,
  });

  final OverlayPortalController panel;
  final LayerLink plus;
  final Rect? anchor;

  final Future<void> Function(String name, BridgeFieldKind kind) onAdd;
  final IdOffer? Function() ids;

  final Widget child;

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
        alignment: Alignment.topLeft,
        child: CompositedTransformFollower(
          link: plus,
          showWhenUnlinked: false,
          targetAnchor: up ? Alignment.topRight : Alignment.bottomRight,
          followerAnchor: up ? Alignment.bottomRight : Alignment.topRight,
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

class AddField extends StatelessWidget {
  const AddField({
    super.key,
    required this.plus,
    required this.panel,
    required this.onTap,
  });

  final LayerLink plus;
  final OverlayPortalController panel;
  final VoidCallback onTap;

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
          behavior: HitTestBehavior.opaque,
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
