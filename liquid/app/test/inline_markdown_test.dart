import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rich_text/inline_markdown.dart';

const _bold = InlineMark.bold;
const _italic = InlineMark.italic;
const _strike = InlineMark.strike;
const _code = InlineMark.code;

List<(String, Set<InlineMark>)> _read(String text) => [
  for (final (:start, :end, :marks) in inlineMarkdown(text))
    (text.substring(start, end), marks),
];

List<String> _shown(List<(String, Set<InlineMark>)> pieces) => [
  for (final (text, marks) in pieces)
    '$text ${[for (final mark in InlineMark.values)
      if (marks.contains(mark)) mark.name]}',
];

void main() {
  test('leaves text alone that only looks like Markdown', () {
    for (final text in [
      'plain text',
      'snake_case and _emphasis_',
      'unmatched **',
      '** spaced **',
      r'\*literal\*',
      'The key sk-****abcd stopped working',
      'x~~~~y',
      '~~~a~~~',
      '~~a~~~',
      '~~~a~~',
      'x = 2*(a+b)*c',
      'say*"hi"*',
      'signal = (7 * 2**3 * 5)**4',
      '<a title="`">*',
    ]) {
      expect(_shown(_read(text)), _shown([(text, const {})]), reason: text);
    }
  });

  test('styles as the sent message will be shown', () {
    for (final (text, expected) in [
      (
        'use 2*x and *this* one',
        [
          ('use 2*x and ', <InlineMark>{}),
          ('this', {_italic}),
          (' one', <InlineMark>{}),
        ],
      ),
      (
        'a**b and **bold** here',
        [
          ('a**b and ', <InlineMark>{}),
          ('bold', {_bold}),
          (' here', <InlineMark>{}),
        ],
      ),
      (
        'x~~y and ~~gone~~ ok',
        [
          ('x~~y and ', <InlineMark>{}),
          ('gone', {_strike}),
          (' ok', <InlineMark>{}),
        ],
      ),
      (
        '**重要。**请阅读。',
        [
          ('重要。', {_bold}),
          ('请阅读。', <InlineMark>{}),
        ],
      ),
      (
        '*hi!*😀',
        [
          ('hi!', {_italic}),
          ('😀', <InlineMark>{}),
        ],
      ),
      (
        '😀*(a)*',
        [
          ('😀', <InlineMark>{}),
          ('(a)', {_italic}),
        ],
      ),
      (
        '***both***',
        [
          ('both', {_bold, _italic}),
        ],
      ),
      (
        '*a **b** c*',
        [
          ('a ', {_italic}),
          ('b', {_italic, _bold}),
          (' c', {_italic}),
        ],
      ),
      (
        '**a `code` c**',
        [
          ('a ', {_bold}),
          ('code', {_bold, _code}),
          (' c', {_bold}),
        ],
      ),
      (
        '***a** b*',
        [
          ('a', {_italic, _bold}),
          (' b', {_italic}),
        ],
      ),
      (
        '***a** b',
        [
          ('*', <InlineMark>{}),
          ('a', {_bold}),
          (' b', <InlineMark>{}),
        ],
      ),
      (
        '`**not bold**`',
        [
          ('**not bold**', {_code}),
        ],
      ),
      (
        '``a ` **b** `` **c**',
        [
          ('``a ` **b** `` ', <InlineMark>{}),
          ('c', {_bold}),
        ],
      ),
    ]) {
      expect(_shown(_read(text)), _shown(expected), reason: text);
    }
  });
}
