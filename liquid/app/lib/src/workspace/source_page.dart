import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../agent/bounded_picture.dart';
import '../agent/file_preview.dart' show PdfPreview;
import '../controls.dart';
import '../menu.dart';
import '../reveal_file.dart';
import '../rust/api/chart.dart';
import '../rust/api/source.dart';
import '../rust/api/workspace.dart' show BridgeMutation;
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ignored_files.dart';
import 'lookup.dart';
import 'source_cards.dart';
import 'read_warning.dart';
import 'markdown_view.dart';
import 'source_kind.dart';
import 'source_listing.dart';
import 'source_table.dart';
import 'source_text.dart';
import 'stored_name.dart';
import 'roles.dart' show setProtection, sourceProtected;
import 'workspace_state.dart';
import '../format.dart';
import '../owns.dart';

const _longText = 64 * 1024;

bool _long(BridgeSourceFile file) =>
    kindOf(file.path) != 'Markdown' && (file.text?.length ?? 0) > _longText;

class const SourcePage({
  super.key,
  required final WorkspaceState state,
  required final OpenPage open,
}) extends StatefulWidget {
  @override
  State<SourcePage> createState() => _SourcePageState();
}

class _SourcePageState() extends State<SourcePage> with Owns {
  BridgeFolder? _folder;
  BridgeSourceFile? _file;
  List<(String, String, String)> _users = const [];
  String? _path;
  DateTime? _readAt;
  int _reads = 0;
  int _generation = 0;
  bool _opened = false;
  Object? _failure;
  BridgeMutation? _chart;
  String? _chartFailure;
  bool _adding = false;

  WorkspaceState get _state => widget.state;
  String get _source => widget.open.source!;
  String get _inside => widget.open.inside;

  BridgeSource? get _entry =>
      _state.sources(widget.open.area).value.byId(_source);

  @override
  void initState() {
    super.initState();
    listen(_state.sources(widget.open.area), _renamed);
    unawaited(_read());
    own(
      _state.located.listen((source) {
        if (source == _source) unawaited(_read());
      }),
    );
  }

  void _watch(String root) {
    _state.sourceFiles.show(
      this,
      _source,
      [
        if (_inside.isNotEmpty) '',
        for (final slash in '/'.allMatches(_inside))
          _inside.substring(0, slash.start),
        _inside,
      ],
      (dirty) async {
        if (dirty.contains(_inside)) await _read();
      },
      root: root,
    );
  }

  @override
  void dispose() {
    _state.sourceFiles.hide(this);
    super.dispose();
  }

  BridgeSourceKind? _kind;

  void _renamed() {
    final entry = _entry;
    if (entry == null) {
      _state.sourceFiles.hide(this);
      _kind = null;
    } else if (entry.kind != _kind) {
      unawaited(_read());
    }
    if (mounted) setState(() {});
  }

  Future<void> _read() async {
    final read = ++_reads;
    _kind = _entry?.kind;
    final workspace = _state.workspace;
    try {
      final path = await workspace.sourcePath(sourceId: _source);
      if (!mounted || read != _reads) return;
      if (path == null || _entry == null) {
        _state.sourceFiles.hide(this);
      } else {
        _watch(path);
      }
      BridgeFolder? folder;
      BridgeSourceFile? file;
      if (_entry?.kind == .folder) {
        folder = await workspace.sourceFolder(
          sourceId: _source,
          inside: _inside,
        );
        if (folder.read == .missing && _inside.isNotEmpty) folder = null;
      }
      if (folder == null) {
        file = await workspace.sourceFile(sourceId: _source, inside: _inside);
      }
      final users = <(String, String, String)>[];
      if (_inside.isEmpty && file?.shown == .table) {
        for (final user in await workspace.sourceUsers(sourceId: _source)) {
          users.add((user.page, user.block, await _chartTitle(user)));
        }
      }
      if (!mounted || read != _reads) return;
      setState(() {
        _failure = null;
        _path = path;
        _folder = folder;
        _file = file;
        _users = users;
        _readAt = .now();
        _generation++;
      });
      if (file?.read == .read && !_opened) {
        _opened = true;
        _state.openedFile(_source, _inside);
      }
    } on Object catch (error) {
      if (mounted && read == _reads) setState(() => _failure = error);
    }
  }

  Future<String> _chartTitle(SourceUser user) async {
    final answer = await _state.read(
      query(.views, page: user.page, limit: 1000),
    );
    final title = answer.views
        .where((view) => view.block == user.block)
        .firstOrNull
        ?.title;
    return title == null || title.isEmpty ? 'Chart' : title;
  }

  String? get _absolute => _file?.path.isNotEmpty == true
      ? _file!.path
      : _path == null
      ? null
      : _inside.isEmpty
      ? _path
      : '$_path/$_inside';

  Future<void> _launch(String path) => _state.told(
    runOpener(switch (Platform.operatingSystem) {
      'macos' => ('open', [path]),
      'windows' => ('explorer', [path]),
      _ => ('xdg-open', [path]),
    }),
  );

  void _open(String inside) =>
      _state.open.value = .source(widget.open.area, _source, inside: inside);

  Future<void> _remove() => _state.removeSource(_source);

  void _openPage(String page) => _state.openPageById(page);

  Future<void> _useInBlock(String page) async {
    final file = _file;
    if (_adding) return;
    final state = _state;
    final source = _source;
    _adding = true;
    try {
      if (_chart == null) {
        if (file == null) return;
        final added = await state.apply(mutation(.addChartBlock, page: page));
        final group = file.columns
            .where((column) => !column.number)
            .firstOrNull;
        final value = file.columns.where((column) => column.number).firstOrNull;
        _chart = mutation(
          .setChart,
          page: page,
          block: added.block,
          named: const [],
          chart: BridgeChartSetup(
            kind: .bar,
            source: source,
            group: group?.id,
            value: value == null ? .count : .sum,
            field: value?.id,
          ),
        );
      }
      await state.apply(_chart!, shouldReport: unreported);
      _chart = null;
      if (mounted) {
        setState(() => _chartFailure = null);
        _openPage(page);
      }
    } on Object catch (error) {
      if (_chart == null) return;
      final message =
          'The Chart on “${state.titleOf(page)}” was added without its Source. $error';
      if (mounted) {
        setState(() => _chartFailure = message);
      } else {
        state.report(message);
      }
    } finally {
      _adding = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final entry = _entry;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _header(context, entry),
        readWarning(_state),
        if (_failure case final error?)
          WarningNotice(
            'Liquid could not read this Source. What shows may be out of date. $error',
            danger: true,
          )
        else if (_folder?.read == .unreadable)
          const WarningNotice(
            'Liquid could not read every entry in this folder. Reload to try again.',
          ),
        if (_chartFailure case final error?)
          retryNotice(error, () => _useInBlock(_chart!.page!)),
        Expanded(
          child: entry == null
              ? Center(
                  child: Text(
                    'This Source was removed.',
                    style: TextStyle(color: ws.textFaint),
                  ),
                )
              : _body(context, entry),
        ),
      ],
    );
  }

  Widget _header(BuildContext context, BridgeSource? entry) {
    final ws = context.ws;
    final area = _state.areas.value.byId(widget.open.area);
    final parts = _inside.isEmpty ? const <String>[] : _inside.split('/');
    final crumbs = <(String, String?)>[
      (area?.name ?? '', null),
      (entry?.name ?? '', parts.isEmpty ? null : ''),
      for (final (at, part) in parts.indexed)
        (part, at == parts.length - 1 ? null : parts.take(at + 1).join('/')),
    ];
    final muted = TextStyle(color: ws.textMuted);
    return Container(
      key: const Key('source-header'),
      height: WsMetrics.rowHeader,
      padding: const .only(left: WsMetrics.space7, right: WsMetrics.space4),
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                for (final (at, (label, target)) in crumbs.indexed) ...[
                  if (at > 0)
                    Padding(
                      padding: const .symmetric(horizontal: WsMetrics.space2),
                      child: Text('›', style: muted),
                    ),
                  Flexible(
                    child: target == null
                        ? OneLine(
                            label,
                            at == crumbs.length - 1
                                ? TextStyle(
                                    color: ws.text,
                                    fontWeight: WsMetrics.fwMedium,
                                  )
                                : muted,
                          )
                        : InkButton(
                            onTap: () => _open(target),
                            child: Text(label, maxLines: 1, style: muted),
                          ),
                  ),
                ],
              ],
            ),
          ),
          GhostButton(
            label: 'Reload',
            icon: LucideIcons.refreshCw,
            onPressed: () => unawaited(_read()),
          ),
          if (_absolute case final path?)
            GhostButton(
              label: revealLabel,
              onPressed: () => unawaited(_state.told(revealFile(path))),
            ),
          MenuButton<VoidCallback>(
            key: const Key('source actions'),
            tooltip: 'More actions',
            icon: LucideIcons.ellipsis,
            onSelected: (run) => run(),
            entries: (choose) => [
              MenuRow.custom(
                label: 'Protected',
                key: const Key('protect source'),
                leading: Icon(LucideIcons.lock, size: WsMetrics.iconSm),
                checked: sourceProtected(_state, _source),
                onTap: () => choose(
                  () => unawaited(
                    setProtection(
                      _state,
                      source: _source,
                      on: !sourceProtected(_state, _source),
                    ),
                  ),
                ),
                child: const Tooltip(
                  message: 'Area grants give only Read; only grants naming it give more',
                  child: Text('Protected'),
                ),
              ),
              MenuRow(
                icon: LucideIcons.file,
                label: entry?.kind == .folder
                    ? 'Choose folder…'
                    : 'Choose file…',
                onTap: () => choose(
                  () => unawaited(
                    _state.locateSource(
                      _source,
                      folder: entry?.kind == .folder,
                    ),
                  ),
                ),
              ),
              const MenuDivider(),
              MenuRow(
                icon: LucideIcons.trash,
                label: 'Move to Trash',
                danger: true,
                onTap: () => choose(() => unawaited(_remove())),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _body(BuildContext context, BridgeSource entry) {
    final ws = context.ws;
    final folder = _folder;
    final file = _file;
    final reading = folder == null && file == null;
    final missing = folder?.read == .missing || file?.read == .missing;
    final caption = compactStyle(ws.textFaint);
    final read = _readAt == null ? '' : ' · read at ${formatClock(_readAt!)}';
    final title = _inside.isEmpty ? entry.name : _inside.split('/').last;
    final info = switch ((folder, file)) {
      _ when _inside.isNotEmpty && file != null && file.read == .read =>
        'In the Source ${entry.name} · ${kindOf(file.name)} · '
            '${fileSize(file.size.toInt())}$read',
      _ when _inside.isNotEmpty => 'In the Source ${entry.name}$read',
      _ when missing =>
        'Source · local ${entry.kind == .folder ? 'folder' : 'file'} '
            '${_path ?? ''}',
      (final folder?, _) =>
        'Source · local folder ${_path ?? ''} · read-only$read'
            ' · ${_counted(folder.entries)}',
      (_, final file?) when file.shown == .table =>
        'Source · local file ${_path ?? ''} · read-only$read · '
            '${file.rows.length} ${file.rows.length == 1 ? 'row' : 'rows'}',
      _ => 'Source · local file ${_path ?? ''} · read-only$read',
    };
    final children = <Widget>[
      Row(
        children: [
          Icon(
            sourceIcon(
              title,
              folder: folder != null || (reading && entry.kind == .folder),
            ),
            size: 28,
            color: ws.textFaint,
          ),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: _inside.isEmpty
                ? NameField(
                    field: const Key('source name'),
                    owner: _state,
                    stored: entry.name,
                    rename: (_, name) => _state.workspace.renameSource(
                      sourceId: _source,
                      name: name,
                    ),
                    style: Theme.of(context).textTheme.displaySmall,
                  )
                : Text(title, style: Theme.of(context).textTheme.displaySmall),
          ),
        ],
      ),
      const SizedBox(height: WsMetrics.space2),
      Text(info, key: const Key('source caption'), style: caption),
      const SizedBox(height: WsMetrics.space4),
    ];
    if (reading || missing && _failure != null) {
      if (_failure == null) children.add(const LoadingRow());
      return _column(children);
    }
    if (missing) return _column([...children, _missing(context, entry)]);
    if (folder != null) {
      children.addAll([
        Expanded(
          child: SourceListing(
            entries: folder.entries,
            ignored: folder.ignored.length,
            onIgnored: () =>
                showIgnored(context, _state, _source, _inside, folder.ignored),
            inside: _inside,
            onOpen: _open,
          ),
        ),
        const SizedBox(height: WsMetrics.space3),
        Text('Liquid reads this folder and never writes it.', style: caption),
      ]);
      return _column(children, fill: true);
    }
    final shown = file!;
    void launch() => unawaited(_launch(shown.path));
    Widget card(String text) =>
        SourceCard(text: text, path: shown.path, onOpen: launch);
    final body = switch ((shown.read, shown.shown)) {
      (.tooLarge, _) => card('Liquid reads at most 50 MiB of a file.'),
      (.unreadable, _) => card('Liquid can’t read this file as text.'),
      (_, .table) => null,
      (_, .text) when _long(shown) => null,
      (_, .text) => Container(
        key: const Key('source text'),
        padding: const .all(WsMetrics.space4),
        decoration: roundedBox(null, border: ws.border),
        child: kindOf(shown.path) == 'Markdown'
            ? MarkdownView(text: shown.text ?? '')
            : SelectableText(shown.text ?? ''),
      ),
      (_, .image) => Image(
        image: BoundedPicture(shown.bytes!),
        key: const Key('source image'),
        errorBuilder: unshownPicture,
      ),
      (_, .pdf) => Expanded(
        child: PdfPreview(
          key: ValueKey((shown.path, _generation)),
          bytes: shown.bytes!,
          sourceCard: card,
        ),
      ),
      (_, .other) => card('Liquid shows no preview for this kind of file.'),
    };
    if (body == null && shown.shown == .text) {
      return SourceText(shown.text ?? '', head: children);
    }
    if (body == null) {
      return SourceTable(
        state: _state,
        file: shown,
        head: children,
        users: _users,
        root: _inside.isEmpty,
        onPage: _chart == null ? _useInBlock : null,
        onOpenPage: _openPage,
      );
    }
    return _column([...children, body], fill: body is Expanded);
  }

  String _counted(List<BridgeFileEntry> entries) {
    final folders = entries.where((entry) => entry.folder).length;
    final files = entries.length - folders;
    return [
      if (folders > 0) '$folders ${folders == 1 ? 'folder' : 'folders'}',
      '$files ${files == 1 ? 'file' : 'files'}',
    ].join(', ');
  }

  Widget _column(List<Widget> children, {bool fill = false}) {
    const padding = EdgeInsets.fromLTRB(
      WsMetrics.space7,
      28,
      WsMetrics.space7,
      WsMetrics.space8,
    );
    final column = Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: WsMetrics.widthReading),
        child: Column(crossAxisAlignment: .stretch, children: children),
      ),
    );
    return fill
        ? Padding(padding: padding, child: column)
        : SingleChildScrollView(padding: padding, child: column);
  }

  Widget _missing(BuildContext context, BridgeSource entry) {
    final ws = context.ws;
    final folder = _inside.isEmpty && entry.kind == .folder;
    return Container(
      key: const Key('source missing'),
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          Text(
            'Liquid can’t find this ${folder ? 'folder' : 'file'} on this device.',
            style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
          ),
          Text(
            'It may have been moved, renamed or deleted. Blocks that use it '
            'show nothing until it is back.',
            style: compactStyle(ws.textMuted),
          ),
          if (_inside.isEmpty)
            Row(
              spacing: WsMetrics.space2,
              children: [
                PrimaryButton(
                  label: folder ? 'Choose folder…' : 'Choose file…',
                  onPressed: () =>
                      unawaited(_state.locateSource(_source, folder: folder)),
                ),
                SecondaryButton(
                  label: 'Move to Trash',
                  onPressed: () => unawaited(_remove()),
                ),
              ],
            ),
        ],
      ),
    );
  }
}
