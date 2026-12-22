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

typedef FilePatch = ({List<DiffLine> lines, String? note, VoidCallback? open});

void scrollToFile(
  State state,
  ScrollController scroll,
  Map<String, GlobalKey> keys,
  String path, {
  bool wrapped = false,
}) {
  final context = keys[path]?.currentContext;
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
  final next = math.min(
    pixels + position.viewportDimension,
    position.maxScrollExtent,
  );
  var again = wrapped;
  if (next > pixels) {
    scroll.jumpTo(next);
  } else if (!wrapped) {
    scroll.jumpTo(0);
    again = true;
  } else {
    return;
  }
  WidgetsBinding.instance.addPostFrameCallback((_) {
    if (state.mounted) {
      scrollToFile(state, scroll, keys, path, wrapped: again);
    }
  });
}

class DiffComments {
  const DiffComments({
    required this.comments,
    required this.draft,
    required this.section,
    required this.onSelect,
    required this.onCancel,
    required this.onSubmit,
    required this.onDelete,
    this.submitLabel = 'Comment',
    this.note,
    this.text,
  });

  final TextEditingController? text;

  final String submitLabel;
  final String? note;

  final List<BridgeReviewComment> comments;
  final ReviewDraft? draft;

  final ReviewSection section;

  final void Function(String path, int index, {required bool extend}) onSelect;
  final VoidCallback onCancel;
  final ValueChanged<BridgeReviewComment> onSubmit;
  final ValueChanged<BridgeReviewComment> onDelete;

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

class StackedDiff extends StatefulWidget {
  const StackedDiff({
    super.key,
    required this.files,
    required this.generation,
    required this.load,
    required this.settings,
    required this.collapsed,
    required this.onToggle,
    required this.keys,
    required this.controller,
    this.comments,
    this.headerTrailing,
    this.below,
    this.footer,
  });

  final Widget? Function(BridgeFileChange change)? headerTrailing;
  final Iterable<Widget> Function(BridgeFileChange change, DiffLine line)?
  below;
  final Widget? footer;

  final List<BridgeFileChange> files;
  final int generation;
  final Future<FilePatch> Function(BridgeFileChange change) load;
  final DiffSettings settings;
  final Set<String> collapsed;
  final ValueChanged<String> onToggle;

  final Map<String, GlobalKey> keys;
  final ScrollController controller;
  final DiffComments? comments;

  @override
  State<StackedDiff> createState() => _StackedDiffState();
}

class _Patch {
  _Patch(this.generation, this.result);

  final int generation;
  final FilePatch result;
  late final split = splitRows(result.lines);
  late final indexes = {
    for (final (index, line) in result.lines.indexed) line: index,
  };
  late final widest = widestLines(result.lines);
}

class _StackedDiffState extends State<StackedDiff> {
  final _requested = <String, int>{};
  final _loaded = <String, _Patch>{};

  static const _mostWaiting = 40;

  _Patch? _current(BridgeFileChange change) {
    final patch = _loaded[change.path];
    return patch?.generation == widget.generation ? patch : null;
  }

  void _requestLoad(BridgeFileChange change) {
    final generation = widget.generation;
    if (_requested[change.path] == generation) return;
    _requested[change.path] = generation;
    unawaited(
      widget.load(change).then((result) {
        if (!mounted || _requested[change.path] != generation) return;
        setState(() {
          _loaded[change.path] = _Patch(generation, result);
        });
      }),
    );
  }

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
        scrollDirection: Axis.horizontal,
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

  int _lineCount(_Patch patch) => widget.settings.layout == DiffLayout.split
      ? patch.split.length
      : patch.result.lines.length;

  Widget _rowAt(BuildContext context, int index) {
    var at = index;
    for (final change in widget.files) {
      if (at == 0) {
        return _Header(
          key: widget.keys.putIfAbsent(change.path, GlobalKey.new),
          change: change,
          collapsed: widget.collapsed.contains(change.path),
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
      _requestLoad(change);
      final lines = (change.added + change.removed).clamp(1, _mostWaiting);
      return SizedBox(height: lines * UnifiedLineRow.heightIn(context));
    }
    if (at == _lineCount(patch)) {
      final open = patch.result.open;
      return Padding(
        padding: const EdgeInsets.all(WsMetrics.space3),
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
      change: change,
      patch: patch,
      at: at,
      settings: widget.settings,
      comments: widget.comments,
      below: widget.below,
    );
  }

  double _codeWidth(BuildContext context) {
    final style = DefaultTextStyle.of(context).style.merge(monoStyle(context));
    final scaler = MediaQuery.textScalerOf(context);
    final digit = measureText('0', style, scaler).width;
    final split = widget.settings.layout == DiffLayout.split;
    var widest = 0.0;
    for (final change in widget.files) {
      final patch = _current(change);
      if (patch == null) continue;
      final texts = patch.widest.texts.fold(
        0.0,
        (wide, text) => math.max(wide, measureText(text, style, scaler).width),
      );
      final code =
          math.max(texts, patch.widest.columns * digit) + WsMetrics.space6;
      widest = math.max(
        widest,
        split ? 2 * (UnifiedLineRow.side + code) : UnifiedLineRow.gutter + code,
      );
    }
    return widest;
  }
}

class _Row extends StatelessWidget {
  const _Row({
    required this.change,
    required this.patch,
    required this.at,
    required this.settings,
    this.comments,
    this.below,
  });

  final BridgeFileChange change;
  final _Patch patch;
  final int at;
  final DiffSettings settings;
  final DiffComments? comments;
  final Iterable<Widget> Function(BridgeFileChange change, DiffLine line)?
  below;

  @override
  Widget build(BuildContext context) {
    final language = languageOf(change.shown);
    final wrap = settings.wordWrap;
    final rowHeight = UnifiedLineRow.heightIn(context);
    Widget sized(Widget row) =>
        wrap ? row : SizedBox(height: rowHeight, child: row);
    final shared = comments;
    if (settings.layout == DiffLayout.split) {
      final row = patch.split[at];
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          sized(
            SplitLineRow(
              row: row,
              language: language,
              wrap: wrap,
              selected: (line) => _selected(patch.indexes[line]!),
              onComment: shared == null
                  ? null
                  : (line) => _select(patch.indexes[line]!),
            ),
          ),
          for (final line in {row.left, row.right})
            if (line != null) ...[
              ..._commentsEndingAt(patch.indexes[line]!),
              ...?below?.call(change, line),
            ],
        ],
      );
    }
    final line = patch.result.lines[at];
    return Semantics(
      explicitChildNodes: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          sized(
            UnifiedLineRow(
              line: line,
              language: language,
              wrap: wrap,
              selected: _selected(at),
              onComment: shared != null && line.kind != DiffKind.hunk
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
        padding: const EdgeInsets.all(WsMetrics.space3),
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
      padding: const EdgeInsets.all(WsMetrics.space3),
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

class _Header extends StatelessWidget {
  const _Header({
    super.key,
    required this.change,
    required this.collapsed,
    required this.onTap,
    this.trailing,
  });

  final BridgeFileChange change;
  final bool collapsed;
  final VoidCallback onTap;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      expanded: !collapsed,
      label: collapsed ? 'Expand ${change.shown}' : 'Collapse ${change.shown}',
      child: InkWell(
        onTap: onTap,
        child: Container(
          height: 36,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          decoration: BoxDecoration(
            color: ws.subtle,
            border: Border(top: BorderSide(color: ws.border)),
          ),
          child: Row(
            children: [
              Icon(
                collapsed ? LucideIcons.chevronRight : LucideIcons.chevronDown,
                size: 14,
                color: ws.textFaint,
              ),
              const SizedBox(width: WsMetrics.space2),
              Expanded(
                child: Text(
                  change.shown,
                  overflow: TextOverflow.ellipsis,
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
      ),
    );
  }
}

class DiffToggle extends StatelessWidget {
  const DiffToggle({
    super.key,
    required this.label,
    required this.on,
    required this.onTap,
    this.action = false,
  });

  final String label;
  final bool on;
  final VoidCallback onTap;

  final bool action;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: action,
      toggled: action ? null : on,
      child: Material(
        type: MaterialType.transparency,
        child: InkWell(
          onTap: onTap,
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          child: Ink(
            height: 28,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              color: on ? ws.accentSubtle : null,
              border: on ? null : Border.all(color: ws.borderStrong),
              borderRadius: BorderRadius.circular(WsMetrics.radius),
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
