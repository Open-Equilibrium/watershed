import 'package:analyzer/dart/analysis/utilities.dart';
import 'package:analyzer/dart/ast/ast.dart';
import 'package:analyzer/dart/ast/visitor.dart';
import 'package:flutter_test/flutter_test.dart';

const _violet = {'tide', 'tideUnder', 'rimTide', 'seam', 'seamGlow', 'seamTip'};

const _otherOwners = {'GlassRim', 'place'};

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
}
