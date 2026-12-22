import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../listening.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'panel_tabs.dart';
import 'tabs/sliding_tabs.dart';

typedef PanelOffer = ({
  PanelKind kind,
  VoidCallback open,
  String? missing,
  String? unavailable,
  List<({String name, VoidCallback open})> profiles,
});

class RightPanel extends StatefulWidget {
  const RightPanel({
    super.key,
    required this.tabs,
    required this.all,
    required this.active,
    required this.look,
    required this.offers,
    required this.onSelect,
    required this.onClose,
    required this.entries,
    required this.focus,
    required this.settings,
    required this.adding,
    required this.picked,
    required this.child,
  });

  static const double defaultWidth = 540;

  static const double minWidth = 360;

  static const double chatMinWidth = 360;

  static double maxWidthOf(double viewport, double container) =>
      math.max(minWidth, math.min(viewport * 0.7, container - chatMinWidth));

  final PanelTabs tabs;
  final List<PanelTab> all;
  final PanelTab? active;
  final SlidingTab Function(PanelTab tab) look;
  final List<PanelOffer> offers;
  final ValueChanged<String> onSelect;
  final ValueChanged<List<String>> onClose;
  final List<MenuRow> Function(PanelTab tab, ValueChanged<VoidCallback> choose)
  entries;
  final FocusNode focus;
  final DiffSettingsController settings;
  final Listenable adding;
  final ValueNotifier<Set<String>> picked;
  final Widget child;

  @override
  State<RightPanel> createState() => _RightPanelState();
}

class _RightPanelState extends State<RightPanel> with Listening {
  final _addMenu = OverlayPortalController();
  int? _marked;

  bool get _launches => widget.active == null;

  @override
  void initState() {
    super.initState();
    listen(widget.adding, _addMenu.show);
  }

  @override
  void didUpdateWidget(RightPanel old) {
    super.didUpdateWidget(old);
    if (!_launches) _marked = null;
  }

  void _dragBy(double dx) {
    final box = context.findRenderObject()! as RenderBox;
    final settings = widget.settings;
    settings.value = settings.value.copyWith(width: box.size.width - dx);
  }

  void _dragEnded() => WidgetsBinding.instance.addPostFrameCallback((_) {
    final settings = widget.settings;
    if (!mounted || settings.value.width == null) return;
    final box = context.findRenderObject()! as RenderBox;
    unawaited(settings.change(settings.value.copyWith(width: box.size.width)));
  });

  void _select(String id) {
    final keys = HardwareKeyboard.instance;
    final ids = [for (final tab in widget.all) tab.id];
    final from = ids.indexOf(widget.active?.id ?? '');
    final to = ids.indexOf(id);
    if (keys.isShiftPressed && from >= 0 && from != to) {
      widget.picked.value = {
        ...ids.sublist(math.min(from, to), math.max(from, to) + 1),
      };
      return;
    }
    widget.picked.value = const {};
    widget.onSelect(id);
  }

  void _close(String id) => widget.onClose(
    widget.picked.value.contains(id) ? [...widget.picked.value] : [id],
  );

  Future<void> _menu(String id, Offset at) async {
    final tab = widget.tabs.of(id);
    if (tab == null) return;
    final ids = [for (final tab in widget.all) tab.id];
    final after = ids.sublist(ids.indexOf(id) + 1);
    final picked = widget.picked.value.contains(id);
    final chosen = await showContextMenu<VoidCallback>(context, at, (choose) {
      final own = widget.entries(tab, choose);
      return [
        ...own,
        if (own.isNotEmpty) const MenuDivider(),
        MenuRow(
          label: picked ? 'Close selected tabs' : 'Close',
          detail: Keymap.of(context).label(Command.closeTab),
          onTap: () => choose(() => _close(id)),
        ),
        MenuRow(
          label: 'Close others',
          disabledReason: 'This is the only tab.',
          onTap: ids.length < 2
              ? null
              : () => choose(() => widget.onClose([...ids]..remove(id))),
        ),
        MenuRow(
          label: 'Close to the right',
          disabledReason: 'This is the last tab.',
          onTap: after.isEmpty
              ? null
              : () => choose(() => widget.onClose(after)),
        ),
        MenuRow(
          label: 'Close all',
          onTap: () => choose(() => widget.onClose(ids)),
        ),
      ];
    });
    chosen?.call();
  }

  List<PanelOffer> get _open => [
    for (final offer in widget.offers)
      if (offer.missing == null) offer,
  ];

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    if (!_launches ||
        event is KeyUpEvent ||
        !node.hasPrimaryFocus ||
        keys.isMetaPressed ||
        keys.isControlPressed ||
        keys.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final open = _open;
    final key = event.logicalKey;
    final by = switch (key) {
      LogicalKeyboardKey.arrowDown || LogicalKeyboardKey.arrowRight => 1,
      LogicalKeyboardKey.arrowUp || LogicalKeyboardKey.arrowLeft => -1,
      _ => 0,
    };
    if (by != 0 && open.isNotEmpty) {
      final from = _marked ?? (by > 0 ? -1 : 0);
      setState(() => _marked = (from + by) % open.length);
      return KeyEventResult.handled;
    }
    final chosen = key == LogicalKeyboardKey.enter
        ? open.elementAtOrNull(_marked ?? open.length)
        : open
              .where((it) => it.kind.letter == key.keyLabel.toUpperCase())
              .firstOrNull;
    if (chosen == null) return KeyEventResult.ignored;
    chosen.open();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Focus(
      focusNode: widget.focus,
      skipTraversal: true,
      onKeyEvent: _key,
      child: Listener(
        onPointerDown: (_) {
          if (!widget.focus.hasFocus) widget.focus.requestFocus();
        },
        child: Stack(
          fit: StackFit.expand,
          children: [
            DecoratedBox(
              key: const Key('right panel'),
              decoration: BoxDecoration(
                border: Border(left: BorderSide(color: ws.border)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  _strip(ws),
                  Expanded(child: _launches ? _launcher(ws) : widget.child),
                ],
              ),
            ),
            if (!widget.tabs.maximized)
              Positioned(
                left: 0,
                top: 0,
                bottom: 0,
                width: 8,
                child: MouseRegion(
                  cursor: SystemMouseCursors.resizeColumn,
                  child: GestureDetector(
                    key: const Key('panel resize'),
                    behavior: HitTestBehavior.opaque,
                    onHorizontalDragUpdate: (details) =>
                        _dragBy(details.delta.dx),
                    onHorizontalDragEnd: (_) => _dragEnded(),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _strip(WsPalette ws) => Container(
    height: _stripHeight,
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
    decoration: ruledBox(ws),
    child: Row(
      children: [
        Expanded(
          child: ValueListenableBuilder(
            valueListenable: widget.picked,
            builder: (context, picked, _) => SlidingTabs<String>(
              all: [for (final tab in widget.all) tab.id],
              selected: widget.active?.id,
              picked: picked,
              height: _stripHeight,
              minWidth: 96,
              maxWidth: 160,
              look: (id) => widget.look(widget.tabs.of(id)!),
              onSelect: _select,
              onClose: _close,
              onMove: (id, to) => widget.tabs.move(id, to, picked),
              onKeep: (id) {
                if (widget.tabs.of(id) case final FilePanelTab tab) {
                  widget.tabs.keep(tab.path);
                }
              },
              onMenu: (id, at) => unawaited(_menu(id, at)),
              trailing: _add(),
            ),
          ),
        ),
        LiquidIconButton(
          icon: widget.tabs.maximized
              ? LucideIcons.minimize2
              : LucideIcons.maximize2,
          tooltip: widget.tabs.maximized
              ? 'Restore panel size'
              : 'Maximize panel',
          onPressed: () => widget.tabs.maximize(!widget.tabs.maximized),
        ),
      ],
    ),
  );

  Widget _add() => MenuButton<VoidCallback>(
    key: const Key('add panel surface'),
    icon: LucideIcons.plus,
    tooltip: Command.addPanelSurface.label,
    controller: _addMenu,
    end: true,
    entries: (choose) => [
      for (final offer in widget.offers)
        if (offer.profiles.isNotEmpty)
          MenuRow.submenu(
            key: Key('add ${offer.kind.label}'),
            label: offer.kind.label,
            icon: offer.kind.icon,
            detail: offer.kind.letter,
            onTap: () => choose(offer.open),
            submenuLabel: _inProfile,
            submenu: [
              for (final (:name, :open) in offer.profiles)
                MenuRow(label: name, onTap: () => choose(open)),
            ],
          )
        else
          MenuRow(
            key: Key('add ${offer.kind.label}'),
            label: offer.kind.label,
            icon: offer.kind.icon,
            detail: offer.kind.letter,
            disabledReason: offer.unavailable,
            onTap: offer.missing == null ? () => choose(offer.open) : null,
          ),
    ],
    onSelected: (open) => open(),
  );

  Widget _launcher(WsPalette ws) {
    final open = _open;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(WsMetrics.space6),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 320),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Padding(
                padding: const EdgeInsets.only(bottom: WsMetrics.space4),
                child: Text(
                  'Open a surface',
                  textAlign: TextAlign.center,
                  style: compactStyle(ws.text, WsMetrics.fwMedium),
                ),
              ),
              for (final offer in widget.offers)
                _row(ws, offer, marked: open.indexOf(offer) == _marked),
            ],
          ),
        ),
      ),
    );
  }

  Widget _row(WsPalette ws, PanelOffer offer, {required bool marked}) {
    final enabled = offer.missing == null;
    final color = enabled ? ws.text : ws.textDisabled;
    final row = ChromeButton(
      key: Key('open ${offer.kind.label}'),
      label: offer.kind.label,
      tooltip: offer.missing,
      cursor: enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
      onPressed: enabled ? offer.open : () {},
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: const RoundedRectangleBorder(
          borderRadius: BorderRadius.all(Radius.circular(WsMetrics.radius)),
        ),
        child: Container(
          height: WsMetrics.rowMenu,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          decoration: roundedBox(
            enabled && (hovered || marked) ? ws.hover : null,
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(offer.kind.icon, size: WsMetrics.iconMd, color: color),
              Expanded(
                child: Text(offer.kind.label, style: compactStyle(color)),
              ),
              Text(offer.kind.letter, style: smallStyle(ws.textFaint)),
            ],
          ),
        ),
      ),
    );
    if (offer.profiles.isEmpty) return row;
    return Stack(
      alignment: Alignment.centerRight,
      children: [
        row,
        Positioned(
          right: WsMetrics.space6,
          child: MenuButton<VoidCallback>(
            key: const Key('open Browser in a profile'),
            icon: LucideIcons.chevronDown,
            tooltip: _inProfile,
            end: true,
            width: 224,
            entries: (choose) => [
              for (final (:name, :open) in offer.profiles)
                MenuRow(label: name, onTap: () => choose(open)),
            ],
            onSelected: (open) => open(),
          ),
        ),
      ],
    );
  }
}

const _stripHeight = 40.0;
const _inProfile = 'Open browser in a profile';
