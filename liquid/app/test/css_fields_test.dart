import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';

import 'css_conformance/live.dart';

const _tab = LogicalKeyboardKey.tab;
const _up = LogicalKeyboardKey.arrowUp;
const _left = LogicalKeyboardKey.arrowLeft;
const _escape = LogicalKeyboardKey.escape;
const _delete = LogicalKeyboardKey.backspace;

void main() {
  final apps = LiveApps()..start();
  final mac = TargetPlatformVariant.only(.macOS);

  testWidgets('a select advances from its choice and keeps focus', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" /><select className="b" defaultValue="two">'
      '<option>one</option><option>two</option><option>three</option></select></div>',
    );
    await app.press('a');
    await app.press('b');
    await app.keys([LogicalKeyboardKey.arrowDown, LogicalKeyboardKey.enter]);
    expect(app.value('b'), 'three');
    expect(app.page.input.focusOf(app.box('b')).hasFocus, isTrue);
  });

  testWidgets('a date is typed field by field', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="date" /><input className="b" type="text" /></div>',
    );
    await app.tap(app.parts('a', '-webkit-datetime-edit-month-field').first);
    await app.keys(['2']);
    expect((app.value('a'), app.prop('a', 'part')), ('', 'month=2;day=;year='));
    await app.keys(['31', '2024']);
    expect(app.value('a'), '', reason: 'February has no 31st');
    await app.keys([_left, _up]);
    expect(app.value('a'), '2024-02-01');
    await app.keys([_left, _up, _tab]);
    expect(app.text('a'), startsWith('03/01/2024'));
    expect(app.value('a'), '2024-03-01');
    await app.keys([_delete]);
    expect(app.value('a'), '');
    await app.keys([_tab, _tab]);
    expect(app.page.input.focusOf(app.box('b')).hasFocus, isTrue);
  });

  testWidgets('pickers open, choose and close', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="date" defaultValue="2024-02-10" /><input className="b" type="time" max="02:00" /><input className="c" type="color" /></div>',
    );
    Future<void> open(String name) =>
        app.tap(app.parts(name, '-webkit-calendar-picker-indicator').first);
    await open('a');
    expect(find.byType(DatePicker), findsOneWidget);
    await tester.tap(find.text('17').hitTestable());
    await app.rest();
    expect(app.value('a'), '2024-02-17');
    expect(find.byType(DatePicker), findsNothing);
    await open('a');
    await app.keys([_escape]);
    expect(find.byType(DatePicker), findsNothing);
    await open('b');
    expect(find.byType(MenuButton<String>), findsNothing);
    await tester.tap(find.textContaining('1:30'));
    await app.rest();
    expect(app.value('b'), '01:30');
    await app.press('c');
    await tester.enterText(find.byType(TextField).last, 'ff8800');
    await tester.testTextInput.receiveAction(.done);
    await app.rest();
    expect(app.value('c'), '#ff8800');
  });

  testWidgets('text an App makes editable is written in its place', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><p className="b">{said}</p>'
      '<p className="a" contentEditable suppressContentEditableWarning '
      'onBlur={(event) => say(event.currentTarget.textContent)}>one two</p>'
      '<input /></div>',
      css:
          '.a { font: 20px/30px Ahem; width: 80px; margin: 0; padding: 5px; } '
          '.a:focus { color: #ff0000; }',
    );
    expect(app.box('a').size, const Size(90, 70));
    await app.press('a');
    expect(app.box('a').style.colour, const Color(0xffff0000));
    await tester.enterText(find.byType(EditableText).first, 'one twox');
    await app.keys([_tab]);
    expect(app.text('b'), 'one twox');
    expect(app.box('a').style.colour, isNot(const Color(0xffff0000)));
  });

  testWidgets('keys and typing keep to what a field allows', variant: mac, (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main onKeyDown={(event) => say(event.key)}>'
      '<textarea className="fixed" readOnly={true} defaultValue="ab" />'
      '<textarea className="full" maxLength={2} defaultValue="ab" />'
      '<textarea className="free" maxLength={3} defaultValue="ab" />'
      '<input className="still" type="number" readOnly={true} defaultValue="5" />'
      '<input className="any" type="number" step="any" defaultValue="2.5" />'
      '<input className="short" maxLength={4} /></main>',
      css: 'textarea, input { display: block; width: 100px; height: 40px; }',
    );
    for (final (name, key, value) in [
      ('fixed', LogicalKeyboardKey.enter, 'ab'),
      ('full', LogicalKeyboardKey.enter, 'ab'),
      ('free', LogicalKeyboardKey.enter, 'ab\n'),
      ('still', _up, '5'),
      ('any', _up, '3.5'),
    ]) {
      await app.press(name);
      await app.keys([key]);
      expect(app.value(name), value, reason: name);
    }
    await app.press('short');
    for (final (before, typed, kept, composing) in const [
      ('', 'abc😀', 'abc', false),
      ('a', 'a👍🏽', 'a', true),
      ('abcd', 'abcd\u0301', 'abcd', false),
      ('ab', 'ab😀', 'ab😀', false),
    ]) {
      tester.testTextInput.enterText('');
      tester.testTextInput.enterText(before);
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: typed,
          selection: .collapsed(offset: typed.length),
          composing: composing
              ? TextRange(start: before.length, end: typed.length)
              : .empty,
        ),
      );
      await app.rest();
      expect(app.value('short'), kept, reason: typed);
    }
  });

  testWidgets('a refused form says why at its field', variant: mac, (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<form><input className="a" required={true} /><button className="b">Go</button></form>',
    );
    await app.press('b');
    expect(find.text('Please fill out this field.'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'x');
    await app.rest();
    expect(find.text('Please fill out this field.'), findsNothing);
  });
}
