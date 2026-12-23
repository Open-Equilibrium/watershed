import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_lines.dart';
import '../diff/diff_model.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_draft.dart';
import 'app_error.dart';
import 'app_view.dart';
import 'css/css_view.dart';
import 'lookup.dart';
import 'workspace_state.dart';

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

class _AppPageState() extends State<AppPage> {
  late final AppView _app;
  late var _part = widget.review ? _Part.code : _Part.app;
  BridgeApp? _summary;

  BridgeAppEntry get _entry =>
      BridgeAppEntry(id: widget.block, page: widget.page, name: widget.title);

  @override
  void initState() {
    super.initState();
    _app = AppView(
      widget.state.workspace,
      page: widget.page,
      block: widget.block,
      refused: widget.state.report,
    )..open();
    unawaited(_load());
  }

  Future<void> _load({bool fresh = false}) async {
    try {
      final summary = await widget.state.appSummary(_entry, fresh: fresh);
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
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: at == crumbs.length - 1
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
                onSelect: (part) => setState(() => _part = part),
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
                  onChanged: () => unawaited(_load(fresh: true)),
                ),
              ),
            ),
          ),
        Expanded(
          child: switch (_part) {
            _Part.code => _CodeView(
              state: widget.state,
              page: widget.page,
              block: widget.block,
              draft: _summary?.draft,
              review: widget.review,
            ),
            _Part.versions => SingleChildScrollView(
              padding: const .all(WsMetrics.space7),
              child: Align(
                alignment: .topCenter,
                child: ConstrainedBox(
                  constraints: BoxConstraints(maxWidth: WsMetrics.widthReading),
                  child: AppVersionsView(
                    state: widget.state,
                    agents: widget.agents,
                    versions: versions,
                    onRestore: (version) => unawaited(
                      restoreVersion(
                        context,
                        widget.state,
                        page: widget.page,
                        block: widget.block,
                        version: version,
                      ).then((_) => _load(fresh: true)),
                    ),
                  ),
                ),
              ),
            ),
            _Part.app => LayoutBuilder(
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
          },
        ),
      ],
    );
  }

  Widget _tree(double height) {
    if (_app.tree != null) return CssView(app: _app, height: height);
    if (_app.error case final error?) return AppErrorView(message: error);
    return const LoadingRow();
  }
}

class const _CodeView({
  required final WorkspaceState state,
  required final String page,
  required final String block,
  required final BridgeAppDraft? draft,
  required final bool review,
}) extends StatefulWidget {
  @override
  State<_CodeView> createState() => _CodeViewState();
}

class _CodeViewState() extends State<_CodeView> {
  late final Future<(String, Map<String, String>)> _listing = _read();
  String? _chosen;

  Future<(String, Map<String, String>)> _read() async {
    final listed = jsonDecode(
      await widget.state.workspace.appFiles(
        page: widget.page,
        block: widget.block,
      ),
    ) as Map<String, Object?>;
    return (
      listed['entry']! as String,
      (listed['files']! as Map).cast<String, String>(),
    );
  }

  @override
  Widget build(BuildContext context) =>
      FutureBuilder<(String, Map<String, String>)>(
        future: _listing,
        builder: (context, snapshot) {
          if (snapshot.hasError) {
            return Padding(
              padding: const .all(WsMetrics.space5),
              child: WarningNotice('${snapshot.error}', danger: true),
            );
          }
          if (!snapshot.hasData) return const LoadingRow();
          final (entry, files) = snapshot.data!;
          final changes = {
            for (final change in widget.draft?.changes ?? <BridgeAppChange>[])
              change.path: change,
          };
          final names = {...files.keys, ...changes.keys}.toList()..sort();
          final firstChange = changes.keys.firstOrNull;
          final shown =
              _chosen ??
              (widget.review && firstChange != null
                  ? firstChange
                  : files.containsKey(entry)
                  ? entry
                  : names.first);
          final change = changes[shown];
          return Row(
            crossAxisAlignment: .stretch,
            children: [
              SizedBox(
                width: WsMetrics.widthSide * 0.6,
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    for (final connection
                        in widget.draft?.connections ??
                            const <BridgeDraftConnection>[])
                      Padding(
                        key: Key('review connection ${connection.alias}'),
                        padding: const .symmetric(
                          horizontal: WsMetrics.space3,
                          vertical: WsMetrics.space2,
                        ),
                        child: Text(
                          connectionLine(connection),
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: appType(
                            WsMetrics.fsSmall,
                            WsMetrics.lhSmall,
                            color: context.ws.textMuted,
                          ),
                        ),
                      ),
                    for (final name in names)
                      _FileRow(
                        name: name,
                        selected: name == shown,
                        status: changes[name]?.kind,
                        onTap: () => setState(() => _chosen = name),
                      ),
                  ],
                ),
              ),
              Expanded(
                child: change == null
                    ? _Source(name: shown, text: files[shown]!)
                    : _Diff(name: shown, patch: change.patch),
              ),
            ],
          );
        },
      );
}

class const _FileRow({
  required final String name,
  required final bool selected,
  required final BridgeAppChangeKind? status,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final color = selected ? ws.accent : ws.text;
    return InkWell(
      onTap: onTap,
      child: Container(
        height: WsMetrics.rowNav,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        color: selected ? ws.accentSubtle : null,
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Icon(LucideIcons.file, size: WsMetrics.iconMd, color: ws.textMuted),
            Expanded(
              child: Text(
                name,
                maxLines: 1,
                overflow: .ellipsis,
                style: appType(
                  WsMetrics.fsSide,
                  WsMetrics.lhSide,
                  color: color,
                ),
              ),
            ),
            if (status case final status?)
              Text(
                switch (status) {
                  .added => 'added',
                  .changed => 'changed',
                  .removed => 'removed',
                },
                style: appType(
                  WsMetrics.fsSmall,
                  WsMetrics.lhSmall,
                  color: ws.textMuted,
                ),
              ),
          ],
        ),
      ),
    );
  }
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

class const _Diff({required final String name, required final String patch})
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
          child: Text(
            name,
            style: appType(
              WsMetrics.fsCompact,
              WsMetrics.lhCompact,
              color: ws.text,
              weight: WsMetrics.fwMedium,
            ),
          ),
        ),
        Expanded(
          child: FutureBuilder<List<DiffLine>>(
            future: parsePatchInBackground(patch),
            builder: (context, snapshot) {
              if (!snapshot.hasData) return const LoadingRow();
              final lines = snapshot.data!;
              return ListView.builder(
                itemCount: lines.length,
                itemBuilder: (context, at) => UnifiedLineRow(line: lines[at]),
              );
            },
          ),
        ),
      ],
    );
  }
}
