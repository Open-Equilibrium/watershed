import 'dart:math' as math;

const assistantCitationMaxLength = 8000;
const assistantCitationMaxCommentLength = 8000;
const _contextLength = 32;
const _labelLength = 64;
const _hrefPrefix = 't3-citation://v1/';

final _link = RegExp(r'\[Assistant quote\]\((t3-citation://v1/[^\s)]+)\)');
final _whitespace = RegExp(r'\s+');
final _pathUnsafe = RegExp(r"[!'()*]");
final _offset = RegExp(r'^\d{1,16}$');

class AssistantCitation {
  const AssistantCitation({
    required this.environmentId,
    required this.threadId,
    required this.messageId,
    required this.text,
    required this.start,
    required this.end,
    required this.prefix,
    required this.suffix,
    this.comment,
  });

  final String environmentId;
  final String threadId;
  final String messageId;
  final String text;
  final String? comment;
  final int start;
  final int end;
  final String prefix;
  final String suffix;

  AssistantCitation withComment(String? comment) => AssistantCitation(
    environmentId: environmentId,
    threadId: threadId,
    messageId: messageId,
    text: text,
    start: start,
    end: end,
    prefix: prefix,
    suffix: suffix,
    comment: comment,
  );

  String get label {
    final note = comment?.trim() ?? '';
    final preview = (note.isEmpty ? text : note).replaceAll(_whitespace, ' ');
    if (preview.length <= _labelLength) return preview;
    var stop = _labelLength;
    if (_isHighSurrogate(preview.codeUnitAt(stop - 1)) &&
        _isLowSurrogate(preview.codeUnitAt(stop))) {
      stop -= 1;
    }
    return '${preview.substring(0, stop)}…';
  }
}

/// Locates a selection in the message's rendered text. Offsets count
/// normalized whitespace, as T3 Code's citations do. A phrase that occurs
/// more than once is not located: a selection does not say which occurrence
/// it is.
AssistantCitation? citationOf({
  required String environmentId,
  required String threadId,
  required String messageId,
  required String source,
  required String selected,
}) {
  final quote = _normalized(selected).trim();
  if (quote.isEmpty) return null;
  final text = _normalized(source);
  final start = text.indexOf(quote);
  if (start < 0 || text.indexOf(quote, start + 1) >= 0) return null;
  final end = start + quote.length;
  var from = math.max(0, start - _contextLength);
  var to = math.min(text.length, end + _contextLength);
  if (_splitsPair(text, from)) from += 1;
  if (_splitsPair(text, to)) to -= 1;
  return AssistantCitation(
    environmentId: environmentId,
    threadId: threadId,
    messageId: messageId,
    text: selected,
    start: start,
    end: end,
    prefix: text.substring(from, start),
    suffix: text.substring(end, to),
  );
}

String assistantCitationLink(AssistantCitation citation) =>
    '[Assistant quote](${_href(citation)})';

/// Splits a sent message into its text and the citations its links carry.
({String body, List<AssistantCitation> citations}) splitAssistantCitations(
  String text,
) {
  final citations = <AssistantCitation>[];
  final body = text.replaceAllMapped(_link, (match) {
    final citation = _parse(match[1]!);
    if (citation == null) return match[0]!;
    citations.add(citation);
    return '';
  });
  return (body: body.trim(), citations: citations);
}

String _href(AssistantCitation citation) {
  final path = [
    citation.environmentId,
    citation.threadId,
    citation.messageId,
  ].map(_pathPart).join('/');
  final query = {
    'text': citation.text,
    'start': '${citation.start}',
    'end': '${citation.end}',
    'prefix': citation.prefix,
    'suffix': citation.suffix,
    'comment': ?citation.comment,
  };
  final pairs = [
    for (final entry in query.entries)
      '${entry.key}=${Uri.encodeQueryComponent(entry.value)}',
  ];
  return '$_hrefPrefix$path?${pairs.join('&')}';
}

String _pathPart(String value) => Uri.encodeComponent(value).replaceAllMapped(
  _pathUnsafe,
  (match) => '%${match[0]!.codeUnitAt(0).toRadixString(16).toUpperCase()}',
);

AssistantCitation? _parse(String href) {
  if (!href.startsWith(_hrefPrefix)) return null;
  final body = href.substring(_hrefPrefix.length);
  final split = body.indexOf('?');
  if (split < 0) return null;
  try {
    final ids = [
      for (final part in body.substring(0, split).split('/'))
        Uri.decodeComponent(part),
    ];
    final query = Uri.splitQueryString(body.substring(split + 1));
    if (ids.length != 3 ||
        const [
          'text',
          'start',
          'end',
          'prefix',
          'suffix',
        ].any((key) => !query.containsKey(key))) {
      return null;
    }
    final start = query['start']!;
    final end = query['end']!;
    if (!_offset.hasMatch(start) || !_offset.hasMatch(end)) return null;
    return AssistantCitation(
      environmentId: ids[0],
      threadId: ids[1],
      messageId: ids[2],
      text: query['text']!,
      start: int.parse(start),
      end: int.parse(end),
      prefix: query['prefix']!,
      suffix: query['suffix']!,
      comment: query['comment'],
    );
  } on FormatException {
    return null;
  }
}

String _normalized(String text) => text.replaceAll(_whitespace, ' ');

bool _splitsPair(String text, int offset) =>
    offset > 0 &&
    offset < text.length &&
    _isHighSurrogate(text.codeUnitAt(offset - 1)) &&
    _isLowSurrogate(text.codeUnitAt(offset));

bool _isHighSurrogate(int unit) => unit >= 0xd800 && unit <= 0xdbff;

bool _isLowSurrogate(int unit) => unit >= 0xdc00 && unit <= 0xdfff;
