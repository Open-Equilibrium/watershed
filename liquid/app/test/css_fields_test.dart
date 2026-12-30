import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/css/css_area_lines.dart';
import 'package:liquid/src/workspace/css/css_box.dart' show Box;

import 'css_conformance/live.dart';

const _tab = LogicalKeyboardKey.tab;
const _up = LogicalKeyboardKey.arrowUp;
const _down = LogicalKeyboardKey.arrowDown;
const _left = LogicalKeyboardKey.arrowLeft;
const _enter = LogicalKeyboardKey.enter;
const _escape = LogicalKeyboardKey.escape;
const _delete = LogicalKeyboardKey.backspace;

void main() {
  final apps = LiveApps()..start();
  final mac = TargetPlatformVariant.only(.macOS);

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
  testWidgets('a range adds no shade of its own', variant: mac, (tester) async {
    await apps.open(tester, '<div><input type="range" /></div>');
    final slider = find.byType(Slider);
    debugDisableShadows = false;
    tester.renderObject(slider).markNeedsPaint();
    await tester.pump();
    try {
      expect(slider, isNot(paints..shadow()));
    } finally {
      debugDisableShadows = true;
    }
  });
  testWidgets('a styled thumb is held where it is drawn', variant: mac, (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="range" defaultValue={50} /></div>',
      css: 'div { padding: 40px; } input { display: block; appearance: none; margin: 0; width: 240px; height: 4px; padding: 0 20px; box-sizing: border-box; } input::-webkit-slider-thumb { appearance: none; width: 40px; height: 40px; } input::-webkit-slider-thumb:hover { opacity: 0.5; }',
    );
    Box thumb() => app.parts('a', '-webkit-slider-thumb').single;
    expect(app.rect(thumb()), const Rect.fromLTWH(140, 22, 40, 40));
    expect(thumb().style.opacity, 1);
    final edge = app.rect(thumb()).topCenter + const Offset(0, 4);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: edge);
    await mouse.moveTo(edge + const Offset(1, 0));
    await app.rest();
    expect(thumb().style.opacity, 0.5);
    await mouse.down(edge);
    await mouse.moveTo(edge + const Offset(40, 0));
    await app.rest();
    expect(app.value('a'), '75');
    expect(app.rect(thumb()).left, 180);
    await mouse.moveTo(edge + const Offset(400, 0));
    await mouse.up();
    await app.rest();
    expect(app.value('a'), '100');
    await app.tapAt(const Offset(80, 42));
    expect(app.value('a'), '0');
  });
  testWidgets('a switch turns by its knob', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="checkbox" /></div>',
      css: 'input { display: block; appearance: none; position: relative; width: 40px; height: 20px; margin: 0; } input::after { content: ""; position: absolute; left: 0; width: 20px; height: 20px; } input:checked::after { left: 20px; }',
    );
    Rect knob() => app.rect(app.parts('a', 'after').single);
    expect(knob(), const Rect.fromLTWH(0, 0, 20, 20));
    await tester.tapAt(knob().center, kind: .mouse);
    await app.rest();
    expect(knob(), const Rect.fromLTWH(20, 0, 20, 20));
  });
  testWidgets(
    'a click beside the text of a field places the caret',
    variant: mac,
    (tester) async {
      final app = await apps.open(
        tester,
        '<div><input className="a" defaultValue="XXXX" /><input className="b" defaultValue="XXXX" /></div>',
        css: 'input { display: block; width: 200px; margin: 0; padding: 20px; border: 0; font: 20px/20px Ahem; }',
      );
      for (final (name, at) in const [
        ('a', Offset(10, 10)),
        ('b', Offset(61, 55)),
      ]) {
        final place = app.rect(app.box(name)).topLeft + at;
        await tester.tapAt(place, kind: .mouse);
        await app.rest();
        final to = name == 'a' ? 0 : 2;
        expect(app.page.input.marks(app.box(name)), {'from': to, 'to': to});
      }
    },
  );
  testWidgets('a line as high as its field drops half a dot', variant: mac, (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" defaultValue="X" /><input className="b" defaultValue="X" /></div>',
      css: 'input { position: absolute; top: 0; border: 0; padding: 0; font-size: 20px; line-height: 41px; } .a { height: 41px; } .b { height: 43px; }',
    );
    expect(app.box('a').childPlace.dy, -0.5);
    expect(app.box('b').childPlace.dy, 0.5);
  });
  testWidgets('lines of a textarea stand on whole dots', variant: mac, (
    tester,
  ) async {
    await apps.open(
      tester,
      '<div><textarea defaultValue="X&#10;X&#10;X&#10;X" /></div>',
      css: 'textarea { font-size: 10px; line-height: 13.3px; height: 80px; }',
    );
    final tops = <double>[];
    final lines = find.byWidgetPredicate(
      (widget) =>
          widget is CustomPaint && widget.foregroundPainter is AreaLines,
    );
    expect(
      lines,
      paints..everything((method, arguments) {
        if (method == #drawParagraph) {
          tops.add((arguments[1] as Offset).dy);
        }
        return true;
      }),
    );
    final seen = tops.sublist(tops.length - 4);
    expect([for (final top in seen) top - seen.first], [0, 13, 27, 40]);
  });
  testWidgets('times and weeks step round', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="time" defaultValue="23:59" /><input className="b" type="week" defaultValue="2024-W01" /><input className="c" type="month" defaultValue="2024-01" /><input className="d" type="date" readOnly={true} defaultValue="2024-01-01" /></div>',
    );
    await app.tap(app.parts('a', '-webkit-datetime-edit-minute-field').first);
    await app.keys([_up]);
    expect(app.value('a'), '23:00');
    await app.keys(['5', 'a']);
    expect(app.value('a'), '23:05');
    await app.keys([_tab, 'a']);
    expect(app.value('a'), '11:05');
    await app.tap(app.parts('b', '-webkit-datetime-edit-week-field').first);
    await app.keys([_down]);
    expect(app.value('b'), '', reason: '2024 has 52 weeks');
    expect(app.text('b'), startsWith('Week 53, 2024'));
    await app.keys([_down]);
    expect(app.value('b'), '2024-W52');
    await app.tap(app.parts('c', '-webkit-datetime-edit-month-field').first);
    await app.keys(['m', 'a', 'y']);
    expect(app.value('c'), '2024-05');
    await app.tap(app.parts('d', '-webkit-datetime-edit-day-field').first);
    await app.keys([_up]);
    expect(app.value('d'), '2024-01-01');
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
  testWidgets('numbers spin and search clears', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="number" step={5} max={12} defaultValue={2} /><input className="b" type="search" defaultValue="x" /></div>',
    );
    final spin = app.rect(app.parts('a', '-webkit-inner-spin-button').first);
    await app.tapAt(spin.center - const Offset(0, 4));
    expect(app.value('a'), '7');
    await app.tapAt(spin.center + const Offset(0, 4));
    expect(app.value('a'), '2');
    final held = await tester.startGesture(
      spin.center - const Offset(0, 4),
      kind: .mouse,
    );
    await tester.pump(const Duration(milliseconds: 510));
    await tester.pump(const Duration(milliseconds: 400));
    await held.up();
    await app.rest();
    expect(app.value('a'), '12');
    await app.tap(app.parts('b', '-webkit-search-cancel-button').first);
    expect(app.value('b'), '');
  });
  testWidgets('a range with step="any" takes values between', (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" type="range" min={0} max={1} step="any" defaultValue={0} />'
      '<input className="b" type="range" min={0} max={4} step={0} defaultValue={0} /></div>',
    );
    Future<double> pressed(String name) async {
      final rect = app.rect(app.box(name));
      await app.tapAt(rect.centerLeft + Offset(rect.width * 0.3, 0));
      return double.parse('${app.value(name)}');
    }

    expect(await pressed('a'), closeTo(0.3, 0.05));
    expect(await pressed('b'), 1);
  });
  testWidgets('a pull ends with its press when the field is gone', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><p className="b" onPointerEnter={() => say(said + "y")}>x{said}</p>'
      '{!said && <textarea className="a" onPointerDown={() => say("x")} />}'
      '</div>',
    );
    final corner = app.rect(app.box('a')).bottomRight - const Offset(4, 4);
    final mouse = await tester.startGesture(corner, kind: .mouse);
    await app.rest();
    expect(app.text('b'), 'xx');
    await mouse.up();
    await mouse.moveTo(app.rect(app.box('b')).center);
    await app.rest();
    expect(app.text('b'), 'xxy');
  });
  testWidgets('a list takes one or many', variant: mac, (tester) async {
    const options =
        '<option className="NAMEa" value="a">A</option><option className="NAMEb" value="b">B</option><option className="NAMEc" value="c" disabled={true}>C</option><option className="NAMEd" value="d">D</option>';
    final app = await apps.open(
      tester,
      '<div><select className="one" size={3}>${options.replaceAll('NAME', 'o')}</select><select className="many" multiple={true} defaultValue={["b"]}>${options.replaceAll('NAME', 'm')}</select></div>',
    );
    List<bool> chosen(String list) => [
      for (final name in ['a', 'b', 'c', 'd'])
        app.prop('$list$name', 'checked') == true,
    ];
    await app.press('ob');
    await app.press('oc');
    expect(chosen('o'), [false, true, false, false]);
    await app.keys([_down]);
    expect(chosen('o'), [false, false, false, true]);
    expect(app.value('one'), 'd');
    await tester.sendKeyDownEvent(.metaLeft);
    await app.press('md');
    await tester.sendKeyUpEvent(.metaLeft);
    expect(chosen('m'), [false, true, false, true]);
    await app.press('ma');
    expect(chosen('m'), [true, false, false, false]);
    await tester.sendKeyDownEvent(.shiftLeft);
    await app.press('md');
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(chosen('m'), [true, true, false, true]);
  });
  testWidgets('lines of a textarea stay whole where the App asks', (
    tester,
  ) async {
    const words = 'one two three four five six seven eight nine ten&#10;b';
    final app = await apps.open(
      tester,
      '<div><textarea className="a" defaultValue="$words" />'
      '<textarea className="b" defaultValue="$words" wrap="off" /></div>',
      css:
          'textarea { width: 100px; height: 60px; font: 10px Ahem; } '
          '.a { white-space: pre; }',
    );
    for (final field in tester.widgetList<EditableText>(
      find.byType(EditableText),
    )) {
      final state = tester.state<EditableTextState>(find.byWidget(field));
      expect(state.renderEditable.size.width, greaterThan(480));
    }
    expect(app.box('a').size.width, app.box('b').size.width);
  });
  testWidgets('a textarea tells how high its text is', (tester) async {
    final app = await apps.open(
      tester,
      '<div><textarea className="a" rows={1} value={said} onChange={(event) => {'
      ' const area = event.target; say(area.value); area.style.height = "auto";'
      r' area.style.height = `${area.scrollHeight}px`; }} /></div>',
      css:
          'textarea { display: block; width: 100px; padding: 5px; border: 0; '
          'font: 20px/20px Ahem; box-sizing: border-box; }',
    );
    expect(app.box('a').size.height, 30);
    for (final (words, high) in [
      ('x x x x x x', 70.0),
      ('x\nx\n', 70.0),
      ('x', 30.0),
    ]) {
      await tester.enterText(find.byType(EditableText), words);
      await app.rest();
      expect(app.box('a').size.height, high, reason: words);
    }
  });
  testWidgets('code scrolls a textarea and hears it', (tester) async {
    final app = await apps.open(
      tester,
      '<div><textarea id="area" defaultValue="x&#10;x&#10;x&#10;x&#10;x" '
      r'onScroll={(event) => say(`${event.currentTarget.scrollTop}/'
      r'${event.currentTarget.scrollHeight}`)} />'
      '<button className="b" onClick={() => { document.getElementById("area").scrollTop = 500; }}>'
      'x</button><p className="c">{said}</p></div>',
      css:
          'textarea { display: block; width: 100px; height: 40px; padding: 0; '
          'border: 0; font: 20px/20px Ahem; }',
    );
    await app.press('b');
    expect(app.text('c'), '60/100');
  });
  testWidgets('code reads and moves how far a long line is scrolled', (
    tester,
  ) async {
    const at = 'const at = document.getElementById("at");';
    const say = r'say(`${at.scrollLeft}/${at.scrollTop}/${at.scrollWidth}`)';
    final app = await apps.open(
      tester,
      '<div><input id="at" defaultValue="${'x' * 20}" />'
      '<button className="b" onClick={() => { $at at.scrollTop = 9; at.scrollLeft = 30; }}>x</button>'
      '<button className="d" onClick={() => { $at $say; }}>x</button><p className="c">{said}</p></div>',
      css:
          'input { display: block; width: 100px; padding: 0; border: 0; '
          'font: 20px/20px Ahem; }',
    );
    await app.press('d');
    expect(app.text('c'), '0/0/400');
    await app.press('b');
    await app.press('d');
    expect(app.text('c'), '30/0/400');
  });
  testWidgets('a line goes back to its start when the field is left', (
    tester,
  ) async {
    const at = 'const at = document.getElementById("at");';
    final app = await apps.open(
      tester,
      '<div><input id="at" defaultValue="${'x' * 20}" />'
      '<textarea id="b" defaultValue="${'x ' * 20}" />'
      '<button className="b" onClick={() => { $at at.focus(); at.scrollLeft = 290; document.getElementById("b").scrollTop = 40; }}>x</button>'
      '<button className="f" onClick={() => document.getElementById("b").focus()}>x</button></div>',
      css:
          'input, textarea { display: block; width: 100px; height: 40px; padding: 0; border: 0; '
          'font: 20px/20px Ahem; }',
    );
    Iterable<double> scrolled() => tester
        .widgetList<TextField>(find.byType(TextField))
        .map((field) => field.scrollController!.offset);
    await app.press('b');
    expect(scrolled(), [290, 40]);
    await app.press('f');
    expect(scrolled(), [0, 40]);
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
  testWidgets('a corner resizes a textarea', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><textarea className="a" /><textarea className="b" /></div>',
      css: '.b { resize: vertical; }',
    );
    for (final (name, by) in [
      ('a', const Offset(30, 20)),
      ('b', const Offset(0, 20)),
    ]) {
      final before = app.rect(app.box(name));
      await tester.dragFrom(
        before.bottomRight - const Offset(4, 4),
        const Offset(30, 20),
        kind: .mouse,
      );
      await app.rest();
      final after = app.rect(app.box(name));
      expect(after.bottomRight - after.topLeft, before.size.bottomRight(by));
    }
  });
  testWidgets('a datalist suggests while typing', variant: mac, (tester) async {
    final app = await apps.open(
      tester,
      '<div><input className="a" list="l" /><datalist id="l"><option value="Apple" /><option value="Pear">Fruit</option><option value="Beet" disabled={true} /></datalist></div>',
    );
    await app.press('a');
    await tester.enterText(find.byType(TextField), 'ea');
    await app.rest();
    expect(find.byType(Menu), findsOneWidget);
    expect(find.text('Pear'), findsOneWidget);
    expect(find.text('Beet'), findsNothing);
    await app.keys([_down, _enter]);
    expect(app.value('a'), 'Pear');
    expect(find.byType(Menu), findsNothing);
    await app.keys([_down]);
    expect(find.byType(Menu), findsOneWidget);
    await app.keys([_escape]);
    expect(find.byType(Menu), findsNothing);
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
