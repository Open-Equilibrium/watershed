import 'dart:async';
import 'dart:typed_data';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../rust/api/session.dart';
import 'browser_address.dart';
import 'browser_failure.dart';
import 'browser_pick.dart';
import 'browser_profiles.dart';
import 'browser_viewport.dart';

const browserZoomLevels = <double>[
  0.25,
  0.33,
  0.5,
  0.67,
  0.75,
  0.8,
  0.9,
  1.0,
  1.1,
  1.25,
  1.5,
  1.75,
  2.0,
  2.5,
  3.0,
  4.0,
  5.0,
];

double zoomStep(double zoom, int by) {
  if (by == 0) return 1.0;
  final index = browserZoomLevels.lastIndexWhere(
    (level) => level <= zoom + 0.001,
  );
  return browserZoomLevels[math.max(
    0,
    math.min(index + by, browserZoomLevels.length - 1),
  )];
}

typedef BrowserReach = ({int? port})?;

Map<String, Object?>? reachToJson(BrowserReach reach) =>
    reach == null ? null : {'port': ?reach.port};

BrowserReach reachFromJson(Object? told) => switch (told) {
  {'port': final int port} => (port: port),
  Map() => (port: null),
  _ => null,
};

class BrowserStatus {
  const BrowserStatus({
    this.url,
    this.wished,
    this.loading = false,
    this.canGoBack = false,
    this.canGoForward = false,
    this.title,
    this.failure,
    this.reach,
    this.wishedReach,
  });

  final Uri? url;
  final Uri? wished;
  final bool loading;
  final bool canGoBack;
  final bool canGoForward;
  final String? title;
  final BrowserFailure? failure;
  final BrowserReach reach;
  final BrowserReach wishedReach;

  Uri? get address => wished ?? url;

  BrowserReach get addressReach => wished == null ? reach : wishedReach;

  BrowserReach reachBroughtTo(Uri url) =>
      reach == null ? null : (port: loopbackPortOf(url));

  BrowserStatus wishing(Uri wished) => BrowserStatus(
    url: url,
    wished: wished,
    canGoBack: canGoBack,
    canGoForward: canGoForward,
    title: title,
    reach: reach,
    wishedReach: reachBroughtTo(wished),
  );
}

enum BrowserShortcut { zoomIn, zoomOut, resetZoom, find, reload, address }

const _shortcutMessageMax = 16;

BrowserShortcut? browserShortcutOf(String message) {
  if (message.length > _shortcutMessageMax) return null;
  return switch (message) {
    'zoom-in' => BrowserShortcut.zoomIn,
    'zoom-out' => BrowserShortcut.zoomOut,
    'reset-zoom' => BrowserShortcut.resetZoom,
    'find' => BrowserShortcut.find,
    'reload' => BrowserShortcut.reload,
    'address' => BrowserShortcut.address,
    _ => null,
  };
}

class BrowserFind {
  const BrowserFind({this.active = 0, this.matches = 0});

  final int active;
  final int matches;
}

BrowserFind browserFindOf(String result) {
  final Object? decoded;
  try {
    decoded = jsonDecode(result);
  } on FormatException {
    return const BrowserFind();
  }
  return switch (decoded) {
    [final int active, final int matches] when active >= 0 && matches >= 0 =>
      BrowserFind(active: active, matches: matches),
    _ => const BrowserFind(),
  };
}

enum BrowserFindStep {
  fresh(0),
  next(1),
  previous(-1);

  const BrowserFindStep(this.delta);

  final int delta;
}

typedef BrowserReport = void Function(BrowserStatus status, {bool finished});

typedef BrowserPickPalette = ({Color accent, Color onAccent});

typedef BrowserMemo = ({
  Uri? url,
  double zoom,
  DeviceViewport? viewport,
  BrowserAppearance appearance,
  bool muted,
  String profile,
  BrowserReach reach,
});

enum BrowserAppearance {
  system('System'),
  light('Light'),
  dark('Dark');

  const BrowserAppearance(this.label);

  final String label;
}

typedef BrowserEngineFactory = BrowserEngine Function(
  BrowserReport report,
  String profile,
);

typedef BrowserPopupEngine = BrowserEngine Function(BrowserReport report);

const _offersShown = 3;

sealed class BrowserRequest {
  const BrowserRequest();
}

enum BrowserPlace { window, tab }

class BrowserPopup extends BrowserRequest {
  BrowserPopup({
    required this.url,
    required this.asking,
    required this.window,
    required this.engine,
    this.relayPort,
  });

  final Uri? url;
  final Uri? asking;
  final bool window;
  final BrowserPopupEngine engine;
  final int? relayPort;
  BrowserPlace? place;
  var remote = false;
}

class BrowserRefused extends BrowserRequest {
  const BrowserRefused(this.url);

  final Uri url;
}

class BrowserLeft extends BrowserRequest {
  const BrowserLeft();
}

enum BrowserDialogKind { alert, confirm, prompt, leave }

typedef BrowserDialogAnswer = ({
  bool accept,
  String text,
  bool silence,
  bool taken,
});

class BrowserDialog extends BrowserRequest {
  BrowserDialog({
    required this.kind,
    required this.host,
    required this.text,
    this.filled = '',
    this.again = false,
    this.silence = false,
    this.focused = false,
  });

  final BrowserDialogKind kind;
  final String host;
  final String text;
  String filled;
  final bool again;
  bool silence;
  final bool focused;
  final _answer = Completer<BrowserDialogAnswer>.sync();

  Future<BrowserDialogAnswer> get answered => _answer.future;

  void answer({required bool accept, bool taken = false}) {
    if (_answer.isCompleted) return;
    _answer.complete((
      accept: accept,
      text: filled,
      silence: silence,
      taken: taken,
    ));
  }
}

class BrowserOffer extends BrowserRequest {
  const BrowserOffer(this.url, this.name);

  final Uri url;
  final String name;
}

sealed class BrowserDownloadEnd {
  const BrowserDownloadEnd();
}

abstract final class BrowserDownloads {
  static final _ended = StreamController<BrowserDownloadEnd>.broadcast();

  static Stream<BrowserDownloadEnd> get ended => _ended.stream;

  static void end(BrowserDownloadEnd download) => _ended.add(download);
}

class BrowserSaved extends BrowserDownloadEnd {
  const BrowserSaved(this.path);

  final String path;
}

class BrowserSaveFailed extends BrowserDownloadEnd {
  const BrowserSaveFailed(this.name, this.reason);

  final String name;
  final String reason;
}

abstract interface class BrowserEngine {
  Widget get view;

  Stream<BrowserRequest> get requests;

  int get windows;

  Future<void> download(Uri url);

  Future<void> focus();

  Future<void> load(Uri url, {required bool person});

  Future<void> limit(BrowserReach reach);

  Future<void> reload();

  Future<void> reloadFromOrigin();

  Future<void> stop();

  Future<void> back();

  Future<void> forward();

  Future<void> zoom(double factor);

  Future<void> layout(double? width);

  Future<BrowserFind> find(String query, BrowserFindStep step);

  Future<void> clearFind();

  Future<void> clearCache();

  Future<void> clearCookies();

  Future<bool> inspect();

  Stream<String> get pageMessages;

  Future<void> startPick(BrowserPickPalette palette);

  Future<void> stopPick();

  Future<void> pickTool(BrowserPickTool tool);

  Future<void> pickStyle(String property, String value);

  Future<void> appearance(BrowserAppearance appearance);

  Future<void> mute({required bool on});

  Stream<bool> get audible;

  Future<Uint8List> snapshot([Rect? crop]);

  Stream<String> get pickMessages;

  Future<void> separate({required bool open, String? title});

  Stream<void> get separateClosed;

  void dispose();
}

class BrowserPage extends ChangeNotifier {
  BrowserPage(
    BrowserEngineFactory create, {
    this._zoom = 1,
    this._viewport,
    this.profile = 'default',
    BrowserAppearance appearance = BrowserAppearance.system,
  }) {
    _engine = create(_report, profile);
    if (appearance != _appearance) unawaited(setAppearance(appearance));
    _sounds = _engine.audible.listen(_sounded);
    _picks = _engine.pickMessages.listen(_pickMessage);
    _separateClosed = _engine.separateClosed.listen((_) => _leftWindow());
    _asked = _engine.requests.listen(_request);
  }

  final String profile;
  late final BrowserEngine _engine;
  late final StreamSubscription<String> _picks;
  late final StreamSubscription<void> _separateClosed;
  late final StreamSubscription<bool> _sounds;
  late final StreamSubscription<BrowserRequest> _asked;
  final _requests = StreamController<BrowserRequest>.broadcast(sync: true);
  final _offers = <BrowserOffer>[];
  BrowserDialog? _dialog;
  var _separate = false;
  final _annotations = StreamController<BrowserPickSubmitted>.broadcast();
  final _failures = StreamController<String>.broadcast();
  BrowserStatus _status = const BrowserStatus();
  double _zoom;
  var _query = '';
  BrowserFind? _found;
  DeviceViewport? _viewport;
  var _appearance = BrowserAppearance.system;
  var _muted = false;
  var _silenced = false;
  var _audible = false;
  var _picking = false;
  var _capturingPick = false;
  var _pickRun = 0;
  var _shots = 0;
  BrowserPickSelection? _selection;
  Uri? _unloaded;
  int? _relayPort;
  var _disposed = false;

  BrowserStatus get status => _status;

  bool get incognito => profile == BrowserProfile.incognito.id;

  bool get picking => _picking;

  bool get separate => _separate;

  bool get capturingPick => _capturingPick;

  List<BridgePreviewElement> get pickedElements =>
      _selection?.elements ?? const [];

  BrowserPickTargets get pickTargets =>
      _selection?.targets ?? (elements: 0, regions: 0, strokes: 0);

  Map<String, String> get pickStyle => _selection?.style ?? const {};

  BrowserPickTool get pickTool => _selection?.tool ?? BrowserPickTool.select;

  Stream<BrowserRequest> get requests => _requests.stream;

  int get windows => _engine.windows;

  List<BrowserOffer> get offers => List.unmodifiable(_offers);

  BrowserDialog? get dialog => _dialog;

  void _ask(BrowserDialog dialog) {
    _dialog?.answer(accept: false);
    _dialog = dialog;
    unawaited(
      dialog.answered.then((_) {
        if (_disposed || !identical(dialog, _dialog)) return;
        _dialog = null;
        notifyListeners();
      }),
    );
    notifyListeners();
  }

  void _request(BrowserRequest request) {
    if (_disposed) return;
    if (request is BrowserDialog) return _ask(request);
    if (request is! BrowserOffer) {
      _requests.add(request);
      return;
    }
    _offers.add(request);
    if (_offers.length > _offersShown) _offers.removeAt(0);
    notifyListeners();
  }

  void drop(BrowserOffer offer) {
    if (_offers.remove(offer)) notifyListeners();
  }

  Future<void> save(BrowserOffer offer) {
    drop(offer);
    return _call('download ${offer.name}', () => _engine.download(offer.url));
  }

  Future<void> focus() async {
    if (_disposed || _separate || target == null) return;
    await _call('focus the page', _engine.focus);
  }

  Stream<BrowserPickSubmitted> get annotations => _annotations.stream;

  BrowserMemo get memo => (
    url: target,
    zoom: _zoom,
    viewport: _viewport,
    appearance: _appearance,
    muted: _muted,
    profile: profile,
    reach: _status.addressReach,
  );

  BrowserAppearance get appearance => _appearance;

  bool get muted => _muted;

  bool get audible => _audible;

  void _sounded(bool audible) {
    if (_disposed || audible == _audible) return;
    _audible = audible;
    notifyListeners();
  }

  Future<void> setMuted(bool muted) async {
    if (_disposed || muted == _muted) return;
    _muted = muted;
    notifyListeners();
    final done = await _call(
      muted ? 'mute the tab' : 'unmute the tab',
      () => _engine.mute(on: muted),
    );
    if (done) {
      _silenced = muted;
    } else if (!_disposed && _muted != _silenced) {
      _muted = _silenced;
      notifyListeners();
    }
  }

  Uri? get unloadedUrl => _unloaded;

  bool get opening =>
      _unloaded == null &&
      _status.url != null &&
      _status.wished != null &&
      _status.failure == null;

  Uri? get target => _unloaded ?? _status.address;

  Uri? get covered => _unloaded != null || _status.failure != null
      ? target
      : _status.url ?? _status.wished;

  bool mayRelay(Uri url) => _relayPort == url.port;

  void allowRelay(Uri? url) {
    if (_disposed) return;
    _relayPort = loopbackPortOf(url);
    notifyListeners();
  }

  void openFor(BrowserPopup popup, BrowserPage opener) {
    final BrowserPopup(:relayPort) = popup;
    final BrowserReach reach = popup.remote ? (port: relayPort) : null;
    _status = BrowserStatus(
      url: Uri.parse('about:blank'),
      wished: popup.url,
      reach: reach,
      wishedReach: reach,
    );
    _unloaded = popup.url;
    _relayPort = opener._relayPort == relayPort ? relayPort : null;
    notifyListeners();
  }

  void wish(Uri url) {
    if (_disposed) return;
    _status = _status.wishing(url);
    notifyListeners();
  }

  void openWhenShown(Uri url, {required bool mayRelay, BrowserReach reach}) {
    _limit(url, reach);
    _unloaded = url;
    _relayPort = mayRelay ? loopbackPortOf(url) : null;
    notifyListeners();
  }

  void restore(BrowserMemo memo) {
    _zoom = memo.zoom;
    _viewport = memo.viewport;
    if (memo.appearance != _appearance) {
      unawaited(setAppearance(memo.appearance));
    }
    if (memo.muted) unawaited(setMuted(true));
    _limit(memo.url, memo.reach);
    _unloaded = memo.url;
  }

  void _limit(Uri? wished, BrowserReach reach) {
    _status = BrowserStatus(wished: wished, reach: reach, wishedReach: reach);
    if (reach != null) {
      unawaited(_call('open the page', () => _engine.limit(reach)));
    }
  }

  Stream<String> get failures => _failures.stream;

  double get zoom => _zoom;

  BrowserFind? get found => _found;

  DeviceViewport? get viewport => _viewport;

  Stream<BrowserShortcut> get shortcuts => _engine.pageMessages
      .map(browserShortcutOf)
      .where((shortcut) => shortcut != null)
      .cast<BrowserShortcut>();

  Widget get view => _engine.view;

  Future<void> load(Uri url, {required bool person}) {
    _unloaded = null;
    _report(
      BrowserStatus(
        url: _status.url,
        wished: person || _status.url == null ? url : null,
        loading: true,
        canGoBack: _status.canGoBack,
        canGoForward: _status.canGoForward,
        reach: _status.reach,
        wishedReach: person
            ? _status.reachBroughtTo(url)
            : _status.addressReach,
      ),
    );
    return _call('load the page', () => _engine.load(url, person: person));
  }

  Future<void> reload() => _call('reload the page', _engine.reload);

  Future<void> hardReload() =>
      _call('reload the page', _engine.reloadFromOrigin);

  Future<void> setAppearance(BrowserAppearance appearance) async {
    _appearance = appearance;
    notifyListeners();
    await _call('set the appearance', () => _engine.appearance(appearance));
  }

  Future<Uint8List?> capture() async {
    try {
      return await _engine.snapshot();
    } on Object catch (error) {
      if (!_failures.isClosed) {
        _failures.add('Could not capture a screenshot: $error');
      }
      return null;
    }
  }

  Future<void> clearCache() => _call('clear the cache', _engine.clearCache);

  Future<void> clearCookies() =>
      _call('clear the cookies', _engine.clearCookies);

  Future<bool?> inspect() async {
    bool? opened;
    await _call('open DevTools', () async => opened = await _engine.inspect());
    return opened;
  }

  Future<void> stop() => _call('stop the load', _engine.stop);

  Future<void> back() => _call('go back', _engine.back);

  Future<void> forward() => _call('go forward', _engine.forward);

  Future<void> zoomIn() => _zoomTo(zoomStep(_zoom, 1));

  Future<void> zoomOut() => _zoomTo(zoomStep(_zoom, -1));

  Future<void> resetZoom() => _zoomTo(1.0);

  Future<void> _zoomTo(double factor) async {
    if (_disposed || factor == _zoom) return;
    _zoom = factor;
    notifyListeners();
    if (_picking) unawaited(cancelPick());
    if (target == null) return;
    await _call('zoom the page', () => _engine.zoom(factor));
  }

  double? _layoutWidth;
  Size? _shownAt;

  Size get layoutSize => switch (_viewport) {
    final viewport? => Size(viewport.width * _zoom, viewport.height * _zoom),
    null => _shownAt ?? const Size(1280, 800),
  };

  void shownAt(Size size) => _shownAt = size;

  void layOut(double? width) {
    if (_disposed || width == _layoutWidth) return;
    _layoutWidth = width;
    unawaited(_call('scale the page', () => _engine.layout(width)));
  }

  void setViewport(DeviceViewport? viewport) {
    if (_disposed || viewport == _viewport) return;
    _viewport = viewport;
    notifyListeners();
  }

  Future<void> openSeparate() async {
    if (_disposed || _separate || target == null) return;
    if (_picking) unawaited(cancelPick());
    _separate = true;
    notifyListeners();
    await SchedulerBinding.instance.endOfFrame;
    if (_disposed || !_separate) return;
    final title = _status.title;
    final opened = await _call(
      'open the separate preview window',
      () => _engine.separate(open: true, title: title),
    );
    if (!opened) _leftWindow();
  }

  Future<void> closeSeparate() async {
    if (_disposed || !_separate) return;
    await _call(
      'close the separate preview window',
      () => _engine.separate(open: false),
    );
    _leftWindow();
  }

  void _leftWindow() {
    if (_disposed || !_separate) return;
    _separate = false;
    notifyListeners();
  }

  Future<void> startPick(BrowserPickPalette palette) async {
    if (_disposed || _picking || _separate || _status.url == null) return;
    _picking = true;
    _pickRun++;
    notifyListeners();
    await _call(
      'start annotating',
      () => _engine.startPick(palette),
      onFailure: _endPick,
    );
  }

  Future<void> cancelPick() async {
    if (_disposed || !_picking) return;
    _endPick();
    await _call('end annotating', _engine.stopPick);
  }

  Future<void> setPickTool(BrowserPickTool tool) async {
    if (_disposed || !_picking) return;
    await _call('choose the annotation tool', () => _engine.pickTool(tool));
  }

  Future<void> setPickStyle(String property, String value) async {
    if (_disposed || !_picking) return;
    await _call('change the style', () => _engine.pickStyle(property, value));
  }

  Future<void> submitPick({required String comment, required bool send}) async {
    final url = _status.url;
    final selection = _selection;
    final bounds = selection?.bounds;
    if (_disposed ||
        !_picking ||
        _capturingPick ||
        url == null ||
        selection == null ||
        bounds == null ||
        comment.length > browserCommentMax) {
      return;
    }
    _capturingPick = true;
    final run = _pickRun;
    notifyListeners();
    Uint8List? shot;
    try {
      shot = await _engine.snapshot(bounds);
    } on Object {
      shot = null;
    }
    if (_disposed || run != _pickRun) return;
    _capturingPick = false;
    if (!_picking) {
      notifyListeners();
      return;
    }
    if (shot == null) {
      _failures.add(
        'Could not capture the picked element. '
        'The annotation was kept without the screenshot.',
      );
    }
    final annotation = BridgePreviewAnnotation(
      pageUrl: url.toString(),
      pageTitle: selection.pageTitle,
      comment: comment.trim(),
      elements: selection.elements,
      regionCount: selection.regions.length,
      strokeCount: selection.strokes.length,
      screenshot: shot == null ? null : _shotName(),
      styleChanges: selection.styleChanges,
    );
    _endPick();
    unawaited(_call('end annotating', _engine.stopPick));
    _annotations.add(
      BrowserPickSubmitted(
        annotation: annotation,
        send: send,
        screenshot: shot,
      ),
    );
  }

  String _shotName() =>
      'preview-annotation-${DateTime.now().microsecondsSinceEpoch.toRadixString(36)}${(_shots++).toRadixString(36)}.png';

  void _endPick() {
    if (_disposed) return;
    _picking = false;
    _capturingPick = false;
    _selection = null;
    notifyListeners();
  }

  void _pickMessage(String message) {
    if (_disposed || !_picking) return;
    switch (parseBrowserPick(message)) {
      case BrowserPickCancelled():
        _endPick();
      case final BrowserPickSelection selection:
        _selection = selection;
        notifyListeners();
      case null:
    }
  }

  Future<void> search(String query) {
    _query = query;
    return query.isEmpty ? closeFind() : _find(BrowserFindStep.fresh);
  }

  Future<void> stepFind({required bool forward}) =>
      _find(forward ? BrowserFindStep.next : BrowserFindStep.previous);

  Future<void> closeFind() async {
    if (_disposed) return;
    _query = '';
    _found = null;
    notifyListeners();
    await _call('end the find', _engine.clearFind);
  }

  Future<void> _find(BrowserFindStep step) async {
    final query = _query;
    if (_disposed || query.isEmpty) return;
    BrowserFind? found;
    await _call('find on the page', () async {
      found = await _engine.find(query, step);
    });
    if (_disposed || query != _query) return;
    _found = found;
    notifyListeners();
  }

  void _report(BrowserStatus status, {bool finished = false}) {
    if (_disposed) return;
    if (status.loading) {
      _picking = false;
      _selection = null;
    }
    final waits = status.wished == null && status.url == null;
    _status = BrowserStatus(
      url: status.url,
      wished: waits ? _status.address : status.wished,
      loading: status.loading,
      canGoBack: status.canGoBack,
      canGoForward: status.canGoForward,
      title: status.title,
      failure: status.failure,
      reach: status.reach,
      wishedReach: waits ? _status.addressReach : status.wishedReach,
    );
    notifyListeners();
    if (finished) {
      unawaited(_call('zoom the page', () => _engine.zoom(_zoom)));
      if (_query.isNotEmpty) unawaited(_find(BrowserFindStep.fresh));
    }
  }

  Future<bool> _call(
    String what,
    Future<void> Function() action, {
    void Function()? onFailure,
  }) async {
    try {
      await action();
      return true;
    } on Object catch (error) {
      if (!_failures.isClosed) _failures.add('Could not $what: $error');
      onFailure?.call();
      return false;
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _dialog?.answer(accept: false);
    if (_separate) {
      unawaited(_engine.separate(open: false).catchError((Object _) {}));
    }
    unawaited(_separateClosed.cancel());
    unawaited(_asked.cancel());
    unawaited(_sounds.cancel());
    unawaited(_requests.close());
    unawaited(_picks.cancel());
    unawaited(_annotations.close());
    unawaited(_failures.close());
    _engine.dispose();
    super.dispose();
  }
}
