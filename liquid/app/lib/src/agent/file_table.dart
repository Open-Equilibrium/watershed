import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../format.dart';
import '../theme/theme.dart';
import 'delimited_text.dart';
import 'file_find.dart';
import 'file_preview.dart';
import 'rows_table.dart';

final renderTable = ValueNotifier(true);

class FileTable extends StatefulWidget {
  const FileTable({
    super.key,
    required this.name,
    required this.text,
    required this.delimiter,
    required this.find,
  });

  final String name;
  final String text;
  final String delimiter;
  final FileFind find;

  @override
  State<FileTable> createState() => _FileTableState();
}

class _FileTableState extends State<FileTable> {
  late final _read = readDelimited(widget.text, widget.delimiter);
  late final _rows = _read.rows;
  late final _columns = columnCount(_rows);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PreviewBar(
          child: Text(
            '${counted(math.max(0, _rows.length - 1), 'row')} · '
            '${counted(_columns, 'column')}',
            style: muted,
          ),
        ),
        if (_read.columnsCut)
          const PreviewNotice(
            'Showing the first 1,024 columns. Source and Save retain every '
            'column.',
          ),
        Expanded(
          child: _rows.isEmpty
              ? Center(child: Text('This file is empty.', style: muted))
              : RowsTable(name: widget.name, rows: _rows, find: widget.find),
        ),
      ],
    );
  }
}
