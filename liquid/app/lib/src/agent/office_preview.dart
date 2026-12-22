import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart';
import 'file_password.dart';
import 'file_preview.dart';
import 'file_tree.dart' show baseName;
import 'preview_failure.dart';
import 'sealed_engine.dart';
import 'sealed_preview.dart';

const _openLimit = Duration(seconds: 30);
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

class OfficePreview extends StatefulWidget {
  const OfficePreview({super.key, required this.session, required this.path});

  final SessionBackend session;
  final String path;

  @override
  State<OfficePreview> createState() => _OfficePreviewState();
}

class _OfficePreviewState extends State<OfficePreview>
    with SealedPreview, DressedPreview {
  bool? _incorrect;
  var _truncated = false;
  List<(int, String)>? _sheets;
  var _notice = '';
  int? _slides;
  String? _pages;
  var _index = 0;

  @override
  Future<void> open() async {
    try {
      final file = await widget.session.readAsset(widget.path);
      if (file.bytes.length > _officeBytes) {
        return fail(previewFailure('document-too-large'));
      }
      await begin(
        sealedEngineDocument(
          scripts: _scripts,
          start: 'startOffice',
          options: {
            'name': baseName(widget.path),
            'kind': _officeName.firstMatch(widget.path)![1]!.toLowerCase(),
            'look': look,
          },
          bytes: file.bytes,
          scriptSources: " blob: 'wasm-unsafe-eval'",
          policy: _policy,
          style: await previewPart('office.css'),
        ),
        within: _openLimit,
      );
    } on Object catch (error) {
      fail(error);
    }
  }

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
  void answered(EngineMessage message) {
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
      case 'password':
        arrived();
        setState(() => _incorrect = message['incorrect']! as bool);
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

  void _unlock(String password) {
    setState(() => _incorrect = null);
    within(_openLimit);
    engine?.call('open', [password]);
  }

  void _select(int index) => engine?.call('select', [index]);

  @override
  Widget build(BuildContext context) {
    if (failure case final failure?) return UnpreviewedFile(failure);
    if (_incorrect case final incorrect?) {
      return FilePassword(
        key: ValueKey(incorrect),
        incorrect: incorrect,
        onUnlock: _unlock,
      );
    }
    final slides = _slides;
    final sheets = _sheets;
    final details = slides != null ? counted(slides, 'slide') : _pages;
    if (details == null && sheets == null) {
      return const Center(child: LoadingRow());
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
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

  Widget _slideBar(int count) => PreviewBar(
    child: Row(
      spacing: WsMetrics.space2,
      children: [
        LiquidIconButton(
          icon: LucideIcons.chevronLeft,
          tooltip: 'Previous slide',
          disabledReason: 'This is the first slide',
          onPressed: _index == 0 ? null : () => _select(_index - 1),
        ),
        Expanded(
          child: Text(
            'Slide ${_index + 1} of $count',
            textAlign: TextAlign.center,
            style: smallStyle(context.ws.text),
          ),
        ),
        LiquidIconButton(
          icon: LucideIcons.chevronRight,
          tooltip: 'Next slide',
          disabledReason: 'This is the last slide',
          onPressed: _index + 1 == count ? null : () => _select(_index + 1),
        ),
      ],
    ),
  );

  Widget _sheetBar(List<(int, String)> sheets) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: 'Sheets',
    child: Container(
      padding: const EdgeInsets.all(WsMetrics.space1),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: context.ws.border)),
      ),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Segments<int>(
          options: sheets,
          selected: _index,
          onSelect: _select,
        ),
      ),
    ),
  );
}
