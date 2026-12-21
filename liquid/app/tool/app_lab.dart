import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_kit.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/css/css_words.dart';

import 'app_lab_measure.dart';
import 'app_lab_workspace.dart';

final _picture = GlobalKey();
final _page = ScrollController();

Future<void> main(List<String> args) async {
  try {
    await _run(args).timeout(const Duration(seconds: 60));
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
  final view = await _shown(app);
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

Future<CssViewState> _shown(AppView app) async {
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
  final (name, arg) = (step.substring(0, at), step.substring(at + 1));
  switch (name) {
    case 'wait':
      await _wait(arg);
    case 'key':
      final [key, ...times] = arg.split('*');
      for (var i = 0; i < int.parse(times.firstOrNull ?? '1'); i++) {
        final box = view.scene.root!.all.firstWhere(
          (box) => box.handler('onKeyDown') != null,
          orElse: () => throw 'No element listens to keys.',
        );
        view.widget.app.send(box.handler('onKeyDown')!, {
          'key': key == 'Space' ? ' ' : key,
          'repeat': false,
        });
        await _wait('0.04');
      }
    case 'hover' || 'click':
      await _point(view, _target(view, arg), press: name == 'click');
      await _wait('0.15');
    default:
      throw 'Unknown step: $step';
  }
}

Box _target(CssViewState view, String wanted) {
  bool acts(Box box) =>
      box.handler('onClick') != null || box.handler('onPointerDown') != null;
  String said(Box box) =>
      '${box.props['aria-label'] ?? [for (final child in box.children)
                if (child.isText) ...child.pieces!.map((piece) => piece.text)].join()}'
          .trim();
  final all = view.scene.root!.all.where((box) => !box.isText).toList();
  final named = all.where((box) => said(box) == wanted);
  final found = wanted.startsWith('.')
      ? all.where(acts).elementAtOrNull(int.parse(wanted.substring(1)))
      : named.where(acts).firstOrNull ?? named.firstOrNull;
  return found ?? (throw 'No element is called “$wanted”.');
}

Future<void> _point(CssViewState view, Box box, {required bool press}) async {
  Offset place() => (view.context.findRenderObject()! as RenderBox)
      .localToGlobal(box.global + box.size.center(Offset.zero));
  final wanted = _page.offset + place().dy - 200;
  _page.jumpTo(wanted.clamp(0, _page.position.maxScrollExtent));
  await WidgetsBinding.instance.endOfFrame;
  const mouse = PointerDeviceKind.mouse;
  final at = place();
  [
    PointerHoverEvent(position: at, kind: mouse),
    if (press) ...[
      PointerDownEvent(position: at, kind: mouse, buttons: kPrimaryButton),
      PointerUpEvent(position: at, kind: mouse),
    ],
  ].forEach(GestureBinding.instance.handlePointerEvent);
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
