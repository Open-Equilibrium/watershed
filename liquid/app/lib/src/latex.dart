import 'dart:collection';

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_math_fork/tex.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

const _longest = 5000;
const _mostExpanded = 10000;
const _settings = TexParserSettings(maxExpand: 1000);
const _mostParts = 800;
const _deepest = 50;
const _partsPerFrame = 400;
const _wokenPerFrame = 20;
const _ahead = 250.0;

class const LatexProblem(final String message, {final bool tooLarge = false})
    implements Exception {
  static const large = LatexProblem(
    'This formula is too large to show.',
    tooLarge: true,
  );

  @override
  String toString() => message;
}

class const Latex(final SyntaxTree tree, final int parts) {
  factory Latex.read(String source) {
    if (source.length > _longest) throw LatexProblem.large;
    final parser = _parser(source);
    final EquationRowNode root;
    try {
      root = parser.parse();
    } on LatexProblem {
      rethrow;
    } on Object catch (problem) {
      if (parser.macroExpander.expansionCount > _settings.maxExpand) {
        throw LatexProblem.large;
      }
      throw LatexProblem(
        problem is ParseException
            ? problem.messageWithType
            : 'This formula cannot be read.',
      );
    }
    return Latex(SyntaxTree(greenRoot: root), _count(root, 0, _deepest));
  }

  Widget typeset({
    MathStyle mathStyle = .display,
    TextStyle? textStyle,
    required Widget Function(LatexProblem problem) instead,
  }) => Math(
    ast: tree,
    mathStyle: mathStyle,
    textStyle: textStyle,
    onErrorFallback: (problem) =>
        instead(LatexProblem(problem.messageWithType)),
  );
}

int _count(GreenNode? part, int before, int deeper) {
  if (before == _mostParts || deeper == 0) throw LatexProblem.large;
  var count = before + 1;
  for (final each in part?.children ?? const <GreenNode?>[]) {
    count = _count(each, count, deeper - 1);
  }
  return count;
}

class _Expanded<T>(final List<T> _tokens) extends ListBase<T> {
  var room = _mostExpanded;

  @override
  int get length => _tokens.length;

  @override
  set length(int length) => _tokens.length = length;

  @override
  T operator [](int index) => _tokens[index];

  @override
  void operator []=(int index, T token) => _tokens[index] = token;

  @override
  void add(T token) => _tokens.add(token);

  @override
  void addAll(Iterable<T> tokens) {
    room -= tokens.length;
    if (room < 0) throw LatexProblem.large;
    _tokens.addAll(tokens);
  }

  List<T> filled(List<T> body, List<List<T>> values, String Function(T) text) {
    final filled = <T>[];
    for (var at = body.length - 1; at >= 0; at--) {
      if (text(body[at]) != '#') {
        filled.add(body[at]);
      } else if (text(body[--at]) == '#') {
        filled.add(body[at]);
      } else {
        filled.addAll(values[int.parse(text(body[at])) - 1].reversed);
      }
      if (filled.length > room) throw LatexProblem.large;
    }
    return filled.reversed.toList();
  }
}

_Expanded<T> _bounded<T>(List<T> tokens) => _Expanded(tokens);

TexParser _parser(String source) {
  final parser = TexParser(source, _settings);
  final expander = parser.macroExpander;
  final expanded = _bounded(expander.stack);
  expander.stack = expanded;
  for (final command in const [
    r'\newcommand',
    r'\renewcommand',
    r'\providecommand',
  ]) {
    final define = expander.macros.get(command)!;
    expander.macros.set(
      command,
      MacroDefinition((context) {
        final named = context.consumeArgs(1).single;
        if (named.length != 1) {
          throw ParseException('$command needs the name of a macro');
        }
        expander
          ..pushTokens(named)
          ..beginGroup();
        define.expand(context);
        final name = named.single.text;
        final body = expander.macros.get(name)!.expand(context);
        expander
          ..endGroup()
          ..macros.set(
            name,
            MacroDefinition(
              (context) => MacroExpansion(
                tokens: expanded.filled(
                  body.tokens,
                  context.consumeArgs(body.numArgs),
                  (token) => token.text,
                ),
                numArgs: 0,
              ),
            ),
          );
        return const MacroExpansion(tokens: [], numArgs: 0);
      }),
    );
  }
  return parser;
}

class const LatexView(
  final String source, {
  super.key,
  final MathStyle mathStyle = .display,
  final TextStyle? textStyle,
  required final Widget Function(LatexProblem? problem) instead,
}) extends StatefulWidget {
  @override
  State<LatexView> createState() => _LatexViewState();
}

class _LatexViewState() extends State<LatexView> {
  static final _waiting = <_LatexViewState>{};
  static var _spent = 0;
  static var _counting = false;

  Widget? _typeset;
  LatexProblem? _problem;

  @override
  void didUpdateWidget(LatexView old) {
    super.didUpdateWidget(old);
    if (widget.source == old.source &&
        widget.mathStyle == old.mathStyle &&
        widget.textStyle == old.textStyle) {
      return;
    }
    _typeset = _problem = null;
  }

  @override
  void dispose() {
    _waiting.remove(this);
    super.dispose();
  }

  static void _watch() {
    if (_counting) return;
    _counting = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _counting = false;
      _spent = 0;
      if (_waiting.isEmpty) return;
      _watch();
      for (final view
          in _waiting
              .where((view) => view._near)
              .take(_wokenPerFrame)
              .toList()) {
        _waiting.remove(view);
        view.setState(() {});
      }
    });
  }

  bool get _near {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || !box.attached || !box.hasSize) return false;
    final view = View.of(context);
    final window = Offset.zero & view.physicalSize / view.devicePixelRatio;
    return window.inflate(_ahead).overlaps(box.localToGlobal(.zero) & box.size);
  }

  void _read() {
    _watch();
    if (_spent >= _partsPerFrame) {
      _waiting.add(this);
      return;
    }
    _waiting.remove(this);
    try {
      final latex = Latex.read(widget.source);
      _spent += latex.parts;
      final typeset = latex.typeset(
        mathStyle: widget.mathStyle,
        textStyle: widget.textStyle,
        instead: (problem) => widget.instead(problem),
      );
      _typeset = widget.mathStyle == .display
          ? SingleChildScrollView(scrollDirection: .horizontal, child: typeset)
          : typeset;
    } on LatexProblem catch (problem) {
      _spent += _mostParts;
      _problem = problem;
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_typeset == null && _problem == null) _read();
    return _typeset ?? widget.instead(_problem);
  }
}

class const LatexSource(
  final String source, {
  super.key,
  final LatexProblem? problem,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    spacing: WsMetrics.space1,
    children: [
      Text(source, style: monoStyle(context, color: context.ws.textFaint)),
      if (problem case final problem?)
        Text(problem.message, style: smallStyle(context.ws.danger)),
    ],
  );
}
