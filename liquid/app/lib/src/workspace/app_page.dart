import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_lines.dart';
import '../diff/diff_model.dart';
import '../highlight.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_draft.dart';
import 'app_kit.dart';
import 'app_view.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';

enum _Part { app, code, versions }

class AppPage extends StatefulWidget {
  const AppPage({
    super.key,
    required this.state,
    required this.agents,
    required this.page,
    required this.block,
    required this.title,
    this.review = false,
  });

  final WorkspaceState state;
  final List<HostAgent> agents;
  final String page;
  final String block;
  final String title;
  final bool review;

  @override
  State<AppPage> createState() => _AppPageState();
}

class _AppPageState extends State<AppPage> {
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

  List<String> _crumbs() {
    final app = widget.title.isEmpty ? 'App' : widget.title;
    for (final area in widget.state.areas.value) {
      for (final page in widget.state.pages(area.id).value) {
        if (page.id == widget.page) {
          return [area.name, page.title.isEmpty ? untitled : page.title, app];
        }
      }
    }
    return [app];
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted);
    final draft = _summary?.draft;
    final versions = _summary?.versions ?? const <BridgeAppVersion>[];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          key: const Key('app-header'),
          height: WsMetrics.rowHeader,
          padding: const EdgeInsets.only(
            left: WsMetrics.space7,
            right: WsMetrics.space4,
          ),
          child: Row(
            children: [
              Expanded(
                child: ListenableBuilder(
                  listenable: widget.state.pagesChanged,
                  builder: (context, _) {
                    final crumbs = _crumbs();
                    return Row(
                      children: [
                        for (final (at, label) in crumbs.indexed) ...[
                          if (at > 0)
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: WsMetrics.space2,
                              ),
                              child: Text('›', style: muted),
                            ),
                          Flexible(
                            child: Text(
                              label,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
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
                    );
                  },
                ),
              ),
              Segments<_Part>(
                options: const [
                  (_Part.app, 'App'),
                  (_Part.code, 'Code'),
                  (_Part.versions, 'Versions'),
                ],
                selected: _part,
                onSelect: (part) => setState(() => _part = part),
              ),
            ],
          ),
        ),
        if (draft case final draft?)
          Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: WsMetrics.widthReading),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(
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
              padding: const EdgeInsets.all(WsMetrics.space7),
              child: Align(
                alignment: Alignment.topCenter,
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
            _Part.app => ListenableBuilder(
              listenable: _app,
              builder: (context, _) => SingleChildScrollView(
                padding: const EdgeInsets.all(WsMetrics.space7),
                child: Align(
                  alignment: Alignment.topCenter,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: WsMetrics.widthReading,
                    ),
                    child: _tree(),
                  ),
                ),
              ),
            ),
          },
        ),
      ],
    );
  }

  Widget _tree() {
    if (_app.tree case final tree?) return AppKit(node: tree, send: _app.send);
    if (_app.error case final error?) return AppErrorView(message: error);
    return const LoadingRow();
  }
}

class _CodeView extends StatefulWidget {
  const _CodeView({
    required this.state,
    required this.page,
    required this.block,
    required this.draft,
    required this.review,
  });

  final WorkspaceState state;
  final String page;
  final String block;
  final BridgeAppDraft? draft;
  final bool review;

  @override
  State<_CodeView> createState() => _CodeViewState();
}

class _CodeViewState extends State<_CodeView> {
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
              padding: const EdgeInsets.all(WsMetrics.space5),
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
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: WsMetrics.widthSide * 0.75,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(
                    WsMetrics.space4,
                    (WsMetrics.rowHeader - WsMetrics.rowNav) / 2,
                    WsMetrics.space3,
                    WsMetrics.space3,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final connection
                          in widget.draft?.connections ??
                              const <BridgeDraftConnection>[])
                        Padding(
                          key: Key('review connection ${connection.alias}'),
                          padding: const EdgeInsets.symmetric(
                            horizontal: WsMetrics.space4,
                            vertical: WsMetrics.space2,
                          ),
                          child: Text(
                            connectionLine(connection),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: appType(
                              WsMetrics.fsSmall,
                              WsMetrics.lhSmall,
                              color: context.ws.textMuted,
                            ),
                          ),
                        ),
                      for (final name in names)
                        _FileRow(
                          key: Key('app file $name'),
                          name: name,
                          selected: name == shown,
                          status: changes[name]?.kind,
                          onTap: () => setState(() => _chosen = name),
                        ),
                    ],
                  ),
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

class _FileRow extends StatelessWidget {
  const _FileRow({
    super.key,
    required this.name,
    required this.selected,
    required this.status,
    required this.onTap,
  });

  final String name;
  final bool selected;
  final BridgeAppChangeKind? status;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final radius = BorderRadius.circular(WsMetrics.radius);
    return InkWell(
      onTap: onTap,
      borderRadius: radius,
      child: Container(
        height: WsMetrics.rowNav,
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
        decoration: BoxDecoration(
          color: selected ? ws.selected : null,
          borderRadius: radius,
        ),
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Icon(LucideIcons.file, size: WsMetrics.iconMd, color: ws.textMuted),
            Expanded(
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: appType(
                  WsMetrics.fsSide,
                  WsMetrics.lhSide,
                  color: selected ? ws.text : ws.textMuted,
                ),
              ),
            ),
            if (status case final status?)
              Text(
                switch (status) {
                  BridgeAppChangeKind.added => 'added',
                  BridgeAppChangeKind.changed => 'changed',
                  BridgeAppChangeKind.removed => 'removed',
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

class _Source extends StatelessWidget {
  const _Source({required this.name, required this.text});

  final String name;
  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: WsMetrics.rowHeader,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          alignment: Alignment.centerLeft,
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
            padding: const EdgeInsets.all(WsMetrics.space4),
            child: SingleChildScrollView(
              child: SelectableText.rich(
                highlight(context, text, language: languageOf(name)),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _Diff extends StatelessWidget {
  const _Diff({required this.name, required this.patch});

  final String name;
  final String patch;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: WsMetrics.rowHeader,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          alignment: Alignment.centerLeft,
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
