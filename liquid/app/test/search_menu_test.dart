import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/search_menu.dart';

import 'focus_kit.dart';

final _search = find.byKey(const Key('search'));

void main() {
  final taken = <String>[];
  setUp(taken.clear);

  MenuRow row(String label, {bool checked = false, bool open = true}) =>
      MenuRow(
        label: label,
        checked: checked,
        onTap: open ? () => taken.add(label) : null,
      );

  Future<void> show(WidgetTester tester, Found Function(String typed) find) =>
      pumpApp(
        tester,
        Scaffold(
          body: SizedBox(
            width: 300,
            height: 300,
            child: SearchMenu(
              searchKey: const Key('search'),
              hint: 'Search',
              failed: (error) => 'Not read: $error',
              onClose: () => taken.add('closed'),
              find: find,
            ),
          ),
        ),
      );

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(_search, text);
    await tester.pumpAndSettle();
  }

  Found among(List<MenuRow> rows, String typed) => Found(
    [
      for (final row in rows)
        if (row.label.contains(typed)) row,
    ],
    heading: 'Known',
    first: [row('None')],
    last: [row('Add…')],
  );

  testWidgets('a press cannot choose a replacement search result', (
    tester,
  ) async {
    await show(
      tester,
      (typed) => Found([row(typed.isEmpty ? 'Apple' : 'Pear')]),
    );
    final press = await tester.startGesture(
      tester.getCenter(find.text('Apple')),
    );
    await type(tester, 'pea');
    expectOne(find.text('Pear'));
    await press.up();
    await tester.pumpAndSettle();
    expect(taken, isEmpty);
  });

  testWidgets(
    'Linux hears a note once and each row the arrows choose once',
    variant: TargetPlatformVariant.only(.linux),
    (tester) async {
      final heard = heardAnnouncements();
      final rows = [row('Apple', checked: true), row('Pear')];
      await show(tester, (_) => Found(rows, note: 'Limited'));
      expect(
        heard,
        unorderedEquals([
          'Limited',
          allOf(contains('Apple'), contains('selected')),
        ]),
      );
      heard.clear();
      await type(tester, 'p');
      expect(heard.single, contains('Apple'));
      heard.clear();
      await key(tester, .arrowDown);
      expect(heard, ['Pear']);
      heard.clear();
      await pumpApp(tester, Scaffold(body: Menu(entries: rows)));
      await key(tester, .arrowDown);
      await key(tester, .arrowDown);
      expect(heard, [contains('Apple'), 'Pear']);
    },
  );

  testWidgets('confirming an input method takes nothing', (tester) async {
    await show(tester, (typed) => among([row('かな')], typed));
    await confirmComposed(tester, _search, 'かな');
    expect(taken, isEmpty);
    await key(tester, .enter);
    expect(taken, ['かな']);
  });

  testWidgets('what was found stays until the answer to the text typed, and '
      'Enter waits for it', (tester) async {
    final answers = {
      '': Completer<Found>()..complete(Found([row('old')])),
    };
    await show(
      tester,
      (typed) => .later(() => (answers[typed] ??= Completer()).future),
    );
    await type(tester, 'a');
    await type(tester, 'ab');
    expectOne(find.text('old'));
    await tester.tap(find.text('old'), warnIfMissed: false);
    await key(tester, .enter);
    expect(taken, isEmpty);
    answers['ab']!.complete(Found([row('new')]));
    await tester.pumpAndSettle();
    answers['a']!.complete(Found([row('late')]));
    await tester.pumpAndSettle();
    expectNone(find.text('late'));
    await key(tester, .enter);
    expect(taken, ['new']);

    await type(tester, 'abc');
    await type(tester, 'abcd');
    answers['abc']!.completeError('late failure');
    await tester.pump();
    await tester.pump();
    expectNone(find.textContaining('late failure'));
    answers['abcd']!.completeError('offline');
    await tester.pumpAndSettle();
    expectOne(find.textContaining('offline'));
    expectNone(find.text('new'));
  });
}
