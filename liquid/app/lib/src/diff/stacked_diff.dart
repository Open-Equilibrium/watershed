import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../highlight.dart';
import '../rust/api/events.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diff_lines.dart';
import 'diff_model.dart';
import 'diff_settings.dart';

/// One file's parsed patch, or why it could not be shown.
typedef FilePatch = ({List<DiffLine> lines, String? note});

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
  });

  final BridgeFileChange change;
  final int generation;
  final Future<FilePatch> Function(BridgeFileChange change) load;
  final DiffSettings settings;
  final bool collapsed;
  final VoidCallback onToggle;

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
  });

  final BridgeFileChange change;
  final List<DiffLine> lines;
  final DiffSettings settings;

  @override
  Widget build(BuildContext context) {
    final language = languageOf(change.shown);
    final split = settings.layout == DiffLayout.split;
    final wrap = settings.wordWrap;
    final rows = <Widget>[
      if (split)
        for (final row in splitRows(lines))
          SplitLineRow(row: row, language: language, wrap: wrap)
      else
        for (final line in lines)
          UnifiedLineRow(line: line, language: language, wrap: wrap),
    ];
    if (wrap) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: rows,
      );
    }
    final scaler = MediaQuery.textScalerOf(context);
    final rowHeight = UnifiedLineRow.heightIn(scaler);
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
              children: [
                for (final row in rows) SizedBox(height: rowHeight, child: row),
              ],
            ),
          ),
        );
      },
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
