import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/media_type.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'focus_kit.dart';
import 'core_kit.dart';
import 'shared_state.dart';

const fields = [
  BridgeField(id: 'name', name: 'Name', kind: .text, options: [], formula: ''),
  BridgeField(
    id: 'files',
    name: 'Files',
    kind: .file,
    options: [],
    formula: '',
  ),
];

const bookingTable = TablePart([], fields: fields);

void main() {
  final kit = CoreKit(statusBar: true);
  final picked = <MediaSource>[];
  String? saveTo;

  setUp(() {
    picked.clear();
    saveTo = null;
    giveBackAfterTest();
    MediaPlatform.pickFiles = () async => [...picked];
    MediaPlatform.saveLocation = (_) async => saveTo;
    MediaPlatform.fileSize = (path) async => File(path).lengthSync();
  });

  String putFile(String name, int size) => kit.core.file(name, Uint8List(size));

  void pick(String name, int size) =>
      picked.add(.file(name, putFile(name, size), size));

  BridgeMedia stored(String name, int size) => BridgeMedia(
    name: name,
    mediaType: mediaTypeOf(name),
    attachment: kit.core.now(
      (bridge) => bridge.addBytes(bytes: Uint8List(size)),
    ),
    size: size,
  );

  BridgeRow row(String id, String name, List<BridgeMedia> files) => BridgeRow(
    id: id,
    cells: [
      BridgeFieldCell(
        field: 'name',
        value: cell(.text, text: name),
      ),
      if (files.isNotEmpty)
        BridgeFieldCell(
          field: 'files',
          value: BridgeCell(
            links: const [],
            kind: .files,
            number: 0,
            checked: false,
            files: files,
          ),
        ),
    ],
    computed: const [],
  );

  Future<void> bookings(
    WidgetTester tester,
    List<BridgeMedia> Function() files,
  ) async {
    await kit.show(tester, [bookingTable]);
    kit.addRows(kit.core.tables.single.id, [
      row('r1', 'Hotel', files()),
      row('r2', 'Train to Porto', const []),
    ]);
    await tester.pumpAndSettle();
  }

  Future<void> paste(WidgetTester tester, String path) async {
    giveBackAfterTest();
    readClipboard = () async => Pasted(files: [path]);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
  }

  Finder fileCell(String row) => kit.inTable(
    find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id('files')}')),
  );

  String lastWrite() {
    final set = kit.applied(.setCell).last;
    return '${kit.nameOf(set.row)}: ${[for (final file in set.cell!.files) file.name].join(', ')}';
  }

  testWidgets('⏎ opens a cell\'s files: Save as…, Remove and Add files…', (
    tester,
  ) async {
    await bookings(
      tester,
      () => [stored('Hotel booking.eml', 48000), stored('Invoice.pdf', 120000)],
    );
    await tap(tester, fileCell('r1'));
    await key(tester, .enter);
    expectOne(find.text('2 files'));
    expectOne(find.text('Hotel booking.eml · 48 KB'));

    final copy = saveTo = kit.core.file('booking.eml');
    await tap(
      tester,
      find.byKey(const ValueKey('file save Hotel booking.eml')),
    );
    expect(File(copy).lengthSync(), 48000);

    pick('CP ticket.pdf', 5);
    await tap(tester, find.byKey(const Key('add files')));
    expect(
      lastWrite(),
      'r1: Hotel booking.eml, Invoice.pdf, CP ticket.pdf',
      reason: 'after the files it holds',
    );

    await tap(tester, fileCell('r1'));
    await key(tester, .enter);
    await key(tester, .backspace);
    expect(lastWrite(), 'r1: Invoice.pdf, CP ticket.pdf');
  });

  testWidgets('files dropped on a file cell go into it, not onto the Page', (
    tester,
  ) async {
    await bookings(tester, () => const []);
    final path = putFile('CP ticket.pdf', 3);
    Future<void> native(String method, Object arguments) async {
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'desktop_drop',
        const StandardMethodCodec().encodeMethodCall(
          MethodCall(method, arguments),
        ),
        (_) {},
      );
      await tester.pump();
    }

    final at = tester.getCenter(fileCell('r2'));
    await native('entered', [at.dx, at.dy]);
    await native('updated', [at.dx, at.dy]);
    expectNone(find.byKey(const Key('drop line')));
    await native('performOperation', [path]);
    await tester.pumpAndSettle();

    expect(lastWrite(), 'r2: CP ticket.pdf');
    expect(kit.views.where((view) => view.kind == .media), isEmpty);
  });

  testWidgets(
    'a queued add goes to the row it was made in, wherever it moved',
    (tester) async {
      await bookings(tester, () => const []);
      final gate = kit.core.uploadGate = Completer<void>();
      await tap(tester, fileCell('r1'));
      await paste(tester, putFile('A.pdf', 3));
      await paste(tester, putFile('B.pdf', 3));
      final block = kit.core.tables.single.id;
      kit.change(
        mutation(
          .moveRow,
          block: block,
          row: kit.id('r1'),
          after: kit.id('r2'),
        ),
      );
      await tester.pump();
      gate.complete();
      await tester.pumpAndSettle();
      final rows = {
        for (final set in kit.applied(.setCell)) kit.nameOf(set.row),
      };
      expect(rows, {'r1'});
      expect(lastWrite(), 'r1: A.pdf, B.pdf');
    },
  );
}
