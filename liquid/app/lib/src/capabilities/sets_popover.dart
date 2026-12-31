import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../entry_switch.dart';
import '../workspace/choice_anchor.dart';
import '../rust/api/capability_sets.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'catalog_changes.dart';
import 'catalog_dialogs.dart';
import '../owns.dart';

const _width = 324.0;
const _inset = 10.0;

class const SetsBar({
  super.key,
  required final CapabilitiesState caps,
  required final CapabilityItem item,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final sets = caps.tree.value?.setsWith(item.id) ?? const [];
    final (IconData icon, List<(String, bool)> line) = switch (item) {
      _ when item.liquid != null => (
        LucideIcons.layers,
        [('Always on', true), (', in every set and with No set', false)],
      ),
      _ when item.kind == .instruction => (
        LucideIcons.fileText,
        [
          (
            'For every agent and project on hosts that follow this Workspace.',
            false,
          ),
        ],
      ),
      _ when sets.isEmpty => (LucideIcons.layers, [('In no set', true)]),
      _ => (
        LucideIcons.layers,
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

class const SetsButton({
  super.key,
  required final CapabilitiesState caps,
  required final CapabilityItem item,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return QueryAnchor(
      height: null,
      width: _width,
      end: true,
      menu: (close) => _SetsPanel(
        caps: caps,
        item: item,
        onNew: () {
          close();
          unawaited(newSetAsked(context, caps));
        },
      ),
      anchor: (toggle, open) => Semantics(
        button: true,
        expanded: open,
        label: 'Sets: choose which include ${item.title}',
        onTap: toggle,
        child: ExcludeSemantics(
          child: InkWell(
            customBorder: const StadiumBorder(),
            hoverColor: ws.hover,
            focusColor: ws.hover,
            onTap: toggle,
            child: Container(
              height: WsMetrics.sizeButton,
              padding: const .symmetric(horizontal: _inset),
              decoration: ShapeDecoration(
                color: open ? ws.hover : null,
                shape: const StadiumBorder(),
              ),
              child: Row(
                mainAxisSize: .min,
                spacing: 6,
                children: [
                  Icon(
                    LucideIcons.layers,
                    size: WsMetrics.iconMd,
                    color: open ? ws.text : ws.textMuted,
                  ),
                  Text(
                    'Sets',
                    style: compactStyle(
                      open ? ws.text : ws.textMuted,
                      WsMetrics.fwMedium,
                    ),
                  ),
                  SmallIcon(
                    LucideIcons.chevronDown,
                    open ? ws.text : ws.textMuted,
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

class const _SetsPanel({
  required final CapabilitiesState caps,
  required final CapabilityItem item,
  required final VoidCallback onNew,
}) extends StatefulWidget {
  @override
  State<_SetsPanel> createState() => _SetsPanelState();
}

class _SetsPanelState() extends State<_SetsPanel> with Owns {
  final _nodes = <String, FocusNode>{};
  late final _scope = own(FocusScopeNode(debugLabel: 'Capability sets'));

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) (_nodes.values.firstOrNull ?? _scope).requestFocus();
    });
  }

  String _label(BridgeCapabilitySet set) =>
      '${widget.item.title} in ${set.name}';

  FocusNode _node(BridgeCapabilitySet set) =>
      _nodes.putIfAbsent(set.id, () => own(FocusNode(debugLabel: _label(set))));

  void _move(int by) {
    final nodes = _nodes.values.toList();
    if (nodes.isEmpty) return;
    final at = nodes.indexWhere((node) => node.hasFocus);
    nodes[(at + by) % nodes.length].requestFocus();
  }

  Widget _head(WsPalette ws, int on) => Padding(
    padding: const .symmetric(horizontal: _inset, vertical: 6),
    child: Row(
      children: [
        Expanded(
          child: OneLine(
            widget.item.title,
            compactStyle(ws.text, WsMetrics.fwSemibold),
          ),
        ),
        Text(switch (on) {
          0 => 'In no set',
          1 => 'In 1 set',
          _ => 'In $on sets',
        }, style: smallStyle(ws.textFaint)),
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
          const SingleActivator(.arrowDown): () => _move(1),
          const SingleActivator(.arrowUp): () => _move(-1),
        },
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: 'Capability sets that include ${item.title}',
          child: FloatingPanel(
            width: _width,
            padding: const .all(6),
            child: ValueListenableBuilder(
              valueListenable: widget.caps.tree,
              builder: (context, tree, _) {
                final sets = tree?.sets ?? const [];
                return Column(
                  mainAxisSize: .min,
                  crossAxisAlignment: .stretch,
                  children: [
                    _head(ws, tree?.setsWith(item.id).length ?? 0),
                    Flexible(
                      child: SingleChildScrollView(
                        child: Column(
                          children: [
                            for (final set in sets)
                              EntrySwitch(
                                key: ValueKey(set.id),
                                icon: LucideIcons.layers,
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
                        alignment: .centerStart,
                        child: GhostButton(
                          label: 'New capability set…',
                          onPressed: widget.onNew,
                        ),
                      ),
                    Divider(height: 11, thickness: 1, color: ws.border),
                    Padding(
                      padding: const .fromLTRB(_inset, 2, _inset, 6),
                      child: Text(
                        _offMeans,
                        style: captionStyle(ws.textFaint, line: 17),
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

  String get _offMeans => widget.item.kind == .mcpServer
      ? 'Off: ${widget.item.title} doesn’t start in that set’s threads, '
            'unless someone turns it on for one thread.'
      : 'Off: ${widget.item.title} is hidden in that set’s threads, unless '
            'someone turns it on for one thread.';
}
