import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../rust/api/browser.dart';
import '../session/backend.dart';
import 'browser_files.dart';

typedef FrameDecoder = Future<ui.Image> Function(Uint8List jpeg);

Future<ui.Image> decodeFrame(Uint8List jpeg) async {
  final codec = await ui.instantiateImageCodec(jpeg);
  try {
    return (await codec.getNextFrame()).image;
  } finally {
    codec.dispose();
  }
}

enum ServerController { you, agent, anotherViewer, unclaimed }

typedef ServerDialog = ({
  String type,
  String message,
  String defaultValue,
  String? challenge,
});

class ServerControl {
  const ServerControl(this.canOperate, this.controller, this.dialog);

  final bool canOperate;
  final ServerController controller;
  final ServerDialog? dialog;
}

class ServerPointer {
  const ServerPointer(this.at, this.sequence, {required this.click});

  final Offset at;
  final int sequence;
  final bool click;
}

typedef ServerOption = ({String label, bool disabled});

class ServerSelectMenu {
  const ServerSelectMenu(this.id, this.options, this.selected, this.rect);

  final String id;
  final List<ServerOption> options;
  final int selected;
  final Rect rect;
}

typedef ServerFileChooser = ({String id, bool multiple, String accept});

typedef ServerDownload = ({String id, String name});

sealed class ServerProblem {
  const ServerProblem();
}

class ServerGone extends ServerProblem {
  const ServerGone();
}

class ServerRefused extends ServerProblem {
  const ServerRefused();
}

class ServerNotDrawing extends ServerProblem {
  const ServerNotDrawing();
}

class ServerHostSetup extends ServerProblem {
  const ServerHostSetup(this.text, this.command);

  final String text;
  final String command;

  factory ServerHostSetup.parse(String reason) {
    Object? json;
    try {
      json = jsonDecode(reason);
    } on FormatException {
      json = null;
    }
    final (need, command) = switch (json) {
      {'need': final String asked, 'command': final String run}
          when asked == 'sandbox' || asked == 'libraries' =>
        (asked, run),
      _ => ('sandbox', 'sudo npx t3 browser setup'),
    };
    return ServerHostSetup(
      need == 'sandbox'
          ? "This server's host blocks the sandbox its browser runs in. "
                'Run this once on the host, then try again:'
          : "This server's host is missing libraries its browser needs. "
                'Run this once on the host, then try again:',
      command,
    );
  }
}

const serverNotDrawing =
    "The server's browser loaded this page but is not drawing it. Try "
    'reloading, or open the page in a browser on this computer.';

const _settle = Duration(milliseconds: 150);
const _drawWait = Duration(seconds: 10);
const _pressCounts = Duration(seconds: 5);
const _downloadsShown = 3;
var _connections = 0;

class ServerView extends ChangeNotifier {
  ServerView(
    this._session,
    this.tab, {
    this._decode = decodeFrame,
    this.onPopup,
  });

  final SessionBackend _session;
  final String tab;
  final FrameDecoder _decode;
  final ValueChanged<String>? onPopup;

  ui.Image? frame;
  Size? viewport;
  ServerControl? control;
  ServerPointer? pointer;
  ServerSelectMenu? selectMenu;
  ServerFileChooser? chooser;
  final downloads = <ServerDownload>[];
  final _saving = <String>{};
  var uploading = false;
  ServerProblem? problem;
  var fillsBox = true;

  String? _connection;
  StreamSubscription<BridgeBrowserViewItem>? _items;
  Size? _box;
  Size _asked = Size.zero;
  var _attempt = 0;
  var _refusals = 0;
  var _heard = false;
  var _started = false;
  Future<void> _sending = Future.value();
  Timer? _retry;
  Timer? _settleTimer;
  Timer? _drawTimer;
  Timer? _pressed;
  Uint8List? _pending;
  var _decoding = false;
  var _disposed = false;

  String get status => switch (control) {
    null => 'Connecting...',
    ServerControl(canOperate: false) => 'Read-only',
    ServerControl(controller: ServerController.you) => 'You have control',
    ServerControl(controller: ServerController.agent) => 'Agent has control',
    ServerControl(controller: ServerController.anotherViewer) =>
      'Another viewer has control',
    _ => 'Watching',
  };

  bool get inControl =>
      control?.canOperate == true &&
      control?.controller == ServerController.you;

  void show(Size box, double ratio) {
    if (box.isEmpty || _disposed) return;
    final changed = _box != box;
    _box = box;
    final wanted = Size(
      math.max(_asked.width, (box.width * ratio).roundToDouble()),
      math.max(_asked.height, (box.height * ratio).roundToDouble()),
    );
    if (!changed && wanted == _asked) return;
    _settleTimer?.cancel();
    _settleTimer = Timer(_settle, () {
      if (wanted != _asked) {
        _asked = wanted;
        if (_connection != null) _connect();
      }
      _sendSize();
    });
    if (!_started) {
      _started = true;
      _asked = wanted;
      _connect();
    }
  }

  void retry() {
    _attempt = 0;
    _refusals = 0;
    problem = null;
    _connect();
    notifyListeners();
  }

  bool toggleControl() =>
      send({'type': inControl ? 'releaseControl' : 'takeControl'});

  bool send(Map<String, Object?> message) {
    final connection = _connection;
    final current = control;
    if (connection == null || current == null || !current.canOperate) {
      return false;
    }
    if (message['type'] != 'takeControl' &&
        current.controller != ServerController.you) {
      return false;
    }
    if (message['action'] == 'down' || message['type'] == 'text') {
      _pressed?.cancel();
      _pressed = Timer(_pressCounts, () => _pressed = null);
    }
    _sending = _sending
        .then((_) => _session.browserInput(connection, message))
        .catchError((Object _) {});
    return true;
  }

  void choose(int index) {
    final menu = selectMenu;
    if (menu == null) return;
    selectMenu = null;
    send({'type': 'selectMenu', 'id': menu.id, 'index': index});
    notifyListeners();
  }

  void closeSelectMenu() {
    if (selectMenu == null) return;
    selectMenu = null;
    notifyListeners();
  }

  bool saving(ServerDownload download) => _saving.contains(download.id);

  Future<String?> save(ServerDownload download) async {
    if (!_saving.add(download.id)) return null;
    notifyListeners();
    try {
      final path = await _session.browserDownloadSave(
        tab,
        download.id,
        download.name,
      );
      downloads.remove(download);
      return path;
    } finally {
      _saving.remove(download.id);
      if (!_disposed) notifyListeners();
    }
  }

  void dropDownload(ServerDownload download) {
    if (downloads.remove(download)) notifyListeners();
  }

  Future<bool> answerChooser(
    ServerFileChooser asked,
    List<String> paths,
  ) async {
    if (uploading || chooser != asked || !inControl) return false;
    uploading = true;
    notifyListeners();
    try {
      await _session.browserUpload(tab, asked.id, uploadsOf(paths));
      if (chooser == asked) chooser = null;
      return true;
    } finally {
      uploading = false;
      if (!_disposed) notifyListeners();
    }
  }

  void answer({required bool accept, String? text}) => send({
    'type': 'dialog',
    'accept': accept,
    'authChallengeId': ?control?.dialog?.challenge,
    if (accept && control?.dialog?.type == 'prompt') 'promptText': text ?? '',
  });

  Rect? _fit(Size box) {
    final image = frame;
    final page = viewport;
    if (image == null || page == null || page.isEmpty) return null;
    final scale = math.min(box.width / image.width, box.height / image.height);
    final size = Size(image.width * scale, image.height * scale);
    return Offset(
          (box.width - size.width) / 2,
          (box.height - size.height) / 2,
        ) &
        size;
  }

  Offset? pageOffset(Offset local, Size box, {bool dragging = false}) {
    final fit = _fit(box);
    final page = viewport;
    if (fit == null || page == null) return null;
    if (!dragging && !fit.contains(local)) return null;
    return Offset(
      ((local.dx - fit.left) * page.width / fit.width).clamp(0, page.width),
      ((local.dy - fit.top) * page.height / fit.height).clamp(0, page.height),
    );
  }

  Offset? boxOffset(Offset at, Size box) {
    final fit = _fit(box);
    final page = viewport;
    if (fit == null || page == null) return null;
    return Offset(
      fit.left + at.dx * fit.width / page.width,
      fit.top + at.dy * fit.height / page.height,
    );
  }

  void _sendSize() {
    final box = _box;
    if (box == null || !fillsBox || !inControl) return;
    send({
      'type': 'resize',
      'width': box.width.round(),
      'height': box.height.round(),
    });
  }

  void _connect() {
    _retry?.cancel();
    _stop();
    if (_disposed) return;
    final connection = '$tab:${++_connections}';
    _connection = connection;
    _heard = false;
    _setup = null;
    _drawTimer?.cancel();
    _drawTimer = Timer(_drawWait, _notDrawing);
    _items = _session
        .browserView(
          connection,
          tab,
          width: _asked.width.round(),
          height: _asked.height.round(),
        )
        .listen(
          (item) => _item(connection, item),
          onError: (Object _) => _ended(connection, _heard ? 1006 : 0, ''),
          onDone: () => _ended(connection, 1006, ''),
        );
  }

  void _stop() {
    final items = _items;
    _items = null;
    _connection = null;
    if (items != null) unawaited(items.cancel());
  }

  void _notDrawing() {
    if (frame != null || problem != null) return;
    problem = const ServerNotDrawing();
    notifyListeners();
  }

  void _item(String connection, BridgeBrowserViewItem item) {
    if (connection != _connection) return;
    _heard = true;
    _refusals = 0;
    if (problem is ServerRefused || problem is ServerHostSetup) {
      problem = null;
      notifyListeners();
    }
    switch (item.kind) {
      case BridgeBrowserViewKind.frame:
        _attempt = 0;
        _drawTimer?.cancel();
        if (problem is ServerNotDrawing) {
          problem = null;
          notifyListeners();
        }
        _paint(item.frame);
      case BridgeBrowserViewKind.message:
        _message(item.message);
      case BridgeBrowserViewKind.closed:
        _ended(connection, item.code, item.message);
    }
  }

  void _paint(Uint8List jpeg) {
    if (_decoding) {
      _pending = jpeg;
      return;
    }
    _decoding = true;
    unawaited(
      _decode(jpeg)
          .then((image) {
            if (_disposed) {
              image.dispose();
              return;
            }
            frame?.dispose();
            frame = image;
            notifyListeners();
          })
          .catchError((Object _) {})
          .whenComplete(() {
            _decoding = false;
            final next = _pending;
            _pending = null;
            if (next != null && !_disposed) _paint(next);
          }),
    );
  }

  ServerHostSetup? _setup;

  void _message(String text) {
    final Object? json;
    try {
      json = jsonDecode(text);
    } on FormatException {
      return;
    }
    switch (json) {
      case {'type': 'hostSetup'}:
        _setup = ServerHostSetup.parse(text);
      case {
        'type': 'viewport',
        'width': final num width,
        'height': final num height,
      }:
        _attempt = 0;
        viewport = Size(width.toDouble(), height.toDouble());
      case {
        'type': 'control',
        'canOperate': final bool canOperate,
        'controller': final String who,
      }:
        final gained = !inControl && canOperate && who == 'you';
        control = ServerControl(canOperate, switch (who) {
          'you' => ServerController.you,
          'agent' => ServerController.agent,
          'another-viewer' => ServerController.anotherViewer,
          _ => ServerController.unclaimed,
        }, _dialog(json['dialog']));
        if (!inControl) selectMenu = null;
        if (gained) _sendSize();
      case {
        'type': 'pointer',
        'phase': final String phase,
        'x': final num x,
        'y': final num y,
        'sequence': final int sequence,
      }:
        pointer = ServerPointer(
          Offset(x.toDouble(), y.toDouble()),
          sequence,
          click: phase == 'click',
        );
      case {
        'type': 'selectMenu',
        'id': final String id,
        'options': final List<Object?> options,
        'selectedIndex': final int selected,
        'x': final num x,
        'y': final num y,
        'width': final num width,
        'height': final num height,
      }:
        selectMenu = ServerSelectMenu(
          id,
          [
            for (final option in options)
              if (option case {
                'label': final String label,
                'disabled': final bool disabled,
              })
                (label: label, disabled: disabled),
          ],
          selected,
          Rect.fromLTWH(
            x.toDouble(),
            y.toDouble(),
            width.toDouble(),
            height.toDouble(),
          ),
        );
      case {'type': 'clipboard', 'text': final String copied}:
        if (inControl) {
          unawaited(Clipboard.setData(ClipboardData(text: copied)));
        }
        return;
      case {'type': 'popup', 'tabId': final String popup}:
        if (!inControl || _pressed == null) return;
        _pressed?.cancel();
        _pressed = null;
        onPopup?.call(popup);
        return;
      case {
        'type': 'download',
        'id': final String id,
        'fileName': final String name,
      }:
        if (!inControl) return;
        downloads.add((id: id, name: name));
        if (downloads.length > _downloadsShown) downloads.removeAt(0);
      case {
        'type': 'fileChooser',
        'id': final String id,
        'multiple': final bool multiple,
        'accept': final String accept,
      }:
        chooser = (id: id, multiple: multiple, accept: accept);
      case {'type': 'fileChooserClosed', 'id': final String id}:
        if (chooser?.id != id) return;
        chooser = null;
      case {'type': 'selectMenuClosed', 'id': final String id}:
        if (selectMenu?.id != id) return;
        selectMenu = null;
      default:
        return;
    }
    notifyListeners();
  }

  ServerDialog? _dialog(Object? json) => switch (json) {
    {'type': final String type, 'message': final String message} => (
      type: type,
      message: message,
      defaultValue: switch (json['defaultValue']) {
        final String value => value,
        _ => '',
      },
      challenge: switch (json['authChallengeId']) {
        final String id => id,
        _ => null,
      },
    ),
    _ => null,
  };

  void _ended(String connection, int code, String reason) {
    if (connection != _connection || _disposed) return;
    _stop();
    control = null;
    selectMenu = null;
    chooser = null;
    _drawTimer?.cancel();
    switch (code) {
      case 4404:
        problem = const ServerGone();
      case 4503:
        problem = _setup ?? ServerHostSetup.parse(reason);
      case 1008 || 4401:
        problem = const ServerRefused();
      case 0:
        if (++_refusals >= 3) {
          problem = const ServerRefused();
        } else {
          _retry = Timer(Duration(seconds: 2 * _refusals), _connect);
        }
      default:
        final wait = math.min(500 * math.pow(2, _attempt++).toInt(), 10000);
        _retry = Timer(Duration(milliseconds: wait), _connect);
    }
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _retry?.cancel();
    _settleTimer?.cancel();
    _drawTimer?.cancel();
    _pressed?.cancel();
    _stop();
    frame?.dispose();
    super.dispose();
  }
}
