import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../theme/theme.dart';
import 'file_find.dart';
import 'file_preview.dart';
import 'preview_failure.dart';
import 'rows_table.dart';
import 'sealed_engine.dart';
import 'sealed_preview.dart';

const _pageLimit = Duration(seconds: 15);
const _richTextBytes = 8 * 1024 * 1024;
const _documentBytes = 50 * 1024 * 1024;
const _policy = "img-src data:; style-src 'unsafe-inline'; ";
const _scripts = [
  'unpack',
  'crypt',
  'xml',
  'image_size',
  'document_xml',
  'open_document_lock',
  'open_document',
  'rich_text',
  'office_archive',
  'document_pages',
];
final _documentName = RegExp(r'\.(odt|ods|odp|rtf)$', caseSensitive: false);

bool isDocument(String path) => _documentName.hasMatch(path);

typedef _Sheet = ({
  String name,
  List<List<String>> rows,
  List<int> numbers,
  int columns,
  bool truncated,
});

class const DocumentPreview({
  super.key,
  required super.session,
  required super.path,
  required final FileFind find,
}) extends SealedFile {
  @override
  State<DocumentPreview> createState() => _DocumentPreviewState();
}

class _DocumentPreviewState()
    extends State<DocumentPreview>
    with SealedPreview, DressedPreview {
  var _slides = false;
  int? _pages;
  List<_Sheet>? _sheets;
  var _index = 0;

  @override
  Future<void> open() {
    final kind = _documentName.firstMatch(widget.path)![1]!.toLowerCase();
    return openWith(
      scripts: _scripts,
      start: 'startDocument',
      style: 'reader.css',
      policy: _policy,
      kind: kind,
      most: kind == 'rtf' ? _richTextBytes : _documentBytes,
    );
  }

  @override
  void told(EngineMessage message) {
    arrived();
    switch (message['type']) {
      case 'failed':
        fail(previewFailure(message['code']! as String));
      case 'document':
        within(_pageLimit);
        setState(() {
          _slides = message['navigation'] == 'slide';
          _pages = (message['titles']! as List).length;
        });
      case 'sheets':
        setState(() => _sheets = _read(message['sheets']! as List));
        stop();
    }
  }

  static List<_Sheet> _read(List<Object?> sheets) => [
    for (final (index, sheet) in sheets.cast<Map<String, Object?>>().indexed)
      (
        name: sheet['name'] as String? ?? 'Sheet ${index + 1}',
        columns: (sheet['columns']! as List).length,
        numbers: [
          for (final number in (sheet['numbers']! as List).cast<num>())
            number.toInt() + 1,
        ],
        rows: [
          [
            for (final column in (sheet['columns']! as List).cast<num>())
              columnLetters(column.toInt()),
          ],
          for (final row in (sheet['rows']! as List).cast<List<Object?>>())
            row.cast<String>(),
        ],
        truncated: sheet['truncated']! as bool,
      ),
  ];

  void _show(int index) {
    setState(() => _index = index);
    if (_sheets case final sheets?) {
      if (sheets[index].numbers.isEmpty) widget.find.clear();
      return;
    }
    within(_pageLimit);
    engine?.call('show', [index]);
  }

  @override
  Widget opened(BuildContext context) {
    if (_sheets case final sheets?) return _workbook(sheets);
    final pages = _pages;
    if (pages == null) return const Center(child: LoadingRow());
    final kind = _slides ? 'slide' : 'page';
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (pages > 1)
          _turner(
            kind,
            pages,
            Text(
              '${_slides ? 'Slide' : 'Page'} ${_index + 1} of $pages',
              textAlign: .center,
              style: smallStyle(context.ws.text),
            ),
          ),
        const PreviewNotice(
          'Text and images. Layout and embedded objects may differ from the '
          'original.',
        ),
        PreviewBar(
          child: readingBar('${counted(pages, kind)} · ${formatBytes(size)}'),
        ),
        Expanded(child: engine!.view(widget.path)),
      ],
    );
  }

  Widget _turner(String kind, int count, Widget middle) => StepBar(
    kind: kind,
    onBack: _index == 0 ? null : () => _show(_index - 1),
    onNext: _index + 1 == count ? null : () => _show(_index + 1),
    child: middle,
  );

  Widget _workbook(List<_Sheet> sheets) {
    final sheet = sheets[_index];
    final muted = smallStyle(context.ws.textMuted);
    final rows = sheet.numbers.length;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _turner(
          'sheet',
          sheets.length,
          Align(
            alignment: .centerStart,
            child: MenuButton<int>(
              width: 280,
              fromChecked: true,
              entries: (choose) => [
                for (final (
                      index,
                      (:name, columns: _, rows: _, numbers: _, truncated: _),
                    )
                    in sheets.indexed)
                  MenuRow(
                    label: name,
                    checked: index == _index,
                    onTap: () => choose(index),
                  ),
              ],
              onSelected: _show,
              trigger: (open) => SecondaryButton(
                label: sheet.name,
                semanticsLabel: 'Sheet: ${sheet.name}',
                onPressed: open,
              ),
            ),
          ),
        ),
        PreviewBar(
          child: Text(
            [
              'Sheet ${_index + 1} of ${sheets.length}',
              counted(rows, 'row'),
              counted(sheet.columns, 'column'),
              formatBytes(size),
            ].join(' · '),
            style: muted,
          ),
        ),
        PreviewNotice(
          'Cell values only. Charts, images, and formatting are not shown.'
          '${sheet.truncated ? ' Limited to 500 rows and 50 columns.' : ''}',
        ),
        Expanded(
          child: rows == 0
              ? Center(
                  child: Text(
                    sheet.truncated
                        ? 'This sheet has values beyond the previewed columns.'
                        : 'This sheet is empty.',
                    style: muted,
                  ),
                )
              : RowsTable(
                  key: ValueKey(_index),
                  name: '${widget.path}: ${sheet.name}',
                  rows: sheet.rows,
                  numbers: sheet.numbers,
                  find: widget.find,
                ),
        ),
      ],
    );
  }
}

String columnLetters(int index) =>
    (index < 26 ? '' : columnLetters(index ~/ 26 - 1)) +
    .fromCharCode(65 + index % 26);
