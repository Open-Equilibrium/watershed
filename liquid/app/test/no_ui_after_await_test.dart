import 'dart:io';

import 'package:analyzer/dart/analysis/results.dart';
import 'package:analyzer/dart/analysis/utilities.dart';
import 'package:analyzer/dart/ast/ast.dart';
import 'package:analyzer/dart/ast/visitor.dart';
import 'package:flutter_test/flutter_test.dart';

const _scanned = ['lib/src/workspace', 'lib/src/agent', 'lib/src/session'];

const _writeSinks = {
  'open.value',
  'caret',
  'caret.value',
  'focusBoard.value',
  'fullBoard.value',
};

const _readSinks = {'open.value', 'currentPage.value'};

const _controllerProperties = {'selection', 'text', 'value'};

const _controllerNameEndings = ['controller', 'text', 'name'];

const _callSinks = {
  'requestFocus',
  'unfocus',
  'focusAfterWait',
  'land',
  'writeText',
  'showDialog',
  'showMenu',
  'showGeneralDialog',
  'showModalBottomSheet',
};

const _modalCalls = {
  'showDialog',
  'showMenu',
  'showGeneralDialog',
  'showModalBottomSheet',
  'getDirectoryPath',
  'openFile',
  'openFiles',
  'getSaveLocation',
};

const _closureHelpers = {'then', 'whenComplete', 'catchError', 'listen'};

String? _ownerName(Expression? expression) => switch (expression) {
  SimpleIdentifier(:final name) => name,
  PrefixedIdentifier(:final identifier) => identifier.name,
  PropertyAccess(:final propertyName) => propertyName.name,
  _ => null,
};

String? _joined(String? owner, String member) =>
    owner == null ? null : '$owner.$member';

String? _qualifiedName(Expression expression) => switch (expression) {
  SimpleIdentifier(:final name) => name,
  PrefixedIdentifier(:final prefix, :final identifier) => _joined(
    _ownerName(prefix),
    identifier.name,
  ),
  PropertyAccess(:final target, :final propertyName) => _joined(
    _ownerName(target),
    propertyName.name,
  ),
  _ => null,
};

bool _isControllerWrite(Expression expression) {
  final (owner, member) = switch (expression) {
    PrefixedIdentifier(:final prefix, :final identifier) => (
      _ownerName(prefix),
      identifier.name,
    ),
    PropertyAccess(:final target, :final propertyName) => (
      _ownerName(target),
      propertyName.name,
    ),
    _ => (null, ''),
  };
  final lower = owner?.toLowerCase();
  return lower != null &&
      _controllerProperties.contains(member) &&
      _controllerNameEndings.any(lower.endsWith);
}

bool _isNavigator(Expression? target) =>
    target != null && target.toSource().toLowerCase().contains('navigator');

bool _isOverlayOf(Expression? target) =>
    target != null && target.toSource().startsWith('Overlay.of(');

bool _isCallSink(MethodInvocation call) {
  final name = call.methodName.name;
  return _callSinks.contains(name) ||
      (name == 'push' && _isNavigator(call.target)) ||
      (name == 'insert' && _isOverlayOf(call.target));
}

bool _isSameFileReceiver(Expression? target) =>
    target == null || target is ThisExpression || target is SuperExpression;

bool _isModalName(String name) =>
    _modalCalls.contains(name) || name.startsWith('pick');

bool _isModal(Expression expression) {
  if (expression is! MethodInvocation) return false;
  final name = expression.methodName.name;
  return _isModalName(name) ||
      (name == 'push' && _isNavigator(expression.target));
}

bool _isAsyncHelper(MethodInvocation call) {
  final name = call.methodName.name;
  final target = call.target?.toSource();
  return _closureHelpers.contains(name) ||
      (name == 'delayed' && target == 'Future') ||
      (name == 'periodic' && target == 'Timer') ||
      (target == null && (name == 'Timer' || name == 'scheduleMicrotask'));
}

bool _isTaintedClosure(FunctionBody body, _Scope? outer) {
  final closure = body.parent;
  if (closure is! FunctionExpression) return false;
  var argument = closure.parent;
  if (argument is NamedArgument) argument = argument.parent;
  final call = argument is ArgumentList ? argument.parent : null;
  if (call is! MethodInvocation) return false;
  if (call.methodName.name == 'addPostFrameCallback') {
    return outer?.covers(call) ?? false;
  }
  return _isAsyncHelper(call);
}

final class _Taint {
  const _Taint({
    required this.from,
    required this.anchor,
    required this.exclusions,
  });

  final int from;
  final int anchor;
  final List<AstNode> exclusions;

  bool covers(AstNode node) {
    final reached =
        node.end > from || (node.end == from && node.offset <= anchor);
    return reached &&
        !exclusions.any(
          (branch) => branch.offset <= node.offset && node.end <= branch.end,
        );
  }
}

final class _Scope {
  const _Scope({required this.external, required this.taints});

  final bool external;
  final List<_Taint> taints;

  bool covers(AstNode node) =>
      external || taints.any((taint) => taint.covers(node));
}

Iterable<AstNode> _siblingBranches(AstNode parent, AstNode child) =>
    switch (parent) {
      IfStatement(:final thenStatement, :final elseStatement)
          when identical(child, thenStatement) =>
        [?elseStatement],
      IfStatement(:final thenStatement, :final elseStatement)
          when identical(child, elseStatement) =>
        [thenStatement],
      ConditionalExpression(:final thenExpression, :final elseExpression)
          when identical(child, thenExpression) =>
        [elseExpression],
      ConditionalExpression(:final thenExpression, :final elseExpression)
          when identical(child, elseExpression) =>
        [thenExpression],
      SwitchStatement(:final members) when members.contains(child) =>
        members.where((member) => !identical(member, child)),
      SwitchExpression(:final cases) when cases.contains(child) => cases.where(
        (item) => !identical(item, child),
      ),
      _ => const [],
    };

final class _TaintScan extends RecursiveAstVisitor<void> {
  _TaintScan(this._root);

  final FunctionBody _root;
  final _points = <({AstNode anchor, int from})>[];
  final _loops = <AstNode>[];

  List<_Taint> get taints => [
    for (final point in _points)
      _Taint(
        from: point.from,
        anchor: point.anchor.offset,
        exclusions: _exclusions(point.anchor),
      ),
    for (final loop in _loops)
      if (_points.any(
        (point) =>
            loop.offset <= point.anchor.offset && point.anchor.end <= loop.end,
      ))
        _Taint(
          from: loop.offset,
          anchor: loop.offset,
          exclusions: _exclusions(loop),
        ),
  ];

  List<AstNode> _exclusions(AstNode anchor) {
    final excluded = <AstNode>[];
    var child = anchor;
    while (!identical(child, _root) && child.parent != null) {
      final parent = child.parent!;
      excluded.addAll(_siblingBranches(parent, child));
      child = parent;
    }
    return excluded;
  }

  @override
  void visitBlockFunctionBody(BlockFunctionBody node) {
    if (identical(node, _root)) super.visitBlockFunctionBody(node);
  }

  @override
  void visitExpressionFunctionBody(ExpressionFunctionBody node) {
    if (identical(node, _root)) super.visitExpressionFunctionBody(node);
  }

  @override
  void visitAwaitExpression(AwaitExpression node) {
    if (!_isModal(node.expression)) {
      _points.add((anchor: node, from: node.end));
    }
    super.visitAwaitExpression(node);
  }

  @override
  void visitForStatement(ForStatement node) {
    if (node.awaitKeyword == null) {
      _loops.add(node);
    } else {
      _points.add((anchor: node, from: node.body.offset));
    }
    super.visitForStatement(node);
  }

  @override
  void visitWhileStatement(WhileStatement node) {
    _loops.add(node);
    super.visitWhileStatement(node);
  }

  @override
  void visitDoStatement(DoStatement node) {
    _loops.add(node);
    super.visitDoStatement(node);
  }
}

final class _Detector extends RecursiveAstVisitor<void> {
  _Detector(this._result, this._sinkMethods);

  final ParseStringResult _result;
  final Map<String, String> _sinkMethods;
  final _scopes = <_Scope>[];
  final hits = <({int line, String sink})>[];
  final calls = <String>{};
  String? firstSink;
  var _deferredDepth = 0;

  void _report(AstNode node, String sink) {
    if (_deferredDepth == 0) firstSink ??= sink;
    if (_scopes.isNotEmpty && _scopes.last.covers(node)) {
      final line = _result.lineInfo.getLocation(node.offset).lineNumber;
      hits.add((line: line, sink: sink));
    }
  }

  void _enter(FunctionBody body) {
    final outer = _scopes.isEmpty ? null : _scopes.last;
    final scan = _TaintScan(body);
    body.accept(scan);
    _scopes.add(
      _Scope(external: _isTaintedClosure(body, outer), taints: scan.taints),
    );
  }

  @override
  void visitBlockFunctionBody(BlockFunctionBody node) {
    _enter(node);
    super.visitBlockFunctionBody(node);
    _scopes.removeLast();
  }

  @override
  void visitExpressionFunctionBody(ExpressionFunctionBody node) {
    _enter(node);
    super.visitExpressionFunctionBody(node);
    _scopes.removeLast();
  }

  @override
  void visitAssignmentExpression(AssignmentExpression node) {
    final target = node.leftHandSide;
    final name = _qualifiedName(target);
    if (name != null &&
        (_writeSinks.contains(name) || _isControllerWrite(target))) {
      _report(node, 'write $name');
    }
    super.visitAssignmentExpression(node);
  }

  @override
  void visitPrefixedIdentifier(PrefixedIdentifier node) {
    _readSink(node);
    super.visitPrefixedIdentifier(node);
  }

  @override
  void visitPropertyAccess(PropertyAccess node) {
    _readSink(node);
    super.visitPropertyAccess(node);
  }

  void _readSink(Expression node) {
    final name = _qualifiedName(node);
    final parent = node.parent;
    final written =
        parent is AssignmentExpression && identical(parent.leftHandSide, node);
    if (!written && name != null && _readSinks.contains(name)) {
      _report(node, 'read $name');
    }
  }

  @override
  void visitFunctionExpression(FunctionExpression node) {
    final parent = node.parent;
    final synchronous = parent is ArgumentList || parent is FunctionDeclaration;
    if (!synchronous) _deferredDepth++;
    super.visitFunctionExpression(node);
    if (!synchronous) _deferredDepth--;
  }

  @override
  void visitMethodInvocation(MethodInvocation node) {
    final name = node.methodName.name;
    final sameFile = _isSameFileReceiver(node.target);
    if (sameFile && _deferredDepth == 0) calls.add(name);
    final via = sameFile ? _sinkMethods[name] : null;
    if (_isCallSink(node)) {
      _report(node, 'call $name');
    } else if (via != null) {
      _report(node, 'call $name -> $via');
    }
    super.visitMethodInvocation(node);
  }
}

final class _Declarations extends RecursiveAstVisitor<void> {
  final found = <({String name, AstNode node})>[];

  @override
  void visitMethodDeclaration(MethodDeclaration node) {
    found.add((name: node.name.lexeme, node: node));
    super.visitMethodDeclaration(node);
  }

  @override
  void visitFunctionDeclaration(FunctionDeclaration node) {
    found.add((name: node.name.lexeme, node: node));
    super.visitFunctionDeclaration(node);
  }
}

_Detector _probe(ParseStringResult result, AstNode node) {
  final probe = _Detector(result, const {});
  node.accept(probe);
  return probe;
}

String? _firstSinkCall(Set<String> calls, Map<String, String> sinks) {
  for (final call in calls) {
    if (sinks[call] case final sink?) return sink;
  }
  return null;
}

Map<String, String> _sinkMethods(ParseStringResult result) {
  final declarations = _Declarations();
  result.unit.accept(declarations);
  final members = [
    for (final declaration in declarations.found)
      (name: declaration.name, probe: _probe(result, declaration.node)),
  ];
  final sinks = <String, String>{};
  var grew = true;
  while (grew) {
    grew = false;
    for (final member in members) {
      if (sinks.containsKey(member.name) || _isModalName(member.name)) {
        continue;
      }
      final via =
          member.probe.firstSink ?? _firstSinkCall(member.probe.calls, sinks);
      if (via == null) continue;
      sinks[member.name] = via;
      grew = true;
    }
  }
  return sinks;
}

List<({int line, String sink})> _flagged(String source, String path) {
  final result = parseString(content: source, path: path);
  final detector = _Detector(result, _sinkMethods(result));
  result.unit.accept(detector);
  return detector.hits;
}

void main() {
  test('no open page, caret, focus or draft write or read follows an await in workspace code', () {
    final found = <({String path, int line, String sink})>[];
    for (final dir in _scanned) {
      final files = Directory(dir)
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.endsWith('.dart'))
          .toList();
      expect(files, isNotEmpty, reason: '$dir has no Dart files');
      for (final file in files) {
        for (final hit in _flagged(file.readAsStringSync(), file.path)) {
          found.add((path: file.path, line: hit.line, sink: hit.sink));
        }
      }
    }
    found.sort(
      (a, b) => a.path == b.path ? a.line - b.line : a.path.compareTo(b.path),
    );
    final lines = [
      for (final hit in found) '${hit.path}:${hit.line} ${hit.sink}',
    ];
    expect(lines, isEmpty, reason: lines.join('\n'));
  });

  group('grammar', () {
    List<String> flagged(String source) => [
      for (final hit in _flagged(source, 'fixture.dart'))
        '${hit.line} ${hit.sink}',
    ];

    test('a write after an await is flagged', () {
      expect(
        flagged('Future<void> f() async { await load(); open.value = page; }'),
        ['1 write open.value'],
      );
    });

    test('a write before the first await is not flagged', () {
      expect(
        flagged('Future<void> f() async { open.value = page; await load(); }'),
        isEmpty,
      );
    });

    test('a write in a then closure is flagged', () {
      expect(flagged('void f() { load().then((_) { open.value = page; }); }'), [
        '1 write open.value',
      ]);
    });

    test('a post-frame callback registered before an await is not flagged', () {
      expect(
        flagged(
          'Future<void> f() async { '
          'WidgetsBinding.instance.addPostFrameCallback((_) { open.value = page; }); '
          'await load(); }',
        ),
        isEmpty,
      );
    });

    test('a post-frame callback registered after an await is flagged', () {
      expect(
        flagged(
          'Future<void> f() async { await load(); '
          'WidgetsBinding.instance.addPostFrameCallback((_) { open.value = page; }); }',
        ),
        ['1 write open.value'],
      );
    });

    test('a write after an await of a modal is not flagged', () {
      expect(
        flagged(
          'Future<void> f() async { '
          'await showDialog<void>(context: c, builder: (_) => w); '
          'open.value = page; }',
        ),
        isEmpty,
      );
    });

    test(
      'a closure after an await that is no async helper is its own body',
      () {
        expect(
          flagged(
            'Future<void> f() async { await load(); '
            'items.forEach((item) { open.value = item; }); }',
          ),
          isEmpty,
        );
      },
    );

    test('an await inside such a closure starts its own taint', () {
      expect(
        flagged(
          'Future<void> f() async { await load(); '
          'items.forEach((item) async { await save(item); open.value = item; }); }',
        ),
        ['1 write open.value'],
      );
    });

    test('a loop with an await taints its earlier statements', () {
      expect(
        flagged(
          'Future<void> f() async { '
          'for (final x in xs) { open.value = x; await g(x); } }',
        ),
        ['1 write open.value'],
      );
    });

    test('a write whose value awaits is flagged', () {
      expect(flagged('Future<void> f() async { open.value = await load(); }'), [
        '1 write open.value',
      ]);
    });

    test('a read after an await is flagged', () {
      expect(
        flagged('Future<void> f() async { await load(); print(open.value); }'),
        ['1 read open.value'],
      );
    });

    test('a controller text write after an await is flagged', () {
      expect(
        flagged(
          'Future<void> f() async { await load(); _nameController.text = t; }',
        ),
        ['1 write _nameController.text'],
      );
    });

    test('a focus call after an await is flagged', () {
      expect(
        flagged(
          'Future<void> f() async { await load(); focus.requestFocus(); }',
        ),
        ['1 call requestFocus'],
      );
    });

    test('a stream listen callback is flagged', () {
      expect(
        flagged('void f() { stream.listen((event) { open.value = event; }); }'),
        ['1 write open.value'],
      );
    });

    test('an addListener callback is not flagged', () {
      expect(
        flagged(
          'void f() { controller.addListener(() { open.value = page; }); }',
        ),
        isEmpty,
      );
    });

    test(
      'a call to a same-file method reaching a sink after an await is flagged',
      () {
        expect(
          flagged(
            'void _publish() { caret.value = c; } '
            'void _seekTo() { _publish(); } '
            'Future<void> f() async { await load(); _seekTo(); }',
          ),
          ['1 call _seekTo -> write caret.value'],
        );
      },
    );

    test('a call to such a method before any await is not flagged', () {
      expect(
        flagged(
          'void _publish() { caret.value = c; } '
          'Future<void> f() async { _publish(); await load(); }',
        ),
        isEmpty,
      );
    });

    test('a method named like a modal exemption is not a sink', () {
      expect(
        flagged(
          'Future<void> pickColor() async { caret.value = c; } '
          'Future<void> f() async { await load(); pickColor(); }',
        ),
        isEmpty,
      );
    });

    test('a sink in a closure passed positionally to a same-file method is flagged', () {
      expect(
        flagged(
          'void _publish() { items.forEach((x) { caret.value = x; }); } '
          'Future<void> f() async { await load(); _publish(); }',
        ),
        ['1 call _publish -> write caret.value'],
      );
    });

    test('a sink in a closure passed as a named argument is not a sink of the method', () {
      expect(
        flagged(
          'void _publish() { button(onTap: () { caret.value = c; }); } '
          'Future<void> f() async { await load(); _publish(); }',
        ),
        isEmpty,
      );
    });

    test(
      'a sink in a closure stored in a variable is not a sink of the method',
      () {
        expect(
          flagged(
            'void _publish() { final cb = () { caret.value = c; }; } '
            'Future<void> f() async { await load(); _publish(); }',
          ),
          isEmpty,
        );
      },
    );

    test(
      'a call through this to a same-file method reaching a sink is flagged',
      () {
        expect(
          flagged(
            'class C { void _publish() { caret.value = c; } '
            'Future<void> f() async { await load(); this._publish(); } }',
          ),
          ['1 call _publish -> write caret.value'],
        );
      },
    );

    test(
      'a call on another receiver with a same-file method name is not flagged',
      () {
        expect(
          flagged(
            'void start() { caret.value = c; } '
            'Future<void> f() async { await load(); agentWork.start(); }',
          ),
          isEmpty,
        );
      },
    );

    test('an await in an if branch does not taint the else branch', () {
      expect(
        flagged(
          'Future<void> f(bool c) async { '
          'if (c) { await load(); } else { open.value = page; } }',
        ),
        isEmpty,
      );
    });

    test('a write after an if whose then branch awaits is flagged', () {
      expect(
        flagged(
          'Future<void> f(bool c) async { '
          'if (c) { await load(); } open.value = page; }',
        ),
        ['1 write open.value'],
      );
    });

    test('an await in a ternary branch does not taint the other branch', () {
      expect(
        flagged(
          'Future<void> f(bool c) async { '
          'c ? await load() : print(open.value); }',
        ),
        isEmpty,
      );
    });

    test('an await in a switch case does not taint another case', () {
      expect(
        flagged(
          'Future<void> f(int k) async { '
          'switch (k) { case 1: await load(); break; case 2: open.value = page; } }',
        ),
        isEmpty,
      );
    });

    test('a catch clause after an awaiting try block is flagged', () {
      expect(
        flagged(
          'Future<void> f() async { '
          'try { await load(); } catch (e) { open.value = page; } }',
        ),
        ['1 write open.value'],
      );
    });
  });
}
