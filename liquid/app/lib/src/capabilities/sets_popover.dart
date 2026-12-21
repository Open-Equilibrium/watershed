import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../entry_switch.dart';
import '../menu.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/capability_sets.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'catalog_changes.dart';
import 'catalog_dialogs.dart';
import 'glyphs.dart';

const _width = 324.0;
const _inset = 10.0;

class SetsBar extends StatelessWidget {
  const SetsBar({super.key, required this.caps, required this.item});

  final CapabilitiesState caps;
  final CapabilityItem item;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final sets = caps.tree.value?.setsWith(item.id) ?? const [];
    final (IconData icon, List<(String, bool)> line) = switch (item) {
      _ when item.liquid != null => (
        CapabilityGlyphs.set,
        [('Always on', true), (', in every set and with No set', false)],
      ),
      _ when item.kind == BridgeCapabilityKind.instruction => (
        LucideIcons.fileText,
        [
          (
            'For every agent and project on hosts that follow this Workspace.',
            false,
          ),
        ],
      ),
      _ when sets.isEmpty => (CapabilityGlyphs.set, [('In no set', true)]),
      _ => (
        CapabilityGlyphs.set,
        [
          ('In sets: ', false),
          ...strongNames([for (final set in sets) set.name]),
        ],
      ),
    };
    return AreaBar(
      leading: Icon(icon, size: WsMetrics.iconMd, color: ws.textFaint),
      line: line,
      action: item.inSets ? SetsButton(caps: caps, item: item) : null,
    );
  }
}

class SetsButton extends StatefulWidget {
  const SetsButton({super.key, required this.caps, required this.item});

  final CapabilitiesState caps;
  final CapabilityItem item;

  @override
  State<SetsButton> createState() => _SetsButtonState();
}

class _SetsButtonState extends State<SetsButton> {
  final _popover = OverlayPortalController();
  final _trigger = FocusNode(debugLabel: 'Sets');

  @override
  void dispose() {
    _trigger.dispose();
    super.dispose();
  }

  void _flip() {
    if (_popover.isShowing) return _close();
    setState(_popover.show);
  }

  void _close() {
    setState(_popover.hide);
    _trigger.requestFocus();
  }

  void _new() {
    _close();
    unawaited(newSetAsked(context, widget.caps));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final open = _popover.isShowing;
    return AnchoredMenu(
      controller: _popover,
      end: true,
      width: _width,
      gap: WsMetrics.space3,
      onTapOutside: (_) => _close(),
      menu: (_) => CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _close},
        child: _SetsPanel(caps: widget.caps, item: widget.item, onNew: _new),
      ),
      child: Semantics(
        button: true,
        expanded: open,
        label: 'Sets: choose which include ${widget.item.title}',
        onTap: _flip,
        child: ExcludeSemantics(
          child: InkWell(
            focusNode: _trigger,
            customBorder: const StadiumBorder(),
            hoverColor: ws.hover,
            focusColor: ws.hover,
            onTap: _flip,
            child: Container(
              height: WsMetrics.sizeButton,
              padding: const EdgeInsets.symmetric(horizontal: _inset),
              decoration: ShapeDecoration(
                color: open ? ws.hover : null,
                shape: const StadiumBorder(),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: 6,
                children: [
                  Icon(
                    CapabilityGlyphs.set,
                    size: WsMetrics.iconMd,
                    color: open ? ws.text : ws.textMuted,
                  ),
                  Text(
                    'Sets',
                    style: TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      fontWeight: WsMetrics.fwMedium,
                      color: open ? ws.text : ws.textMuted,
                    ),
                  ),
                  Icon(
                    LucideIcons.chevronDown,
                    size: WsMetrics.iconSm,
                    color: open ? ws.text : ws.textMuted,
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _SetsPanel extends StatefulWidget {
  const _SetsPanel({
    required this.caps,
    required this.item,
    required this.onNew,
  });

  final CapabilitiesState caps;
  final CapabilityItem item;
  final VoidCallback onNew;

  @override
  State<_SetsPanel> createState() => _SetsPanelState();
}

class _SetsPanelState extends State<_SetsPanel> {
  final _nodes = <String, FocusNode>{};
  final _scope = FocusScopeNode(debugLabel: 'Capability sets');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) (_nodes.values.firstOrNull ?? _scope).requestFocus();
    });
  }

  @override
  void dispose() {
    for (final node in _nodes.values) {
      node.dispose();
    }
    _scope.dispose();
    super.dispose();
  }

  String _label(BridgeCapabilitySet set) =>
      '${widget.item.title} in ${set.name}';

  FocusNode _node(BridgeCapabilitySet set) =>
      _nodes.putIfAbsent(set.id, () => FocusNode(debugLabel: _label(set)));

  void _move(int by) {
    final nodes = _nodes.values.toList();
    if (nodes.isEmpty) return;
    final at = nodes.indexWhere((node) => node.hasFocus);
    nodes[(at + by) % nodes.length].requestFocus();
  }

  Widget _head(WsPalette ws, int on) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: _inset, vertical: 6),
    child: Row(
      children: [
        Expanded(
          child: Text(
            widget.item.title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwSemibold,
              color: ws.text,
            ),
          ),
        ),
        Text(switch (on) {
          0 => 'In no set',
          1 => 'In 1 set',
          _ => 'In $on sets',
        }, style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint)),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final item = widget.item;
    return FocusScope(
      node: _scope,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1),
          const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1),
        },
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: 'Capability sets that include ${item.title}',
          child: FloatingPanel(
            width: _width,
            padding: const EdgeInsets.all(6),
            child: ValueListenableBuilder(
              valueListenable: widget.caps.tree,
              builder: (context, tree, _) {
                final sets = tree?.sets ?? const [];
                return Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _head(ws, tree?.setsWith(item.id).length ?? 0),
                    Flexible(
                      child: SingleChildScrollView(
                        child: Column(
                          children: [
                            for (final set in sets)
                              EntrySwitch(
                                key: ValueKey(set.id),
                                icon: CapabilityGlyphs.set,
                                name: set.name,
                                label: _label(set),
                                on: set.holds(item.id),
                                focusNode: _node(set),
                                inset: _inset,
                                onChanged: (on) => unawaited(
                                  widget.caps.switchInSet(set, item.id, on),
                                ),
                              ),
                          ],
                        ),
                      ),
                    ),
                    if (sets.isEmpty)
                      Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: GhostButton(
                          label: 'New capability set…',
                          onPressed: widget.onNew,
                        ),
                      ),
                    Divider(height: 11, thickness: 1, color: ws.border),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(_inset, 2, _inset, 6),
                      child: Text(
                        _offMeans,
                        style: TextStyle(
                          fontSize: WsMetrics.fsSmall,
                          height: 17 / WsMetrics.fsSmall,
                          color: ws.textFaint,
                        ),
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }

  String get _offMeans => widget.item.kind == BridgeCapabilityKind.mcpServer
      ? 'Off: ${widget.item.title} doesn’t start in that set’s threads, '
            'unless someone turns it on for one thread.'
      : 'Off: ${widget.item.title} is hidden in that set’s threads, unless '
            'someone turns it on for one thread.';
}
