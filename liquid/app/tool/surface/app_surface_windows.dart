import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'keys.dart';
import 'app_surface.dart';

const policy =
    "default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src blob: data:; font-src blob: data:; base-uri 'none'; form-action 'none'";
const emptyPage =
    '<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
    '<meta http-equiv="Content-Security-Policy" content="$policy"></head><body></body></html>';

const _textures = MethodChannel('trial/texture');
abstract interface class TrialSurface implements AppSurface {
  int get frames;
  List<Object?> get log;
  void input(Json event);
  Future<Object?> run(String code, [Json values = const {}]);
}
final class HostedEngine implements AppEngine {
  static final _pages = <int, HostedSurface>{};
  static final history = <Json>[];
  static final _answers = <int, Completer<Object?>>{};
  static var _seq = 0, _next = 1;
  static double scale = 1;
  static String? runtime, driver;
  static Future<void> _start() async {
    _textures.setMethodCallHandler((call) async => _heard(call.arguments as String));
  }
  static void _tell(Json words) => unawaited(_textures.invokeMethod<void>('tell', jsonEncode(words)));

  static Future<Object?> _ask(Json words) {
    final answer = _answers[++_seq] = Completer<Object?>();
    _tell({...words, 'seq': _seq});
    return answer.future;
  }

  static void _heard(String line) {
    if (!line.startsWith('{')) return stderr.writeln('host: $line');
    final said = jsonDecode(line) as Json;
    if (said.containsKey('stage')) {
      history.add(said);
      return;
    }
    if (said['driver'] case final String used) driver = used;
    if (said['runtime'] case final String version) runtime = version;
    if (said['seq'] case final int seq) {
      final answer = _answers.remove(seq);
      if (said['fault'] case final String fault) {
        answer?.completeError(fault);
      } else {
        final value = said['value'];
        answer?.complete(value is String ? jsonDecode(value) : value);
      }
      return;
    }
    _pages[said['id']]?._told(said);
  }

  @override
  Future<AppSurface> open(String script, void Function(Json said) said) async {
    await _start();
    final id = _next++;
    final page = _pages[id] = HostedSurface(id, said);
    page._texture = (await _textures.invokeMethod<int>('create'))!;
    _tell({
      'op': 'open', 'id': id, 'html': emptyPage, 'w': 760, 'h': 400, 'scale': scale, 'texture': page._texture,
      'script': '$script\nconst surface = appSurface(value => tell(JSON.stringify(value))); globalThis.surface = surface;',
    });
    try {
      await page._loaded.future.timeout(const Duration(seconds: 20));
    } on Object {
      await page.close();
      rethrow;
    }
    return page;
  }
}

final class HostedSurface implements TrialSurface {
  HostedSurface(this.id, this._said);
  final int id;
  final void Function(Json said) _said;
  final _loaded = Completer<void>();
  late final int _texture;
  @override
  final log = <Object?>[];
  final _cursor = ValueNotifier<MouseCursor>(MouseCursor.defer);
  final _key = GlobalKey<_HostedViewState>();
  var _areas = <Rect>[];
  var field = false;
  var _on = false;
  Size _size = const Size(760, 400);
  @override
  int frames = 0;

  void _told(Json said) {
    switch (said) {
      case {'said': final String text}:
        final given = jsonDecode(text) as Json;
        switch (given['type']) {
          case 'loaded':
            if (!_loaded.isCompleted) _loaded.complete();
          case 'areas':
            _areas = [
              for (final place in given['places']! as List)
                if ((place as List).cast<num>() case [final x, final y, final w, final h])
                  Rect.fromLTWH(x.toDouble(), y.toDouble(), w.toDouble(), h.toDouble()),
            ];
          case 'focused':
            field = given['field'] == true;
            _key.currentState?.attach();
          default:
            _said(given);
        }
      case {'frame': _}:
        frames++;
      case {'cursor': final String name}:
        _cursor.value = switch (name) {
          'pointer' => SystemMouseCursors.click,
          'text' => SystemMouseCursors.text,
          'grab' => SystemMouseCursors.grab,
          'not-allowed' => SystemMouseCursors.forbidden,
          _ => SystemMouseCursors.basic,
        };
      case {'ended': final Object why}:
        log.add({'ended': why});
        if (!_loaded.isCompleted) return _loaded.completeError(StateError('WebView2 did not open'));
        unawaited(close());
        _said({'type': 'ended', 'why': why});
      case {'options': final List<Object?> _}:
        unawaited(_key.currentState?.choose(said));
      default:
        log.add(said);
    }
  }

  @override
  void input(Json event) => HostedEngine._tell({'id': id, ...event});
  @override
  Future<Object?> run(String code, [Json values = const {}]) => HostedEngine._ask({'op': 'run', 'id': id, 'code': code, 'values': jsonEncode(values)});
  var _choosing = false;

  @override
  Future<void> tell(String message) async {
    if (_choosing && RegExp('"what":"(leave|enter)"').hasMatch(message)) return;
    input({'op': 'tell', 'text': message});
  }

  @override
  void size(Size size) {
    _size = size;
    input({'op': 'size', 'w': size.width, 'h': size.height.clamp(1,2048), 'scale': HostedEngine.scale});
  }

  @override
  void place(Rect inWindow) => input({'op':'place','x':inWindow.left,'y':inWindow.top});

  @override
  void window(double top, double height) {}

  @override
  Future<void> presented() => WidgetsBinding.instance.endOfFrame;

  @override
  Widget view() => HostedView(key: _key, page: this);

  @override
  Future<ui.Image?> picture() async {
    final taken = await _textures.invokeMethod<Map<Object?, Object?>>('picture', {'texture': _texture});
    if (taken == null) return null;
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(taken['bytes']! as Uint8List, taken['width']! as int, taken['height']! as int, ui.PixelFormat.bgra8888, done.complete);
    return done.future;
  }

  @override
  Future<void> focus({required bool on}) async {
    if (_choosing) return;
    _on = on;
    input({'op': 'focus', 'on': on});
    if (!on) field = false;
    _key.currentState?.attach();
  }

  @override
  bool key(KeyEvent event) => _key.currentState?.key(event) ?? false;

  @override
  Future<void> close() async {
    if (HostedEngine._pages.remove(id) == null) return;
    input({'op': 'close'});
    await _textures.invokeMethod<void>('drop', {'texture': _texture});
  }
}

class HostedView extends StatefulWidget {
  const HostedView({super.key, required this.page});
  final HostedSurface page;

  @override
  State<HostedView> createState() => _HostedViewState();
}

class _HostedViewState extends State<HostedView> with TextInputClient {
  late final page = widget.page;
  TextInputConnection? _words;
  var _mine = false;
  var _marked = false;
  var _committed = 0;
  double _ratio = 1;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final ratio = MediaQuery.devicePixelRatioOf(context);
    if (ratio != _ratio) {
      _ratio = HostedEngine.scale = ratio;
      page.size(page._size);
    }
  }



  void attach() {
    if (page.field && page._on && mounted) {
      if (_mine && (_words?.attached ?? false)) return unawaited(_caret());
      _words = TextInput.attach(this, TextInputConfiguration(viewId: View.of(context).viewId, inputType: TextInputType.multiline, inputAction: TextInputAction.newline));
      _mine = true;
      _clear();
      _words!.show();
      unawaited(_caret());
    } else if (_mine) {
      if (_marked) page.input({'op': 'mark', 'text': '', 'at': 0});
      _words?.close();
      _mine = _marked = false;
    }
  }

  void _clear() {
    _committed = 0;
    _marked = false;
    _words?.setEditingState(TextEditingValue.empty.copyWith(selection: const TextSelection.collapsed(offset: 0)));
  }
  Future<void> _caret() async {
    final at = await page.run('return caretOf()');
    final box = mounted ? context.findRenderObject() as RenderBox? : null;
    if (at is! List || box == null || !(_words?.attached ?? false)) return;
    final [x, y, h] = at.cast<num>().map((one) => one.toDouble()).toList();
    final place = Rect.fromLTWH(x, y, 1, h);
    _words!
      ..setEditableSizeAndTransform(box.size, box.getTransformTo(null))
      ..setCaretRect(place)
      ..setComposingRect(place);
  }

  void _commit(String text) {
    if (text.length == 1 && text.codeUnitAt(0) >= 32 && text.codeUnitAt(0) < 127) {
      final key = {'op': 'key', 'repeat': false, 'code': 0, 'mods': 0, ...lettered(text)};
      page
        ..input({...key, 'down': true})
        ..input({...key, 'down': false});
    } else {
      page.input({'op': 'text', 'text': text});
    }
  }

  @override
  void updateEditingValue(TextEditingValue value) {
    page.log.add({'ime': value.text, 'from': value.composing.start, 'to': value.composing.end, 'at': value.selection.end});
    final marks = value.composing.isValid && !value.composing.isCollapsed;
    final until = marks ? value.composing.start : value.text.length;
    if (_marked && (!marks || until > _committed)) page.input({'op': 'mark', 'text': '', 'at': 0});
    if (until > _committed) _commit(value.text.substring(_committed, until));
    _committed = until;
    _marked = marks;
    if (marks) {
      page.input({'op': 'mark', 'text': value.composing.textInside(value.text), 'at': (value.selection.end - until).clamp(0, 1 << 20)});
    } else if (value.text.length > 500) {
      _clear(); // Not after each word: Flutter says one word several times, and an answer would cut the next composition off.
    }
    unawaited(_caret());
  }

  bool key(KeyEvent event) {
    if (_marked) return false;
    final keys = HardwareKeyboard.instance;
    if (keys.isControlPressed || keys.isMetaPressed) return event is! KeyUpEvent && _edit(event.logicalKey, keys.isShiftPressed);
    final given = keyed(event);
    if (given == null || page.field && given['text'] != '') return false;
    page.input(given);
    return true;
  }

  bool _edit(LogicalKeyboardKey key, bool shift) {
    final code = switch (key) {
      LogicalKeyboardKey.keyC => 'return chosenText()',
      LogicalKeyboardKey.keyX when page.field => "const text = chosenText(); document.execCommand('delete'); return text",
      LogicalKeyboardKey.keyA when page.field => "document.execCommand('selectAll')",
      LogicalKeyboardKey.keyZ when page.field => "document.execCommand('${shift ? 'redo' : 'undo'}')",
      LogicalKeyboardKey.keyV when page.field => '',
      _ => null,
    };
    if (code == null) return false;
    unawaited(() async {
      if (key == LogicalKeyboardKey.keyV) {
        final given = await Clipboard.getData('text/plain');
        if (given?.text case final text?) await page.run("document.execCommand('insertText', false, text)", {'text': text});
        return;
      }
      final text = await page.run(code);
      if (text is String && text.isNotEmpty) await Clipboard.setData(ClipboardData(text: text));
    }());
    return true;
  }

  @override
  AutofillScope? get currentAutofillScope => null;
  @override
  TextEditingValue? get currentTextEditingValue => null;
  @override
  void connectionClosed() => _mine = false;
  @override
  void performAction(TextInputAction action) {}
  @override
  void performPrivateCommand(String action, Map<String, dynamic> data) {}
  @override
  void showAutocorrectionPromptRect(int start, int end) {}
  @override
  void updateFloatingCursor(RawFloatingCursorPoint point) {}

  Future<void> choose(Json said) async {
    final box = context.findRenderObject()! as RenderBox;
    final [x, y, w, h] = (said['at']! as List).cast<num>().map((one) => one.toDouble()).toList();
    final from = box.localToGlobal(Offset(x, y + h));
    page._choosing = true;
    final row = await showMenu<int>(
      context: context,
      position: RelativeRect.fromLTRB(from.dx, from.dy, from.dx + w, 0),
      items: [
        for (final (at, row) in (said['options']! as List).cast<Map>().indexed)
          PopupMenuItem(value: at, enabled: row['on'] != false, height: 32, child: Text('${row['text']}')),
      ],
    );
    page.input({'op': 'pick', 'row': row ?? -1});
    await Future<void>.delayed(const Duration(milliseconds: 150));
    page._choosing = false;
  }



  bool owns(Offset global) {
    final box = mounted ? context.findRenderObject() as RenderBox? : null;
    return box != null && page._areas.any((area) => area.contains(box.globalToLocal(global)));
  }

  void _pressed() {
    {
      final at = (context.findRenderObject()! as RenderBox).localToGlobal(Offset.zero);
      page.input({'op': 'place', 'x': at.dx, 'y': at.dy});
    }
    unawaited(page.focus(on: true));
    page._said(const {'type': 'taken'});
  }

  void _point(String kind, PointerEvent event) {
    if (event.kind == PointerDeviceKind.touch) return;
    if (kind == 'down') _pressed();
    page.input({
      'op': 'pointer',
      'kind': kind,
      'x': event.localPosition.dx,
      'y': event.localPosition.dy,
      'button': event.buttons & kSecondaryMouseButton != 0 ? 3 : event.buttons & kMiddleMouseButton != 0 ? 2 : 1,
      'buttons': event.buttons,
      'mods': held(),
    });
  }

  void _tap(Offset at) {
    _pressed();
    for (final kind in ['down', 'up']) {
      page.input({'op': 'touch', 'kind': kind, 'x': at.dx, 'y': at.dy});
    }
  }

  void _wheel(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || !owns(event.position)) return;
    GestureBinding.instance.pointerSignalResolver.register(event, (_) => _turned(event.localPosition, event.scrollDelta));
  }

  void _turned(Offset at, Offset by) => page.input({'op': 'wheel', 'x': at.dx, 'y': at.dy, 'dx': by.dx, 'dy': by.dy});

  @override
  void dispose() {
    _words?.close();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Listener(
    onPointerHover: (event) => _point('move', event),
    onPointerMove: (event) => _point('move', event),
    onPointerDown: (event) => _point('down', event),
    onPointerUp: (event) => _point('up', event),
    onPointerSignal: _wheel,
    child: ValueListenableBuilder(
      valueListenable: page._cursor,
      builder: (_, cursor, child) => MouseRegion(cursor: cursor, onExit: (event) => _point('leave', event), child: child),
      child: RawGestureDetector(
        behavior: HitTestBehavior.opaque,
        gestures: {
          TapGestureRecognizer: GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
            () => TapGestureRecognizer(supportedDevices: const {PointerDeviceKind.touch}),
            (tap) => tap.onTapUp = (up) => _tap(up.localPosition),
          ),
          _InnerDrag: GestureRecognizerFactoryWithHandlers<_InnerDrag>(
            () => _InnerDrag(this),
            (drag) => drag.onUpdate = (by) => _turned(by.localPosition, -by.delta),
          ),
        },
        child: Texture(textureId: page._texture, filterQuality: FilterQuality.none),
      ),
    ),
  );
}
class _InnerDrag extends VerticalDragGestureRecognizer {
  _InnerDrag(this.view) : super(supportedDevices: const {PointerDeviceKind.touch, PointerDeviceKind.trackpad});
  final _HostedViewState view;

  @override
  bool isPointerAllowed(PointerEvent event) => super.isPointerAllowed(event) && view.owns(event.position);

  @override
  bool isPointerPanZoomAllowed(PointerPanZoomStartEvent event) => super.isPointerPanZoomAllowed(event) && view.owns(event.position);
}
