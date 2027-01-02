import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../reveal_file.dart';
import '../search_menu.dart' show SearchField;
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../under_key.dart';
import '../theme/icons.dart';
import '../theme/light_seam.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import '../confirm.dart';
import 'history_words.dart' show actorName, whenOf;
import 'lookup.dart';
import 'moved_rows.dart' show filesOverwrittenLater, staysBehindText;
import 'table_view_parts.dart' show DependentsList;
import 'trash_preview.dart';
import 'workspace_state.dart';
import 'workspace_switcher.dart';
import 'workspaces.dart';

Future<void> showTrash(
  BuildContext context,
  WorkspaceState? state,
  Workspaces? spaces,
  List<HostAgent> agents, {
  String? action,
}) => showDialog<void>(
  context: context,
  barrierColor: Colors.transparent,
  useSafeArea: false,
  builder: (_) =>
      TrashDialog(state: state, spaces: spaces, agents: agents, action: action),
);

class const TrashDialog({
  super.key,
  required final WorkspaceState? state,
  required final Workspaces? spaces,
  required final List<HostAgent> agents,
  final String? action,
}) extends StatefulWidget {
  @override
  State<TrashDialog> createState() => _TrashDialogState();
}

extension on BridgeTrashed {
  bool get unreadable =>
      item.unreadable || below.any((part) => part.unreadable);
}

extension on BridgeTrashItem {
  String get title => titled(name);
  String get kindName => switch (kind) {
    .page => 'Page',
    .table => 'Table',
    .source => 'Source',
    .app => 'App',
    .template => 'Template',
  };
}

String _below(Iterable<BridgeTrashItem> items) => [
  for (final kind in BridgeTrashKind.values)
    if (items.where((item) => item.kind == kind).toList() case final group
        when group.isNotEmpty)
      '${group.length} ${kind == .page ? "subpage" : group.first.kindName}${group.length == 1 ? "" : "s"}',
].join(' and ');

typedef _Row = ({
  BridgeTrashed? entry,
  WorkspaceEntry? space,
  BridgeTrashItem? match,
});

class _TrashDialogState() extends State<TrashDialog> {
  final _search = TextEditingController();
  final _input = FocusNode();
  final _restore = FocusNode();
  final _chosen = GlobalKey();
  List<BridgeTrashed>? _items;
  List<_Row> _rows = [];
  int _at = 0;
  bool _reading = false;
  bool _busy = false;
  String? _error;
  BridgeTrashItem? _sub;
  WorkspaceState? get _state => widget.state;
  List<WorkspaceEntry> get _spaces => widget.spaces?.trashed ?? [];
  String get _workspaceName => shownWorkspace(_state?.named.value.name ?? '');

  @override
  void initState() {
    super.initState();
    afterBuild((widget.action == null ? _input : _restore).requestFocus);
    unawaited(_load());
  }

  @override
  void dispose() {
    _search.dispose();
    _input.dispose();
    _restore.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final entries = await _state?.workspace.trash() ?? <BridgeTrashed>[];
      if (!mounted) return;
      _items = entries;
      _filter();
      if (widget.action case final action?) {
        final found = _rows.indexWhere((row) => row.entry?.original == action);
        if (found >= 0) return _pick(found, open: true);
      }
    } on Object catch (error) {
      if (mounted) {
        _items = [];
        _filter();
        setState(() => _error = '$error');
      }
    }
  }

  void _filter() {
    final terms = _search.text.toLowerCase().trim().split(RegExp(r'\s+'));
    bool hits(String name) => terms.every(name.toLowerCase().contains);
    final rows = <_Row>[];
    for (final entry in _items ?? const <BridgeTrashed>[]) {
      final match = entry.below.where((item) => hits(item.title)).firstOrNull;
      final root = hits(entry.item.title);
      if (root || match != null) {
        rows.add((entry: entry, space: null, match: root ? null : match));
      }
    }
    for (final space in _spaces.where(
      (space) => hits(shownWorkspace(space.name)),
    )) {
      rows.add((entry: null, space: space, match: null));
    }
    setState(() {
      _rows = rows;
      _at = 0;
      _sub = rows.firstOrNull?.match;
      _reading = false;
    });
  }

  void _pick(int i, {bool open = false}) {
    if (_rows.isEmpty) return;
    setState(() {
      _at = i.clamp(0, _rows.length - 1);
      _sub = _rows[_at].match;
      _reading = open;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (_chosen.currentContext case final row?) {
        unawaited(Scrollable.ensureVisible(row));
      }
    });
  }

  void _open(int index) {
    _pick(index, open: true);
    afterBuild(_restore.requestFocus);
  }

  void _close() => Navigator.of(context).pop();

  Future<void> _run(Future<void> Function() work) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await work();
    } on Object catch (error) {
      if (mounted) setState(() => _error = '$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _bringBack() async {
    final row = _rows.elementAtOrNull(_at);
    if (row == null || row.entry?.restoreBlocker != null) return;
    if (row.space case final space?) {
      final spaces = widget.spaces!;
      await spaces.restore(space);
      if (mounted) _close();
      await WidgetsBinding.instance.endOfFrame;
      if (spaces.selected?.dir != space.original) return;
      spaces.current?.inform(
        'Restored “${shownWorkspace(space.name)}”.',
        undo: () => unawaited(
          spaces.moveToTrash(space.original).onError((Object error, _) {
            spaces.current?.report(
              'Could not move the Workspace to Trash: $error',
            );
          }),
        ),
      );
      return;
    }
    final entry = row.entry!;
    final item = entry.item;
    final state = _state!;
    final from = state.open.value;
    final returned = await state.edited(
      state.workspace.restoreTrash(action: entry.action),
    );
    state.restored(item.title, returned);
    final OpenPage open = switch (item.kind) {
      .page || .template => OpenPage(entry.area, item.id),
      .table => .table(item.id),
      .source => .ofSource(
        entry.area,
        item.id,
        (await state.workspace.sources(area: entry.area)).byId(item.id)!.kind,
      ),
      .app => .app(
        item.parent ??
            (await state.read(query(.apps))).apps
                .firstWhere((app) => app.id == item.id)
                .page,
        item.id,
        item.title,
      ),
    };
    if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
    _close();
    underKey(
      from,
      now: () => state.open.value,
      write: () => state.open.value = open,
    );
  }

  Future<void> _delete(_Row? row) async {
    final entry = row?.entry;
    final space = row?.space;
    final targets = entry == null ? _items! : [entry];
    final below = _below(targets.expand((e) => e.below));
    final reviews = targets.where((e) => e.review).length;
    final unreadable = targets.where((e) => e.unreadable).length;
    final title = space != null
        ? 'Delete the Workspace “${shownWorkspace(space.name)}” for good?'
        : entry == null
        ? 'Empty the Trash of “$_workspaceName”?'
        : 'Delete the ${entry.item.kindName} “${entry.item.title}” for good?';
    final warnings = <String>{};
    if (space == null) {
      for (final item in targets.expand((e) => [e.item, ...e.below])) {
        if (item.kind == .table) {
          try {
            final loss = await _state!.read(
              query(.tableDependents, block: item.id),
            );
            for (final user in loss.dependents) {
              warnings.add(
                '“${item.title}” — ${DependentsList.dependentLine(user)}',
              );
            }
          } on Object {
            warnings.add('Could not check what uses “${item.title}”.');
          }
          try {
            final stays = await staysBehindText(_state!, item.id);
            if (stays.isNotEmpty) {
              warnings.add('“${item.title}” — ${stays.trim()}');
            }
          } on Object {
            warnings.add(
              'Could not check moved rows in “${item.title}”. Their earlier values may remain in their former Tables.',
            );
          }
        } else if (item.kind == .app) {
          warnings.add(
            'Earlier values of rows moved into an App’s Tables can remain in their former Tables.',
          );
        }
      }
    }
    if (!mounted) return;
    final lines = space != null
        ? [
            'Its files on this device are deleted, and so is its key in the keychain, unless another Workspace may still need the key. Website sign-ins may remain if ownership is unclear. A copy kept elsewhere may never open again.',
          ]
        : [
            '${entry == null ? "${targets.length} item${targets.length == 1 ? "" : "s"}" : "The ${entry.item.kindName}"}${below.isEmpty ? "" : " with $below"} will be permanently deleted from this Workspace.',
            if (entry == null && unreadable > 0)
              'This includes $unreadable unreadable item${unreadable == 1 ? "" : "s"}.',
            if (unreadable > 0)
              'Some row pages, apps and files may stay stored on this device, '
                  'because Liquid cannot check whether something else still uses them.'
            else if (targets.any(
              (e) => [e.item, ...e.below].any((i) => i.kind != .source),
            ))
              filesOverwrittenLater,
            ...warnings,
            if (reviews > 0)
              '$reviews ${reviews == 1 ? "item was" : "items were"} deleted by an agent and still need review.',
            if (targets.any(
              (e) => [e.item, ...e.below].any((i) => i.kind == .source),
            ))
              'Files of removed Sources stay where they are.',
            if (entry == null && _spaces.isNotEmpty)
              'Workspaces in Trash stay.',
            if (entry != null)
              'History keeps its entries as “a deleted ${entry.item.kindName}”.',
          ];
    if (!await confirmDanger(
          context,
          title: title,
          action: row == null ? 'Empty Trash' : 'Delete for good',
          cancelFirst: true,
          text: [...lines, 'This cannot be undone.'].join('\n\n'),
        ) ||
        !mounted) {
      return;
    }
    try {
      if (space != null) {
        await widget.spaces!.deleteForGood(space);
      } else {
        final failed = <String>[];
        for (final target in targets) {
          try {
            final held = await _state!.workspace.purgeTrash(
              action: target.action,
            );
            if (held != null) {
              _state!.report(
                'The database log still holds the content. Quit and reopen Liquid to clear the log: $held',
              );
            }
          } on Object catch (error) {
            if (row != null) rethrow;
            failed.add(
              '${target.item.kindName} “${target.item.title}” — $error',
            );
          }
        }
        if (mounted && failed.isNotEmpty) {
          setState(() => _error = 'Could not delete:\n${failed.join("\n")}');
        }
      }
    } finally {
      if (mounted) await _load();
    }
  }

  String _by(BridgeTrashed entry) =>
      actorName(_state!, entry.actor, widget.agents);
  String _path(BridgeTrashed entry) =>
      [entry.areaName, ...entry.path.map(titled)].join(' › ');

  Widget _row(int i, bool narrow) {
    final row = _rows[i];
    final e = row.entry;
    final item = e?.item;
    final space = row.space;
    final ws = context.ws;
    final subtitle = e == null
        ? 'Workspace on this device'
        : [
            if (e.unreadable)
              'Unreadable'
            else if (e.restoreBlocker != null)
              'Restore Page first',
            if (_by(e) != 'You') _by(e),
            if (row.match case final sub?)
              '${sub.kind == .page ? "Subpage" : sub.kindName} “${sub.title}”'
            else
              [
                item!.kindName,
                if (e.below.isNotEmpty) _below(e.below),
              ].join(', '),
            _path(e),
          ].join(' · ');
    final selected = !narrow && _at == i;
    final button = InkButton(
      key: _at == i ? _chosen : null,
      selected: selected,
      onTap: () => _open(i),
      onFocusChange: (focused) {
        if (focused && _at != i) _pick(i);
      },
      child: Container(
        padding: const .symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        constraints: const BoxConstraints(minHeight: 52),
        decoration: BoxDecoration(
          color: selected ? ws.selected : null,
          border: Border(bottom: BorderSide(color: ws.border)),
        ),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            if (space != null)
              WorkspaceIcon(dir: space.dir, name: space.name, icon: space.icon)
            else if (item!.icon.isNotEmpty)
              Text(item.icon)
            else
              Icon(
                switch (item.kind) {
                  .app => LucideIcons.appWindow,
                  .table => LucideIcons.table,
                  .source => LucideIcons.folder,
                  _ => LucideIcons.fileText,
                },
                size: WsMetrics.iconMd,
                color: ws.textMuted,
              ),
            Expanded(
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      Expanded(
                        child: OneLine(
                          item?.title ?? shownWorkspace(space!.name),
                          uiStyle(ws.text),
                        ),
                      ),
                      if (e?.review ?? false)
                        Text('To review', style: smallStyle(ws.tide)),
                      Text(
                        whenOf(e?.at ?? space!.deletedAt),
                        style: smallStyle(ws.textMuted),
                      ),
                    ],
                  ),
                  OneLine(subtitle, smallStyle(ws.textMuted)),
                ],
              ),
            ),
          ],
        ),
      ),
    );
    return e != null && e.review
        ? LightSeam(
            lights: _state!.seamLights,
            change: (id: e.action, at: e.at),
            child: button,
          )
        : button;
  }

  Widget _list(bool narrow) {
    final ws = context.ws;
    return Column(
      children: [
        Padding(
          padding: const .all(WsMetrics.space4),
          child: SearchField(
            hint: 'Search Trash',
            controller: _search,
            focusNode: _input,
            onChanged: (_) => _filter(),
            onSubmitted: (_) => _open(_at),
          ),
        ),
        if (_rows.isEmpty)
          Expanded(
            child: Center(
              child: Column(
                mainAxisSize: .min,
                children: [
                  const Text('No results'),
                  if (_state != null) ...[
                    const Text('Deleted rows and Blocks are in History.'),
                    GhostButton(
                      label: 'Open History',
                      onPressed: () {
                        _close();
                        _state!.history.value = (
                          page: null,
                          block: null,
                          name: '',
                        );
                      },
                    ),
                  ],
                ],
              ),
            ),
          )
        else
          Expanded(
            child: ListView(
              padding: .zero,
              children: [
                for (final (i, row) in _rows.indexed) ...[
                  if (i == 0 || row.space != null && _rows[i - 1].space == null)
                    Padding(
                      padding: const .symmetric(
                        horizontal: WsMetrics.space4,
                        vertical: WsMetrics.space2,
                      ),
                      child: Row(
                        children: [
                          Expanded(
                            child: OneLine(
                              row.space != null
                                  ? 'Workspaces on this device'
                                  : _workspaceName,
                              smallStyle(ws.textMuted),
                            ),
                          ),
                          if (row.space == null && _search.text.isEmpty)
                            GhostButton(
                              label: 'Empty…',
                              onPressed: () =>
                                  unawaited(_run(() => _delete(null))),
                            ),
                        ],
                      ),
                    ),
                  _row(i, narrow),
                ],
              ],
            ),
          ),
      ],
    );
  }

  WorkspaceEntry? _checked;
  Future<bool>? _unavailable;

  Widget _detail(_Row row) {
    final space = row.space;
    if (_checked != space) {
      _checked = space;
      _unavailable = space == null
          ? null
          : widget.spaces!.keyUnavailable(space);
    }
    if (space == null) return _preview(row, false);
    return FutureBuilder<bool>(
      key: ValueKey(space),
      future: _unavailable,
      builder: (_, result) => _preview(row, result.data),
    );
  }

  Widget _preview(_Row row, bool? unavailable) {
    final e = row.entry;
    final space = row.space;
    final ws = context.ws;
    final rehome = e?.fallback == true && e?.item.kind == .app;
    final blocked = e?.restoreBlocker != null;
    void forPreview(Future<void> Function() action) {
      if (_rows.elementAtOrNull(_at) == row) unawaited(_run(action));
    }

    final where =
        e?.restoreBlocker ??
        (e == null
            ? 'Restoring opens it with its tabs, History and settings'
            : rehome
            ? 'Returns to ${e.areaName}, on a new Page'
            : e.fallback
            ? 'Its old Page is gone, so this returns to the top of ${e.areaName}'
            : 'Returns to ${_path(e)}${e.below.isEmpty ? "" : ", with ${_below(e.below)}"}');
    final by = e == null ? 'You' : _by(e);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          padding: const .all(WsMetrics.space4),
          decoration: ruledBox(ws),
          child: Wrap(
            alignment: .spaceBetween,
            crossAxisAlignment: .center,
            spacing: WsMetrics.space3,
            runSpacing: WsMetrics.space2,
            children: [
              Column(
                mainAxisSize: .min,
                crossAxisAlignment: .start,
                children: [
                  Text(
                    'Deleted by ${by == "You" ? "you" : by} · ${whenOf(e?.at ?? space!.deletedAt)}${e?.review == true ? " · To review" : ""}',
                    style: smallStyle(ws.textMuted),
                  ),
                  Text(where, style: smallStyle(ws.text)),
                ],
              ),
              Wrap(
                children: [
                  if (unavailable == true && space != null)
                    SecondaryButton(
                      label: 'Show folder',
                      onPressed: () =>
                          forPreview(() => widget.spaces!.showFolder(space)),
                    )
                  else if (unavailable == false)
                    SecondaryButton(
                      label: 'Delete for good…',
                      color: ws.danger,
                      onPressed: () => forPreview(() => _delete(row)),
                    ),
                  PrimaryButton(
                    label: 'Restore',
                    focusNode: _restore,
                    disabledReason: blocked ? where : null,
                    onPressed: blocked
                        ? null
                        : () => unawaited(_run(_bringBack)),
                  ),
                ],
              ),
            ],
          ),
        ),
        if (space != null)
          Expanded(
            child: ListView(
              padding: const .all(WsMetrics.space5),
              children: [
                Text(
                  shownWorkspace(space.name),
                  style: Theme.of(context).textTheme.headlineSmall,
                ),
                if (unavailable == true)
                  Text(
                    'Liquid couldn’t read the key, so unlock your $keyStoreName and reopen Trash to try again, or remove the folder yourself.',
                  )
                else
                  const Text(
                    'A Workspace is one encrypted file, so its Pages can be read once it is restored.',
                  ),
                const Text(
                  'Its Automations rest. After restoring, those that are due run at once.',
                ),
              ],
            ),
          )
        else if (e != null) ...[
          if (_sub != null)
            Align(
              alignment: .centerLeft,
              child: GhostButton(
                label: e.item.title,
                icon: LucideIcons.arrowLeft,
                onPressed: () => setState(() => _sub = null),
              ),
            ),
          Expanded(
            child: Padding(
              padding: const .all(WsMetrics.space5),
              child: TrashPreview(
                key: ValueKey((e.action, _sub?.id)),
                state: _state!,
                entry: e,
                item: _sub ?? e.item,
                agents: widget.agents,
                below: _sub != null || e.below.isEmpty
                    ? null
                    : Column(
                        crossAxisAlignment: .start,
                        children: [
                          Text(switch (e.item.kind) {
                            .page || .template => 'Below this Page',
                            _ => 'Deleted with it',
                          }),
                          for (final item in e.below)
                            GhostButton(
                              label: item.title,
                              onPressed: () => setState(() => _sub = item),
                            ),
                        ],
                      ),
              ),
            ),
          ),
        ],
      ],
    );
  }

  @override
  Widget build(BuildContext context) => LargeDialog(
    onClose: _close,
    child: FloatingPanel(
      dialog: true,
      width: 1060,
      constraints: .tightFor(
        height: MediaQuery.sizeOf(context).width < 800
            ? MediaQuery.sizeOf(context).height
            : 640,
      ),
      child: Material(
        type: .transparency,
        child: LayoutBuilder(
          builder: (context, room) {
            final narrow = room.maxWidth < 800;
            final detail = narrow && _reading && _rows.isNotEmpty;
            final empty =
                _items?.isEmpty == true && _spaces.isEmpty && _error == null;
            return Semantics(
              label: 'Trash',
              explicitChildNodes: true,
              child: Focus(
                onKeyEvent: (node, event) {
                  if (event is KeyUpEvent || _rows.isEmpty) return .ignored;
                  if (event.logicalKey == .escape &&
                      _search.text.isNotEmpty &&
                      !detail) {
                    _search.clear();
                    _filter();
                    _input.requestFocus();
                    return .handled;
                  }
                  if (detail && event.logicalKey == .escape) {
                    setState(() => _reading = false);
                    _input.requestFocus();
                    return .handled;
                  }
                  if (detail) return .ignored;
                  final step = switch (event.logicalKey) {
                    .arrowUp => -1,
                    .arrowDown => 1,
                    _ => 0,
                  };
                  if (step == 0) return .ignored;
                  _pick(_at + step);
                  return .handled;
                },
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    DialogHeader(
                      title: const Text('Trash'),
                      actions: const [],
                      onClose: _close,
                      backTo: 'Back to Trash',
                      onBack: detail
                          ? () {
                              setState(() => _reading = false);
                              _input.requestFocus();
                            }
                          : null,
                    ),
                    if (_error case final error?)
                      Semantics(
                        liveRegion: true,
                        child: ConstrainedBox(
                          constraints: BoxConstraints(
                            maxHeight: room.maxHeight / 4,
                          ),
                          child: SingleChildScrollView(
                            child: Text(
                              error,
                              style: smallStyle(context.ws.danger),
                            ),
                          ),
                        ),
                      ),
                    Expanded(
                      child: AbsorbPointer(
                        absorbing: _busy,
                        child: _items == null
                            ? const Center(child: LoadingRow())
                            : empty
                            ? Center(
                                child: SizedBox(
                                  width: 360,
                                  child: Padding(
                                    padding: const .all(WsMetrics.space7),
                                    child: Column(
                                      mainAxisSize: .min,
                                      spacing: WsMetrics.space2,
                                      children: [
                                        const Text('Trash is empty'),
                                        Text(
                                          'Deleted Pages, Tables, Sources, Apps and Workspaces stay here until you restore them or delete them for good.',
                                          textAlign: .center,
                                          style: uiStyle(context.ws.textMuted),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                              )
                            : detail
                            ? _detail(_rows[_at])
                            : narrow
                            ? _list(true)
                            : Row(
                                crossAxisAlignment: .stretch,
                                children: [
                                  SizedBox(width: 430, child: _list(false)),
                                  VerticalDivider(
                                    width: 1,
                                    color: context.ws.border,
                                  ),
                                  Expanded(
                                    child: _rows.isEmpty
                                        ? const SizedBox.shrink()
                                        : _detail(_rows[_at]),
                                  ),
                                ],
                              ),
                      ),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    ),
  );
}
