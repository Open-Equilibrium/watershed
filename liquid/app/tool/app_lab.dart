import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_kit.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/css/css_words.dart';

import 'app_lab_acts.dart';
import 'app_lab_measure.dart';
import 'app_lab_pages.dart';
import 'app_lab_workspace.dart';

final _picture = GlobalKey();
final _page = ScrollController();

Future<void> main(List<String> args) async {
  try {
    if (args.first == 'pages') {
      await drawPages();
    } else {
      await _run(args).timeout(const Duration(seconds: 60));
    }
  } on Object catch (error, stack) {
    stderr.writeln(error is String ? error : '$error\n$stack');
    exit(1);
  }
  exit(0);
}

Future<void> _run(List<String> args) async {
  final [mode, folder, ...options] = args;
  String option(String name, String fallback) {
    final at = options.indexOf('--$name');
    return at < 0 ? fallback : options[at + 1];
  }

  final speak = options.contains('--speak');
  WidgetsFlutterBinding.ensureInitialized();
  if (speak) SemanticsBinding.instance.ensureSemantics();
  final workspace = await LabWorkspace.start(folder);
  final app = AppView(workspace, page: '', block: '', refused: stderr.writeln);
  final opened = Stopwatch()..start();
  app.open();
  runApp(
    _Stage(
      app: app,
      dark: options.contains('--dark'),
      reduced: options.contains('--reduced'),
      width: double.parse(option('width', '760')),
    ),
  );
  final view = await shownView(app);
  if (mode == 'measure') {
    stdout.writeln(
      await measure(view, workspace, opened, int.parse(option('seconds', '8'))),
    );
    return;
  }
  await _wait(option('wait', '0.8'));
  for (final step in option('do', '').split(';')) {
    if (step.isNotEmpty) await _act(view, step.trim());
  }
  if (app.error case final error?) throw 'The App failed: $error';
  if (speak) _spoken().forEach(stdout.writeln);
  await _shoot(option('out', ''));
  final wide = _wide(view).take(5);
  if (wide.isNotEmpty) stdout.writeln('wider than the App: ${wide.join(', ')}');
}

class _Stage extends StatelessWidget {
  const _Stage({
    required this.app,
    required this.dark,
    required this.reduced,
    required this.width,
  });

  final AppView app;
  final bool dark;
  final bool reduced;
  final double width;

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: liquidTheme(dark ? Brightness.dark : Brightness.light),
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
      child: child!,
    ),
    home: Scaffold(
      body: LayoutBuilder(
        builder: (context, size) => SingleChildScrollView(
          controller: _page,
          child: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: _picture,
              child: Builder(
                builder: (context) => Container(
                  color: Theme.of(context).scaffoldBackgroundColor,
                  width: width + 32,
                  padding: const EdgeInsets.all(16),
                  child: ListenableBuilder(
                    listenable: app,
                    builder: (_, _) => switch (app.tree) {
                      null => const SizedBox(height: 40),
                      final tree when CssView.shows(tree) => CssView(
                        app: app,
                        height: size.maxHeight - 32,
                      ),
                      final tree => AppKit(node: tree, send: app.send),
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

Future<void> _wait(String seconds) => Future<void>.delayed(
  Duration(milliseconds: (double.parse(seconds) * 1000).round()),
);

Future<CssViewState> shownView(AppView app) async {
  for (var tries = 0; tries < 400; tries++) {
    await Future<void>.delayed(const Duration(milliseconds: 25));
    if (app.error case final error?) throw 'The App failed: $error';
    final view = _view(WidgetsBinding.instance.rootElement!);
    if (view != null && view.scene.root != null) return view;
  }
  throw 'The App drew nothing with its own CSS.';
}

CssViewState? _view(Element element) {
  if (element case StatefulElement(state: final CssViewState view)) return view;
  CssViewState? found;
  element.visitChildren((child) => found ??= _view(child));
  return found;
}

Future<void> _act(CssViewState view, String step) async {
  final at = step.indexOf(':');
  if (at < 0) throw 'Unknown step: $step';
  final (name, arg) = (step.substring(0, at), step.substring(at + 1));
  switch (name) {
    case 'wait':
      await _wait(arg);
    case 'key':
      final [key, ...times] = arg.split('*');
      for (var i = 0; i < int.parse(times.firstOrNull ?? '1'); i++) {
        await pressKey(view, key);
        await _wait('0.04');
      }
    case 'hover' || 'click':
      final at = await _shownAt(targetOf(view, arg));
      if (name == 'hover') movePointer(at);
      if (name == 'click') clickAt(at);
      await _wait('0.15');
    case 'drag':
      final (label, by) = _given(arg);
      final [dx, dy] = by.split(',').map(double.parse).toList();
      await dragFrom(await _shownAt(targetOf(view, label)), Offset(dx, dy));
      await _wait('0.15');
    case 'scroll':
      final (label, by) = _given(arg);
      final at = await _shownAt(targetOf(view, label));
      scrollAt(at, double.parse(by));
      await _wait('0.15');
    case 'type':
      final (label, text) = _given(arg);
      clickAt(await _shownAt(targetOf(view, label)));
      await _wait('0.1');
      typeText(text);
      await _wait('0.15');
    default:
      throw 'Unknown step: $step';
  }
}

(String, String) _given(String arg) {
  final at = arg.lastIndexOf('>');
  if (at < 0) throw 'Write “label>value”, not “$arg”.';
  return (arg.substring(0, at), arg.substring(at + 1));
}

Future<Offset> _shownAt(Offset Function() place) async {
  final wanted = _page.offset + place().dy - 200;
  _page.jumpTo(wanted.clamp(0, _page.position.maxScrollExtent));
  await WidgetsBinding.instance.endOfFrame;
  return place();
}

Future<void> _shoot(String out) async {
  await WidgetsBinding.instance.endOfFrame;
  final boundary =
      _picture.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await boundary.toImage(pixelRatio: 2);
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  File(out)
    ..parent.createSync(recursive: true)
    ..writeAsBytesSync(bytes!.buffer.asUint8List());
  stdout.writeln('wrote $out (${image.width} × ${image.height})');
}

Iterable<String> _wide(CssViewState view) {
  final root = view.scene.root!;
  return [
    for (final box in root.all)
      if (!box.isText &&
          !box.shape &&
          box.style.position != 'absolute' &&
          box.global.dx + box.size.width > root.size.width + 1)
        '<${box.tag}> “${wordsOf(box)}”',
  ];
}

List<String> _spoken() {
  final lines = <String>[];
  void visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    final flags = data.flagsCollection;
    final roles = [
      if (flags.isButton) 'button',
      if (flags.isHeader) 'heading',
      if (flags.isImage) 'image',
      if (flags.isTextField) 'text field',
      if (data.hasAction(SemanticsAction.tap)) 'can be pressed',
    ].join(', ');
    if (data.label.isNotEmpty || roles.isNotEmpty) {
      lines.add('said: ${data.label} ${data.hint} ${data.value} [$roles]');
    }
    node
        .debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder)
        .forEach(visit);
  }

  for (final view in RendererBinding.instance.renderViews) {
    final root = view.owner?.semanticsOwner?.rootSemanticsNode;
    if (root != null) visit(root);
  }
  return lines;
}
