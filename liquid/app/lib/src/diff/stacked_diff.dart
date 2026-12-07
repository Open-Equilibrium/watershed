import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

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

/// One file's parsed patch, or why it could not be shown.
typedef FilePatch = ({List<DiffLine> lines, String? note});

/// The comment state the stacked diff shows and changes: the comments saved for the next message,
/// the draft being written and what each gesture does (ADR-0350).
class DiffComments {
  const DiffComments({
    required this.comments,
    required this.draft,
    required this.sectionId,
    required this.sectionTitle,
    required this.onSelect,
    required this.onCancel,
    required this.onSubmit,
    required this.onDelete,
  });

  final List<BridgeReviewComment> comments;
  final ReviewDraft? draft;

  /// The shown scope, as T3 Code names the section a comment belongs to.
  final String sectionId;
  final String sectionTitle;

  /// A line's number was pressed: starts a draft there, or with [extend] moves its end to there.
  final void Function(String path, int index, {required bool extend}) onSelect;
  final VoidCallback onCancel;
  final ValueChanged<BridgeReviewComment> onSubmit;
  final ValueChanged<BridgeReviewComment> onDelete;
}

/// Every changed file stacked, as T3 Code's diff does: a header per file with its chevron, and its
/// lines under it. A file's patch loads when its section first opens, so a collapsed file costs
/// nothing; a new [generation] reloads every patch.
class StackedDiff extends StatelessWidget {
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
  });

  final List<BridgeFileChange> files;
  final int generation;
  final Future<FilePatch> Function(BridgeFileChange change) load;
  final DiffSettings settings;
  final Set<String> collapsed;
  final ValueChanged<String> onToggle;

  /// Keys by path, so the view can scroll a file into place.
  final Map<String, GlobalKey> keys;
  final ScrollController controller;
  final DiffComments? comments;

  @override
  Widget build(BuildContext context) => ListView.builder(
    controller: controller,
    itemCount: files.length,
    itemBuilder: (context, index) {
      final change = files[index];
      return _FileSection(
        key: keys.putIfAbsent(change.path, GlobalKey.new),
        change: change,
        generation: generation,
        load: load,
        settings: settings,
        collapsed: collapsed.contains(change.path),
        onToggle: () => onToggle(change.path),
        comments: comments,
      );
    },
  );
}

class _FileSection extends StatefulWidget {
  const _FileSection({
    super.key,
    required this.change,
    required this.generation,
    required this.load,
    required this.settings,
    required this.collapsed,
    required this.onToggle,
    this.comments,
  });

  final BridgeFileChange change;
  final int generation;
  final Future<FilePatch> Function(BridgeFileChange change) load;
  final DiffSettings settings;
  final bool collapsed;
  final VoidCallback onToggle;
  final DiffComments? comments;

  @override
  State<_FileSection> createState() => _FileSectionState();
}

class _FileSectionState extends State<_FileSection> {
  Future<FilePatch>? _patch;
  int _loaded = -1;

  @override
  Widget build(BuildContext context) {
    if (!widget.collapsed && (_patch == null || _loaded != widget.generation)) {
      _loaded = widget.generation;
      _patch = widget.load(widget.change);
    }
    final patch = _patch;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Header(
          change: widget.change,
          collapsed: widget.collapsed,
          onTap: widget.onToggle,
        ),
        if (!widget.collapsed && patch != null)
          FutureBuilder<FilePatch>(
            future: patch,
            builder: (context, snapshot) {
              final result = snapshot.data;
              if (result == null) return const SizedBox(height: 0);
              final note = result.note;
              if (note != null) {
                return Padding(
                  padding: const EdgeInsets.all(WsMetrics.space3),
                  child: Text(
                    note,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                );
              }
              return _Lines(
                change: widget.change,
                lines: result.lines,
                settings: widget.settings,
                comments: widget.comments,
              );
            },
          ),
      ],
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({
    required this.change,
    required this.collapsed,
    required this.onTap,
  });

  final BridgeFileChange change;
  final bool collapsed;
  final VoidCallback onTap;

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
                style: TextStyle(
                  color: ws.textFaint,
                  fontSize: WsMetrics.fsSmall,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Lines extends StatelessWidget {
  const _Lines({
    required this.change,
    required this.lines,
    required this.settings,
    this.comments,
  });

  final BridgeFileChange change;
  final List<DiffLine> lines;
  final DiffSettings settings;

  /// Comments start on a line's number in either layout, and each shows under its last line.
  final DiffComments? comments;

  @override
  Widget build(BuildContext context) {
    final language = languageOf(change.shown);
    final split = settings.layout == DiffLayout.split;
    final wrap = settings.wordWrap;
    final scaler = MediaQuery.textScalerOf(context);
    final rowHeight = UnifiedLineRow.heightIn(scaler);
    Widget sized(Widget row) =>
        wrap ? row : SizedBox(height: rowHeight, child: row);
    final indexes = {for (final (index, line) in lines.indexed) line: index};
    final rows = <Widget>[
      if (split)
        for (final row in splitRows(lines)) ...[
          sized(
            SplitLineRow(
              row: row,
              language: language,
              wrap: wrap,
              selected: (line) => _selected(indexes[line]!),
              onComment: comments == null
                  ? null
                  : (line) => _select(indexes[line]!),
            ),
          ),
          for (final line in {row.left, row.right})
            if (line != null) ..._commentsEndingAt(indexes[line]),
        ]
      else
        for (final (index, line) in lines.indexed) ...[
          sized(
            UnifiedLineRow(
              line: line,
              language: language,
              wrap: wrap,
              selected: _selected(index),
              onComment: comments != null && line.kind != DiffKind.hunk
                  ? () => _select(index)
                  : null,
            ),
          ),
          ..._commentsEndingAt(index),
        ],
    ];
    if (wrap) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: rows,
      );
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        final style = DefaultTextStyle.of(context).style
            .merge(monoStyle(context));
        final widest = widestLines(lines);
        final code =
            math.max(
              widest.texts.fold(
                0.0,
                (wide, text) =>
                    math.max(wide, measureText(text, style, scaler).width),
              ),
              widest.columns * measureText('0', style, scaler).width,
            ) +
            WsMetrics.space6;
        return SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: SizedBox(
            width: math.max(
              constraints.maxWidth,
              split
                  ? 2 * (UnifiedLineRow.side + code)
                  : UnifiedLineRow.gutter + code,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: rows,
            ),
          ),
        );
      },
    );
  }

  bool _selected(int index) {
    final draft = comments?.draft;
    if (draft == null || draft.path != change.path) return false;
    final range = draftRange(draft);
    return index >= range.start && index <= range.end;
  }

  void _select(int index) {
    final shift = HardwareKeyboard.instance.logicalKeysPressed.any(
      (key) =>
          key == LogicalKeyboardKey.shiftLeft ||
          key == LogicalKeyboardKey.shiftRight,
    );
    comments!.onSelect(change.path, index, extend: shift);
  }

  /// The saved comments and the draft that end on [index], each under its last line.
  Iterable<Widget> _commentsEndingAt(int? index) sync* {
    final shared = comments;
    if (shared == null || index == null) return;
    for (final comment in shared.comments) {
      if (comment.filePath != change.path || comment.endIndex != index) {
        continue;
      }
      yield Padding(
        padding: const EdgeInsets.all(WsMetrics.space3),
        child: ReviewCommentBlock(
          comment: comment,
          onDelete: () => shared.onDelete(comment),
        ),
      );
    }
    final draft = shared.draft;
    if (draft == null || draft.path != change.path) return;
    final range = draftRange(draft);
    if (range.end != index) return;
    yield Padding(
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: ReviewCommentBox(
        rangeLabel: reviewCommentOf(
          sectionId: shared.sectionId,
          sectionTitle: shared.sectionTitle,
          filePath: change.path,
          lines: lines,
          start: range.start,
          end: range.end,
          text: '',
        ).rangeLabel,
        onCancel: shared.onCancel,
        onComment: (text) => shared.onSubmit(
          reviewCommentOf(
            sectionId: shared.sectionId,
            sectionTitle: shared.sectionTitle,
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

/// A toggle that reads as on or off, drawn as a labelled pill.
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

  /// A button that does something rather than switching a setting.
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
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          child: Ink(
            height: 28,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              color: on ? ws.accentSubtle : null,
              border: on ? null : Border.all(color: ws.borderStrong),
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: Center(
              widthFactor: 1,
              child: Text(
                label,
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  color: on ? ws.accent : ws.textMuted,
                  fontWeight: on ? WsMetrics.fwMedium : WsMetrics.fwRegular,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
