import 'dart:convert';
import 'dart:typed_data' show BytesBuilder;

import 'package:flutter/foundation.dart';

import '../pasted_keys/pasted_keys.dart';
import '../random_hex.dart';
import '../rust/api/private_text.dart';
import '../rust/api/session.dart';
import 'assistant_citation.dart';
import 'draft_context.dart';

typedef StashedFile = ({String name, bool image, Uint8List bytes});

class StashedPrompt({
  required final int stashedMs,
  required final String prompt,
  String? environment,
  final List<StashedFile> files = const [],
  final AssistantCitation? reply,
  final List<BridgeReviewComment> reviews = const [],
  final List<BridgeThreadReference> threads = const [],
}) {
  this : environment = securedKeysIn(prompt).isEmpty ? null : environment;

  final String? environment;
  Iterable<Uint8List> get _contents => files.map((file) => file.bytes);

  late final int bytes = _contents.fold(
    utf8.encode(prompt).length,
    (sum, bytes) => sum + bytes.length,
  );

  int get images => files.where((file) => file.image).length;

  Uint8List encode() {
    final head = utf8.encode(
      jsonEncode({
        'stashedMs': stashedMs,
        'prompt': prompt,
        'environment': ?environment,
        'files': [
          for (final file in files)
            {'name': file.name, 'image': file.image, 'size': file.bytes.length},
        ],
        if (reply case final reply?) 'reply': assistantCitationLink(reply),
        if (reviews.isNotEmpty)
          'reviews': reviews.map(reviewCommentJson).toList(),
        if (threads.isNotEmpty)
          'threads': threads.map(threadReferenceJson).toList(),
      }),
    );
    final text = BytesBuilder(copy: false)
      ..add(Uint8List(4)..buffer.asByteData().setUint32(0, head.length))
      ..add(head);
    _contents.forEach(text.add);
    return text.takeBytes();
  }

  static StashedPrompt? decode(Uint8List text) {
    try {
      var at = 4 + ByteData.sublistView(text).getUint32(0);
      final head = jsonDecode(utf8.decode(Uint8List.sublistView(text, 4, at)));
      if (head case {
        'stashedMs': final int stashedMs,
        'prompt': final String prompt,
        'files': final List<Object?> saved,
      }) {
        final files = <StashedFile>[];
        for (final file in saved) {
          if (file case {
            'name': final String name,
            'image': final bool image,
            'size': final int size,
          }) {
            final bytes = Uint8List.sublistView(text, at, at += size);
            files.add((name: name, image: image, bytes: bytes));
          } else {
            return null;
          }
        }
        final notes = <String>[];
        for (final json in _list(head['annotations'])) {
          if (json is! Map) return null;
          notes.add(_noteOf(json));
          if (json['size'] case final int size) {
            final bytes = Uint8List.sublistView(text, at, at += size);
            files.add((
              name: '${json['screenshot']}',
              image: true,
              bytes: bytes,
            ));
          }
        }
        if (at != text.length) return null;
        return StashedPrompt(
          stashedMs: stashedMs,
          prompt: [if (prompt.isNotEmpty) prompt, ...notes].join('\n\n'),
          environment: switch (head['environment']) {
            final String environment => environment,
            _ => null,
          },
          files: files,
          reply: switch (head['reply']) {
            final String link => assistantCitationsIn(
              link,
            ).firstOrNull?.citation,
            _ => null,
          },
          reviews: [
            for (final json in _list(head['reviews'])) ?reviewCommentOf(json),
          ],
          threads: [
            for (final json in _list(head['threads'])) ?threadReferenceOf(json),
          ],
        );
      }
    } on FormatException catch (_) {
    } on RangeError catch (_) {}
    return null;
  }
}

String _noteOf(Map<Object?, Object?> annotation) => [
  annotation['comment'],
  annotation['pageUrl'],
  for (final element in _list(annotation['elements']))
    if (element is Map) element['selector'] ?? element['tagName'],
  for (final change in _list(annotation['styleChanges']))
    if (change is Map)
      '${change['property']}: ${change['previousValue']} → ${change['value']}',
].whereType<String>().where((line) => line.isNotEmpty).join('\n');

List<Object?> _list(Object? json) => json is List<Object?> ? json : const [];

class PromptStash([final Future<LiquidPrivateText> Function()? _store])
    extends ValueNotifier<List<StashedPrompt>> {
  this : super(const []);

  static const prefix = 'stash-';
  static const most = 100;
  static const mostBytes = 100 * 1024 * 1024;
  static const mostTotalBytes = 200 * 1024 * 1024;

  final _names = <StashedPrompt, String>{};

  Future<void> ready() async => _store?.call();

  String? refusal(int bytes) {
    String limit(int bytes) => '${bytes ~/ (1024 * 1024)} MB';
    if (value.length >= most) {
      return 'The stash holds $most prompts. Restore or delete one to make '
          'room; the composer was left as-is.';
    }
    if (bytes > mostBytes) {
      return 'The stash takes up to ${limit(mostBytes)} per prompt with its '
          'files; the composer was left as-is.';
    }
    if (value.fold(bytes, (sum, entry) => sum + entry.bytes) > mostTotalBytes) {
      return 'The stash holds up to ${limit(mostTotalBytes)}. Restore or '
          'delete a prompt to make room; the composer was left as-is.';
    }
    return null;
  }

  Future<void> add(StashedPrompt entry) async {
    final store = await _store?.call();
    if (store != null) {
      final name = '$prefix${randomHex(16)}';
      try {
        await store.write(name: name, text: entry.encode());
      } on Object {
        await store.remove(name: name).catchError((Object _) {});
        rethrow;
      }
      _names[entry] = name;
    }
    value = [entry, ...value];
  }

  Future<void> remove(StashedPrompt entry) async {
    value = [
      for (final kept in value)
        if (!identical(kept, entry)) kept,
    ];
    if (_names.remove(entry) case final name?) {
      await (await _store!()).remove(name: name);
    }
  }

  void restore(Map<StashedPrompt, String> saved) {
    _names.addAll(saved);
    value = [...value, ...saved.keys]
      ..sort((a, b) => b.stashedMs.compareTo(a.stashedMs));
  }
}
