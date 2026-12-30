import 'dart:ui';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/overlay_semantics.dart';

class _Recorded() extends AutomatedTestWidgetsFlutterBinding {
  final nodes = <int, List<int>>{};

  @override
  SemanticsUpdateBuilder createSemanticsUpdateBuilder() =>
      _Recorder(super.createSemanticsUpdateBuilder(), nodes);

  Set<int> get reached {
    final found = <int>{};
    void visit(int id) {
      if (found.add(id)) nodes[id]!.forEach(visit);
    }

    visit(0);
    return found;
  }
}

class _Recorder(
  final SemanticsUpdateBuilder _plain,
  final Map<int, List<int>> _nodes,
) implements SemanticsUpdateBuilder {
  final _sent = <int>{};

  @override
  SemanticsUpdate build() {
    final reached = _binding.reached;
    expect(_sent.difference(reached), isEmpty, reason: 'nodes without parent');
    _nodes.removeWhere((id, _) => !reached.contains(id));
    return _plain.build();
  }

  @override
  Object? noSuchMethod(Invocation call) {
    final named = call.namedArguments;
    final id = named[#id] as int;
    _sent.add(id);
    _nodes[id] = named[#childrenInTraversalOrder] as Int32List;
    return Function.apply(_plain.updateNode, const [], named);
  }
}

class _Binding() extends _Recorded with OverlaySemantics;

final _binding = _Binding();

void main() {
  _binding;

  Widget over(Widget child, String text, [OverlayPortalController? shown]) =>
      OverlayPortal(
        controller: shown ?? (OverlayPortalController()..show()),
        overlayChildBuilder: (_) => Align(child: Text(text)),
        child: child,
      );

  for (final (name, build) in <(String, Widget Function(Widget))>[
    ('inside the anchor of another', (menu) => over(menu, 'outer')),
    (
      'with an anchor that is excluded',
      (menu) => ExcludeSemantics(child: menu),
    ),
    (
      'with an anchor merged into its parent',
      (menu) => MergeSemantics(child: Semantics(container: true, child: menu)),
    ),
  ]) {
    testWidgets('a screen reader reaches an overlay $name', (tester) async {
      _binding.nodes.clear();
      final menu = OverlayPortalController();
      await tester.pumpWidget(
        MaterialApp(home: build(over(const Text('anchor'), 'menu', menu))),
      );
      for (var round = 0; round < 2; round++) {
        menu.show();
        await tester.pump();
        final id = tester.getSemantics(find.text('menu')).id;
        expect(_binding.reached, contains(id));
        menu.hide();
        await tester.pump();
        expect(_binding.reached, isNot(contains(id)));
      }
    });
  }
}
