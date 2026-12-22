import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/image_marks.dart';
import 'package:liquid/src/agent/image_viewer.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

const _size = 200;

Future<Uint8List> _white() async {
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawColor(const Color(0xffffffff), BlendMode.src);
  final image = await recorder.endRecording().toImage(_size, _size);
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  return bytes!.buffer.asUint8List();
}

Future<Color> _pixel(Uint8List png, int x, int y) async {
  final image = await decodeImageFromList(png);
  final bytes = (await image.toByteData())!;
  final at = (y * image.width + x) * 4;
  return Color.fromARGB(
    bytes.getUint8(at + 3),
    bytes.getUint8(at),
    bytes.getUint8(at + 1),
    bytes.getUint8(at + 2),
  );
}

class _Frames extends ImageProvider<_Frames> {
  final _stream = _FrameStream();

  Future<void> show(WidgetTester tester, Color color) async {
    final recorder = ui.PictureRecorder();
    Canvas(recorder).drawColor(color, BlendMode.src);
    final picture = recorder.endRecording();
    final image = (await tester.runAsync(() => picture.toImage(_size, _size)))!;
    _stream.add(ImageInfo(image: image));
    await tester.pumpAndSettle();
  }

  @override
  Future<_Frames> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(_Frames key, ImageDecoderCallback decode) =>
      _stream;
}

class _FrameStream extends ImageStreamCompleter {
  void add(ImageInfo frame) => setImage(frame);
}

void main() {
  setUp(readPlainMarkdown);

  final viewer = find.byType(ImageViewer);
  final surface = find.byKey(const Key('drawing surface'));

  Future<void> until(WidgetTester tester, bool Function() reached) async {
    for (var turn = 0; !reached() && turn < 500; turn++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }
    expect(reached(), isTrue);
    await tester.pumpAndSettle();
  }

  Future<ChatBench> showAttached(
    WidgetTester tester,
    List<String> names,
  ) async {
    final image = (await tester.runAsync(_white))!;
    final pickFiles = MediaPlatform.pickFiles;
    MediaPlatform.pickFiles = () async => [
      for (final name in names) MediaSource.bytes(name, image),
    ];
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    final chat = await showChat(tester);
    await chat.attachFiles();
    return chat;
  }

  LiquidIconButton button(WidgetTester tester, String tooltip) => tester.widget(
    find.byWidgetPredicate(
      (widget) => widget is LiquidIconButton && widget.tooltip == tooltip,
    ),
  );

  Future<void> open(WidgetTester tester, String name) async {
    await tap(tester, find.byTooltip('Preview $name'));
    await until(
      tester,
      () => button(tester, 'Draw on image').onPressed != null,
    );
  }

  Future<void> closed(WidgetTester tester) =>
      until(tester, () => surface.evaluate().isEmpty);

  Future<void> storing(WidgetTester tester, ChatBench chat) => until(
    tester,
    () =>
        chat.host.calls.where((call) => call.startsWith('upload ')).length == 2,
  );

  Future<void> drawStroke(WidgetTester tester) async {
    await tap(tester, find.byTooltip('Draw on image'));
    await tester.drag(surface, const Offset(40, 20));
    await tester.pumpAndSettle();
  }

  testWidgets('an attached image opens large, arrows step through the others, '
      'and Escape closes it', (tester) async {
    await showAttached(tester, ['one.png', 'notes.txt', 'two.png']);
    expectNone(find.byTooltip('Preview notes.txt'));
    await open(tester, 'one.png');
    expectOne(find.text('one.png (1/2)'));
    await key(tester, LogicalKeyboardKey.arrowRight);
    expectOne(find.text('two.png (2/2)'));
    await until(
      tester,
      () => button(tester, 'Draw on image').onPressed != null,
    );
    await key(tester, LogicalKeyboardKey.arrowRight);
    expectOne(find.text('one.png (1/2)'));
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(viewer);
  });

  testWidgets('a moving image keeps its zoom, stands still while it is drawn '
      'on and moves again after', (tester) async {
    final frames = _Frames();
    await pumpApp(
      tester,
      ImageViewer(
        index: 0,
        images: () => [
          (
            name: 'spin.gif',
            picture: frames,
            onDraw: (_, _) async {},
            onDownload: null,
          ),
        ],
      ),
    );
    final shown = find.descendant(of: viewer, matching: find.byType(RawImage));
    ui.Image? frame() => tester.widget<RawImage>(shown).image;
    await frames.show(tester, const Color(0xffff0000));
    final (first, size) = (frame(), tester.getRect(shown));
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: tester.getCenter(shown),
        scrollDelta: const Offset(0, -200),
      ),
    );
    await tester.pumpAndSettle();
    final zoomed = tester.getRect(shown);
    expect(zoomed.width, greaterThan(size.width));
    await frames.show(tester, const Color(0xff00ff00));
    expect(tester.getRect(shown), zoomed);
    final second = frame();
    expect(second, isNot(same(first)));

    await drawStroke(tester);
    await frames.show(tester, const Color(0xff0000ff));
    expect(button(tester, 'Undo').onPressed, isNotNull);
    expect(frame(), same(second));

    await key(tester, LogicalKeyboardKey.escape);
    expectNone(surface);
    await frames.show(tester, const Color(0xffff0000));
    expect(frame(), isNot(same(second)));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a drawing replaces the attached image and is what is sent', (
    tester,
  ) async {
    final chat = await showAttached(tester, ['shot.jpg']);
    await open(tester, 'shot.jpg');
    await tap(tester, find.byTooltip('Draw on image'));
    await tap(tester, find.byTooltip('Red'));
    final at = tester.getRect(surface);
    await tester.dragFrom(
      at.centerLeft + const Offset(20, 0),
      Offset(at.width - 40, 0),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Done'));
    await closed(tester);
    expectOne(find.byTooltip('Draw on image'));
    await key(tester, LogicalKeyboardKey.escape);

    final item = chat.state.composerDrafts.attachments.items.single;
    expect(item.name, 'shot.png');
    expect(item.id, 'att-2');
    expect(chat.host.discarded, ['att-1']);
    final drawn = chat.state.composerDrafts.attachments.imageOf(item)!;
    final (line, beside) = (await tester.runAsync(
      () async => (
        await _pixel(drawn, _size ~/ 2, _size ~/ 2),
        await _pixel(drawn, _size ~/ 2, 20),
      ),
    ))!;
    expect(line, const Color(0xffef4444));
    expect(beside, const Color(0xffffffff));
  });

  testWidgets('keys pick the tools, undo a stroke, and Escape leaves the image '
      'as it was; letters typed in a label stay in it', (tester) async {
    final chat = await showAttached(tester, ['shot.png']);
    await open(tester, 'shot.png');
    await drawStroke(tester);
    expect(button(tester, 'Undo').onPressed, isNotNull);
    await chat.press(LogicalKeyboardKey.keyZ);
    expect(button(tester, 'Undo').onPressed, isNull);

    for (final (letter, tool) in [
      (LogicalKeyboardKey.keyA, 'Draw an arrow (A)'),
      (LogicalKeyboardKey.keyE, 'Erase a stroke (E)'),
      (LogicalKeyboardKey.keyD, 'Draw freehand (D)'),
    ]) {
      expect(button(tester, tool).on, isFalse);
      await key(tester, letter);
      expect(button(tester, tool).on, isTrue);
    }

    await key(tester, LogicalKeyboardKey.keyT);
    await tester.tapAt(tester.getCenter(surface));
    await tester.pumpAndSettle();
    final label = find.byKey(const Key('drawing label'));
    await key(tester, LogicalKeyboardKey.keyD);
    expectOne(label);
    await tester.enterText(label, 'Here');
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(label);

    await key(tester, LogicalKeyboardKey.escape);
    expectNone(surface);
    expectOne(viewer);
    expect(chat.state.composerDrafts.attachments.items.single.id, 'att-1');
  });

  testWidgets('a drawing that cannot be stored stays open and says so', (
    tester,
  ) async {
    final chat = await showAttached(tester, ['shot.png']);
    await open(tester, 'shot.png');
    await drawStroke(tester);
    chat.host.failures['upload shot.png'] = 'offline';
    await tap(tester, find.text('Done'));
    final failed = find.text(
      'The drawing could not be saved. Try again or cancel.',
    );
    await until(tester, () => failed.evaluate().isNotEmpty);
    expectOne(surface);
    await tap(tester, find.text('Done'));
    await closed(tester);
  });

  testWidgets('a drawing being saved can no longer be cancelled', (
    tester,
  ) async {
    final chat = await showAttached(tester, ['shot.png']);
    await open(tester, 'shot.png');
    await drawStroke(tester);
    final stored = chat.host.gates['upload shot.png'] = Completer<void>();
    await tap(tester, find.text('Done'));
    await storing(tester, chat);
    expect(button(tester, 'Cancel drawing').onPressed, isNull);
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(surface);

    stored.complete();
    await closed(tester);
    expect(chat.state.composerDrafts.attachments.items.single.id, 'att-2');
  });

  testWidgets('a drawing whose image leaves the composer while it is saved '
      'closes with it', (tester) async {
    final chat = await showAttached(tester, ['shot.png']);
    await open(tester, 'shot.png');
    await drawStroke(tester);
    final stored = chat.host.gates['upload shot.png'] = Completer<void>();
    await tap(tester, find.text('Done'));
    await storing(tester, chat);
    final files = chat.state.composerDrafts.attachments;
    await files.remove(files.items.single.key);
    await tester.pumpAndSettle();
    expectNone(viewer);

    stored.complete();
    await until(tester, () => chat.host.discarded.length == 2);
    expect(tester.takeException(), isNull);
    expect(chat.host.discarded, ['att-1', 'att-2']);
  });

  test('erase hits a label or stroke by its box and an arrow by its line', () {
    const color = Color(0xff000000);
    const arrow = DrawnArrow(color, 4, Offset.zero, Offset(100, 100));
    expect(arrow.covers(const Offset(50, 52)), isTrue);
    expect(arrow.covers(const Offset(90, 10)), isFalse);
    const line = DrawnLine(color, 4, [Offset.zero, Offset(100, 100)]);
    expect(line.covers(const Offset(90, 10)), isTrue);
  });

  test('a label too wide for the image shrinks into it', () {
    TestWidgetsFlutterBinding.ensureInitialized();
    const image = Size(100, 50);
    final label = DrawnText.at(
      const Offset(90, 45),
      'A label far wider than the image',
      color: const Color(0xff000000),
      outline: const Color(0xffffffff),
      size: 20,
      image: image,
    );
    expect(label.size, lessThan(20));
    expect(
      (Offset.zero & image).inflate(0.5).contains(label.box.topLeft),
      true,
    );
    expect(label.box.right, lessThanOrEqualTo(100.5));
    expect(label.box.bottom, lessThanOrEqualTo(50.5));
  });
}
