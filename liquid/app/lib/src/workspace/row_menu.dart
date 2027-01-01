import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _handleWidth = 50.0;

class const RowHandle({
  super.key,
  required final double height,
  required final Widget? box,
  required final ValueChanged<bool> onInsert,
  required final LayerLink menu,
  required final bool menuOpen,
  required final VoidCallback onMenu,
  required final String row,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget button(
      Key key,
      String label,
      IconData icon,
      VoidCallback onTap, {
      double width = 14,
      bool? on,
    }) => TapButton(
      key: key,
      label: label,
      expanded: on,
      focusable: false,
      onTap: onTap,
      child: Container(
        width: width,
        height: 24,
        alignment: .center,
        decoration: roundedBox(on ?? false ? ws.hover : null),
        child: Icon(
          icon,
          size: 14,
          color: on ?? false ? ws.textMuted : ws.textFaint,
        ),
      ),
    );
    return Container(
      key: const Key('row handle'),
      width: _handleWidth,
      height: height,
      padding: const .only(right: WsMetrics.space1),
      alignment: .centerRight,
      color: Colors.transparent,
      child: Row(
        mainAxisSize: .min,
        children: [
          button(
            const Key('insert row'),
            'Insert below',
            LucideIcons.plus,
            () => onInsert(HardwareKeyboard.instance.isAltPressed),
          ),
          CompositedTransformTarget(
            link: menu,
            child: Draggable<String>(
              data: row,
              feedback: Material(
                color: Colors.transparent,
                child: FloatingPanel(
                  width: 20,
                  constraints: const .tightFor(height: 24),
                  child: Center(
                    child: Icon(
                      LucideIcons.gripVertical,
                      size: 14,
                      color: ws.textMuted,
                    ),
                  ),
                ),
              ),
              child: button(
                const Key('row menu button'),
                'Row menu',
                LucideIcons.gripVertical,
                onMenu,
                width: 12,
                on: menuOpen,
              ),
            ),
          ),
          ?box,
        ],
      ),
    );
  }
}

MenuRow moveToRow(VoidCallback onTap) => MenuRow(
  key: const Key('move row'),
  icon: LucideIcons.arrowRightLeft,
  label: 'Move to…',
  onTap: onTap,
);

class const TableRowMenu({
  super.key,
  required final void Function({bool aside}) onOpen,
  required final ValueChanged<bool> onInsert,
  required final VoidCallback onMove,
  required final VoidCallback onDelete,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const Keys(.escape).activator: onClose},
    child: Menu(
      key: const Key('row menu'),
      width: 200,
      entries: [
        MenuRow(icon: LucideIcons.maximize2, label: 'Open', onTap: onOpen),
        MenuRow(
          icon: LucideIcons.plus,
          label: 'Open in new tab',
          onTap: () => onOpen(aside: true),
        ),
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.arrowUp,
          label: 'Insert above',
          onTap: () => onInsert(true),
        ),
        MenuRow(
          icon: LucideIcons.arrowDown,
          label: 'Insert below',
          onTap: () => onInsert(false),
        ),
        const MenuDivider(),
        moveToRow(onMove),
        MenuRow(
          icon: LucideIcons.trash,
          label: 'Delete row',
          danger: true,
          onTap: onDelete,
        ),
      ],
    ),
  );
}

class const HoverRegion({
  super.key,
  required final void Function(bool hovered, Object region) onHover,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<HoverRegion> createState() => _HoverRegionState();
}

class _HoverRegionState() extends State<HoverRegion> {
  var _hovered = false;

  void _hover(bool hovered) {
    _hovered = hovered;
    widget.onHover(hovered, this);
  }

  @override
  void dispose() {
    if (_hovered) scheduleMicrotask(() => widget.onHover(false, this));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => _hover(true),
    onExit: (_) => _hover(false),
    child: widget.child,
  );
}

class RowHandles({
  required final int? Function(String row) indexOf,
  required final Future<String?> Function(int index) idAt,
  required final Future<void> Function(String? after) insert,
  required final Future<void> Function(String row) move,
  required final Future<void> Function(String row) remove,
  required final void Function(String row, {bool aside}) open,
  required final void Function(String row) select,
  required final Widget? Function(String row) box,
}) extends ChangeNotifier {
  final handle = OverlayPortalController();
  final handleAnchor = LayerLink();
  final menu = OverlayPortalController();
  final menuAnchor = LayerLink();

  String? handleRow;
  String? menuRow;

  int? _menuAt;

  String? _pointerRow;
  Object? _rowRegion;
  Object? _handleRegion;

  var _disposed = false;

  void _show() {
    final show =
        handleRow != null &&
        (_pointerRow == handleRow || _handleRegion != null || menuRow != null);
    if (show != handle.isShowing) show ? handle.show() : handle.hide();
  }

  void _changed() {
    _show();
    notifyListeners();
  }

  void hoverRow(String row, bool hovered, Object region) {
    if (_disposed) return;
    if (hovered) {
      _pointerRow = row;
      _rowRegion = region;
    } else if (_rowRegion == region) {
      _pointerRow = null;
      _rowRegion = null;
    }
    if (menuRow == null && _pointerRow != null) handleRow = _pointerRow;
    _changed();
  }

  void hoverHandle(bool hovered, Object region) {
    if (_disposed) return;
    if (hovered) {
      _handleRegion = region;
    } else if (_handleRegion == region) {
      _handleRegion = null;
    }
    _changed();
  }

  void toggleMenu() {
    if (HardwareKeyboard.instance.isShiftPressed) {
      closeMenu();
      if (handleRow case final row?) select(row);
      return;
    }
    if (menuRow != null) return closeMenu();
    menuRow = handleRow;
    _menuAt = handleRow == null ? null : indexOf(handleRow!);
    menu.show();
    notifyListeners();
  }

  void closeMenu() {
    if (menuRow == null) return;
    menuRow = null;
    handleRow = _pointerRow ?? handleRow;
    menu.hide();
    _changed();
  }

  void read() {
    if (menuRow case final row? when indexOf(row) != _menuAt) {
      menuRow = null;
      handleRow = _pointerRow ?? handleRow;
      menu.hide();
    }
    if (_pointerRow case final row? when indexOf(row) == null) {
      _pointerRow = null;
      _rowRegion = null;
    }
    if (handleRow case final row? when indexOf(row) == null) {
      handleRow = _pointerRow;
      menuRow = null;
      menu.hide();
    }
    _show();
  }

  Future<void> insertNext(String? row, {required bool above}) async {
    closeMenu();
    final index = row == null ? null : indexOf(row);
    if (index == null) return;
    var after = row;
    if (above) {
      after = index == 0 ? null : await idAt(index - 1);
      if (index > 0 && after == null) return;
    }
    if (!_disposed) await insert(after);
  }

  void openRow({bool aside = false}) {
    final row = menuRow;
    closeMenu();
    if (row != null) open(row, aside: aside);
  }

  void _take(Future<void> Function(String row) act) {
    final row = menuRow;
    closeMenu();
    if (row != null) unawaited(act(row));
  }

  Widget handleView(BuildContext context) {
    final row = handleRow;
    if (row == null) return const SizedBox.shrink();
    return Align(
      alignment: .topLeft,
      child: CompositedTransformFollower(
        link: handleAnchor,
        showWhenUnlinked: false,
        followerAnchor: .topRight,
        child: MouseRegion(
          opaque: false,
          child: HoverRegion(
            onHover: hoverHandle,
            child: TapRegion(
              groupId: menu,
              child: RowHandle(
                height: WsMetrics.rowTable,
                box: box(row),
                onInsert: (above) => unawaited(insertNext(row, above: above)),
                menu: menuAnchor,
                menuOpen: menuRow != null,
                onMenu: toggleMenu,
                row: row,
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget menuView(BuildContext context) {
    if (menuRow == null) return const SizedBox.shrink();
    return Align(
      alignment: .topLeft,
      child: CompositedTransformFollower(
        link: menuAnchor,
        showWhenUnlinked: false,
        targetAnchor: .bottomLeft,
        offset: const Offset(0, WsMetrics.space1),
        child: TapRegion(
          groupId: menu,
          onTapOutside: (_) => closeMenu(),
          child: TableRowMenu(
            onOpen: openRow,
            onInsert: (above) => unawaited(insertNext(menuRow, above: above)),
            onMove: () => _take(move),
            onDelete: () => _take(remove),
            onClose: closeMenu,
          ),
        ),
      ),
    );
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
