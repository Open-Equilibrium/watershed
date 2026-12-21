import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/app_address.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'css_kit.dart';

const _block = {'display': 'block', 'font-size': 10, 'height': 20};
const _web = 'https://example.com/a?b=1#c';

const _question = 'Open this address in your browser?';

void main() {
  late List<String> opened;
  setUp(() {
    opened = [];
    final browse = Links.browse;
    Links.browse = (url) async => opened.add(url);
    addTearDown(() => Links.browse = browse);
  });

  Future<CssKit> shown(
    WidgetTester tester, [
    Object href = _web,
    String inside = '#text',
  ]) async {
    final kit = CssKit(tester);
    await kit.show(
      el('html', 0, 0, [
        el(
          'a',
          1,
          0,
          [
            inside == '#text' ? 'xx' : el(inside, 2, 0, ['xx']),
          ],
          {'href': href},
        ),
        el('select', 3, 0, [], {
          'choices': [
            ['a', 'a'],
          ],
          'value': 'a',
        }),
      ]),
      [_block],
    );
    return kit;
  }

  Future<void> answered(CssKit kit, {bool refused = false}) async {
    final seq = (kit.events('onClick').last['sent']! as Map)['seq'];
    kit.tell({
      'heard': seq,
      if (refused) 'held': [seq],
    });
    await kit.tester.pumpAndSettle();
  }

  Offset link(WidgetTester tester) =>
      tester.getTopLeft(find.byType(CssView)) + const Offset(5, 5);

  Future<void> press(CssKit kit, {bool refused = false}) async {
    await kit.tester.tapAt(link(kit.tester));
    await answered(kit, refused: refused);
  }

  testWidgets('a pressed web address opens only after a yes, and once', (
    tester,
  ) async {
    final kit = await shown(tester);
    await tester.tapAt(link(tester));
    await tester.pump();
    expect(find.text(_question), findsNothing);
    await answered(kit);
    expect(find.text(_question), findsOne);
    expect(find.text(_web, findRichText: true), findsOne);
    expect(find.text('The address can contain data from this App.'), findsOne);
    expect(opened, isEmpty);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect((find.text(_question).evaluate().length, opened.length), (0, 0));

    await press(kit);
    await tester.pump(openDelay);
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(opened, [_web]);
    expect(find.text(_question), findsNothing);
  });

  testWidgets('Enter on the focused link asks and Enter again cancels', (
    tester,
  ) async {
    final kit = await shown(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
    if (kit.events('onClick').isEmpty) {
      final seq = (kit.events('onKeyDown').last['sent']! as Map)['seq'];
      kit.tell({'heard': seq});
    }
    await answered(kit);
    expect(find.text(_question), findsOne);
    await tester.pump(openDelay);
    await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(opened, isEmpty);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect((find.text(_question).evaluate().length, opened.length), (0, 0));
  });

  testWidgets('nothing an App does by itself asks or answers', (tester) async {
    final kit = await shown(tester);
    await press(kit, refused: true);
    expect(find.text(_question), findsNothing);

    kit.tell({
      'heard': 99,
      'asks': [
        [1, 1, 'click'],
        [2, 1, 'browse', _web],
        [3, 1, 'focus', true],
      ],
    });
    await tester.pumpAndSettle();
    expect(find.text(_question), findsNothing);

    await press(kit);
    final cancel = FocusManager.instance.primaryFocus;
    kit.tell({
      'asks': [
        [4, 3, 'focus', true],
        [5, 3, 'picker'],
        [6, 3, 'blur'],
      ],
    });
    await tester.pumpAndSettle();
    expect(FocusManager.instance.primaryFocus, cancel);
    expect(find.text(_question), findsOne);
    await tester.tap(find.text('Open'), warnIfMissed: false);
    expect(opened, isEmpty, reason: 'the second half of a double press');
  });

  testWidgets('a late answer, a lost App and an inner button ask nothing', (
    tester,
  ) async {
    var kit = await shown(tester);
    await tester.tapAt(link(tester));
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    pressLife = Duration.zero;
    addTearDown(() => pressLife = const Duration(seconds: 5));
    await answered(kit);
    expect(find.text(_question), findsNothing);
    pressLife = const Duration(seconds: 5);

    await tester.tapAt(link(tester));
    kit.state.input.events.release();
    await tester.pumpAndSettle();
    expect(find.text(_question), findsNothing);
    await tester.pumpWidget(const SizedBox());

    kit = await shown(tester, _web, 'button');
    await press(kit);
    expect(find.text(_question), findsNothing);
  });

  testWidgets('one question at a time, and none for what is no web address', (
    tester,
  ) async {
    final kit = await shown(tester);
    await tester.tapAt(link(tester));
    await tester.tapAt(link(tester));
    await answered(kit);
    expect(find.text(_question), findsOne);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    expect(find.text(_question), findsNothing);

    for (final (href, said) in [
      ('mailto:a@b.c', false),
      ('file:///etc/passwd', false),
      ('javascript:alert(1)', false),
      ('/a', false),
      ('#c', false),
      ('https://', true),
      ('https://a.com/${'x' * 2048}', true),
    ]) {
      final kit = await shown(tester, href);
      await press(kit);
      expect(find.text(_question), findsNothing, reason: href);
      expect(kit.reported.isNotEmpty, said, reason: href);
      await tester.pumpWidget(const SizedBox());
    }
    expect(opened, isEmpty);
  });

  test('an address is read once, shown whole and spelled in ASCII', () {
    String? made(String text) => switch (webAddress(text)) {
      WebAddress(:final parts) => parts.join('|'),
      _ => null,
    };
    for (final (given, wanted) in [
      ('https://example.com', 'https://|example.com|'),
      (' HTTP://EXAMPLE.com:80/a b ', 'http://|example.com|/a%20b'),
      (
        'https://bücher.de/ü?q=ü#ü',
        'https://|xn--bcher-kva.de|/%C3%BC?q=%C3%BC#%C3%BC',
      ),
      ('https://B%C3%BCcher.de', 'https://|xn--bcher-kva.de|'),
      ('https://例え.テスト:8443/', 'https://|xn--r8jz45g.xn--zckzah|:8443/'),
      ('https://bank.com:pw@evil.com/', 'https://bank.com:pw@|evil.com|/'),
      ('https://[::1]:80/', 'https://|[::1]|:80/'),
      ('https://a.com/\u202egnp.exe\n', 'https://|a.com|/%E2%80%AEgnp.exe'),
      ('https://a.com/?x=[1]&y=%zz|', 'https://|a.com|/?x=%5B1%5D&y=%25zz%7C'),
      ("https://a.com/';open -a X;'", "https://|a.com|/';open%20-a%20X;'"),
    ]) {
      expect(made(given), wanted, reason: given);
      final address = webAddress(given)! as WebAddress;
      expect(address.parts.join(), address.text);
      expect((webAddress(address.text)! as WebAddress).text, address.text);
    }
    for (final given in [
      r'https://good.com\@evil.com/',
      'https:example.com',
      'https:///example.com',
      'https://a\u200b.com/',
      'https://a。com/',
      'https://a b.com/',
      'https://a.com:99999/',
      'https://${'ü' * 80}.de/',
    ]) {
      expect(webAddress(given), isA<BadAddress>(), reason: given);
    }
  });
}
