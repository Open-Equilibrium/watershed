import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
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
const _pageLimit = Duration(seconds: 15);
const _policy =
    "img-src blob: data:; font-src blob: data:; media-src blob:; "
    "style-src 'unsafe-inline'; ";

bool isEpub(String path) => path.toLowerCase().endsWith('.epub');

typedef _Place = ({int index, String? anchor, String title});

class EpubPreview extends StatefulWidget {
  const EpubPreview({super.key, required this.session, required this.path});

  final SessionBackend session;
  final String path;

  @override
  State<EpubPreview> createState() => _EpubPreviewState();
}

class _EpubPreviewState extends State<EpubPreview>
    with SealedPreview, DressedPreview {
  int _size = 0;
  bool? _incorrect;
  Object? _chapterFailure;
  var _rightToLeft = false;
  var _chapters = const <({String? title, bool linear})>[];
  var _contents = const <_Place>[];
  var _index = 0;
  String? _anchor;
  String? _title;
  var _narrated = false;
  var _narrating = false;
  var _narrationFailed = false;

  @override
  Future<void> open() async {
    try {
      final file = await widget.session.readAsset(widget.path);
      _size = file.bytes.length;
      await begin(
        sealedEngineDocument(
          scripts: ['unpack', 'image_size', 'epub_media', 'epub', 'reader'],
          start: 'startReader',
          options: {'name': baseName(widget.path), 'look': look},
          bytes: file.bytes,
          policy: _policy,
          style: await previewPart('reader.css'),
        ),
        within: _openLimit,
      );
    } on Object catch (error) {
      fail(error);
    }
  }

  @override
  void answered(EngineMessage message) {
    int? whole(String name) => (message[name] as num?)?.toInt();
    switch (message['type']) {
      case 'link':
        unawaited(Links.open(message['url']! as String));
      case 'password':
        arrived();
        setState(() => _incorrect = message['incorrect']! as bool);
      case 'failed' when message['index'] == null:
        fail(previewFailure(message['code']! as String));
      case 'failed':
        arrived();
        setState(() {
          _index = whole('index')!;
          _chapterFailure = previewFailure(message['code']! as String);
          _narrated = false;
        });
      case 'narration':
        setState(() {
          _narrating = message['playing']! as bool;
          _narrationFailed = message['failed']! as bool;
        });
      case 'book':
        setState(() {
          _index = whole('first')!;
          _rightToLeft = message['rightToLeft']! as bool;
          _chapters = [
            for (final chapter in (message['chapters']! as List).cast<Map>())
              (
                title: chapter['title'] as String?,
                linear: chapter['linear']! as bool,
              ),
          ];
          _contents = [
            for (final place in (message['contents']! as List).cast<Map>())
              (
                index: (place['index']! as num).toInt(),
                anchor: place['anchor'] as String?,
                title: place['title']! as String,
              ),
          ];
        });
      case 'page':
        arrived();
        setState(() {
          final index = whole('index')!;
          if (index != _index || message.containsKey('title')) {
            _title = message['title'] as String?;
            _narrating = false;
            _narrationFailed = false;
          }
          _index = index;
          _anchor = message['anchor'] as String?;
          _narrated = message['narrated']! as bool;
          _chapterFailure = null;
        });
    }
  }

  void _unlock(String password) {
    setState(() => _incorrect = null);
    within(_openLimit);
    engine?.call('open', [password]);
  }

  void _show(int index, [String? anchor]) {
    within(_pageLimit);
    engine?.call('show', [index, anchor]);
  }

  String _named(int index) =>
      _chapters[index].title ??
      (index == _index ? _title : null) ??
      'Chapter ${index + 1}';

  List<_Place> get _places {
    final named = {for (final place in _contents) place.index};
    final places = [
      ..._contents,
      for (var index = 0; index < _chapters.length; index++)
        if (!named.contains(index))
          (index: index, anchor: null, title: _named(index)),
    ];
    final order = {for (final (at, place) in places.indexed) place: at};
    return places..sort(
      (a, b) => a.index != b.index
          ? a.index.compareTo(b.index)
          : order[a]!.compareTo(order[b]!),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (failure case final failure?) return UnpreviewedFile(failure);
    final engine = this.engine;
    if (engine == null) return const Center(child: LoadingRow());
    if (_incorrect case final incorrect?) {
      return FilePassword(incorrect: incorrect, onUnlock: _unlock);
    }
    final reader = engine.view(widget.path);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_chapters.length > 1 || _contents.length > 1)
          PreviewBar(child: _chapterBar()),
        if (_chapters.isNotEmpty)
          PreviewBar(
            child: readingBar(
              'Chapter ${_index + 1} of ${_chapters.length} · '
              '${formatBytes(_size)}',
            ),
          ),
        if (_narrated) PreviewBar(child: _narrationBar(context)),
        Expanded(
          child: Stack(
            fit: StackFit.expand,
            children: [
              reader,
              if (_chapters.isEmpty || _chapterFailure != null)
                ColoredBox(
                  color: context.ws.surface,
                  child: _chapterFailure == null
                      ? const Center(child: LoadingRow())
                      : FailedPreview(_chapterFailure!),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _chapterBar() {
    final places = _places;
    var at = places.indexWhere(
      (place) => place.index == _index && place.anchor == _anchor,
    );
    if (at < 0) at = places.indexWhere((place) => place.index == _index);
    final title = at < 0 ? _named(_index) : places[at].title;
    final before = _chapters
        .sublist(0, _index)
        .lastIndexWhere((chapter) => chapter.linear);
    final after = _chapters.indexWhere((chapter) => chapter.linear, _index + 1);
    return Row(
      textDirection: _rightToLeft ? TextDirection.rtl : TextDirection.ltr,
      spacing: WsMetrics.space2,
      children: [
        LiquidIconButton(
          icon: _rightToLeft
              ? LucideIcons.chevronRight
              : LucideIcons.chevronLeft,
          tooltip: 'Previous chapter',
          disabledReason: 'This is the first chapter',
          onPressed: before < 0 ? null : () => _show(before),
        ),
        Expanded(
          child: Align(
            child: MenuButton<_Place>(
              width: 320,
              fromChecked: true,
              entries: (choose) => [
                for (final (index, place) in places.indexed)
                  MenuRow(
                    label: place.title,
                    checked: index == at,
                    onTap: () => choose(place),
                  ),
              ],
              onSelected: (place) => _show(place.index, place.anchor),
              trigger: (open) => SecondaryButton(
                label: title,
                semanticsLabel: 'Chapter: $title',
                onPressed: open,
              ),
            ),
          ),
        ),
        LiquidIconButton(
          icon: _rightToLeft
              ? LucideIcons.chevronLeft
              : LucideIcons.chevronRight,
          tooltip: 'Next chapter',
          disabledReason: 'This is the last chapter',
          onPressed: after < 0 ? null : () => _show(after),
        ),
      ],
    );
  }

  Widget _narrationBar(BuildContext context) => Row(
    spacing: WsMetrics.space2,
    children: [
      SecondaryButton(
        label: _narrating ? 'Pause narration' : 'Read aloud',
        onPressed: () => engine?.call('narrate', const []),
      ),
      if (_narrationFailed)
        Text(
          'Could not play narration.',
          style: smallStyle(context.ws.textMuted),
        ),
    ],
  );
}
