part of 'roles.dart';

typedef _Target = ({
  BridgeTargetKind kind,
  String? id,
  String label,
  bool protected,
});

List<_Target> _targets(WorkspaceState state) {
  _Target target(
    BridgeTargetKind kind,
    String? id,
    String name, [
    bool protected = false,
  ]) => (
    kind: kind,
    id: id,
    label: name.isEmpty && kind != BridgeTargetKind.area ? untitled : name,
    protected: protected,
  );
  final areas = state.areas.value;
  return [
    target(BridgeTargetKind.workspace, null, 'All areas'),
    for (final area in areas) target(BridgeTargetKind.area, area.id, area.name),
    for (final area in areas)
      for (final page in state.pages(area.id).value)
        target(BridgeTargetKind.page, page.id, page.title, page.protected),
    for (final area in areas)
      for (final source in state.sources(area.id).value)
        target(
          BridgeTargetKind.source,
          source.id,
          source.name,
          source.protected,
        ),
    for (final table in state.tables.value)
      target(BridgeTargetKind.table, table.id, table.name, table.protected),
    for (final app in state.apps.value)
      target(BridgeTargetKind.app, app.id, app.name),
  ];
}

String _missing(BridgeTargetKind kind) => switch (kind) {
  BridgeTargetKind.workspace => 'All areas',
  BridgeTargetKind.area => 'a deleted area',
  BridgeTargetKind.page => 'a deleted Page',
  BridgeTargetKind.source => 'a deleted Source',
  BridgeTargetKind.table => 'a deleted Table',
  BridgeTargetKind.app => 'a deleted App',
};

Widget _addGrant(
  Iterable<_Target> targets,
  List<BridgeGrant> grants,
  ValueChanged<List<BridgeGrant>> onChanged,
) {
  final ids = {for (final grant in grants) grant.id};
  final all = grants.any((grant) => grant.kind == BridgeTargetKind.workspace);
  return Align(
    alignment: Alignment.centerLeft,
    child: Token(
      name: 'add grant',
      label: 'Add an area, Page, Source, Table or App',
      add: true,
      choices: [
        for (final target in targets)
          if (target.kind == BridgeTargetKind.workspace
              ? !all
              : !ids.contains(target.id))
            (
              target.label,
              false,
              () => onChanged([
                ...grants,
                BridgeGrant(kind: target.kind, id: target.id, allows: _read),
              ]),
            ),
      ],
    ),
  );
}

class _Grid extends StatelessWidget {
  const _Grid({
    required this.grants,
    required this.fixed,
    required this.state,
    required this.targets,
    required this.onChanged,
  });

  final WorkspaceState state;
  final Map<(BridgeTargetKind, String?), _Target> targets;
  final List<BridgeGrant> grants;
  final bool fixed;
  final ValueChanged<List<BridgeGrant>> onChanged;

  void _replace(int index, BridgeAllows allows, List<String>? actions) {
    final old = grants[index];
    onChanged(
      [...grants]
        ..[index] = BridgeGrant(
          kind: old.kind,
          id: old.id,
          allows: allows,
          actions: actions,
        ),
    );
  }

  Widget? _actions(int index, BridgeGrant grant) {
    if (grant.kind != BridgeTargetKind.app || !grant.allows.apply) return null;
    return _AppActions(
      state: state,
      app: state.apps.value.where((app) => app.id == grant.id).firstOrNull,
      index: index,
      grant: grant,
      onChanged: (actions) => _replace(index, grant.allows, actions),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    _Target? lookup(BridgeGrant grant) =>
        targets[(
          grant.kind,
          grant.kind == BridgeTargetKind.workspace ? null : grant.id,
        )];
    final head = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint);
    Widget row(List<Widget> cells) => Container(
      height: WsMetrics.rowTable,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Expanded(flex: 3, child: cells.first),
          for (final cell in cells.skip(1).take(capabilities.length))
            Expanded(child: Center(child: cell)),
          SizedBox(width: 32, child: cells.length > 6 ? cells.last : null),
        ],
      ),
    );
    Widget box(int index, BridgeGrant grant, String capability) {
      final app =
          grant.kind == BridgeTargetKind.app &&
          capability != 'Read' &&
          capability != 'Apply';
      final source =
          grant.kind == BridgeTargetKind.source && capability != 'Read';
      final check = Checkbox(
        key: Key('allow $capability $index'),
        value: allowed(grant.allows, capability),
        onChanged: fixed || app || source
            ? null
            : (on) => _replace(
                index,
                allowing(grant.allows, capability, on ?? false),
                grant.actions,
              ),
      );
      return source
          ? Tooltip(message: 'Sources are read-only', child: check)
          : app
          ? Tooltip(message: 'An App takes only Read and Apply', child: check)
          : check;
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        row([
          Text('Allowed on', style: head),
          for (final capability in capabilities)
            FittedBox(
              fit: BoxFit.scaleDown,
              child: Text(capability, style: head),
            ),
        ]),
        for (final (index, grant) in grants.indexed) ...[
          row([
            Row(
              children: [
                Icon(
                  switch (grant.kind) {
                    BridgeTargetKind.table => LucideIcons.table,
                    BridgeTargetKind.page => LucideIcons.fileText,
                    BridgeTargetKind.app => LucideIcons.appWindow,
                    _ => LucideIcons.folder,
                  },
                  size: 14,
                  color: ws.textFaint,
                ),
                const SizedBox(width: WsMetrics.space2),
                Flexible(
                  child: Text(
                    lookup(grant)?.label ?? _missing(grant.kind),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                if (lookup(grant)?.protected ?? false) ...[
                  const SizedBox(width: WsMetrics.space2),
                  const ProtectedMark(),
                ],
              ],
            ),
            for (final capability in capabilities)
              box(index, grant, capability),
            if (!fixed)
              LiquidIconButton(
                key: Key('remove grant $index'),
                icon: LucideIcons.x,
                tooltip: 'Remove',
                onPressed: () => onChanged([...grants]..removeAt(index)),
              ),
          ]),
          ?_actions(index, grant),
        ],
      ],
    );
  }
}

class _AppActions extends StatelessWidget {
  const _AppActions({
    required this.state,
    required this.app,
    required this.index,
    required this.grant,
    required this.onChanged,
  });

  final WorkspaceState state;
  final BridgeAppEntry? app;
  final int index;
  final BridgeGrant grant;
  final ValueChanged<List<String>?> onChanged;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint);
    final entry = app;
    if (entry == null) return const SizedBox.shrink();
    return FutureBuilder<BridgeApp>(
      future: state.appSummary(entry),
      builder: (context, snapshot) {
        final summary = snapshot.data;
        if (summary == null) {
          return Padding(
            padding: const EdgeInsets.only(left: WsMetrics.space6),
            child: Text(
              snapshot.hasError
                  ? 'Liquid could not read the actions of this App.'
                  : 'Loading…',
              style: faint,
            ),
          );
        }
        final names = [for (final action in summary.actions) action.name];
        final granted = grant.actions;
        return Padding(
          padding: const EdgeInsets.only(
            left: WsMetrics.space6,
            bottom: WsMetrics.space2,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('Actions', style: faint),
              if (names.isEmpty) Text('No actions yet', style: faint),
              for (final action in summary.actions)
                Row(
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(action.name),
                          Text(action.description, style: faint),
                        ],
                      ),
                    ),
                    Checkbox(
                      key: Key('action $index ${action.name}'),
                      value: granted == null || granted.contains(action.name),
                      onChanged: (on) {
                        bool checked(String name) => name == action.name
                            ? on ?? false
                            : granted == null || granted.contains(name);
                        final kept = [
                          for (final name in names)
                            if (checked(name)) name,
                        ];
                        onChanged(kept.length == names.length ? null : kept);
                      },
                    ),
                  ],
                ),
            ],
          ),
        );
      },
    );
  }
}
