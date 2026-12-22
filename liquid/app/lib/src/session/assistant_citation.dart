import 'dart:math' as math;

const assistantCitationMaxLength = 8000;
const assistantCitationMaxCommentLength = 8000;
const _contextLength = 32;
const _labelLength = 64;
const _maxIdLength = 4096;
const _maxSafeInteger = 9007199254740991;
const _requiredKeys = ['text', 'start', 'end', 'prefix', 'suffix'];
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

String quotedStart(String text) {
  if (text.length <= assistantCitationMaxLength) return text;
  return text.substring(
    0,
    assistantCitationMaxLength -
        (_splitsPair(text, assistantCitationMaxLength) ? 1 : 0),
  );
}

String assistantCitationLink(AssistantCitation citation) =>
    '[Assistant quote](${_href(citation)})';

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

List<({int start, int end, AssistantCitation citation})> assistantCitationsIn(
  String text,
) => [
  for (final match in _link.allMatches(text))
    if (_parse(match[1]!) case final citation?)
      (start: match.start, end: match.end, citation: citation),
];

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
  final fragment = href.indexOf('#');
  if (fragment >= 0 && fragment < href.length - 1) return null;
  final url = fragment < 0 ? href : href.substring(0, fragment);
  final split = url.indexOf('?');
  if (split < 0) return null;
  try {
    final parts = url.substring(_hrefPrefix.length, split).split('/');
    final query = <String, String>{};
    for (final pair in url.substring(split + 1).split('&')) {
      if (pair.isEmpty) continue;
      final equals = pair.indexOf('=');
      final key = Uri.decodeQueryComponent(
        equals < 0 ? pair : pair.substring(0, equals),
      );
      if (query.containsKey(key)) return null;
      query[key] = Uri.decodeQueryComponent(
        equals < 0 ? '' : pair.substring(equals + 1),
      );
    }
    if (parts.length != 3 ||
        !query.keys.every(
          (key) => key == 'comment' || _requiredKeys.contains(key),
        ) ||
        !_requiredKeys.every(query.containsKey)) {
      return null;
    }
    final ids = [for (final part in parts) Uri.decodeComponent(part).trim()];
    final start = query['start']!;
    final end = query['end']!;
    if (ids.any((id) => id.isEmpty || id.length > _maxIdLength) ||
        !_offset.hasMatch(start) ||
        !_offset.hasMatch(end)) {
      return null;
    }
    final citation = AssistantCitation(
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
    return _withinSchema(citation) ? citation : null;
  } on FormatException {
    return null;
  } on ArgumentError {
    return null;
  }
}

bool _withinSchema(AssistantCitation citation) =>
    citation.end > citation.start &&
    citation.end <= _maxSafeInteger &&
    citation.text.trim().isNotEmpty &&
    citation.text.length <= assistantCitationMaxLength &&
    (citation.comment?.length ?? 0) <= assistantCitationMaxCommentLength &&
    citation.prefix.length <= _contextLength &&
    citation.suffix.length <= _contextLength;

String _normalized(String text) => text.replaceAll(_whitespace, ' ');

bool _splitsPair(String text, int offset) =>
    offset > 0 &&
    offset < text.length &&
    _isHighSurrogate(text.codeUnitAt(offset - 1)) &&
    _isLowSurrogate(text.codeUnitAt(offset));

bool _isHighSurrogate(int unit) => unit >= 0xd800 && unit <= 0xdbff;

bool _isLowSurrogate(int unit) => unit >= 0xdc00 && unit <= 0xdfff;
