import 'dart:io';

import 'package:analyzer/dart/analysis/utilities.dart';
import 'package:analyzer/dart/ast/ast.dart';
import 'package:analyzer/dart/ast/visitor.dart';
import 'package:flutter_test/flutter_test.dart';

const _violet = {'tide', 'tideUnder', 'rimTide', 'seam', 'seamGlow', 'seamTip'};

const _otherOwners = {'GlassRim', 'place'};

const _drawing = {'theme/light_seam.dart', 'theme/glass.dart'};

const _allowed = {
  'theme/light_seam.dart': {'tide', 'seam', 'seamGlow', 'seamTip'},
  'theme/glass.dart': {'tide', 'rimTide'},
  'capabilities/area_meta.dart': {'tide'},
  'capabilities/code_editor.dart': {'tide', 'tideUnder'},
  'capabilities/entry_menus.dart': {'tide'},
  'workspace/agent_review.dart': {'tide'},
  'workspace/comments.dart': {'tide'},
  'workspace/page_edited.dart': {'tide'},
};

const _edges = {
  'Border',
  'BorderDirectional',
  'BorderSide',
  'BoxDecoration',
  'BoxShadow',
  'Paint',
  'ShapeDecoration',
  'roundedBox',
};

class _Uses() extends RecursiveAstVisitor<void> {
  final found = <({String name, bool edge})>[];

  void _use(String? owner, SimpleIdentifier name, AstNode node) {
    if (!_violet.contains(name.name) || _otherOwners.contains(owner)) return;
    found.add((name: name.name, edge: _isEdge(node)));
  }

  bool _isEdge(AstNode node) {
    for (
      AstNode? at = node;
      at != null && at is! FunctionBody;
      at = at.parent
    ) {
      final drawn = switch (at) {
        MethodInvocation(target: SimpleIdentifier(:final name)) => name,
        MethodInvocation(:final methodName) => methodName.name,
        InstanceCreationExpression(:final constructorName) =>
          constructorName.type.name.lexeme,
        _ => null,
      };
      if (_edges.contains(drawn)) return true;
    }
    return false;
  }

  @override
  void visitPrefixedIdentifier(PrefixedIdentifier node) {
    _use(node.prefix.name, node.identifier, node);
    super.visitPrefixedIdentifier(node);
  }

  @override
  void visitPropertyAccess(PropertyAccess node) {
    if (node.target is! ThisExpression) _use(null, node.propertyName, node);
    super.visitPropertyAccess(node);
  }
}

List<({String name, bool edge})> _usesIn(String source) {
  final uses = _Uses();
  parseString(content: source).unit.accept(uses);
  return uses.found;
}

void main() {
  test('the search sees violet edges however they are written', () {
    List<bool> edges(String expression) => [
      for (final use in _usesIn('final x = $expression;')) use.edge,
    ];
    expect(edges('Border.all(color: ws.tide)'), [true]);
    expect(
      edges(
        'BoxDecoration(border: Border(top: BorderSide(color: '
        'a ? ws.seam : ws.border)))',
      ),
      [true],
    );
    expect(edges('[BoxShadow(color: context.ws.tide)]'), [true]);
    expect(
      edges(
        'BoxDecoration(border: .all(color: switch (a) { _ => ws.tide }'
        '))',
      ),
      [true],
    );
    expect(edges('TextStyle(color: ws.tide)'), [false]);
    expect(edges('place.tide'), isEmpty);
  });

  test('only the Light seam draws Tide’s violet around a thing', () {
    final wrong = <String>[];
    final used = <String, Set<String>>{};
    final sources = Directory('lib/src')
        .listSync(recursive: true)
        .whereType<File>()
        .where((file) => file.path.endsWith('.dart'));
    for (final file in sources) {
      final path = file.path.replaceAll(r'\', '/').split('lib/src/').last;
      if (path == 'theme/tokens.g.dart') continue;
      for (final use in _usesIn(file.readAsStringSync())) {
        (used[path] ??= {}).add(use.name);
        if (use.edge && !_drawing.contains(path)) {
          wrong.add('$path draws ${use.name} as an edge: use LightSeam');
        } else if (!(_allowed[path]?.contains(use.name) ?? false)) {
          wrong.add('$path uses ${use.name}: use LightSeam');
        }
      }
    }
    expect(wrong, isEmpty);
    expect(used, _allowed, reason: 'an allowed use is gone');
  });
}
