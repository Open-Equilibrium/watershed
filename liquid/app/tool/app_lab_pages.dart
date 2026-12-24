import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_control.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/render/render_stage.dart';

import '../test/css_conformance/cases.dart';
import '../test/css_conformance/compare.dart';
import '../test/css_conformance/drawn.dart';
import '../test/css_conformance/pixels.dart';
import 'app_lab_workspace.dart';

const _ratio = 2.0;
const _screen = 800.0;
const _strip = 2000;
const _held = 10.0;
const _calm = 200;
const _images = {'svg', 'canvas', 'img'};

typedef _Json = Map<String, Object?>;
typedef _Colours = List<List<List<int>?>?>;
typedef _Shot = ({Snapshot page, List<Bitmap> strips, _Colours colours});

Future<void> drawPages() async {
  AwakeBinding();
  final asked = stdin.transform(utf8.decoder).transform(const LineSplitter());
  await for (final line in asked) {
    final job = jsonDecode(line) as _Json;
    _Json answer;
    try {
      answer = await _judged(job).timeout(const Duration(seconds: 25));
    } on TimeoutException {
      answer = {'failed': 'the App never came to rest'};
    } on Object catch (error, stack) {
      answer = error is String
          ? {'refused': error}
          : {'failed': '$error', 'stack': '$stack'};
    }
    stdout.writeln(jsonEncode(answer));
  }
}

Future<_Json> _judged(_Json job) async {
  final [width, theme] = '${job['shot']}'.split('-');
  if (job['scrolled'] == true) {
    return {
      'apart': await _onStage(
        '${job['app']}',
        double.parse(width),
        dark: theme == 'dark',
        full: false,
        refused: (_) {},
        _scrolled,
      ),
    };
  }
  final want = await _read('${job['want']}');
  final watch = Stopwatch()..start();
  final said = <String>{};
  final (_Shot got, _Json? look) = switch (job['app']) {
    final String app => await _draw(
      app,
      double.parse(width),
      dark: theme == 'dark',
      refused: said.add,
    ),
    _ => (await _read('${job['got']}'), null),
  };
  final drew = watch.elapsedMilliseconds;
  for (final (:page, strips: _, :colours) in [want, got]) {
    if (page.elements.isEmpty || page.elements.length != colours.length) {
      throw StateError('The record of the page is incomplete');
    }
  }
  final stats = <_Json>[];
  final spots = <_Json>[];
  final read = File('${job['want']}.drawings.json');
  final drawings = jsonDecode(await read.readAsString()) as _Json;
  List<Rect> rects(String name) => [
    for (final rect in drawings[name]! as List)
      if ([for (final value in rect as List) (value as num) + 0.0] case [
        final x,
        final y,
        final width,
        final height,
      ])
        .fromLTWH(x, y, width, height),
  ];
  final lines = [
    for (final element in want.page.elements) ...element.lines,
    ...rects('words'),
  ];
  final boxes = [
    for (final (:name, :box, lines: _) in want.page.elements)
      if (box != null && !_images.contains(name.trim().split('.').first)) box,
    ...rects('shapes'),
  ];
  for (var i = 0; i < math.min(want.strips.length, got.strips.length); i++) {
    final (a, b) = _fitted(want.strips[i], got.strips[i]);
    final top = i * _strip.toDouble();
    List<Rect> within(Iterable<Rect> all) => [
      for (final rect in all)
        if (rect.top >= top && rect.bottom <= top + _strip)
          rect.shift(Offset(0, -top)),
    ];
    final judge = PixelJudge(a, b, within(lines), boxes: within(boxes));
    for (final spot in judge.judge()) {
      spots.add({
        'kind': spot.kind,
        'where': _numbers(spot.where.shift(Offset(0, top))),
        'by': (spot.by * 1000).round() / 1000,
        'size': spot.size,
      });
    }
    for (final (index, element) in want.page.elements.indexed) {
      final box = element.box;
      if (box == null || box.bottom <= top || box.top >= top + _strip) continue;
      final by = _apart(
        want.colours.elementAtOrNull(index),
        got.colours.elementAtOrNull(index),
      );
      final area = box.shift(Offset(0, -top));
      if (by <= offColour || !judge.differsIn(area)) continue;
      spots.add({'kind': 'paint', 'where': _numbers(box), 'by': by, 'size': 0});
    }
    if (job['stats'] == true) stats.add(judge.stats.toJson());
  }
  if (uncompared(want.strips, got.strips) case final left?) {
    spots.add({
      'kind': 'size',
      'where': [for (final value in _numbers(left)) value / _ratio],
      'by': 0,
      'size': 0,
    });
  }
  final gaps = _gaps(want.page, got.page);
  final off = gaps.isNotEmpty || spots.isNotEmpty;
  if (job['out'] case final String out when off || job['keep'] == true) {
    await _write(out, got);
  }
  return {
    'boxes': gaps,
    'elements': [want.page.elements.length, got.page.elements.length],
    'spots': spots,
    'look': ?look,
    if (said.isNotEmpty) 'said': [...said],
    if (stats.isNotEmpty) 'stats': stats,
    'ms': [drew, watch.elapsedMilliseconds - drew],
  };
}

int _apart(List<List<int>?>? want, List<List<int>?>? got) {
  if (want == null || got == null) return 0;
  var most = 0;
  for (final (index, colour) in want.indexed) {
    final drawn = got[index];
    if (colour == null || drawn == null) continue;
    for (var channel = 0; channel < 3; channel++) {
      final by = colour[channel] * colour[3] - drawn[channel] * drawn[3];
      most = math.max(most, (by / 255).round().abs());
    }
    most = math.max(most, (colour[3] - drawn[3]).abs());
  }
  return most;
}

const _ownPaint = {Control.range, Control.tick, Control.colour};

_Colours _coloursOf(CssViewState view, AppView app) => [
  for (final (tag: _, :box) in shownOf(view.scene, app.tree!))
    if (box == null ||
        _ownPaint.contains(controlOf(box)) && isNative(box.style))
      null
    else
      [
        for (final colour in [
          box.style.colour,
          box.style.background ?? const Color(0x00000000),
          ...box.style.borderColours,
        ])
          [
            for (final part in [colour.r, colour.g, colour.b, colour.a])
              (part * 255).round(),
          ],
      ],
];

List<double> _numbers(Rect rect) => [
  for (final value in [rect.left, rect.top, rect.width, rect.height])
    (value * 100).round() / 100,
];

List<_Json> _gaps(Snapshot want, Snapshot got) => [
  for (final (index, wanted) in want.elements.indexed)
    if (got.elements.elementAtOrNull(index) case final drawn?) ...[
      if (!near(wanted.box, drawn.box))
        {
          'at': index,
          'want': wanted.box == null ? null : _numbers(wanted.box!),
          'got': drawn.box == null ? null : _numbers(drawn.box!),
        },
      if (wanted.lines.isNotEmpty && !_alike(wanted.lines, drawn.lines))
        {
          'at': index,
          'lines': [for (final line in wanted.lines) _numbers(line)],
          'drew': [for (final line in drawn.lines) _numbers(line)],
        },
    ],
];

bool _alike(List<Rect> want, List<Rect> got) {
  final (a, b) = (_joined(want), _joined(got));
  return a.length == b.length &&
      a.indexed.every((line) => near(line.$2, b[line.$1]));
}

List<Rect> _joined(List<Rect> lines) {
  final made = <Rect>[];
  final sorted = [...lines]
    ..sort(
      (a, b) =>
          a.top != b.top ? a.top.compareTo(b.top) : a.left.compareTo(b.left),
    );
  for (final line in sorted) {
    final last = made.lastOrNull;
    final meets =
        last != null &&
        (last.top - line.top).abs() < 0.02 &&
        (last.height - line.height).abs() < 0.02 &&
        (last.right - line.left).abs() < 0.02;
    if (meets) made.removeLast();
    made.add(meets ? last.expandToInclude(line) : line);
  }
  return made;
}

(Bitmap, Bitmap) _fitted(Bitmap a, Bitmap b) {
  if (a.width == b.width && a.height == b.height) return (a, b);
  final (width, height) = (
    math.min(a.width, b.width),
    math.min(a.height, b.height),
  );
  return (_cut(a, width, height), _cut(b, width, height));
}

Bitmap _cut(Bitmap from, int width, int height) {
  final bytes = Uint8List(width * height * 4);
  for (var y = 0; y < height; y++) {
    bytes.setRange(
      y * width * 4,
      (y + 1) * width * 4,
      from.bytes,
      y * from.width * 4,
    );
  }
  return Bitmap(width, height, bytes);
}

Future<_Shot> _read(String path) async {
  final text = await File('$path.txt').readAsString();
  final page = snapshotOf(text.substring(2).trimRight().split('\n'));
  final strips = <Bitmap>[];
  for (var i = 0; ; i++) {
    final file = File('$path.$i.png');
    if (!file.existsSync()) break;
    final codec = await ui.instantiateImageCodec(await file.readAsBytes());
    final image = (await codec.getNextFrame()).image;
    codec.dispose();
    final strip = await _bitmap(image);
    final width = double.parse(page.head.split(' ').first) * _ratio;
    strips.add(strip.width > width + 1 ? strip.halved() : strip);
  }
  final read = File('$path.colours.json');
  final colours = [
    if (read.existsSync())
      for (final element in jsonDecode(await read.readAsString()) as List)
        [for (final colour in element as List) (colour as List?)?.cast<int>()],
  ];
  return (page: page, strips: strips, colours: colours);
}

Future<Bitmap> _bitmap(ui.Image image) async {
  final data = (await image.toByteData())!;
  final made = Bitmap(image.width, image.height, data.buffer.asUint8List());
  image.dispose();
  return made;
}

Future<void> _write(String path, _Shot shot) async {
  File(path).parent.createSync(recursive: true);
  for (final (index, strip) in shot.strips.indexed) {
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(
      strip.bytes,
      strip.width,
      strip.height,
      .rgba8888,
      done.complete,
    );
    final image = await done.future;
    final png = await image.toByteData(format: .png);
    image.dispose();
    File('$path.$index.png').writeAsBytesSync(png!.buffer.asUint8List());
  }
  final lines = [
    '# ${shot.page.head}',
    for (final (:name, :box, :lines) in shot.page.elements)
      '$name ${show(box)}'
          '${lines.isEmpty ? '' : ' | ${lines.map(show).join(', ')}'}',
  ];
  File('$path.txt').writeAsStringSync('${lines.join('\n')}\n');
}

typedef _Stage = ({
  CssViewState view,
  AppView app,
  LabWorkspace workspace,
  GlobalKey frame,
  double width,
});

Future<List<_Json>> _scrolled(_Stage stage) async {
  final (:view, :app, :workspace, :frame, :width) = stage;
  final scene = view.scene;
  final page = Scrollable.of(view.context).position;
  final held = frame.currentContext!.findRenderObject()! as _RenderFrame;
  Future<Bitmap> drawn({required bool full}) async {
    scene
      ..full = full
      ..painted();
    await WidgetsBinding.instance.endOfFrame;
    return _bitmap(
      await held.held.taken(.fromLTWH(0, page.pixels, width, _screen)),
    );
  }

  final apart = <_Json>[];
  for (final share in const [0.3, 0.5, 1.0]) {
    page.jumpTo(page.maxScrollExtent * share);
    for (final box in scene.root!.all.where((box) => box.style.scrolls)) {
      final range = box.scrollRange;
      view.input.scrolls.to(
        box,
        box.leftmost + range.width * share,
        range.height * share,
        smooth: false,
      );
    }
    await _rest(view, app, workspace);
    final (seen, all) = (await drawn(full: false), await drawn(full: true));
    final off = [
      for (var at = 0; at < all.bytes.length; at++)
        if (seen.bytes[at] != all.bytes[at]) at ~/ 4,
    ];
    if (off.isEmpty) continue;
    final first = off.first;
    apart.add({
      'share': share,
      'pixels': off.toSet().length,
      'first': [first % all.width / _ratio, first ~/ all.width / _ratio],
    });
  }
  return apart;
}

Future<(_Shot, _Json)> _draw(
  String folder,
  double width, {
  required bool dark,
  required void Function(String) refused,
}) => _onStage(folder, width, dark: dark, full: true, refused: refused, (
  stage,
) async {
  final (:view, :app, :workspace, :frame, :width) = stage;
  final page = (
    head: '$width${dark ? ' dark' : ''}',
    elements: drawnOf(view.scene, app.tree!),
    paint: null,
  );
  final strips = await _strips(
    frame,
    width,
    view.scene.root!.size.height / view.scene.scale,
  );
  final around = workspace.style['around']! as _Json;
  return (
    (page: page, strips: strips, colours: _coloursOf(view, app)),
    around['theme']! as _Json,
  );
});

Future<T> _onStage<T>(
  String folder,
  double width,
  Future<T> Function(_Stage stage) use, {
  required bool dark,
  required bool full,
  required void Function(String) refused,
}) async {
  final workspace = await LabWorkspace.start(folder);
  final app = AppView(workspace, page: '', block: '', refused: refused);
  try {
    app.open();
    final frame = GlobalKey();
    runApp(
      _Page(
        key: UniqueKey(),
        frame: frame,
        app: app,
        width: width,
        dark: dark,
        full: full,
      ),
    );
    final view = await shownView(app);
    view.scene.addListener(workspace.active.reset);
    await _rest(view, app, workspace);
    view.scene.step(_held);
    await _rest(view, app, workspace);
    return await use((
      view: view,
      app: app,
      workspace: workspace,
      frame: frame,
      width: width,
    ));
  } finally {
    runApp(const SizedBox());
    await WidgetsBinding.instance.endOfFrame;
    workspace.stop();
    app.dispose();
  }
}

Future<void> _rest(
  CssViewState view,
  AppView app,
  LabWorkspace workspace,
) async {
  bool pictured() => view.scene.root!.all.every((box) {
    final source = box.tag == 'img' ? '${box.props['src']}' : '.svg';
    return source.endsWith('.svg') || view.scene.ink.images(source) != null;
  });
  for (final waited = Stopwatch()..start(); ;) {
    await Future<void>.delayed(const Duration(milliseconds: 20));
    if (app.error case final error?) throw 'The App failed: $error';
    final calm = workspace.active.elapsedMilliseconds > _calm;
    if (!calm || view.scene.relayout) continue;
    if (!pictured() && waited.elapsedMilliseconds <= 4000) continue;
    final turns = workspace.turns;
    await workspace.answered();
    if (turns == workspace.turns && !view.scene.relayout) return;
  }
}

Future<List<Bitmap>> _strips(GlobalKey key, double width, double height) async {
  await WidgetsBinding.instance.endOfFrame;
  final frame = key.currentContext!.findRenderObject()! as _RenderFrame;
  final high = math.max(1, (height * _ratio + 0.01).floor() / _ratio);
  return [
    for (var top = 0.0; top < high; top += _strip)
      await _bitmap(
        await frame.held.taken(
          .fromLTWH(0, top, width, math.min(_strip.toDouble(), high - top)),
        ),
      ),
  ];
}

class const _Frame({super.key, super.child})
    extends SingleChildRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) => _RenderFrame();
}

final class _RenderFrame() extends RenderRepaintBoundary {
  _FrameLayer get held => layer! as _FrameLayer;

  @override
  OffsetLayer updateCompositedLayer({covariant _FrameLayer? oldLayer}) =>
      oldLayer ?? _FrameLayer();
}

final class _FrameLayer() extends OffsetLayer {
  Rect? _area;

  Future<ui.Image> taken(Rect area) async {
    _area = area;
    try {
      return await toImage(area, pixelRatio: _ratio);
    } finally {
      _area = null;
    }
  }

  @override
  void applyTransform(Layer? child, Matrix4 transform) {
    final area = _area;
    if (area == null) return super.applyTransform(child, transform);
    transform
      ..setIdentity()
      ..scaleByDouble(_ratio, _ratio, 1, 1)
      ..translateByDouble(-area.left, -area.top, 0, 1);
  }
}

class const _Page({
  super.key,
  required final GlobalKey frame,
  required final AppView app,
  required final double width,
  required final bool dark,
  required final bool full,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: liquidTheme(dark ? .dark : .light),
    themeAnimationDuration: .zero,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(
        size: Size(width, _screen),
        devicePixelRatio: _ratio,
        disableAnimations: false,
      ),
      child: child!,
    ),
    home: TickerMode(
      enabled: false,
      child: OverflowBox(
        alignment: .topLeft,
        minWidth: width,
        maxWidth: width,
        minHeight: _screen,
        maxHeight: _screen,
        child: SingleChildScrollView(
          child: _Frame(
            key: frame,
            child: Builder(
              builder: (context) => Material(
                color: Theme.of(context).scaffoldBackgroundColor,
                child: ListenableBuilder(
                  listenable: app,
                  builder: (_, _) => app.tree == null
                      ? const SizedBox(height: 40)
                      : CssView(app: app, height: _screen, full: full),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
