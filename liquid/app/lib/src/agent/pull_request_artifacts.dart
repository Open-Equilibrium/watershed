import 'dart:async';
import 'dart:math' show min;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'artifact_webkit.dart';
import 'page_notice.dart';
import 'session_menus.dart';

const _freshFor = Duration(minutes: 1);
const _sourceHeight = 320.0;
const _pieceLength = 2000;

typedef ArtifactView = Widget Function(String page, String name);

class PullRequestArtifacts extends StatefulWidget {
  const PullRequestArtifacts({
    super.key,
    required this.state,
    required this.git,
    required this.url,
    required this.number,
    required this.head,
    required this.refreshes,
    required this.active,
  });

  final SessionState state;
  final GitBackend git;
  final String url;
  final int number;
  final String? head;
  final int refreshes;
  final bool active;

  static ArtifactView view = webKitArtifactView;

  @override
  State<PullRequestArtifacts> createState() => _PullRequestArtifactsState();
}

class _PullRequestArtifactsState extends State<PullRequestArtifacts> {
  var _page = 1;
  int? _open;
  var _reads = 0;
  DateTime? _readAt;
  BridgePullRequestArtifacts? _read;
  Object? _error;

  BridgeArtifactPage get _place =>
      BridgeArtifactPage(number: widget.number, head: widget.head, page: _page);

  @override
  void initState() {
    super.initState();
    if (widget.active) unawaited(_refresh());
  }

  @override
  void didUpdateWidget(PullRequestArtifacts old) {
    super.didUpdateWidget(old);
    if (old.head != widget.head) {
      _show(1);
    } else if (widget.active &&
        (old.refreshes != widget.refreshes || !old.active && !_fresh)) {
      unawaited(_refresh());
    }
  }

  bool get _fresh {
    final at = _readAt;
    return at != null && DateTime.now().difference(at) < _freshFor;
  }

  void _show(int page) {
    _page = page;
    _open = null;
    _read = null;
    _error = null;
    _readAt = null;
    if (widget.active) {
      unawaited(_refresh());
    } else {
      _reads++;
    }
  }

  Future<void> _refresh() async {
    final read = ++_reads;
    BridgePullRequestArtifacts? found;
    Object? error;
    try {
      found = await widget.git.pullRequestArtifacts(_place);
    } on Object catch (caught) {
      error = caught;
    }
    if (!mounted || read != _reads) return;
    setState(() {
      _error = error;
      if (error != null) return;
      _read = found;
      _readAt = DateTime.now();
    });
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.active) return const SizedBox.shrink();
    final read = _read;
    final error = _error;
    if (read == null && error == null) return const LoadingRow();
    if (error == null && _page == 1 && read!.items.isEmpty) {
      return const PageNotice(
        'No artifacts for this revision',
        align: TextAlign.center,
      );
    }
    final more = read?.more ?? false;
    return ListView(
      key: ValueKey(_page),
      padding: const EdgeInsets.only(bottom: WsMetrics.space4),
      children: [
        if (error != null)
          WarningNotice(
            'Could not load artifacts. $error',
            actions: [
              SecondaryButton(
                label: 'Try again',
                onPressed: () => unawaited(_refresh()),
              ),
            ],
          ),
        for (final item in read?.items ?? const <BridgePullRequestArtifact>[])
          _row(item),
        if (_page > 1 || more)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: WsMetrics.space3),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                SecondaryButton(
                  label: 'Previous',
                  disabledReason: 'This is the first page',
                  onPressed: _page == 1
                      ? null
                      : () => setState(() => _show(_page - 1)),
                ),
                SecondaryButton(
                  label: 'Next',
                  disabledReason: 'This is the last page',
                  onPressed: more
                      ? () => setState(() => _show(_page + 1))
                      : null,
                ),
              ],
            ),
          ),
      ],
    );
  }

  Widget _row(BridgePullRequestArtifact item) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final html = item.htmlUpdated;
    final markdown = item.markdown;
    final folds = markdown != null || html != null;
    final open = folds && _open == item.number;
    void onGitHub() => unawaited(
      openLink(widget.state, '${widget.url}/artifacts/${item.number}'),
    );
    return DecoratedBox(
      decoration: ruledBox(ws),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Semantics(
            button: folds,
            link: !folds,
            expanded: folds ? open : null,
            child: InkWell(
              key: Key('artifact ${item.number}'),
              onTap: folds
                  ? () => setState(() => _open = open ? null : item.number)
                  : onGitHub,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  vertical: WsMetrics.space2,
                  horizontal: WsMetrics.space1,
                ),
                child: Row(
                  spacing: WsMetrics.space2,
                  children: [
                    Icon(
                      html == null ? LucideIcons.fileText : LucideIcons.code,
                      size: WsMetrics.iconSm,
                      color: ws.textMuted,
                    ),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            item.name,
                            style: compactStyle(ws.text, WsMetrics.fwMedium),
                          ),
                          if (item.author != null || item.commit != null)
                            Row(
                              spacing: WsMetrics.space2,
                              children: [
                                if (item.author case final author?)
                                  Flexible(
                                    child: Text(
                                      '@$author',
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: muted,
                                    ),
                                  ),
                                if (item.commit case final commit?)
                                  Text(
                                    commit.substring(0, min(7, commit.length)),
                                    style: monoStyle(context).copyWith(
                                      fontSize: WsMetrics.fsSmall,
                                      color: ws.textMuted,
                                    ),
                                  ),
                              ],
                            ),
                        ],
                      ),
                    ),
                    Icon(
                      !folds
                          ? LucideIcons.externalLink
                          : open
                          ? LucideIcons.chevronDown
                          : LucideIcons.chevronRight,
                      size: WsMetrics.iconSm,
                      color: ws.textMuted,
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (open) ...[
            if (markdown != null)
              Padding(
                padding: const EdgeInsets.all(WsMetrics.space2),
                child: MarkdownView(text: markdown, chat: true),
              ),
            if (html != null)
              _HtmlArtifact(
                key: ValueKey((item.number, html)),
                name: item.name,
                read: () => widget.git.pullRequestArtifactHtml(
                  _place,
                  item.number,
                  html,
                ),
              ),
            Align(
              alignment: Alignment.centerLeft,
              child: GhostButton(
                label: 'Open on GitHub',
                icon: LucideIcons.externalLink,
                onPressed: onGitHub,
              ),
            ),
          ],
        ],
      ),
    );
  }
}

class _HtmlArtifact extends StatefulWidget {
  const _HtmlArtifact({super.key, required this.name, required this.read});

  final String name;
  final Future<BridgeArtifactHtml?> Function() read;

  @override
  State<_HtmlArtifact> createState() => _HtmlArtifactState();
}

class _HtmlArtifactState extends State<_HtmlArtifact> {
  late final _reading = widget.read();
  var _preview = false;
  List<String>? _lines;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return FutureBuilder(
      future: _reading,
      builder: (context, read) {
        if (read.connectionState != ConnectionState.done) {
          return const LoadingRow();
        }
        final html = read.data;
        if (html == null) {
          final error = read.error;
          return Padding(
            padding: const EdgeInsets.all(WsMetrics.space3),
            child: Text(
              error == null ? 'Preview unavailable' : '$error',
              style: smallStyle(ws.textMuted),
            ),
          );
        }
        return Container(
          margin: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          decoration: roundedBox(null, border: ws.border),
          clipBehavior: Clip.antiAlias,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.all(WsMetrics.space1),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Segments<bool>(
                      dense: true,
                      options: const [(false, 'Source'), (true, 'Preview')],
                      selected: _preview,
                      onSelect: (preview) => setState(() => _preview = preview),
                    ),
                    Text('HTML', style: smallStyle(ws.textMuted)),
                  ],
                ),
              ),
              if (_preview)
                SizedBox(
                  height: MediaQuery.sizeOf(context).height * 0.6,
                  child: PullRequestArtifacts.view(html.page, widget.name),
                )
              else
                _source(html.source),
            ],
          ),
        );
      },
    );
  }

  Widget _source(String source) {
    final lines = _lines ??= [
      for (final line in source.split('\n'))
        if (line.length <= _pieceLength)
          line
        else
          for (var from = 0; from < line.length; from += _pieceLength)
            line.substring(from, min(from + _pieceLength, line.length)),
    ];
    final style = monoStyle(context).copyWith(fontSize: WsMetrics.fsSmall);
    return ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: _sourceHeight),
      child: SelectionArea(
        child: ListView.builder(
          shrinkWrap: lines.length < 40,
          padding: const EdgeInsets.all(WsMetrics.space3),
          itemCount: lines.length,
          itemBuilder: (context, index) => Text(lines[index], style: style),
        ),
      ),
    );
  }
}
