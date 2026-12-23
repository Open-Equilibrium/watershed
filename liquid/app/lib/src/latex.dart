import 'dart:collection';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_math_fork/ast.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_math_fork/tex.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

const _longest = 5000;
const _mostExpanded = 10000;
const _settings = TexParserSettings(maxExpand: 1000);
const _mostParts = 800;
const _deepest = 50;
const _mostArguments = 9;
const _longestValue = 100;
const _em = 16.0;
const _tallest = 500 * _em;
const _widest = 3000 * _em;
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
    final measured = _Measure()..box(root, _options, _deepest);
    return Latex(SyntaxTree(greenRoot: root), measured.parts);
  }

  static final _options = MathOptions(fontSize: _em, color: Colors.black);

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

typedef _Box = ({double up, double down, double wide});

class _Measure() {
  static const _glyphs = [1.0, 1.2, 1.8, 2.4];

  var parts = 0;

  void _spend(num count) {
    if (!(count <= _mostParts - parts)) throw LatexProblem.large;
    parts += count.ceil();
  }

  _Box box(GreenNode? node, MathOptions options, int deeper) {
    _spend(1);
    if (deeper == 0) throw LatexProblem.large;
    if (node is MatrixNode && node.rows * node.cols > _mostParts) {
      throw LatexProblem.large;
    }
    final (within, styles) = switch (node) {
      null => (const <GreenNode?>[], const <MathOptions>[]),
      PhantomNode(:final phantomChild) => ([phantomChild], [options]),
      _ => (node.children, node.computeChildOptions(options)),
    };
    final box = _around(node, options, deeper, [
      for (final (at, child) in within.indexed)
        this.box(child, styles[at], deeper - 1),
    ]);
    if (box.up + box.down <= _tallest && box.wide <= _widest) return box;
    throw LatexProblem.large;
  }

  _Box _around(
    GreenNode? node,
    MathOptions options,
    int deeper,
    List<_Box> boxes,
  ) {
    final em = options.fontSize * options.sizeMultiplier;
    double length(Measurement size) => size.toLpUnder(options);
    final (:up, :down, :wide) = _stacked(node, boxes);
    switch (node) {
      case SymbolNode(:final symbol, :final overrideFont):
        final accents = symbol.runes.length - 1;
        _spend(2 * accents);
        if (2 * accents >= deeper) throw LatexProblem.large;
        final tall = overrideFont?.fontFamily.startsWith('Size') ?? false;
        return (
          up: (tall ? 1.75 : 0.75 + accents) * em,
          down: (tall ? 1.25 : 0.25) * em,
          wide: 1.2 * em,
        );
      case SpaceNode():
        final (height, depth) = (length(node.height), -length(node.depth));
        final shift = length(node.shift);
        return (
          up: math.max(0, math.max(height, depth) + shift),
          down: math.max(0, -math.min(height, depth) - shift),
          wide: length(node.width).abs(),
        );
      case RaiseBoxNode(:final dy):
        return (
          up: up + math.max(0, length(dy)),
          down: down + math.max(0, -length(dy)),
          wide: wide,
        );
      case LeftRightNode():
        return _bracketed(node, options, em, (up: up, down: down, wide: wide));
      case MatrixNode() || EquationArrayNode():
        return _rows(node, options, boxes, wide);
      case NaryOperatorNode():
        return (
          up: up + 1.4 * em,
          down: down + 0.9 * em,
          wide: wide + 1.7 * em,
        );
      case FracNode(:final barSize?):
        final bar = 0.5 * em + 4 * length(barSize).abs();
        return (up: up + bar, down: down + bar, wide: wide + 1.1 * em);
      case null ||
          EquationRowNode() ||
          StyleNode() ||
          FunctionNode() ||
          PhantomNode():
        return (up: up, down: down, wide: wide);
      default:
        return (
          up: up + 0.5 * em,
          down: down + 0.5 * em,
          wide: wide + 1.1 * em,
        );
    }
  }

  _Box _stacked(GreenNode? node, List<_Box> boxes) {
    final (above, below) = switch (node) {
      MultiscriptsNode() => (const {2, 4}, const {1, 3}),
      NaryOperatorNode() => (const {1}, const {0}),
      FracNode() || StretchyOpNode() => (const {0}, const {1}),
      OverNode() => (const {1}, const <int>{}),
      SqrtNode() => (const {0}, const <int>{}),
      UnderNode() => (const <int>{}, const {1}),
      _ => (const <int>{}, const <int>{}),
    };
    var (up, down, over, under, wide) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (final (at, box) in boxes.indexed) {
      wide += box.wide;
      if (above.contains(at)) {
        over += box.up + box.down;
      } else if (below.contains(at)) {
        under += box.up + box.down;
      } else {
        up = math.max(up, box.up);
        down = math.max(down, box.down);
      }
    }
    return (up: up + over, down: down + under, wide: wide);
  }

  _Box _bracketed(
    LeftRightNode node,
    MathOptions options,
    double em,
    _Box within,
  ) {
    final axis = 0.25 * em;
    var (:up, :down, :wide) = within;
    for (final bracket in [node.leftDelim, ...node.middle, node.rightDelim]) {
      final reach = math.max(up - axis, down + axis) / em;
      final tall = math.max(1.802 * reach, 2 * reach - 0.5);
      final (whole, piece) = _pieces(bracket);
      final stacks = tall > whole;
      if (stacks && piece != null) _spend(tall / piece);
      final drawn = stacks
          ? tall + 0.6
          : _glyphs.firstWhere((glyph) => glyph > tall, orElse: () => 3);
      up = math.max(up, drawn / 2 * em + axis);
      down = math.max(down, drawn / 2 * em - axis);
      final misfits = piece == null
          ? stacks
          : options.style.isTight() && tall <= 2 * whole;
      if (misfits) down = math.max(down, tall * em);
      wide += 1.4 * em;
    }
    return (up: up, down: down, wide: wide);
  }

  (double, double?) _pieces(String? delimiter) => switch (delimiter) {
    null => (.infinity, null),
    '\u27e8' || '\u27e9' || '/' => (3, null),
    '{' || '}' => (3, 0.3),
    '\u27ee' || '\u27ef' || '\u23b0' || '\u23b1' => (1, 0.3),
    '(' ||
    ')' ||
    '[' ||
    ']' ||
    '\u230a' ||
    '\u230b' ||
    '\u2308' ||
    '\u2309' => (3, 0.6),
    _ => (1, 0.6),
  };

  _Box _rows(
    GreenNode? node,
    MathOptions options,
    List<_Box> cells,
    double wide,
  ) {
    final em = options.fontSize;
    final (columns, stretch, spacings) = switch (node) {
      MatrixNode() => (node.cols, node.arrayStretch, node.rowSpacings),
      EquationArrayNode() => (1, node.arrayStretch, node.rowSpacings),
      _ => (0, 0.0, const <Measurement>[]),
    };
    final ups = List.filled(spacings.length, 0.84 * em * stretch);
    final downs = List.filled(spacings.length, 0.36 * em * stretch);
    final widths = List.filled(columns, em);
    for (final (at, cell) in cells.indexed) {
      final (row, column) = (at ~/ columns, at % columns);
      ups[row] = math.max(ups[row], cell.up);
      downs[row] = math.max(downs[row], cell.down);
      widths[column] = math.max(widths[column], cell.wide + em);
    }
    var tall = 0.0;
    for (final (row, spacing) in spacings.indexed) {
      final gap = spacing.toLpUnder(options).abs() + 0.4 * em;
      tall += ups[row] + downs[row] + gap;
    }
    var across = wide;
    if (node is MatrixNode) {
      across = widths.fold(0, (sum, width) => sum + width);
      int dashed(List<MatrixSeparatorStyle> lines) =>
          lines.where((line) => line == .dashed).length;
      _spend((dashed(node.vLines) * tall + dashed(node.hLines) * across) / _em);
    }
    return (up: tall / 2 + 0.25 * em, down: tall / 2, wide: across);
  }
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

class _Parser(super.content, super.settings) extends TexParser {
  var _cells = 0;
  int? _left;

  @override
  List<GreenNode> parseExpression({
    bool breakOnInfix = false,
    String? breakOnTokenText,
    bool infixArgumentMode = false,
  }) {
    if (breakOnTokenText == r'\cr' && ++_cells > _mostParts) {
      throw LatexProblem.large;
    }
    final parts = super.parseExpression(
      breakOnInfix: breakOnInfix,
      breakOnTokenText: breakOnTokenText,
      infixArgumentMode: infixArgumentMode,
    );
    if (parts.length > _mostParts) throw LatexProblem.large;
    return parts;
  }

  @override
  void consume() {
    if (_left case final left?) {
      if (left == 0) throw LatexProblem.large;
      _left = left - 1;
    }
    super.consume();
  }

  @override
  Measurement? parseArgSize({required bool optional}) =>
      _value(() => super.parseArgSize(optional: optional));

  @override
  Color? parseArgColor({required bool optional}) =>
      _value(() => super.parseArgColor(optional: optional));

  T _value<T>(T Function() read) {
    _left = _longestValue;
    final value = read();
    _left = null;
    return value;
  }
}

_Expanded<T> _bounded<T>(List<T> tokens) => _Expanded(tokens);

TexParser _parser(String source) {
  final parser = _Parser(source, _settings);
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
        if (body.numArgs > _mostArguments) {
          throw ParseException('A macro takes at most $_mostArguments values');
        }
        expander
          ..endGroup()
          ..macros.set(
            name,
            MacroDefinition(
              (context) => MacroExpansion(
                tokens: body.numArgs == 0
                    ? body.tokens
                    : expanded.filled(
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
