import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/app_drawing.dart';
import 'package:liquid/src/workspace/app_kit.dart';
import 'package:liquid/src/workspace/app_page.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

Map<String, Object?> el(
  String type,
  Map<String, Object?> props, [
  List<Object?> children = const [],
]) => {'type': type, 'props': props, 'children': children};

Map<String, Object?> handler(int id) => {'handler': id};

final kitTree = el(
  'Stack',
  {'gap': 8},
  [
    el('Heading', {}, ['Fitness']),
    el('Card', {}, [
      el(
        'Row',
        {'gap': 4},
        [
          el('Text', {}, ['Inside']),
        ],
      ),
    ]),
    el('Text', {'color': 'danger'}, ['Total ', 642, ' min']),
    el('Button', {'onPress': handler(1)}, ['Add']),
    el('TextField', {'label': 'Name', 'value': '', 'onChange': handler(2)}),
    el('NumberField', {
      'label': 'Minutes',
      'value': 30,
      'onChange': handler(3),
    }),
    el('Select', {
      'label': 'Kind',
      'options': ['Run', 'Bike'],
      'value': 'Run',
      'onChange': handler(4),
    }),
    el('Checkbox', {'label': 'Done', 'checked': false, 'onChange': handler(5)}),
    el('Segments', {
      'options': ['All', 'Swim'],
      'value': 'All',
      'onChange': handler(6),
    }),
    el('Table', {
      'columns': ['Date', 'Minutes'],
      'rows': [
        ['Nov 27', 42],
      ],
      'onRowPress': handler(7),
    }),
    el('DateField', {
      'label': 'Day',
      'value': '2026-11-27',
      'onChange': handler(9),
    }),
    el(
      'Drawing',
      {'width': 100, 'height': 50},
      [
        el('Rect', {
          'x': 0,
          'y': 0,
          'width': 50,
          'height': 50,
          'fill': 'data1',
          'onPress': handler(8),
        }),
        el('Line', {
          'x1': 0,
          'y1': 0,
          'x2': 100,
          'y2': 50,
          'label': 'Trend',
          'stroke': 'danger',
          'onPress': handler(10),
        }),
      ],
    ),
  ],
);

void main() {
  testWidgets('the App kit draws its components and sends each event back', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.appViews.keys.single;
    kit.fake.appViews[view]!.add(appTree(kitTree));
    await tester.pumpAndSettle();

    final appKit = find.byType(AppKit);
    expect(find.text('Fitness'), findsOneWidget);
    expect(find.text('Total 642 min'), findsOneWidget);
    expect(find.text('Name'), findsOneWidget);

    expect(find.text('Inside'), findsOneWidget);
    await tap(tester, find.text('Add'));
    expect(kit.fake.appEvents.last, (view, 1, 'null'));

    await tester.enterText(
      find.descendant(of: appKit, matching: find.byType(TextField)).at(0),
      'Walk',
    );
    expect(kit.fake.appEvents.last, (view, 2, '"Walk"'));

    await tester.enterText(
      find.descendant(of: appKit, matching: find.byType(TextField)).at(1),
      '45',
    );
    expect(kit.fake.appEvents.last, (view, 3, '45'));

    await tap(tester, find.text('Run'));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text('Bike')),
    );
    expect(kit.fake.appEvents.last, (view, 4, '"Bike"'));

    await tap(tester, find.text('Done'));
    expect(kit.fake.appEvents.last, (view, 5, 'true'));

    await tap(tester, find.text('Swim'));
    expect(kit.fake.appEvents.last, (view, 6, '"Swim"'));

    await tap(tester, find.text('Nov 27'));
    expect(kit.fake.appEvents.last, (view, 7, '0'));

    final drawing = tester.getTopLeft(find.byType(AppDrawing));
    await tester.tapAt(drawing + const Offset(25, 25));
    expect(kit.fake.appEvents.last, (view, 8, 'null'));
    await tester.tapAt(drawing + const Offset(50, 25));
    expect(kit.fake.appEvents.last, (view, 10, 'null'));
  });

  testWidgets(
    'a Button with a label and no children shows the label and presses',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, [const AppPart('Fitness overview')]);
      final view = kit.fake.appViews.keys.single;
      kit.fake.appViews[view]!.add(
        appTree(el('Button', {'label': 'Add item', 'onPress': handler(1)})),
      );
      await tester.pumpAndSettle();

      expect(find.text('Add item'), findsOneWidget);
      await tap(tester, find.text('Add item'));
      expect(kit.fake.appEvents.last, (view, 1, 'null'));
    },
  );

  testWidgets(
    'a pressable Drawing shape takes keyboard focus and presses on Enter or Space',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, [const AppPart('Fitness overview')]);
      final view = kit.fake.appViews.keys.single;
      kit.fake.appViews[view]!.add(
        appTree(
          el(
            'Drawing',
            {'width': 100, 'height': 50},
            [
              el('Rect', {
                'x': 0,
                'y': 0,
                'width': 50,
                'height': 50,
                'fill': 'data1',
                'onPress': handler(8),
              }),
              el('Circle', {
                'cx': 75,
                'cy': 25,
                'r': 20,
                'fill': 'data2',
                'onPress': handler(11),
              }),
            ],
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tabTo(tester, find.byType(AppDrawing));
      expect(find.byKey(const Key('shape focus')), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(kit.fake.appEvents.last, (view, 8, 'null'));

      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('shape focus')), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(kit.fake.appEvents.last, (view, 11, 'null'));
    },
  );

  testWidgets('a Drawing labels its labelled shapes for assistive technology', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final kit = PageKit();
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.appViews.keys.single;
    kit.fake.appViews[view]!.add(appTree(kitTree));
    await tester.pumpAndSettle();

    expect(find.bySemanticsLabel('Trend'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('an App shows its loading state, then its error in place', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(
      tester,
      [const AppPart('Fitness overview')],
      before: () => kit.fake.appViewsAnswer = false,
      settle: false,
    );
    final view = kit.fake.appViews.keys.single;
    await tester.pump(WsMetrics.motionPanel);
    expect(find.text('Loading…'), findsOneWidget);

    kit.fake.appViews[view]!.add(
      appCrashed('the App has no export named tree'),
    );
    await tester.pumpAndSettle();
    expect(find.text('This App could not run.'), findsOneWidget);
    expect(find.text('“the App has no export named tree”'), findsOneWidget);
  });

  testWidgets('a refused action after a tree shows its error in the notices', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.appViews.keys.single;
    kit.fake.appViews[view]!.add(appTree(kitTree));
    kit.fake.appViews[view]!.add(
      appRefused("the caller's Role does not allow running addTask"),
    );
    await tester.pumpAndSettle();

    expect(
      find.text("the caller's Role does not allow running addTask"),
      findsOneWidget,
    );
    expect(find.text('This App could not run.'), findsNothing);
    expect(find.text('Total 642 min'), findsOneWidget);
  });

  testWidgets('a DateField opens the date picker and sends the day picked', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.appViews.keys.single;
    kit.fake.appViews[view]!.add(appTree(kitTree));
    await tester.pumpAndSettle();

    await tap(tester, find.text('Nov 27, 2026'));
    expect(find.byType(DatePicker), findsOneWidget);
    await tap(
      tester,
      find.descendant(of: find.byType(DatePicker), matching: find.text('15')),
    );
    await tester.pumpAndSettle();

    expect(find.byType(DatePicker), findsNothing);
    expect(kit.fake.appEvents.last, (view, 9, jsonEncode('2026-11-15')));
  });

  testWidgets('a crash after a tree replaces the App in place', (tester) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.appViews.keys.single;
    kit.fake.appViews[view]!.add(appTree(kitTree));
    await tester.pumpAndSettle();
    expect(find.text('Total 642 min'), findsOneWidget);

    kit.fake.appViews[view]!.add(appCrashed('the render broke'));
    await tester.pumpAndSettle();

    expect(find.text('This App could not run.'), findsOneWidget);
    expect(find.text('“the render broke”'), findsOneWidget);
    expect(find.text('Total 642 min'), findsNothing);
  });

  testWidgets(
    'Open as page shows the App and its Code, which lists the files',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, [const AppPart('Fitness overview')]);
      final view = kit.fake.appViews.keys.single;
      kit.fake.appViews[view]!.add(appTree(kitTree));
      final block = kit.fake.views[kit.page]!.last;
      kit.fake.appSources[block.block] = (
        'app.ts',
        {
          'app.ts': 'export default 1;',
          'ui.tsx': 'export default function Fitness() {}',
        },
      );
      await tester.pumpAndSettle();

      await tap(tester, find.byKey(Key('app more ${block.id}')));
      await tap(
        tester,
        find.descendant(
          of: find.byType(Menu),
          matching: find.text('Open as page'),
        ),
      );
      final open = kit.workspace.open.value;
      expect(open?.app, block.block);
      expect(open?.title, 'Fitness overview');
      kit.fake.appViews[kit.fake.appViews.keys.last]!.add(appTree(kitTree));
      await tester.pumpAndSettle();

      final header = find.byKey(const Key('app-header'));
      expect(
        find.descendant(of: header, matching: find.text('Fitness overview')),
        findsOneWidget,
      );
      expect(find.text('Total 642 min'), findsWidgets);

      await tap(tester, find.text('Code'));
      expect(find.text('ui.tsx'), findsOneWidget);
      expect(find.text('Liquid AI edits Apps in drafts'), findsOneWidget);
      await tap(tester, find.text('ui.tsx'));
      final code = find.descendant(
        of: find.byType(AppPage),
        matching: find.byType(SelectableText),
      );
      expect(
        tester.widget<SelectableText>(code).data,
        'export default function Fitness() {}',
      );
    },
  );

  testWidgets(
    'an App view opens while its Block shows and closes when it leaves',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, [const AppPart('Fitness overview')]);
      expect(kit.fake.appViews, hasLength(1));

      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(kit.fake.appViews, isEmpty);
    },
  );
}
