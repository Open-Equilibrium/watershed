import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/app_drawing.dart';
import 'package:liquid/src/workspace/app_kit.dart';
import 'package:liquid/src/workspace/app_page.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

const _fitness = r"""
import {
  Button, Card, Checkbox, DateField, Drawing, Heading, Line, NumberField, Rect,
  Row, Segments, Select, Stack, Table, Text, TextField, useState,
} from "liquid:app";

export default function Fitness() {
  const [last, setLast] = useState("nothing");
  const [broken, setBroken] = useState(false);
  const told = (what) => (value) =>
    setLast(`${what} ${JSON.stringify(value ?? null)}`);
  if (broken) throw new Error("the render broke");
  return (
    <Stack gap={8}>
      <Heading>Fitness</Heading>
      <Card>
        <Row gap={4}>
          <Text>Inside</Text>
        </Row>
      </Card>
      <Text color="danger">Total {642} min</Text>
      <Text>{last}</Text>
      <Button onPress={told("Add")}>Add</Button>
      <Button onPress={() => setBroken(true)}>Break</Button>
      <TextField label="Name" value="" onChange={told("Name")} />
      <NumberField label="Minutes" value={30} onChange={told("Minutes")} />
      <Select
        label="Kind"
        options={["Run", "Bike"]}
        value="Run"
        onChange={told("Kind")}
      />
      <Checkbox label="Done" checked={false} onChange={told("Done")} />
      <Segments options={["All", "Swim"]} value="All" onChange={told("Shown")} />
      <Table
        columns={["Date", "Minutes"]}
        rows={[["Nov 27", 42]]}
        onRowPress={told("Table row")}
      />
      <DateField label="Day" value="2026-11-27" onChange={told("Day")} />
      <Drawing width={100} height={50}>
        <Rect x={0} y={0} width={50} height={50} fill="data1" onPress={told("Rect")} />
        <Line
          x1={0} y1={0} x2={100} y2={50}
          label="Trend"
          stroke="danger"
          onPress={told("Line")}
        />
      </Drawing>
    </Stack>
  );
}
""";

const _shapes = r"""
import { Circle, Drawing, Rect, Stack, Text, useState } from "liquid:app";

export default function Shapes() {
  const [last, setLast] = useState("nothing");
  return (
    <Stack>
      <Text>{last}</Text>
      <Drawing width={100} height={50}>
        <Rect
          x={0} y={0} width={50} height={50}
          fill="data1"
          onPress={() => setLast("Rect")}
        />
        <Circle cx={75} cy={25} r={20} fill="data2" onPress={() => setLast("Circle")} />
      </Drawing>
    </Stack>
  );
}
""";

Future<CoreKit> _shown(WidgetTester tester, [String ui = _fitness]) async {
  final kit = CoreKit(statusBar: true);
  await kit.show(tester, [AppPart('Fitness overview', ui: ui)]);
  return kit;
}

void main() {
  testWidgets('the App kit draws its components and sends each event back', (
    tester,
  ) async {
    final kit = await _shown(tester);

    Future<void> says(String last) => kit.appShows(tester, find.text(last));
    final appKit = find.byType(AppKit);
    expect(find.text('Fitness'), findsOneWidget);
    expect(find.text('Total 642 min'), findsOneWidget);
    expect(find.text('Name'), findsOneWidget);

    expect(find.text('Inside'), findsOneWidget);
    await tap(tester, find.text('Add'));
    await says('Add null');

    await tester.enterText(
      find.descendant(of: appKit, matching: find.byType(TextField)).at(0),
      'Walk',
    );
    await says('Name "Walk"');

    await tester.enterText(
      find.descendant(of: appKit, matching: find.byType(TextField)).at(1),
      '45',
    );
    await says('Minutes 45');

    await tap(tester, find.text('Run'));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text('Bike')),
    );
    await says('Kind "Bike"');

    await tap(tester, find.text('Done'));
    await says('Done true');

    await tap(tester, find.text('Swim'));
    await says('Shown "Swim"');

    await tap(tester, find.text('Nov 27'));
    await says('Table row 0');

    await tester.ensureVisible(find.byType(AppDrawing));
    await tester.pumpAndSettle();
    final drawing = tester.getTopLeft(find.byType(AppDrawing));
    await tester.tapAt(drawing + const Offset(25, 25));
    await says('Rect null');
    await tester.tapAt(drawing + const Offset(50, 25));
    await says('Line null');
  });

  testWidgets(
    'a pressable Drawing shape takes keyboard focus and presses on Enter or Space',
    (tester) async {
      final kit = await _shown(tester, _shapes);
      Future<void> says(String last) => kit.appShows(tester, find.text(last));

      await tabTo(tester, find.byType(AppDrawing));
      expect(find.byKey(const Key('shape focus')), findsOneWidget);
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      await says('Rect');

      await tester.sendKeyEvent(.tab);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('shape focus')), findsOneWidget);
      await tester.sendKeyEvent(.space);
      await tester.pumpAndSettle();
      await says('Circle');
    },
  );

  testWidgets('a DateField opens the date picker and sends the day picked', (
    tester,
  ) async {
    final kit = await _shown(tester);

    await tap(tester, find.text('Nov 27, 2026'));
    expect(find.byType(DatePicker), findsOneWidget);
    await tap(
      tester,
      find.descendant(of: find.byType(DatePicker), matching: find.text('15')),
    );
    await tester.pumpAndSettle();

    expect(find.byType(DatePicker), findsNothing);
    await kit.appShows(tester, find.text('Day "2026-11-15"'));
  });

  testWidgets('a DateField opens its picker with the picker’s field focused', (
    tester,
  ) async {
    await _shown(tester);

    await tap(tester, find.text('Nov 27, 2026'));
    expect(
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<DatePicker>(),
      isNotNull,
    );
  });

  testWidgets('a crash after a tree replaces the App in place', (tester) async {
    final kit = await _shown(tester);
    expect(find.text('Total 642 min'), findsOneWidget);

    await tap(tester, find.text('Break'));
    await kit.appShows(tester, find.text('This App could not run.'));

    expect(find.textContaining('Error: the render broke'), findsOneWidget);
    expect(find.text('Total 642 min'), findsNothing);
  });

  testWidgets(
    'Open as page shows the App and its Code, which lists the files',
    (tester) async {
      final kit = await _shown(tester);
      final block = kit.views.single;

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

      final header = find.byKey(const Key('app-header'));
      expect(
        find.descendant(of: header, matching: find.text('Fitness overview')),
        findsOneWidget,
      );
      expect(find.text('Total 642 min'), findsWidgets);

      await tap(tester, find.text('Code'));
      expect(find.text('ui.tsx'), findsOneWidget);
      expect(find.text('Tide edits Apps in drafts'), findsOneWidget);
      await tap(tester, find.text('ui.tsx'));
      final code = find.descendant(
        of: find.byType(AppPage),
        matching: find.byType(SelectableText),
      );
      expect(tester.widget<SelectableText>(code).data, _fitness);
    },
  );
}
