import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';

Future<BridgeAppEntry?> pickApp(BuildContext context, WorkspaceState state) =>
    showDialog<BridgeAppEntry>(
      context: context,
      barrierColor: context.ws.scrim,
      builder: (_) => _ChooseApp(apps: state.apps.value),
    );

class _ChooseApp extends StatefulWidget {
  const _ChooseApp({required this.apps});

  final List<BridgeAppEntry> apps;

  @override
  State<_ChooseApp> createState() => _ChooseAppState();
}

class _ChooseAppState extends State<_ChooseApp> {
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final typed = _query.trim().toLowerCase();
    final found = [
      for (final app in widget.apps)
        if ((app.name.isEmpty ? untitled : app.name).toLowerCase().contains(
          typed,
        ))
          app,
    ];
    return CallbackShortcuts(
      bindings: {escapeKey: () => Navigator.of(context).pop()},
      child: Dialog(
        key: const Key('app picker'),
        backgroundColor: ws.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360),
          child: Padding(
            padding: const EdgeInsets.all(WsMetrics.space2),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    child: ChoiceList(
                      count: found.length,
                      headings: {if (found.isNotEmpty) 0: 'Existing'},
                      header: Padding(
                        padding: const EdgeInsets.only(
                          bottom: WsMetrics.space2,
                        ),
                        child: TextField(
                          key: const Key('app search'),
                          autofocus: true,
                          onChanged: (text) => setState(() => _query = text),
                          style: const TextStyle(fontSize: WsMetrics.fsCompact),
                          decoration: InputDecoration(
                            isDense: true,
                            hintText: 'Search Apps',
                            prefixIcon: Icon(
                              LucideIcons.search,
                              size: WsMetrics.iconSm,
                              color: ws.textFaint,
                            ),
                            prefixIconConstraints: const BoxConstraints(
                              minWidth: 28,
                            ),
                            border: OutlineInputBorder(
                              borderRadius: BorderRadius.circular(
                                WsMetrics.radiusMd,
                              ),
                            ),
                          ),
                        ),
                      ),
                      onChoose: (index) =>
                          Navigator.of(context).pop(found[index]),
                      itemBuilder: (context, index, _) =>
                          _AppRow(app: found[index]),
                    ),
                  ),
                ),
                if (found.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(WsMetrics.space2),
                    child: Text(
                      widget.apps.isEmpty ? 'No Apps yet' : 'No results',
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textFaint,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _AppRow extends StatelessWidget {
  const _AppRow({required this.app});

  final BridgeAppEntry app;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final label = app.name.isEmpty ? untitled : app.name;
    return MergeSemantics(
      child: Semantics(
        key: Key('app ${app.id}'),
        label: label,
        button: true,
        child: Row(
          children: [
            Icon(
              LucideIcons.appWindow,
              size: WsMetrics.iconSm,
              color: ws.textFaint,
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
