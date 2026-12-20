import 'package:flutter/widgets.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

enum _Tone { comment, string, keyword, number }

typedef _Rule = (String, _Tone);

const _lineSlash = r'//.*$';
const _blockSlash = r'/\*[\s\S]*?\*/';
const _hash = r'#.*$';
const _dashes = r'--.*$';
const _double = r'"(?:[^"\\\n]|\\.)*"';
const _single = r"'(?:[^'\\\n]|\\.)*'";
const _triple =
    r'"""[\s\S]*?"""|'
    r"'''[\s\S]*?'''";
const _digits = r'\b\d[\d_.]*\b';

final _slashes = <_Rule>[
  (_lineSlash, _Tone.comment),
  (_blockSlash, _Tone.comment),
];
final _clike = <_Rule>[
  ..._slashes,
  (_double, _Tone.string),
  (_single, _Tone.string),
];
final _javascript = <_Rule>[
  ..._clike,
  (r'`[\s\S]*?`', _Tone.string),
  _words(
    'async await break case catch class const continue debugger default delete do else export extends false finally for from function if import in instanceof let new null return static super switch this throw true try typeof undefined var void while with yield',
  ),
  (_digits, _Tone.number),
];

_Rule _words(String words) =>
    ('\\b(?:${words.split(' ').join('|')})\\b', _Tone.keyword);

({RegExp pattern, List<_Tone> tones}) _lexer(
  List<_Rule> rules, {
  bool caseless = false,
}) => (
  pattern: RegExp(
    [for (final (source, _) in rules) '($source)'].join('|'),
    multiLine: true,
    caseSensitive: !caseless,
  ),
  tones: [for (final (_, tone) in rules) tone],
);

final _lexers = <String, ({RegExp pattern, List<_Tone> tones})>{
  'bash': _lexer([
    (_hash, _Tone.comment),
    (_double, _Tone.string),
    (_single, _Tone.string),
    (r'\$(?:\w+|\{[^}\n]*\}|[@*#?!$0-9])', _Tone.number),
    _words(
      'if then else elif fi for while until do done case esac in function select return local export readonly declare unset exit',
    ),
    (_digits, _Tone.number),
  ]),
  'c': _lexer([
    ..._clike,
    (r'#\w+', _Tone.keyword),
    _words(
      'auto break case char const continue default do double else enum extern float for goto if inline int long register return short signed sizeof static struct switch typedef union unsigned void volatile while',
    ),
    (_digits, _Tone.number),
  ]),
  'cpp': _lexer([
    ..._clike,
    (r'#\w+', _Tone.keyword),
    _words(
      'auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false final float for friend goto if inline int long namespace new nullptr operator override private protected public register return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while',
    ),
    (_digits, _Tone.number),
  ]),
  'csharp': _lexer([
    ..._clike,
    _words(
      'abstract as async await base bool break byte case catch char class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile while yield',
    ),
    (_digits, _Tone.number),
  ]),
  'css': _lexer([
    (_blockSlash, _Tone.comment),
    (_double, _Tone.string),
    (_single, _Tone.string),
    (r'[^\s{};/][^{};\n]*?(?=\s*\{)', _Tone.keyword),
    (r'[\w-]+(?=\s*:)', _Tone.string),
    (r'#[0-9a-fA-F]{3,8}\b|-?\b\d+(?:\.\d+)?[a-zA-Z%]*', _Tone.number),
  ]),
  'dart': _lexer([
    ..._clike,
    (_triple, _Tone.string),
    _words(
      'abstract as assert async await break case catch class const continue covariant default deferred do dynamic else enum export extends extension external factory false final finally for if implements import in interface is late library mixin new null operator part required rethrow return static super switch sync this throw true try typedef var void while with yield',
    ),
    (_digits, _Tone.number),
  ]),
  'go': _lexer([
    ..._clike,
    (r'`[\s\S]*?`', _Tone.string),
    _words(
      'break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false',
    ),
    (_digits, _Tone.number),
  ]),
  'html': _lexer([
    (r'<!--[\s\S]*?-->', _Tone.comment),
    (r'</?[A-Za-z][\w:-]*|/?>', _Tone.keyword),
    (r'[\w:-]+(?==)', _Tone.number),
    (_double, _Tone.string),
    (_single, _Tone.string),
  ]),
  'java': _lexer([
    ..._clike,
    _words(
      'abstract boolean break byte case catch char class continue default do double else enum extends final finally float for if implements import instanceof int interface long new package private protected public return short static super switch this throw throws try void volatile while true false null',
    ),
    (_digits, _Tone.number),
  ]),
  'javascript': _lexer(_javascript),
  'json': _lexer([
    (r'"(?:[^"\\\n]|\\.)*"(?=\s*:)', _Tone.keyword),
    (_double, _Tone.string),
    (r'-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?', _Tone.number),
    _words('true false null'),
  ]),
  'kotlin': _lexer([
    ..._slashes,
    (_triple, _Tone.string),
    (_double, _Tone.string),
    _words(
      'abstract as break class companion const continue data do else enum false fun for if import in interface is null object override package private return sealed super this throw true try typealias val var when while',
    ),
    (_digits, _Tone.number),
  ]),
  'markdown': _lexer([
    (r'^#{1,6}[ \t].*$', _Tone.keyword),
    (r'^[ \t]*(?:[-*+]|\d+\.)(?=[ \t])', _Tone.number),
    (r'`[^`\n]*`', _Tone.string),
    (r'\[[^\]\n]*\]\([^)\n]*\)', _Tone.string),
    (r'\*\*[^*\n]+\*\*|\*[^*\s][^*\n]*\*|\b_[^_\n]+_\b', _Tone.keyword),
  ]),
  'python': _lexer([
    (_triple, _Tone.string),
    (_hash, _Tone.comment),
    (_double, _Tone.string),
    (_single, _Tone.string),
    _words(
      'False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield',
    ),
    (_digits, _Tone.number),
  ]),
  'ruby': _lexer([
    (_hash, _Tone.comment),
    (_double, _Tone.string),
    (_single, _Tone.string),
    _words(
      'alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield require include',
    ),
    (_digits, _Tone.number),
  ]),
  'rust': _lexer([
    ..._slashes,
    (_double, _Tone.string),
    _words(
      'as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while',
    ),
    (_digits, _Tone.number),
  ]),
  'sql': _lexer([
    (_dashes, _Tone.comment),
    (_blockSlash, _Tone.comment),
    (_single, _Tone.string),
    _words(
      'select from where and or not insert into values update set delete create table alter drop join left right inner outer full on group by order having limit offset as distinct union all in is null like between exists case when then else end primary key foreign references default index view with returning true false',
    ),
    (_digits, _Tone.number),
  ], caseless: true),
  'swift': _lexer([
    ..._slashes,
    (_triple, _Tone.string),
    (_double, _Tone.string),
    _words(
      'actor as async await break case catch class continue default defer do else enum extension false fileprivate for func guard if import in init inout internal is let nil operator private protocol public return self static struct subscript super switch throw throws true try typealias var where while',
    ),
    (_digits, _Tone.number),
  ]),
  'toml': _lexer([
    (_hash, _Tone.comment),
    (_triple, _Tone.string),
    (_double, _Tone.string),
    (_single, _Tone.string),
    (r'^\s*\[{1,2}[^\]\n]*\]{1,2}', _Tone.keyword),
    (r'^\s*[\w.-]+(?=\s*=)', _Tone.keyword),
    _words('true false inf nan'),
    (_digits, _Tone.number),
  ]),
  'typescript': _lexer([
    ..._javascript,
    _words(
      'abstract any boolean declare enum implements interface keyof namespace never number private protected public readonly string type unknown',
    ),
  ]),
  'yaml': _lexer([
    (_hash, _Tone.comment),
    (_double, _Tone.string),
    (_single, _Tone.string),
    (r'[\w.-]+(?=\s*:(?:\s|$))', _Tone.keyword),
    _words('true false null yes no on off'),
    (_digits, _Tone.number),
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

Color _colour(WsPalette ws, _Tone tone) => switch (tone) {
  _Tone.comment => ws.synCom,
  _Tone.string => ws.synStr,
  _Tone.keyword => ws.synKw,
  _Tone.number => ws.synNum,
};

TextSpan highlight(BuildContext context, String code, {String language = ''}) {
  final ws = context.ws;
  final lexer = _lexers[language];
  final spans = <TextSpan>[];
  var start = 0;
  if (lexer != null) {
    for (final match in lexer.pattern.allMatches(code)) {
      if (match.start > start) {
        spans.add(TextSpan(text: code.substring(start, match.start)));
      }
      final tone = lexer.tones.indexed
          .firstWhere((group) => match.group(group.$1 + 1) != null)
          .$2;
      spans.add(
        TextSpan(
          text: match.group(0),
          style: TextStyle(color: _colour(ws, tone)),
        ),
      );
      start = match.end;
    }
  }
  if (start < code.length) spans.add(TextSpan(text: code.substring(start)));
  return TextSpan(style: monoStyle(context), children: spans);
}
