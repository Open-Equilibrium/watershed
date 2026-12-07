import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/attachment_parts.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('liquid/pdf');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final calls = <MethodCall>[];
  final pdf = Uint8List.fromList([37, 80, 68, 70]);

  Object? reply(MethodCall call) => switch (call.method) {
    'open' => {
      'id': 7,
      'sizes': [
        [612.0, 792.0],
        [300.0, 200.5],
      ],
      'boxes': [
        [0.0, 0.0, 612.0, 792.0, 90.0],
        [0.0, 0.0, 300.0, 200.5, 0.0],
      ],
    },
    'render' => {
      'width': 2,
      'height': 1,
      'pixels': Uint8List.fromList([255, 0, 0, 255, 0, 0, 255, 255]),
    },
    _ => null,
  };

  void serve(Object? Function(MethodCall call) answer) {
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      return answer(call);
    });
  }

  tearDown(() {
    messenger.setMockMethodCallHandler(channel, null);
    calls.clear();
  });

  test('open answers the page sizes in points', () async {
    serve(reply);
    final pages = await PdfPages.open(pdf);
    expect(pages.sizes, [const ui.Size(612, 792), const ui.Size(300, 200.5)]);
    expect(calls.single.method, 'open');
    expect(calls.single.arguments, {'bytes': pdf});
  });

  test('open answers each page box with its rotation', () async {
    serve(reply);
    final pages = await PdfPages.open(pdf);
    expect(pages.boxes.map((box) => box.rotation), [90, 0]);
    expect(pages.boxes.first.width, 612);
  });

  test(
    'saving with notes sends them to the document, which writes a copy',
    () async {
      serve((call) => call.method == 'save' ? null : reply(call));
      final pages = await PdfPages.open(pdf);
      await pages.saveWithNotes('/Copies/agreement.pdf', [
        {'index': 1, 'ink': const [], 'text': const []},
      ]);
      expect(calls.last.method, 'save');
      expect(calls.last.arguments, {
        'id': 7,
        'path': '/Copies/agreement.pdf',
        'notes': [
          {'index': 1, 'ink': const [], 'text': const []},
        ],
      });
    },
  );

  test('render decodes the RGBA answer into an image of its size', () async {
    serve(reply);
    final pages = await PdfPages.open(pdf);
    final image = await pages.render(1, 2);
    expect((image.width, image.height), (2, 1));
    expect(calls.last.method, 'render');
    expect(calls.last.arguments, {'id': 7, 'page': 1, 'width': 2});
    final pixels = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
    expect(pixels!.buffer.asUint8List(), [255, 0, 0, 255, 0, 0, 255, 255]);
  });

  test('close sends the document id', () async {
    serve(reply);
    final pages = await PdfPages.open(pdf);
    await pages.close();
    expect(calls.last.method, 'close');
    expect(calls.last.arguments, {'id': 7});
  });

  test('a document the renderer refuses throws PdfUnreadable', () async {
    serve((call) => throw PlatformException(code: 'unreadable'));
    await expectLater(PdfPages.open(pdf), throwsA(isA<PdfUnreadable>()));
  });

  test('a platform without the renderer throws PdfUnreadable', () async {
    await expectLater(PdfPages.open(pdf), throwsA(isA<PdfUnreadable>()));
  });
  test(
    'select answers the lines of a page it selects and their text',
    () async {
      serve(
        (call) => call.method == 'select'
            ? {
                'rects': [
                  [10.0, 20.0, 50.0, 30.0],
                  [10.0, 40.0, 80.0, 52.0],
                ],
                'text': 'Lease\nTerm',
              }
            : reply(call),
      );
      final pages = await PdfPages.open(pdf);
      final text = await pages.select(
        1,
        const ui.Offset(1, 2),
        const ui.Offset(3, 4),
      );
      expect(text.rects, [
        ui.Rect.fromLTRB(10, 20, 50, 30),
        ui.Rect.fromLTRB(10, 40, 80, 52),
      ]);
      expect(text.text, 'Lease\nTerm');
      expect(calls.last.method, 'select');
      expect(calls.last.arguments, {
        'id': 7,
        'page': 1,
        'from': [1.0, 2.0],
        'to': [3.0, 4.0],
      });
    },
  );

  group('a PDF read by range', () {
    const part = attachmentPart;
    final file = Uint8List.fromList([
      for (var at = 0; at < 2 * part + 10; at++) at % 251,
    ]);
    final ranges = <(int, int)>[];
    var reader = 0;

    Future<Uint8List> read(int start, int length) async {
      ranges.add((start, length));
      return Uint8List.sublistView(file, start, start + length);
    }

    Object? readerReply(MethodCall call) => switch (call.method) {
      'openRanged' => () {
        reader = (call.arguments as Map)['reader'] as int;
        return {
          'id': 9,
          'sizes': [
            [612.0, 792.0],
          ],
          'boxes': [
            [0.0, 0.0, 612.0, 792.0, 0.0],
          ],
        };
      }(),
      _ => null,
    };

    Future<Object?> native(
      String method,
      Map<String, Object?> arguments,
    ) async {
      ByteData? answer;
      await messenger.handlePlatformMessage(
        'liquid/pdf',
        const StandardMethodCodec().encodeMethodCall(
          MethodCall(method, arguments),
        ),
        (data) => answer = data,
      );
      return const StandardMethodCodec().decodeEnvelope(answer!);
    }

    setUp(() {
      ranges.clear();
      reader = 0;
    });

    test(
      'opens by the size and the reader the document asks through',
      () async {
        serve(readerReply);
        final pages = await PdfPages.openRanged(file.length, read);
        expect(pages.sizes, [const ui.Size(612, 792)]);
        expect(pages.pageByPage, isTrue);
        expect(calls.single.method, 'openRanged');
        expect(calls.single.arguments, {'reader': reader, 'size': file.length});
      },
    );

    test('answers the bytes the renderer asks for, a part at a time', () async {
      serve(readerReply);
      await PdfPages.openRanged(file.length, read);
      expect(
        await native('range', {'reader': reader, 'start': 1000, 'length': 50}),
        file.sublist(1000, 1050),
      );
      expect(ranges, [(0, part)]);
      expect(
        await native('range', {
          'reader': reader,
          'start': part - 4,
          'length': 10,
        }),
        file.sublist(part - 4, part + 6),
      );
      expect(ranges, [(0, part), (part, part)]);
      await native('range', {'reader': reader, 'start': 0, 'length': 1});
      expect(ranges, hasLength(2), reason: 'parts stay for the next ranges');
    });

    test('a range the document no longer has is refused', () async {
      serve(readerReply);
      final pages = await PdfPages.openRanged(file.length, read);
      await pages.close();
      expect(calls.last.method, 'close');
      await expectLater(
        native('range', {'reader': reader, 'start': 0, 'length': 1}),
        throwsA(isA<PlatformException>()),
      );
    });

    test('a file the renderer cannot open throws PdfUnreadable', () async {
      serve((call) => throw PlatformException(code: 'unreadable'));
      await expectLater(
        PdfPages.openRanged(file.length, read),
        throwsA(isA<PdfUnreadable>()),
      );
    });
  });
}
