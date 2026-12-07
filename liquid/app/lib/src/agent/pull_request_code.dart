import 'package:flutter/material.dart';

import '../diff/diff_model.dart';
import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef _Row = ({BridgePullRequestFile file, DiffLine? line});

class PullRequestCode extends StatefulWidget {
  const PullRequestCode({super.key, required this.files});

  final List<BridgePullRequestFile> files;

  @override
  State<PullRequestCode> createState() => _PullRequestCodeState();
}

class _PullRequestCodeState extends State<PullRequestCode> {
  final _lines = <String, List<DiffLine>>{};

  void _toggle(BridgePullRequestFile file) => setState(() {
    if (_lines.remove(file.path) == null) {
      _lines[file.path] = parsePatch(file.patch);
    }
  });

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (widget.files.isEmpty) {
      return Center(
        child: Text('No changed files.', style: TextStyle(color: ws.textMuted)),
      );
    }
    final rows = <_Row>[
      for (final file in widget.files) ...[
        (file: file, line: null),
        for (final line in _lines[file.path] ?? const <DiffLine>[])
          (file: file, line: line),
      ],
    ];
    return ListView.builder(
      itemCount: rows.length,
      itemBuilder: (context, index) {
        final row = rows[index];
        final line = row.line;
        if (line == null) {
          final open = _lines.containsKey(row.file.path);
          return _FileRow(
            file: row.file,
            open: open,
            onTap: () => _toggle(row.file),
          );
        }
        return _PatchLine(line: line);
      },
    );
  }
}

class _FileRow extends StatelessWidget {
  const _FileRow({required this.file, required this.open, required this.onTap});

  final BridgePullRequestFile file;
  final bool open;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final mono = monoStyle(context)
        .copyWith(fontSize: WsMetrics.fsSmall, fontWeight: WsMetrics.fwRegular);
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space2,
        ),
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Icon(
              open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
              size: 14,
              color: ws.textMuted,
            ),
            Expanded(
              child: Text(
                file.path,
                overflow: TextOverflow.ellipsis,
                style: mono.copyWith(color: ws.text),
              ),
            ),
            Text(
              '+${file.added}',
              style: mono.copyWith(
                color: file.added > 0 ? ws.success : ws.textMuted,
              ),
            ),
            Text(
              '−${file.removed}',
              style: mono.copyWith(
                color: file.removed > 0 ? ws.danger : ws.textMuted,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _PatchLine extends StatelessWidget {
  const _PatchLine({required this.line});

  final DiffLine line;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (background, mark) = switch (line.kind) {
      DiffKind.added => (ws.diffAdd, '+'),
      DiffKind.removed => (ws.diffDel, '−'),
      DiffKind.hunk => (ws.subtle, ''),
      DiffKind.context => (Colors.transparent, ''),
    };
    final mono = monoStyle(context).copyWith(
      fontSize: WsMetrics.fsSmall,
      color: line.kind == DiffKind.hunk ? ws.textMuted : ws.text,
    );
    return ColoredBox(
      color: background,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: 1,
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(width: 16, child: Text(mark, style: mono)),
            Expanded(child: Text(shownText(line.text).text, style: mono)),
          ],
        ),
      ),
    );
  }
}
