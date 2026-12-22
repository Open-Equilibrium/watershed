import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';

Future<void> showAppConnections(
  BuildContext context,
  WorkspaceState state,
  BridgeAppEntry app,
) => showDialog<void>(
  context: context,
  builder: (_) => _AppConnectionsDialog(state: state, app: app),
);

class _AppConnectionsDialog extends StatefulWidget {
  const _AppConnectionsDialog({required this.state, required this.app});

  final WorkspaceState state;
  final BridgeAppEntry app;

  @override
  State<_AppConnectionsDialog> createState() => _AppConnectionsDialogState();
}

class _AppConnectionsDialogState extends State<_AppConnectionsDialog> {
  late Future<BridgeApp> _summary = widget.state.appSummary(widget.app);

  void _write(BridgeMutation change) => unawaited(
    widget.state.apply(change).then<void>((_) {
      if (mounted) {
        setState(() {
          _summary = widget.state.appSummary(widget.app, fresh: true);
        });
      }
    }, onError: (Object _) {}),
  );

  BridgeMutation _change(
    BridgeMutationKind kind,
    String alias, {
    String? table,
  }) => mutation(
    kind,
    page: widget.app.page,
    block: widget.app.id,
    text: alias,
    table: table,
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ActionDialog(
      title: 'Connections',
      dismiss: 'Done',
      actions: const [],
      children: [
        FutureBuilder<BridgeApp>(
          future: _summary,
          builder: (context, snapshot) {
            final summary = snapshot.data;
            if (summary == null) {
              return Text(
                snapshot.hasError
                    ? 'Liquid could not read the connections of this App.'
                    : 'Loading…',
                style: TextStyle(color: ws.textMuted),
              );
            }
            if (summary.connections.isEmpty) {
              return Text(
                'No connections yet',
                style: TextStyle(color: ws.textMuted),
              );
            }
            return ListenableBuilder(
              listenable: widget.state.tables,
              builder: (context, _) => Column(
                children: [
                  for (final connection in summary.connections)
                    _ConnectionRow(
                      connection: connection,
                      tables: widget.state.templates.offered(
                        widget.state.tables.value,
                        page: widget.app.page,
                      ),
                      onBind: (table) => _write(
                        _change(
                          BridgeMutationKind.bindAppConnection,
                          connection.alias,
                          table: table,
                        ),
                      ),
                      onUnbind: () => _write(
                        _change(
                          BridgeMutationKind.unbindAppConnection,
                          connection.alias,
                        ),
                      ),
                    ),
                ],
              ),
            );
          },
        ),
      ],
    );
  }
}

class _ConnectionRow extends StatelessWidget {
  const _ConnectionRow({
    required this.connection,
    required this.tables,
    required this.onBind,
    required this.onUnbind,
  });

  final BridgeAppConnection connection;
  final List<BridgeTable> tables;
  final ValueChanged<String> onBind;
  final VoidCallback onUnbind;

  String _name(BridgeTable table) => table.name.isEmpty ? untitled : table.name;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final bound = connection.table;
    final current = bound == null
        ? null
        : tables.where((table) => table.id == bound).firstOrNull;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
      child: Row(
        children: [
          SizedBox(
            width: WsMetrics.widthConnection,
            child: Text(
              connection.alias,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          Expanded(
            child: MenuButton<String>(
              key: Key('connect ${connection.alias}'),
              width: 220,
              onSelected: onBind,
              entries: (choose) => [
                for (final table in tables)
                  MenuRow(
                    label: _name(table),
                    icon: LucideIcons.table,
                    checked: table.id == bound,
                    onTap: () => choose(table.id),
                  ),
              ],
              child: Text(
                bound == null
                    ? 'Not connected'
                    : current == null
                    ? 'a deleted Table'
                    : _name(current),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: bound == null ? ws.textFaint : ws.text),
              ),
            ),
          ),
          if (bound != null)
            GhostButton(
              key: Key('disconnect ${connection.alias}'),
              label: 'Remove',
              onPressed: onUnbind,
            ),
        ],
      ),
    );
  }
}
