import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/link_cells.dart';

Widget _host(Widget child) => MaterialApp(
  theme: liquidTheme(Brightness.light),
  home: Scaffold(body: child),
);

void main() {
  testWidgets('a link cell shows the names of its rows as chips', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        const LinkChips(
          links: [
            BridgeLinkedRow(id: 'ana', name: 'Ana'),
            BridgeLinkedRow(id: 'bo', name: 'Bo'),
          ],
        ),
      ),
    );
    expect(find.text('Ana'), findsOneWidget);
    expect(find.text('Bo'), findsOneWidget);
  });

  testWidgets('a link picker reports the row chosen and the table change', (
    tester,
  ) async {
    final chosen = <String>[];
    var changed = false;
    await tester.pumpWidget(
      _host(
        LinkPicker(
          heading: 'Linked rows',
          choices: const [(id: 'ana', name: 'Ana'), (id: 'bo', name: 'Bo')],
          chosen: const {'ana'},
          onChoose: chosen.add,
          onChangeTable: () => changed = true,
        ),
      ),
    );
    expect(find.text('Linked rows'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('link choice bo')));
    expect(chosen, ['bo']);
    await tester.tap(find.text('Change table…'));
    expect(changed, isTrue);
  });
}
