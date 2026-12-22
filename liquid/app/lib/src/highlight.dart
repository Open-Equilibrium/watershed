import 'package:flutter/widgets.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

enum CodeTone { comment, string, keyword, number }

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

final _clike = <_Rule>[
  (_lineSlash, CodeTone.comment),
  (_double, CodeTone.string),
  (_single, CodeTone.string),
];
final _javascript = <_Rule>[
  ..._clike,
  _words(
    'async await break case catch class const continue debugger default delete do else export extends false finally for from function if import in instanceof let new null return static super switch this throw true try typeof undefined var void while with yield',
  ),
  (_digits, CodeTone.number),
];

_Rule _words(String words) =>
    ('\\b(?:${words.split(' ').join('|')})\\b', CodeTone.keyword);

class CodeLexer {
  CodeLexer._(
    this._rules, {
    List<_Span> spans = const [],
    bool caseless = false,
  }) : _spans = spans,
       _pattern = RegExp(
         [
           for (final span in spans) '(${RegExp.escape(span.open)})',
           for (final (source, _) in _rules) '($source)',
         ].join('|'),
         multiLine: true,
         caseSensitive: !caseless,
       ),
       _ends = [
         for (final (:close, :escapes, open: _, tone: _) in spans)
           RegExp('${escapes ? r'\\.|' : ''}(${RegExp.escape(close)})'),
       ];

  static const none = -1;

  static CodeLexer? of(String language) => _lexers[language];

  final RegExp _pattern;
  final List<_Rule> _rules;
  final List<_Span> _spans;
  final List<RegExp> _ends;

  int after(String line, int open) =>
      open == none && !_spans.any((span) => line.contains(span.open))
      ? none
      : this.line(line, open).open;

  ({List<CodeRun> runs, int open}) line(String line, int open) {
    final runs = <CodeRun>[];
    var at = 0;
    var from = 0;
    while (true) {
      if (open != none) {
        final end = _ends[open]
            .allMatches(line, at)
            .where((match) => match.group(1) != null)
            .firstOrNull
            ?.end;
        if (line.length > from) {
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
      for (final match in _pattern.allMatches(line, at)) {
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
        if (match.end == match.start) continue;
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

final _lexers = <String, CodeLexer>{
  'bash': CodeLexer._([
    (_hash, CodeTone.comment),
    (_double, CodeTone.string),
    (_single, CodeTone.string),
    (r'\$(?:\w+|\{[^}\n]*\}|[@*#?!$0-9])', CodeTone.number),
    _words(
      'if then else elif fi for while until do done case esac in function select return local export readonly declare unset exit',
    ),
    (_digits, CodeTone.number),
  ]),
  'c': CodeLexer._(
    [
      ..._clike,
      (r'#\w+', CodeTone.keyword),
      _words(
        'auto break case char const continue default do double else enum extern float for goto if inline int long register return short signed sizeof static struct switch typedef union unsigned void volatile while',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block],
  ),
  'cpp': CodeLexer._(
    [
      ..._clike,
      (r'#\w+', CodeTone.keyword),
      _words(
        'auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false final float for friend goto if inline int long namespace new nullptr operator override private protected public register return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block],
  ),
  'csharp': CodeLexer._(
    [
      ..._clike,
      _words(
        'abstract as async await base bool break byte case catch char class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile while yield',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block],
  ),
  'css': CodeLexer._(
    [
      (_double, CodeTone.string),
      (_single, CodeTone.string),
      (r'[^\s{};/][^{};\n]*?(?=\s*\{)', CodeTone.keyword),
      (r'[\w-]+(?=\s*:)', CodeTone.string),
      (r'#[0-9a-fA-F]{3,8}\b|-?\b\d+(?:\.\d+)?[a-zA-Z%]*', CodeTone.number),
    ],
    spans: const [_block],
  ),
  'dart': CodeLexer._(
    [
      ..._clike,
      _words(
        'abstract as assert async await break case catch class const continue covariant default deferred do dynamic else enum export extends extension external factory false final finally for if implements import in interface is late library mixin new null operator part required rethrow return static super switch sync this throw true try typedef var void while with yield',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block, ..._triples],
  ),
  'go': CodeLexer._(
    [
      ..._clike,
      _words(
        'break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block, _raw],
  ),
  'html': CodeLexer._(
    [
      (r'</?[A-Za-z][\w:-]*|/?>', CodeTone.keyword),
      (r'[\w:-]+(?==)', CodeTone.number),
      (_double, CodeTone.string),
      (_single, CodeTone.string),
    ],
    spans: const [_markup],
  ),
  'java': CodeLexer._(
    [
      ..._clike,
      _words(
        'abstract boolean break byte case catch char class continue default do double else enum extends final finally float for if implements import instanceof int interface long new package private protected public return short static super switch this throw throws try void volatile while true false null',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block],
  ),
  'javascript': CodeLexer._(_javascript, spans: const [_block, _backtick]),
  'json': CodeLexer._([
    (r'"(?:[^"\\\n]|\\.)*"(?=\s*:)', CodeTone.keyword),
    (_double, CodeTone.string),
    (r'-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?', CodeTone.number),
    _words('true false null'),
  ]),
  'kotlin': CodeLexer._(
    [
      (_lineSlash, CodeTone.comment),
      (_double, CodeTone.string),
      _words(
        'abstract as break class companion const continue data do else enum false fun for if import in interface is null object override package private return sealed super this throw true try typealias val var when while',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block, ..._triples],
  ),
  'markdown': CodeLexer._([
    (r'^#{1,6}[ \t].*$', CodeTone.keyword),
    (r'^[ \t]*(?:[-*+]|\d+\.)(?=[ \t])', CodeTone.number),
    (r'`[^`\n]*`', CodeTone.string),
    (r'\[[^\]\n]*\]\([^)\n]*\)', CodeTone.string),
    (r'\*\*[^*\n]+\*\*|\*[^*\s][^*\n]*\*|\b_[^_\n]+_\b', CodeTone.keyword),
  ]),
  'python': CodeLexer._([
    (_hash, CodeTone.comment),
    (_double, CodeTone.string),
    (_single, CodeTone.string),
    _words(
      'False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield',
    ),
    (_digits, CodeTone.number),
  ], spans: _triples),
  'ruby': CodeLexer._([
    (_hash, CodeTone.comment),
    (_double, CodeTone.string),
    (_single, CodeTone.string),
    _words(
      'alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require include',
    ),
    (_digits, CodeTone.number),
  ]),
  'rust': CodeLexer._(
    [
      (_lineSlash, CodeTone.comment),
      (_double, CodeTone.string),
      _words(
        'as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block],
  ),
  'sql': CodeLexer._(
    [
      (_dashes, CodeTone.comment),
      (_single, CodeTone.string),
      _words(
        'select from where and or not insert into values update set delete create table alter drop join left right inner outer full on group by order having limit offset as distinct union all in is null like between exists case when then else end primary key foreign references default index view with returning true false',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block],
    caseless: true,
  ),
  'swift': CodeLexer._(
    [
      (_lineSlash, CodeTone.comment),
      (_double, CodeTone.string),
      _words(
        'actor as async await break case catch class continue default defer do else enum extension false fileprivate for func guard if import in init inout internal is let nil operator private protocol public return self static struct subscript super switch throw throws true try typealias var where while',
      ),
      (_digits, CodeTone.number),
    ],
    spans: const [_block, ..._triples],
  ),
  'toml': CodeLexer._([
    (_hash, CodeTone.comment),
    (_double, CodeTone.string),
    (_single, CodeTone.string),
    (r'^\s*\[{1,2}[^\]\n]*\]{1,2}', CodeTone.keyword),
    (r'^\s*[\w.-]+(?=\s*=)', CodeTone.keyword),
    _words('true false inf nan'),
    (_digits, CodeTone.number),
  ], spans: _triples),
  'typescript': CodeLexer._(
    [
      ..._javascript,
      _words(
        'abstract any boolean declare enum implements interface keyof namespace never number private protected public readonly string type unknown',
      ),
    ],
    spans: const [_block, _backtick],
  ),
  'yaml': CodeLexer._([
    (_hash, CodeTone.comment),
    (_double, CodeTone.string),
    (_single, CodeTone.string),
    (r'[\w.-]+(?=\s*:(?:\s|$))', CodeTone.keyword),
    _words('true false null yes no on off'),
    (_digits, CodeTone.number),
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
  CodeTone.comment => ws.synCom,
  CodeTone.string => ws.synStr,
  CodeTone.keyword => ws.synKw,
  CodeTone.number => ws.synNum,
};

TextSpan highlight(BuildContext context, String code, {String language = ''}) {
  final ws = context.ws;
  final lexer = CodeLexer.of(language);
  final tokens = <CodeRun>[];
  if (lexer != null) {
    var from = 0;
    var open = CodeLexer.none;
    for (final line in code.split('\n')) {
      final continues = open != CodeLexer.none;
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
  return TextSpan(style: monoStyle(context), children: spans);
}
