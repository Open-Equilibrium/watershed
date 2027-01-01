import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_files.dart';
import '../diff/diff_model.dart';
import '../diff/diff_settings.dart';
import '../diff/stacked_diff.dart';
import '../rust/api/diff_lines.dart';
import '../rust/api/events.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_draft.dart';
import 'app_error.dart';
import 'app_view.dart';
import 'css/css_view.dart';
import 'follow.dart';
import 'lookup.dart';
import 'workspace_state.dart';
import '../owns.dart';

enum _Part() {
  app,
  code,
  versions,
}

class const AppPage({
  super.key,
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  required final String page,
  required final String block,
  required final String title,
  final bool review = false,
}) extends StatefulWidget {
  @override
  State<AppPage> createState() => _AppPageState();
}

class _AppPageState() extends State<AppPage> with Owns {
  late final AppView _app;
  late var _part = widget.review ? _Part.code : _Part.app;
  BridgeApp? _summary;
  late bool _visited = !widget.review;

  AppEntry get _entry =>
      AppEntry(id: widget.block, page: widget.page, name: widget.title);

  @override
  void initState() {
    super.initState();
    _app = own(
      AppView(
        widget.state.workspace,
        page: widget.page,
        block: widget.block,
        refused: widget.state.report,
        openRow: (href) => unawaited(widget.state.openAppRow(_entry, href)),
      )..open(),
    );
    own(
      follow(
        widget.state.workspace,
        BridgeResource(kind: .app, block: widget.block),
      ).listen((_) => unawaited(_load())),
    );
  }

  Future<void> _load() async {
    try {
      final summary = await widget.state.appSummary(_entry, fresh: true);
      if (mounted) setState(() => _summary = summary);
    } on Object {
      return;
    }
  }

  (String, String) _places() {
    final area = widget.state.areas.value.byId(
      widget.state.areaOfPage(widget.page),
    );
    return (area?.name ?? '', widget.state.titleOf(widget.page));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (area, page) = _places();
    final crumbs = [area, page, widget.title.isEmpty ? 'App' : widget.title];
    final muted = TextStyle(color: ws.textMuted);
    final draft = _summary?.draft;
    final versions = _summary?.versions ?? const <BridgeAppVersion>[];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          key: const Key('app-header'),
          height: WsMetrics.rowHeader,
          padding: const .only(left: WsMetrics.space7, right: WsMetrics.space4),
          child: Row(
            children: [
              Expanded(
                child: Row(
                  children: [
                    for (final (at, label) in crumbs.indexed) ...[
                      if (at > 0)
                        Padding(
                          padding: const .symmetric(
                            horizontal: WsMetrics.space2,
                          ),
                          child: Text('›', style: muted),
                        ),
                      Flexible(
                        child: OneLine(
                          label,
                          at == crumbs.length - 1
                              ? TextStyle(
                                  color: ws.text,
                                  fontWeight: WsMetrics.fwMedium,
                                )
                              : muted,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              Segments<_Part>(
                options: const [
                  (.app, 'App'),
                  (.code, 'Code'),
                  (.versions, 'Versions'),
                ],
                selected: _part,
                onSelect: (part) => setState(() {
                  _part = part;
                  _visited |= part == _Part.app;
                }),
              ),
            ],
          ),
        ),
        if (draft case final draft?)
          Align(
            alignment: .topCenter,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: WsMetrics.widthReading),
              child: Padding(
                padding: const .fromLTRB(
                  WsMetrics.space7,
                  WsMetrics.space2,
                  WsMetrics.space7,
                  0,
                ),
                child: AppDraftRow(
                  state: widget.state,
                  agents: widget.agents,
                  page: widget.page,
                  block: widget.block,
                  draft: draft,
                  next: nextAppVersion(versions),
                  onReview: () => setState(() => _part = _Part.code),
                  onChanged: () => unawaited(_load()),
                ),
              ),
            ),
          ),
        Expanded(
          child: Stack(
            fit: .expand,
            children: [
              if (_visited)
                Visibility(
                  visible: _part == _Part.app,
                  maintainState: true,
                  child: LayoutBuilder(
                    builder: (context, size) => ListenableBuilder(
                      listenable: _app,
                      builder: (context, _) => SingleChildScrollView(
                        padding: const .all(WsMetrics.space7),
                        child: Align(
                          alignment: .topCenter,
                          child: ConstrainedBox(
                            constraints: BoxConstraints(
                              maxWidth: WsMetrics.widthReading,
                            ),
                            child: _tree(size.maxHeight - WsMetrics.space7 * 2),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              switch (_part) {
                _Part.app => const SizedBox.shrink(),
                _Part.code => _CodeView(
                  state: widget.state,
                  page: widget.page,
                  block: widget.block,
                  summary: _summary,
                  review: widget.review,
                ),
                _Part.versions => SingleChildScrollView(
                  padding: const .all(WsMetrics.space7),
                  child: Align(
                    alignment: .topCenter,
                    child: ConstrainedBox(
                      constraints: BoxConstraints(
                        maxWidth: WsMetrics.widthReading,
                      ),
                      child: AppVersionsView(
                        state: widget.state,
                        agents: widget.agents,
                        versions: versions,
                        onRestore: (version) => unawaited(
                          applyAppVersion(
                            context,
                            widget.state,
                            page: widget.page,
                            block: widget.block,
                            version: version.number,
                            id: version.action,
                            restore: true,
                          ).then((_) => _load()),
                        ),
                      ),
                    ),
                  ),
                ),
              },
            ],
          ),
        ),
      ],
    );
  }

  Widget _tree(double height) {
    if (_app.tree != null) return CssView(app: _app, height: height);
    if (_app.error case final error?) {
      return AppErrorView(message: error, onAgain: _app.startAgain);
    }
    return const LoadingRow();
  }
}

class const _CodeView({
  required final WorkspaceState state,
  required final String page,
  required final String block,
  required final BridgeApp? summary,
  required final bool review,
}) extends StatefulWidget {
  @override
  State<_CodeView> createState() => _CodeViewState();
}

class _CodeViewState() extends State<_CodeView> with Owns, DiffFiles {
  late var _listing = _read();
  Map<String, String> _files = const {};
  String? _entry;

  @override
  final diffSettings = DiffSettingsController();

  BridgeAppDraft? get _draft => widget.summary?.draft;

  @override
  List<BridgeFileChange> get changes => [
    for (final change in _draft?.changes ?? const <BridgeFileLines>[])
      change.file,
  ];

  Set<String> get _changed => {for (final change in changes) change.path};

  @override
  Iterable<String> get unchangedFiles =>
      _files.keys.where((path) => !_changed.contains(path));

  @override
  Iterable<String> get walkedFiles =>
      treeOf(changes).map((row) => row.path).nonNulls;

  @override
  String? get shownFile {
    if (selectedFile case final chosen?
        when _files.containsKey(chosen) || _changed.contains(chosen)) {
      return chosen;
    }
    final first = _files.containsKey(_entry)
        ? _entry
        : _files.keys.followedBy(_changed).firstOrNull;
    return widget.review || _changed.contains(first)
        ? _changed.firstOrNull ?? first
        : first;
  }

  @override
  void didUpdateWidget(_CodeView old) {
    super.didUpdateWidget(old);
    if (old.summary == widget.summary) return;
    generation++;
    _listing = _read();
  }

  @override
  void showFile(String path) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) super.showFile(path);
      });

  Future<({String entry, Map<String, String> files})> _read() async {
    final listed = jsonDecode(
      await widget.state.workspace.appFiles(
        page: widget.page,
        block: widget.block,
      ),
    ) as Map<String, Object?>;
    return (
      entry: listed['entry']! as String,
      files: (listed['files']! as Map).cast<String, String>(),
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _listing,
    builder: (context, snapshot) {
      if (snapshot.hasError) {
        return Padding(
          padding: const .all(WsMetrics.space5),
          child: WarningNotice('${snapshot.error}', danger: true),
        );
      }
      final listed = snapshot.data;
      if (listed == null) return const LoadingRow();
      _entry = listed.entry;
      _files = listed.files;
      final lines = {
        for (final change in _draft?.changes ?? const <BridgeFileLines>[])
          change.file.path: DiffLines(change.lines),
      };
      final shown = shownFile;
      final source = _changed.contains(shown) ? null : _files[shown];
      return withFileKeys(
        child: withTree(
          files: changes,
          above: [
            for (final connection
                in _draft?.connections ?? const <BridgeDraftConnection>[])
              Padding(
                key: Key('review connection ${connection.alias}'),
                padding: const .symmetric(
                  horizontal: WsMetrics.space3,
                  vertical: WsMetrics.space2,
                ),
                child: OneLine(
                  connectionLine(connection),
                  smallStyle(context.ws.textMuted),
                ),
              ),
          ],
          stack: source != null
              ? _Source(name: shown!, text: source)
              : StackedDiff(
                  files: changes,
                  generation: generation,
                  load: (change) async =>
                      (lines: lines[change.path]!, note: null, open: null),
                  settings: diffSettings.value,
                  collapsed: collapsed,
                  onToggle: toggleFile,
                  keys: fileKeys,
                  controller: diffScroll,
                ),
        ),
      );
    },
  );
}

class const _Source({required final String name, required final String text})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: WsMetrics.rowHeader,
          padding: const .symmetric(horizontal: WsMetrics.space4),
          alignment: .centerLeft,
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Text(
                name,
                style: appType(
                  WsMetrics.fsCompact,
                  WsMetrics.lhCompact,
                  color: ws.text,
                  weight: WsMetrics.fwMedium,
                ),
              ),
              Text(
                'Tide edits Apps in drafts',
                style: appType(
                  WsMetrics.fsCompact,
                  WsMetrics.lhCompact,
                  color: ws.textMuted,
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: Container(
            color: ws.recess,
            padding: const .all(WsMetrics.space4),
            child: SingleChildScrollView(
              child: SelectableText(
                text,
                style:
                    appType(
                      WsMetrics.fsMono,
                      WsMetrics.lhMono,
                      color: ws.text,
                    ).copyWith(
                      fontFamily: WsMetrics.fontMono.first,
                      fontFamilyFallback: WsMetrics.fontMono,
                    ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
