import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/hidden_characters.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/address_view.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/row_fields.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show edit;

import 'core_kit.dart';
import 'core_library.dart';
import 'focus_kit.dart';
import 'row_pages_kit.dart';

const _call = BridgeMark(kind: .link, url: 'tel:+4930901820');

BridgeField _text(String id, String name) => BridgeField(
  id: id,
  name: name,
  kind: .text,
  options: const [],
  formula: '',
);

BridgeRow _contact(String id, String name, String reach) => BridgeRow(
  id: id,
  cells: [
    BridgeFieldCell(field: 'name', value: textValue(.text, name)),
    BridgeFieldCell(field: 'reach', value: textValue(.text, reach)),
  ],
  computed: const [],
);

void main() {
  setUpAll(() => CoreLibrary.instance);

  final kit = CoreKit(statusBar: true);
  late List<String> opened;
  setUp(() => opened = askedOfSystem());

  Future<void> show(WidgetTester tester, List<String> reach) =>
      kit.show(tester, [
        TablePart(
          [
            for (final (index, value) in reach.indexed)
              _contact('r$index', 'Person $index', value),
          ],
          name: 'Contacts',
          fields: [_text('name', 'Name'), _text('reach', 'Reach')],
        ),
      ]);

  Finder cellAt(int row) =>
      find.byKey(ValueKey('cell ${kit.id('r$row')} ${kit.id('reach')}'));
  Finder link(int row) => inside(cellAt(row), find.byKey(const Key('address')));
  final menu = find.byKey(const Key('field menu'));

  Future<void> choose(WidgetTester tester, String kind) async {
    final header = find
        .ancestor(
          of: kit.inTable(find.text('Reach')),
          matching: find.byType(Row),
        )
        .first;
    await tap(
      tester,
      inside(header, find.byKey(const Key('column menu'))).first,
    );
    await tap(tester, inside(menu, find.byKey(const Key('field kind'))));
    await tap(tester, inside(menu, find.text(kind)));
    if (menu.evaluate().isNotEmpty) await key(tester, .escape);
  }

  BridgeField reach() => kit.core
      .database(kit.blockAt(0))
      .fields
      .singleWhere((field) => field.id == kit.id('reach'));

  Future<TestGesture> hover(WidgetTester tester, Finder at) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(at));
    await tester.pumpAndSettle();
    return mouse;
  }

  Future<String> selected(WidgetTester tester) async {
    await key(tester, .enter);
    final editor = tester.widget<TextField>(
      inside(find.byKey(const Key('cell editor')), find.byType(TextField)),
    );
    final text = editor.controller!.text;
    await key(tester, .escape);
    return text;
  }

  testWidgets('the kind menu turns text into addresses and back without '
      'changing a value', (tester) async {
    await show(tester, ['example.com/a', 'ask Ben']);
    for (final (kind, address) in [
      ('URL', BridgeAddressKind.url),
      ('Email', BridgeAddressKind.email),
      ('Phone', BridgeAddressKind.phone),
      ('Text', null),
    ]) {
      await choose(tester, kind);
      expect((reach().kind, reach().address), (BridgeFieldKind.text, address));
      expectOne(inside(cellAt(0), find.text('example.com/a')));
      expectOne(inside(cellAt(1), find.text('ask Ben')));
    }
  });

  testWidgets('a click on an address opens it, a click beside it selects the '
      'cell, and what is no address opens nothing', (tester) async {
    await show(tester, ['example.com/a', 'ask Ben']);
    await tap(tester, inside(cellAt(0), find.text('example.com/a')));
    expect(opened, isEmpty);

    await choose(tester, 'URL');
    await tap(tester, link(0));
    expect(opened, ['browse https://example.com/a']);
    opened.clear();

    expectNone(link(1));
    await tap(tester, inside(cellAt(1), find.text('ask Ben')));
    expect(opened, isEmpty);
    expect(await selected(tester), 'ask Ben');

    final cell = tester.getRect(cellAt(0));
    await tester.tapAt(cell.centerRight - const Offset(6, 0));
    await tester.pumpAndSettle();
    expect(await selected(tester), 'example.com/a');
    expect(opened, isEmpty);
  });

  testWidgets('hovering an address offers Copy, and the cell’s menu opens it', (
    tester,
  ) async {
    await show(tester, ['a@b.co']);
    await choose(tester, 'Email');
    final copy = inside(cellAt(0), find.byTooltip('Copy'));
    expectNone(copy);
    final width = tester.getSize(link(0)).width;
    await hover(tester, link(0));
    expect(tester.getSize(link(0)).width, width);
    expect(await copied(tester, () => tap(tester, copy)), 'a@b.co');
    expect(opened, isEmpty);

    await tester.tapAt(
      tester.getCenter(cellAt(0)),
      kind: .mouse,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Write an email'));
    expect(opened, ['browse mailto:a@b.co']);
  });

  testWidgets('the first value typed into a new field makes it an address, and '
      'the chip names the kind', (tester) async {
    await show(tester, ['', '']);
    await tap(tester, find.byKey(const Key('add field')));
    final name = find.byKey(const Key('new field name'));
    await typeInto(tester, name, 'Site');
    await key(tester, .arrowDown);
    await tester.sendKeyEvent(.keyX, character: 'w');
    await tester.pumpAndSettle();
    await typeInto(
      tester,
      inside(find.byKey(const Key('cell editor')), find.byType(TextField)),
      'www.example.com',
    );
    await key(tester, .enter);
    final made = kit.core.database(kit.blockAt(0)).fields.last;
    expect((made.name, made.address), ('Site', BridgeAddressKind.url));
    expectOne(find.text('“Site” is a URL, from “www.example.com”.'));
  });

  group('on a row’s Page', () {
    final kit = TicketKit();

    testWidgets('an address opens, and a click beside it writes in the field', (
      tester,
    ) async {
      await kit.showTickets(tester);
      kit.change(
        mutation(
          .setCell,
          block: kit.epics,
          row: kit.id('e1'),
          field: kit.id('goal'),
          cell: textValue(.text, '+49 30 901820'),
        ),
      );
      kit.change(
        mutation(
          .setFieldAddress,
          block: kit.epics,
          field: kit.id('goal'),
          address: .phone,
        ),
      );
      await kit.openRow(tester, kit.epics, 'e1');
      final fields = find.byType(RowFields);
      final shown = inside(fields, find.byKey(const Key('address')));
      await tap(tester, shown);
      expect(opened, ['dial tel:+4930901820']);

      final field = find.ancestor(
        of: shown,
        matching: find.byType(AddressView),
      );
      await tester.tapAt(
        tester.getRect(field).centerRight - const Offset(6, 0),
      );
      await tester.pumpAndSettle();
      expect(opened, hasLength(1));
      expectNone(shown);
      tester.testTextInput.enterText('call Ann');
      await key(tester, .enter);
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      expectNone(shown);
      expectOne(inside(fields, find.text('call Ann')));
    });
  });

  test('only complete addresses open, and exactly the one written', () {
    for (final (kind, text, address)
        in const <(BridgeAddressKind, String, String?)>[
          (.url, 'example.com', 'https://example.com/'),
          (
            .url,
            ' https://example.com/a?b=c#d ',
            'https://example.com/a?b=c#d',
          ),
          (.url, 'http://localhost:3000', 'http://localhost:3000/'),
          (.url, 'javascript:alert(1)', null),
          (.url, 'file:///etc/passwd', null),
          (.url, 'mailto:ann@example.com', null),
          (.url, 'liquid://page/p1', null),
          (.url, 'ann@example.com', null),
          (.url, '3.14', null),
          (.url, '0x7f.1', null),
          (.url, 'bücher.de', 'https://xn--bcher-kva.de/'),
          (.url, r'https://good.com\@evil.com/', null),
          (.url, 'two words.com', null),
          (.url, 'https://example.com/\u202Egpj.exe', null),
          (.url, 'https://ann@example.com', null),
          (.url, 'https://ann:pass@example.com/a', null),
          (.url, 'example.com/a@b', 'https://example.com/a@b'),
          (.email, 'ann@example.com', 'mailto:ann@example.com'),
          (.email, 'mailto:ann@example.com', 'mailto:ann@example.com'),
          (.email, 'ann@example.com?bcc=eve@example.com', null),
          (.email, 'ann@example.com,eve@example.com', null),
          (.email, 'ann%0Aeve@example.com', null),
          (.email, 'ann@host', null),
          (.phone, '+49 (0)30 90-18.20', 'tel:+4930901820'),
          (.phone, '(030) 901820', 'tel:030901820'),
          (.phone, 'tel:110', 'tel:110'),
          (.phone, '*#06#', null),
          (.phone, '12', null),
          (.phone, '1234567890123456', null),
          (.phone, '030 901820 ext 4', null),
          (.phone, '030/901820', 'tel:030901820'),
          (.phone, '+43 664/123 45 67', 'tel:+436641234567'),
          (.phone, '0664 - 123 45 67', 'tel:06641234567'),
          (.phone, '+43 (0)1 234', 'tel:+431234'),
          (.phone, '030 / 901820', null),
          (.phone, '234567 / 234568', null),
          (.phone, '110/112', null),
          (.phone, '110 - 112', null),
          (.phone, '234567/234568', null),
          (.phone, '234567 234568', null),
          (.phone, '030 901820/21', null),
          (.phone, '0664/12345/12346', null),
          (.phone, '030/0664', null),
          (.phone, '110, 112', null),
          (.phone, '110; 112', null),
        ]) {
      expect(addressOf(kind, text), address, reason: '$kind “$text”');
    }
    expect(addressOf(null, 'https://example.com'), isNull);
  });

  test('an address with a character nobody sees opens nothing, and a name '
      'shows it', () {
    for (final hidden in const [
      0x034F,
      0x115F,
      0x1160,
      0x17B4,
      0x180B,
      0x200B,
      0x202E,
      0x2060,
      0x2800,
      0x3164,
      0xFE0F,
      0xFFA0,
      0xFFF0,
      0xE0020,
      0xE0101,
    ]) {
      final sign = String.fromCharCode(hidden);
      final code = hidden.toRadixString(16).toUpperCase().padLeft(4, '0');
      expect(escapeHidden('a${sign}b'), 'a<U+$code>b');
      for (final (kind, text) in [
        (BridgeAddressKind.url, 'https://google.com/${sign}a'),
        (BridgeAddressKind.url, 'goo${sign}gle.com'),
        (BridgeAddressKind.email, 'ann$sign@example.com'),
        (BridgeAddressKind.phone, '030 90${sign}1820'),
      ]) {
        expect(addressOf(kind, text), isNull, reason: 'U+$code in $kind');
      }
    }
  });

  testWidgets('only a cell with a phone number starts a call, a link that says '
      'something else never does', (tester) async {
    await show(tester, ['+49 30 901820']);
    await choose(tester, 'Phone');
    await tap(tester, link(0));
    expect(opened, ['dial tel:+4930901820']);
    opened.clear();

    final section = kit
        .change(mutation(.addSection, page: kit.page, text: 'The report'))
        .block;
    kit.change(
      mutation(
        .editSection,
        page: kit.page,
        block: section,
        edits: [
          edit(.mark, at: 1, end: 11, marks: const [_call]),
        ],
      ),
    );
    await tester.pumpAndSettle();
    final report = fieldOf(tester, 0).rectOf(const TextRange(start: 5, end: 6));
    await tester.tapAt(report!.center);
    await tester.pumpAndSettle();
    expect(opened, isEmpty);

    ChatMarkdown.read = (text) => [
      BridgePasted(
        kind: .paragraph,
        paragraph: BridgeParagraph(
          id: '',
          style: .paragraph,
          indent: 0,
          runs: [
            BridgeRun(text: text, marks: const [_call]),
          ],
        ),
        language: '',
        text: '',
      ),
    ];
    await pumpApp(
      tester,
      const Scaffold(body: MarkdownView(text: 'The report', chat: true)),
    );
    await tester.tapOnText(find.textRange.ofSubstring('report'));
    expect(opened, isEmpty);
    for (final number in ['*21#', '12', '1234567890123456', '110,112']) {
      await Links.dial(number);
    }
    expect(opened, isEmpty);
  });
}
