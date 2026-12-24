import 'package:flutter/material.dart';

import 'theme/theme.dart';

const _address = '\u2068';
const _hostId = '\u2066';
const _end = '\u2069';
final _addressed = RegExp('([$_address$_hostId])([^$_end]*)$_end');
final _marks = RegExp('[$_address$_hostId$_end]');

String addressMark(String address) =>
    '$_address${address.replaceAll(_marks, '')}$_end';

String hostIdMark(String id) => '$_hostId${id.replaceAll(_marks, '')}$_end';

String withoutMarks(String text) => text.replaceAll(_marks, '');

bool isAddressed(String text) => _addressed.hasMatch(text);

List<InlineSpan> addressedSpans(BuildContext context, String text) {
  final fonts = context.look.codeFonts;
  final spans = <InlineSpan>[];
  var from = 0;
  for (final match in _addressed.allMatches(text)) {
    if (match.start > from) {
      spans.add(TextSpan(text: text.substring(from, match.start)));
    }
    spans.add(
      TextSpan(
        text: match[0],
        semanticsLabel: '${match[1] == _address ? 'address ' : ''}${match[2]}',
        style: TextStyle(
          fontFamily: fonts.first,
          fontFamilyFallback: fonts,
          fontWeight: .normal,
        ),
      ),
    );
    from = match.end;
  }
  if (from < text.length) spans.add(TextSpan(text: text.substring(from)));
  return spans;
}

class const AddressedText(
  final String text, {
  super.key,
  final TextStyle? style,
  final int? maxLines,
  final TextOverflow? overflow,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => isAddressed(text)
      ? Text.rich(
          TextSpan(children: addressedSpans(context, text)),
          style: style,
          maxLines: maxLines,
          overflow: overflow,
        )
      : Text(text, style: style, maxLines: maxLines, overflow: overflow);
}
