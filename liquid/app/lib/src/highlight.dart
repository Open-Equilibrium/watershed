import 'package:flutter/widgets.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

enum CodeTone() {
  comment,
  string,
  keyword,
  number,
}

typedef _Rule = (String, CodeTone);

typedef _Span = ({String open, String close, bool escapes, CodeTone tone});

typedef CodeRun = ({int start, int end, CodeTone tone});

const _lineSlash = r'//.*$';
const _hash = r'#.*$';
const _dashes = r'--.*$';
const _double = r'"(?:[^"\\\n]|\\.)*"';
const _single = r"'(?:[^'\\\n]|\\.)*'";
const _block = (
  open: '/*',
  close: '*/',
  escapes: false,
  tone: CodeTone.comment,
);
const _backtick = (open: '`', close: '`', escapes: true, tone: CodeTone.string);
const _raw = (open: '`', close: '`', escapes: false, tone: CodeTone.string);
const _markup = (
  open: '<!--',
  close: '-->',
  escapes: false,
  tone: CodeTone.comment,
);
const _triples = [
  (open: '"""', close: '"""', escapes: true, tone: CodeTone.string),
  (open: "'''", close: "'''", escapes: true, tone: CodeTone.string),
];
const _digits = r'\b\d[\d_.]*\b';

const _doubleQuoted = <_Rule>[(_lineSlash, .comment), (_double, .string)];
const _quoted = <_Rule>[..._doubleQuoted, (_single, .string)];
const _directives = <_Rule>[..._quoted, (r'#\w+', .keyword)];
const _hashComments = <_Rule>[
  (_hash, .comment),
  (_double, .string),
  (_single, .string),
];
final _javascript = <_Rule>[
  ..._quoted,
  _words(
    'async await break case catch class const continue debugger default delete do else export extends false finally for from function if import in instanceof let new null return static super switch this throw true try typeof undefined var void while with yield',
  ),
  (_digits, .number),
];

_Rule _words(String words) =>
    ('\\b(?:${words.split(' ').join('|')})\\b', .keyword);

class CodeLexer._(
  final List<_Rule> _rules, {
  final List<_Span> _spans = const [],
  bool caseless = false,
}) {
  this
    : _pattern = RegExp(
        [
          for (final span in _spans) '(${RegExp.escape(span.open)})',
          for (final (source, _) in _rules) '($source)',
        ].join('|'),
        multiLine: true,
        caseSensitive: !caseless,
      ),
      _state = RegExp(
        [
          for (final span in _spans) '(${RegExp.escape(span.open)})',
          for (final (source, tone) in _rules)
            if (tone == CodeTone.comment)
              '($source)'
            else if (source == _double)
              r'("(?:[^"\\]|\\[\s\S])*"?)'
            else if (source == _single)
              r"('(?:[^'\\]|\\[\s\S])*'?)",
        ].join('|'),
      ),
      _ends = [
        for (final (:close, :escapes, open: _, tone: _) in _spans)
          RegExp('${escapes ? r'\\.|' : ''}(${RegExp.escape(close)})'),
      ];

  static const none = -1;

  static CodeLexer? of(String language) => _lexers[language];

  final RegExp _pattern;
  final RegExp _state;
  final List<RegExp> _ends;

  int after(String line, int open) =>
      open == none && !_spans.any((span) => line.contains(span.open))
      ? none
      : this.line(line, open).open;

  ({List<CodeRun> runs, int open}) line(String line, int open) {
    final colour = line.length <= 1024;
    final runs = <CodeRun>[];
    if (!colour && _spans.isEmpty) return (runs: runs, open: none);
    final pattern = colour ? _pattern : _state;
    var at = 0;
    var from = 0;
    while (true) {
      if (open != none) {
        final end = _ends[open]
            .allMatches(line, at)
            .where((match) => match.group(1) != null)
            .firstOrNull
            ?.end;
        if (colour && line.length > from) {
          runs.add((
            start: from,
            end: end ?? line.length,
            tone: _spans[open].tone,
          ));
        }
        if (end == null) return (runs: runs, open: open);
        open = none;
        at = end;
      }
      for (final match in pattern.allMatches(line, at)) {
        var group = 0;
        while (match.group(group + 1) == null) {
          group++;
        }
        if (group < _spans.length) {
          open = group;
          from = match.start;
          at = match.end;
          break;
        }
        if (!colour || match.end == match.start) continue;
        runs.add((
          start: match.start,
          end: match.end,
          tone: _rules[group - _spans.length].$2,
        ));
      }
      if (open == none) return (runs: runs, open: none);
    }
  }
}

CodeLexer _cLike(
  String keywords, {
  List<_Rule> rules = _quoted,
  List<_Span> strings = const [],
}) => CodeLexer._(
  [...rules, _words(keywords), (_digits, .number)],
  spans: [_block, ...strings],
);

final _lexers = <String, CodeLexer>{
  'bash': ._([
    ..._hashComments,
    (r'\$(?:\w+|\{[^}\n]*\}|[@*#?!$0-9])', .number),
    _words(
      'if then else elif fi for while until do done case esac in function select return local export readonly declare unset exit',
    ),
    (_digits, .number),
  ]),
  'c': _cLike(
    'auto break case char const continue default do double else enum extern float for goto if inline int long register return short signed sizeof static struct switch typedef union unsigned void volatile while',
    rules: _directives,
  ),
  'cpp': _cLike(
    'auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false final float for friend goto if inline int long namespace new nullptr operator override private protected public register return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while',
    rules: _directives,
  ),
  'csharp': _cLike(
    'abstract as async await base bool break byte case catch char class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile while yield',
  ),
  'css': ._(
    [
      (_double, .string),
      (_single, .string),
      (r'[^\s{};/][^{};\n]*?(?=\{)', .keyword),
      (r'[\w-]+(?=\s*:)', .string),
      (r'#[0-9a-fA-F]{3,8}\b|-?\b\d+(?:\.\d+)?[a-zA-Z%]*', .number),
    ],
    spans: const [_block],
  ),
  'dart': _cLike(
    'abstract as assert async await break case catch class const continue covariant default deferred do dynamic else enum export extends extension external factory false final finally for if implements import in interface is late library mixin new null operator part required rethrow return static super switch sync this throw true try typedef var void while with yield',
    strings: _triples,
  ),
  'go': _cLike(
    'break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false',
    strings: const [_raw],
  ),
  'html': ._(
    [
      (r'</?[A-Za-z][\w:-]*|/?>', .keyword),
      (r'[\w:-]+(?==)', .number),
      (_double, .string),
      (_single, .string),
    ],
    spans: const [_markup],
  ),
  'java': _cLike(
    'abstract boolean break byte case catch char class continue default do double else enum extends final finally float for if implements import instanceof int interface long new package private protected public return short static super switch this throw throws try void volatile while true false null',
  ),
  'javascript': ._(_javascript, spans: const [_block, _backtick]),
  'json': ._([
    (r'"(?:[^"\\\n]|\\.)*"(?=\s*:)', .keyword),
    (_double, .string),
    (r'-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?', .number),
    _words('true false null'),
  ]),
  'kotlin': _cLike(
    'abstract as break class companion const continue data do else enum false fun for if import in interface is null object override package private return sealed super this throw true try typealias val var when while',
    rules: _doubleQuoted,
    strings: _triples,
  ),
  'markdown': ._([
    (r'^#{1,6}[ \t].*$', .keyword),
    (r'^[ \t]*(?:[-*+]|\d+\.)(?=[ \t])', .number),
    (r'`[^`\n]*`', .string),
    (r'\[[^\]\n]*\]\([^)\n]*\)', .string),
    (r'\*\*[^*\n]+\*\*|\*[^*\s][^*\n]*\*|\b_[^_\n]+_\b', .keyword),
  ]),
  'python': ._([
    ..._hashComments,
    _words(
      'False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield',
    ),
    (_digits, .number),
  ], spans: _triples),
  'ruby': ._([
    ..._hashComments,
    _words(
      'alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require include',
    ),
    (_digits, .number),
  ]),
  'rust': _cLike(
    'as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while',
    rules: _doubleQuoted,
  ),
  'sql': ._(
    [
      (_dashes, .comment),
      (_single, .string),
      _words(
        'select from where and or not insert into values update set delete create table alter drop join left right inner outer full on group by order having limit offset as distinct union all in is null like between exists case when then else end primary key foreign references default index view with returning true false',
      ),
      (_digits, .number),
    ],
    spans: const [_block],
    caseless: true,
  ),
  'swift': _cLike(
    'actor as async await break case catch class continue default defer do else enum extension false fileprivate for func guard if import in init inout internal is let nil operator private protocol public return self static struct subscript super switch throw throws true try typealias var where while',
    rules: _doubleQuoted,
    strings: _triples,
  ),
  'toml': ._([
    ..._hashComments,
    (r'^\s*\[{1,2}[^\]\n]*\]{1,2}', .keyword),
    (r'^\s*[\w.-]+(?=\s*=)', .keyword),
    _words('true false inf nan'),
    (_digits, .number),
  ], spans: _triples),
  'typescript': ._(
    [
      ..._javascript,
      _words(
        'abstract any boolean declare enum implements interface keyof namespace never number private protected public readonly string type unknown',
      ),
    ],
    spans: const [_block, _backtick],
  ),
  'yaml': ._([
    ..._hashComments,
    (r'[\w.-]+(?=\s*:(?:\s|$))', .keyword),
    _words('true false null yes no on off'),
    (_digits, .number),
  ]),
};

const _extensions = {
  'bash': 'bash',
  'c': 'c',
  'cc': 'cpp',
  'cpp': 'cpp',
  'cs': 'csharp',
  'css': 'css',
  'dart': 'dart',
  'go': 'go',
  'h': 'c',
  'hpp': 'cpp',
  'htm': 'html',
  'html': 'html',
  'java': 'java',
  'js': 'javascript',
  'json': 'json',
  'jsx': 'javascript',
  'kt': 'kotlin',
  'kts': 'kotlin',
  'md': 'markdown',
  'markdown': 'markdown',
  'mjs': 'javascript',
  'mts': 'typescript',
  'py': 'python',
  'rb': 'ruby',
  'rs': 'rust',
  'sh': 'bash',
  'sql': 'sql',
  'swift': 'swift',
  'toml': 'toml',
  'ts': 'typescript',
  'tsx': 'typescript',
  'yaml': 'yaml',
  'yml': 'yaml',
};

String languageOf(String path) {
  final dot = path.lastIndexOf('.');
  if (dot < 0) return '';
  return _extensions[path.substring(dot + 1).toLowerCase()] ?? '';
}

Color codeColour(WsPalette ws, CodeTone tone) => switch (tone) {
  .comment => ws.synCom,
  .string => ws.synStr,
  .keyword => ws.synKw,
  .number => ws.synNum,
};

TextSpan highlight(BuildContext context, String code, {String language = ''}) =>
    highlightFrom(context, code, language, CodeLexer.none).span;

({TextSpan span, int open}) highlightFrom(
  BuildContext context,
  String code,
  String language,
  int open,
) {
  final ws = context.ws;
  final lexer = CodeLexer.of(language);
  final tokens = <CodeRun>[];
  if (lexer != null) {
    var from = 0;
    var continues = false;
    for (final line in code.split('\n')) {
      final read = lexer.line(line, open);
      for (final (index, run) in read.runs.indexed) {
        tokens.add((
          start: continues && index == 0
              ? tokens.removeLast().start
              : from + run.start,
          end: from + run.end,
          tone: run.tone,
        ));
      }
      open = read.open;
      continues =
          open != CodeLexer.none &&
          (read.runs.isNotEmpty || (continues && line.isEmpty));
      from += line.length + 1;
    }
  }
  final spans = <TextSpan>[];
  var start = 0;
  for (final token in tokens) {
    if (token.start > start) {
      spans.add(TextSpan(text: code.substring(start, token.start)));
    }
    spans.add(
      TextSpan(
        text: code.substring(token.start, token.end),
        style: TextStyle(color: codeColour(ws, token.tone)),
      ),
    );
    start = token.end;
  }
  if (start < code.length) spans.add(TextSpan(text: code.substring(start)));
  return (
    span: TextSpan(style: monoStyle(context), children: spans),
    open: open,
  );
}
