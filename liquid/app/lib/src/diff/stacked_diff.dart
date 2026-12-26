import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../highlight.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diff_lines.dart';
import 'diff_model.dart';
import 'review_comment_views.dart';
import 'review_comments.dart';
import 'diff_settings.dart';

typedef FilePatch = ({DiffLines lines, String? note, VoidCallback? open});

typedef DiffPlace = ({String path, int line});

void scrollToRow(
  State state,
  ScrollController scroll,
  GlobalKey row, {
  int by = 1,
  bool wrapped = false,
}) {
  final context = row.currentContext;
  if (context != null) {
    unawaited(
      Scrollable.ensureVisible(
        context,
        duration: const Duration(milliseconds: 150),
      ),
    );
    return;
  }
  if (!scroll.hasClients) return;
  final position = scroll.position;
  final pixels = position.pixels;
  final next = (pixels + by * position.viewportDimension).clamp(
    0.0,
    position.maxScrollExtent,
  );
  var again = wrapped;
  if (next != pixels) {
    scroll.jumpTo(next);
  } else if (!wrapped) {
    scroll.jumpTo(by > 0 ? 0 : position.maxScrollExtent);
    again = true;
  } else {
    return;
  }
  WidgetsBinding.instance.addPostFrameCallback((_) {
    if (state.mounted) scrollToRow(state, scroll, row, by: by, wrapped: again);
  });
}

class const DiffComments({
  required final List<BridgeReviewComment> comments,
  required final ReviewDraft? draft,
  required final ReviewSection section,
  required final void Function(String path, int index, {required bool extend})
  onSelect,
  required final VoidCallback onCancel,
  required final ValueChanged<BridgeReviewComment> onSubmit,
  required final ValueChanged<BridgeReviewComment> onDelete,
  final String submitLabel = 'Comment',
  final String? note,
  final TextEditingController? text,
}) {
  Iterable<BridgeReviewComment> endingAt(String path, int index) =>
      comments.where(
        (comment) =>
            comment.sectionId == section.id &&
            comment.filePath == path &&
            comment.endIndex == index,
      );

  ({int start, int end})? draftOn(String path) => switch (draft) {
    final draft? when draft.section == section.id && draft.path == path =>
      draftRange(draft),
    _ => null,
  };
}

class const StackedDiff({
  super.key,
  required final List<BridgeFileChange> files,
  required final int generation,
  required final Future<FilePatch> Function(BridgeFileChange change) load,
  required final DiffSettings settings,
  required final Set<String> collapsed,
  required final ValueChanged<String> onToggle,
  required final Map<String, GlobalKey> keys,
  required final ScrollController controller,
  final DiffPlace? place,
  final String? chosen,
  final FocusNode? focus,
  final DiffComments? comments,
  final Widget? Function(BridgeFileChange change)? headerTrailing,
  final Iterable<Widget> Function(BridgeFileChange change, DiffLine line)?
  below,
  final Widget? footer,
}) extends StatefulWidget {
  @override
  State<StackedDiff> createState() => StackedDiffState();
}

class _Patch(final int generation, final FilePatch result) {
  late final split = splitRows(result.lines);
  late final widest = {
    for (final line in result.lines.widest)
      switch (shownText(line)) {
        (:final text, cut: true) => '$text…',
        (:final text, cut: false) => text,
      },
  };
  late final changes = [
    for (var index = 0; index < result.lines.length; index++)
      if (result.lines.changedAt(index) &&
          (index == 0 || !result.lines.changedAt(index - 1)))
        index,
  ];
}

class StackedDiffState() extends State<StackedDiff> {
  final _requested = <String, (int, Future<_Patch>)>{};
  final _place = GlobalKey();
  final _loaded = <String, _Patch>{};

  static const _mostWaiting = 40;

  _Patch? _current(BridgeFileChange change) {
    final patch = _loaded[change.path];
    return patch?.generation == widget.generation ? patch : null;
  }

  Future<_Patch> _request(BridgeFileChange change) {
    final generation = widget.generation;
    if (_requested[change.path] case (final at, final patch)
        when at == generation) {
      return patch;
    }
    final patch = widget
        .load(change)
        .then((result) => _Patch(generation, result));
    _requested[change.path] = (generation, patch);
    unawaited(
      patch.then((patch) {
        if (!mounted || _requested[change.path]?.$1 != generation) return;
        setState(() => _loaded[change.path] = patch);
      }),
    );
    return patch;
  }

  Future<DiffPlace?> nextChange(DiffPlace from, int by) async {
    final files = widget.files;
    var at = math.max(0, files.indexWhere((file) => file.path == from.path));
    int? line = from.line;
    for (; at >= 0 && at < files.length; at += by) {
      final file = files[at];
      if (!widget.collapsed.contains(file.path)) {
        final changes = (await _request(file)).changes;
        final next = (by > 0 ? changes : changes.reversed)
            .where((change) => line == null || (change - line) * by > 0)
            .firstOrNull;
        if (next != null) return (path: file.path, line: next);
      }
      line = null;
    }
    return null;
  }

  void showPlace(int by) =>
      scrollToRow(this, widget.controller, _place, by: by);

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final wrap = widget.settings.wordWrap;
      final rows = ListView.builder(
        controller: widget.controller,
        itemCount: _rowCount(),
        itemBuilder: _rowAt,
      );
      return SingleChildScrollView(
        scrollDirection: .horizontal,
        physics: wrap ? const NeverScrollableScrollPhysics() : null,
        child: SizedBox(
          width: wrap
              ? constraints.maxWidth
              : math.max(constraints.maxWidth, _codeWidth(context)),
          child: rows,
        ),
      );
    },
  );

  int _rowCount() {
    var count = widget.footer == null ? 0 : 1;
    for (final change in widget.files) {
      count += 1 + _bodyCount(change);
    }
    return count;
  }

  int _bodyCount(BridgeFileChange change) {
    if (widget.collapsed.contains(change.path)) return 0;
    final patch = _current(change);
    if (patch == null) return 1;
    return _lineCount(patch) + (patch.result.note == null ? 0 : 1);
  }

  int _lineCount(_Patch patch) => widget.settings.layout == .split
      ? patch.split.length
      : patch.result.lines.length;

  Widget _rowAt(BuildContext context, int index) {
    var at = index;
    for (final change in widget.files) {
      if (at == 0) {
        return DiffHeader(
          key: widget.keys.putIfAbsent(change.path, GlobalKey.new),
          change: change,
          collapsed: widget.collapsed.contains(change.path),
          focus: change.path == widget.chosen ? widget.focus : null,
          onTap: () => widget.onToggle(change.path),
          trailing: widget.headerTrailing?.call(change),
        );
      }
      final body = _bodyCount(change);
      if (at <= body) return _body(context, change, at - 1);
      at -= body + 1;
    }
    return widget.footer ?? const SizedBox.shrink();
  }

  Widget _body(BuildContext context, BridgeFileChange change, int at) {
    final patch = _current(change);
    if (patch == null) {
      unawaited(_request(change));
      final lines = (change.added + change.removed).clamp(1, _mostWaiting);
      return SizedBox(height: lines * UnifiedLineRow.heightIn(context));
    }
    if (at == _lineCount(patch)) {
      final open = patch.result.open;
      return Padding(
        padding: const .all(WsMetrics.space3),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            Flexible(
              child: Text(
                patch.result.note!,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
            if (open != null)
              SecondaryButton(label: 'Open file', onPressed: open),
          ],
        ),
      );
    }
    return _Row(
      key: _placed(change, patch, at) ? _place : null,
      change: change,
      patch: patch,
      at: at,
      settings: widget.settings,
      comments: widget.comments,
      below: widget.below,
    );
  }

  bool _placed(BridgeFileChange change, _Patch patch, int at) {
    final place = widget.place;
    if (place == null || place.path != change.path) return false;
    if (widget.settings.layout == .stacked) return at == place.line;
    final (:left, :right) = patch.split[at];
    return left == place.line || right == place.line;
  }

  double _codeWidth(BuildContext context) {
    final style = DefaultTextStyle.of(context).style.merge(monoStyle(context));
    final scaler = MediaQuery.textScalerOf(context);
    final digit = measureText('0', style, scaler).width;
    final split = widget.settings.layout == .split;
    var widest = 0.0;
    for (final change in widget.files) {
      final patch = _current(change);
      if (patch == null) continue;
      final texts = patch.widest.fold(
        0.0,
        (wide, text) => math.max(wide, measureText(text, style, scaler).width),
      );
      final code =
          math.max(texts, patch.result.lines.columns * digit) +
          WsMetrics.space6;
      widest = math.max(
        widest,
        split ? 2 * (UnifiedLineRow.side + code) : UnifiedLineRow.gutter + code,
      );
    }
    return widest;
  }
}

class const _Row({
  super.key,
  required final BridgeFileChange change,
  required final _Patch patch,
  required final int at,
  required final DiffSettings settings,
  final DiffComments? comments,
  final Iterable<Widget> Function(BridgeFileChange change, DiffLine line)?
  below,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final language = languageOf(change.shown);
    final wrap = settings.wordWrap;
    final rowHeight = UnifiedLineRow.heightIn(context);
    Widget sized(Widget row) =>
        wrap ? row : SizedBox(height: rowHeight, child: row);
    final shared = comments;
    if (settings.layout == .split) {
      final (:left, :right) = patch.split[at];
      DiffLine? line(int? index) =>
          index == null ? null : patch.result.lines[index];
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          sized(
            SplitLineRow(
              left: line(left),
              right: line(right),
              language: language,
              wrap: wrap,
              selected: (line) => _selected(line.index),
              onComment: shared == null ? null : (line) => _select(line.index),
            ),
          ),
          for (final index in {?left, ?right}) ...[
            ..._commentsEndingAt(index),
            ...?below?.call(change, patch.result.lines[index]),
          ],
        ],
      );
    }
    final line = patch.result.lines[at];
    return Semantics(
      explicitChildNodes: true,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          sized(
            UnifiedLineRow(
              line: line,
              language: language,
              wrap: wrap,
              selected: _selected(at),
              onComment: shared != null && line.kind != .hunk
                  ? () => _select(at)
                  : null,
            ),
          ),
          ..._commentsEndingAt(at),
          ...?below?.call(change, line),
        ],
      ),
    );
  }

  bool _selected(int index) {
    final range = comments?.draftOn(change.path);
    return range != null && index >= range.start && index <= range.end;
  }

  void _select(int index) {
    final shift = HardwareKeyboard.instance.logicalKeysPressed.any(
      (key) =>
          key == LogicalKeyboardKey.shiftLeft ||
          key == LogicalKeyboardKey.shiftRight,
    );
    comments!.onSelect(change.path, index, extend: shift);
  }

  Iterable<Widget> _commentsEndingAt(int index) sync* {
    final shared = comments;
    if (shared == null) return;
    final lines = patch.result.lines;
    for (final comment in shared.endingAt(change.path, index)) {
      yield Padding(
        padding: const .all(WsMetrics.space3),
        child: ReviewCommentBlock(
          comment: comment,
          note: shared.note,
          onDelete: () => shared.onDelete(comment),
        ),
      );
    }
    final range = shared.draftOn(change.path);
    if (range == null || range.end != index) return;
    yield Padding(
      padding: const .all(WsMetrics.space3),
      child: ReviewCommentBox(
        rangeLabel: reviewCommentOf(
          section: shared.section,
          filePath: change.path,
          lines: lines,
          start: range.start,
          end: range.end,
          text: '',
        ).rangeLabel,
        submitLabel: shared.submitLabel,
        text: shared.text,
        onCancel: shared.onCancel,
        onComment: (text) => shared.onSubmit(
          reviewCommentOf(
            section: shared.section,
            filePath: change.path,
            lines: lines,
            start: range.start,
            end: range.end,
            text: text,
          ),
        ),
      ),
    );
  }
}

class const DiffHeader({
  super.key,
  required final BridgeFileChange change,
  required final bool collapsed,
  final FocusNode? focus,
  required final VoidCallback onTap,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: .merge([focus]),
      builder: (context, _) => Semantics(
        button: true,
        selected: focus == null ? null : true,
        liveRegion: focus?.hasPrimaryFocus,
        expanded: !collapsed,
        label: collapsed
            ? 'Expand ${change.shown}'
            : 'Collapse ${change.shown}',
        child: InkWell(
          onTap: onTap,
          child: Container(
            height: 36,
            decoration: BoxDecoration(
              color: ws.subtle,
              border: Border(top: BorderSide(color: ws.border)),
            ),
            child: Stack(
              fit: .expand,
              children: [
                Padding(
                  padding: const .all(2 * WsMetrics.focusWidth),
                  child: FocusRing(
                    shown: focus?.hasPrimaryFocus ?? false,
                    shape: RoundedRectangleBorder(
                      borderRadius: .circular(WsMetrics.radius),
                    ),
                    child: const SizedBox.expand(),
                  ),
                ),
                Padding(
                  padding: const .symmetric(horizontal: WsMetrics.space4),
                  child: Row(
                    children: [
                      Icon(
                        collapsed
                            ? LucideIcons.chevronRight
                            : LucideIcons.chevronDown,
                        size: 14,
                        color: ws.textFaint,
                      ),
                      const SizedBox(width: WsMetrics.space2),
                      Expanded(
                        child: Text(
                          change.shown,
                          overflow: .ellipsis,
                          style: monoStyle(context),
                        ),
                      ),
                      Text(
                        '+${change.added} −${change.removed}',
                        style: smallStyle(ws.textFaint),
                      ),
                      ?trailing,
                    ],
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

class const DiffToggle({
  super.key,
  required final String label,
  required final bool on,
  required final VoidCallback onTap,
  final bool action = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: action,
      toggled: action ? null : on,
      child: Material(
        type: .transparency,
        child: InkWell(
          onTap: onTap,
          borderRadius: .circular(WsMetrics.radius),
          child: Ink(
            height: 28,
            padding: const .symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              color: on ? ws.accentSubtle : null,
              border: on ? null : .all(color: ws.borderStrong),
              borderRadius: .circular(WsMetrics.radius),
            ),
            child: Center(
              widthFactor: 1,
              child: Text(
                label,
                style: compactStyle(
                  on ? ws.accent : ws.textMuted,
                  on ? WsMetrics.fwMedium : WsMetrics.fwRegular,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
