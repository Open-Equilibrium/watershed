import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

class LiquidBinding() extends WidgetsFlutterBinding with OverlaySemantics;

mixin OverlaySemantics on RendererBinding {
  @override
  SemanticsUpdateBuilder createSemanticsUpdateBuilder() {
    final plain = super.createSemanticsUpdateBuilder();
    final parents = <int, int?>{};
    bool visit(SemanticsNode node) {
      if (node.traversalChildIdentifier != null) {
        parents[node.id] = node.parent?.id;
      }
      if (!node.mergeAllDescendantsIntoThisNode) node.visitChildren(visit);
      return true;
    }

    for (final view in renderViews) {
      view.owner?.semanticsOwner?.rootSemanticsNode?.visitChildren(visit);
    }
    return parents.isEmpty ? plain : _OverlaysWherePainted(plain, parents);
  }
}

class _OverlaysWherePainted(
  final SemanticsUpdateBuilder _plain,
  final Map<int, int?> _parents,
) implements SemanticsUpdateBuilder {
  @override
  SemanticsUpdate build() => _plain.build();

  @override
  Object? noSuchMethod(Invocation call) {
    final sent = {...call.namedArguments};
    if (call.memberName != #updateNode) {
      return Function.apply(_plain.updateCustomAction, const [], sent);
    }
    final id = sent[#id] as int;
    if (_parents.containsKey(id)) {
      sent[#transform] = sent[#hitTestTransform];
      sent[#traversalParent] = -1;
    }
    final own = [
      for (final MapEntry(:key, :value) in _parents.entries)
        if (value == id) key,
    ];
    final read = sent[#childrenInTraversalOrder] as Int32List;
    final hit = sent[#childrenInHitTestOrder] as Int32List;
    sent[#childrenInTraversalOrder] = Int32List.fromList([
      ...read.where((child) => !_parents.containsKey(child)),
      ...own,
    ]);
    sent[#childrenInHitTestOrder] = Int32List.fromList([
      ...own.reversed.where((child) => !hit.contains(child)),
      ...hit,
    ]);
    return Function.apply(_plain.updateNode, const [], sent);
  }
}
