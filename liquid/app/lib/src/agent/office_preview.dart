import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart';
import 'file_preview.dart';
import 'preview_failure.dart';
import 'sealed_engine.dart';
import 'sealed_preview.dart';

const _engineLimit = Duration(seconds: 40);
const _officeBytes = 50 * 1024 * 1024;
const _policy =
    'worker-src blob:; img-src blob: data:; font-src blob: data:; '
    "style-src 'unsafe-inline'; ";
const _scripts = [
  'unpack',
  'crypt',
  'xml',
  'external_url',
  'workbook',
  'word_parts',
  'office_lock',
  'office_archive',
  'office',
];
final _officeName = RegExp(r'\.(docx|xlsx|pptx)$', caseSensitive: false);
final _enginePart = RegExp(
  r'^(engine/(docx|xlsx|pptx)\.pack|viewer/[a-z_]+\.js|fonts/[\w-]+\.[ot]tf\.zst)$',
);
const _sharedParts = ['previews/external_url.js', 'previews/image_size.js'];

bool isOffice(String path) => _officeName.hasMatch(path);

class const OfficePreview({
  super.key,
  required super.session,
  required super.path,
}) extends SealedFile {
  @override
  State<OfficePreview> createState() => _OfficePreviewState();
}

class _OfficePreviewState()
    extends State<OfficePreview>
    with SealedPreview, DressedPreview {
  var _truncated = false;
  List<(int, String)>? _sheets;
  var _notice = '';
  int? _slides;
  String? _pages;
  var _index = 0;

  @override
  Future<void> open() => openWith(
    scripts: _scripts,
    start: 'startOffice',
    style: 'office.css',
    scriptSources: " blob: 'wasm-unsafe-eval'",
    policy: _policy,
    kind: _officeName.firstMatch(widget.path)![1]!.toLowerCase(),
    most: _officeBytes,
  );

  Future<void> _answerPart(String path) async {
    final asset = _enginePart.hasMatch(path)
        ? 'assets/office/$path'
        : _sharedParts.contains(path)
        ? 'assets/$path'
        : null;
    String? content;
    if (asset != null) {
      try {
        final data = await rootBundle.load(asset);
        content = base64Encode(Uint8List.sublistView(data));
      } on FlutterError {
        content = null;
      }
    }
    engine?.call('part', [path, content]);
  }

  @override
  void told(EngineMessage message) {
    switch (message['type']) {
      case 'part':
        unawaited(_answerPart(message['path']! as String));
      case 'link':
        unawaited(Links.open(message['url']! as String));
      case 'copy':
        final text = message['text']! as String;
        unawaited(Clipboard.setData(ClipboardData(text: text)));
      case 'failed':
        fail(previewFailure(message['code']! as String));
      case 'prepared':
        within(_engineLimit);
        setState(() => _truncated = message['truncated']! as bool);
      case 'sheets':
        arrived();
        setState(() {
          _sheets = [
            for (final tab
                in (message['tabs']! as List).cast<Map<String, Object?>>())
              ((tab['index']! as num).toInt(), tab['name']! as String),
          ];
          _index = (message['active']! as num).toInt();
          _notice = message['notice']! as String;
        });
      case 'pages':
        arrived();
        final count = (message['count']! as num).toInt();
        final more = message['more']! as bool;
        setState(
          () => _pages = more ? '$count+ pages' : counted(count, 'page'),
        );
      case 'slide':
        arrived();
        setState(() {
          _slides = (message['count']! as num).toInt();
          _index = (message['page']! as num).toInt();
        });
    }
  }

  void _select(int index) => engine?.call('select', [index]);

  @override
  Widget opened(BuildContext context) {
    final slides = _slides;
    final sheets = _sheets;
    final details = slides != null ? counted(slides, 'slide') : _pages;
    if (details == null && sheets == null) {
      return const Center(child: LoadingRow());
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        PreviewBar(
          child: Text(
            details == null
                ? counted(sheets!.length, 'sheet')
                : '$details · Fit to width',
            style: smallStyle(context.ws.textMuted),
          ),
        ),
        if (_truncated)
          const PreviewNotice(
            'Preview limited. Save it or open it in another app to read the '
            'full document.',
          ),
        if (_notice.isNotEmpty) PreviewNotice(_notice),
        if (slides != null) _slideBar(slides),
        Expanded(child: engine!.view(widget.path)),
        if (sheets != null) _sheetBar(sheets),
      ],
    );
  }

  Widget _slideBar(int count) => StepBar(
    kind: 'slide',
    onBack: _index == 0 ? null : () => _select(_index - 1),
    onNext: _index + 1 == count ? null : () => _select(_index + 1),
    child: Text(
      'Slide ${_index + 1} of $count',
      textAlign: .center,
      style: smallStyle(context.ws.text),
    ),
  );

  Widget _sheetBar(List<(int, String)> sheets) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: 'Sheets',
    child: Container(
      padding: const .all(WsMetrics.space1),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: context.ws.border)),
      ),
      child: SingleChildScrollView(
        scrollDirection: .horizontal,
        child: Segments<int>(
          options: sheets,
          selected: _index,
          onSelect: _select,
        ),
      ),
    ),
  );
}
