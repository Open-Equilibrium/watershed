import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../rust/api/browser.dart';
import 'browser_engine.dart';
import 'browser_failure.dart';
import 'browser_pick.dart';
import 'browser_pick_script.dart';
import 'browser_profiles.dart';
import 'keep_download.dart';

BrowserEngine webKitBrowserEngine(BrowserReport report, String profile) =>
    WebKitBrowserEngine(report, profile);

const _findScript = r'''(function (query, step) {
  var state = window.__liquidFind;
  if (!state || state.query !== query || step === 0) {
    state = window.__liquidFind = { query: query, ranges: [], index: 0 };
    if (query) {
      var pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi');
      var walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
      for (var node = walker.nextNode(); node; node = walker.nextNode()) {
        if (node.parentNode && /^(SCRIPT|STYLE)$/.test(node.parentNode.nodeName)) continue;
        for (var match = pattern.exec(node.data); match; match = pattern.exec(node.data)) {
          var range = document.createRange();
          range.setStart(node, match.index);
          range.setEnd(node, match.index + match[0].length);
          state.ranges.push(range);
        }
      }
    }
  } else if (state.ranges.length) {
    state.index = (state.index + step + state.ranges.length) % state.ranges.length;
  }
  var total = state.ranges.length;
  if (total) {
    var selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(state.ranges[state.index]);
    var element = state.ranges[state.index].startContainer.parentElement;
    if (element) element.scrollIntoView({ block: 'center' });
  }
  return JSON.stringify([total ? state.index + 1 : 0, total]);
})''';

const _clearFindScript = r'''(function () {
  window.__liquidFind = null;
  window.getSelection().removeAllRanges();
})()''';

const shortcutScript = r'''(function () {
  if (window.__liquidShortcuts) return;
  window.__liquidShortcuts = true;
  window.addEventListener('keydown', function (event) {
    if (!event.isTrusted || event.defaultPrevented || event.repeat || !event.metaKey || event.ctrlKey || event.altKey) return;
    var message = null;
    if (event.key === '=' || event.key === '+') message = 'zoom-in';
    else if (event.key === '-' && !event.shiftKey) message = 'zoom-out';
    else if (event.key === '0' && !event.shiftKey) message = 'reset-zoom';
    else if (event.key === 'f' && !event.shiftKey) message = 'find';
    else if (event.key === 'r' && !event.shiftKey) message = 'reload';
    else if (event.key === 'l' && !event.shiftKey) message = 'address';
    if (!message) return;
    event.preventDefault();
    webkit.messageHandlers.keys.postMessage(message);
  });
})()''';

class WebKitBrowserEngine._(
  final BrowserReport _report,
  final int _id, {
  final String? _opened,
  String? profile,
}) implements BrowserEngine {
  WebKitBrowserEngine(BrowserReport report, String profile)
    : this._(report, _next++, profile: profile);

  this {
    _native.setMethodCallHandler(_fromNative);
    _engines[_id] = this;
    _ready = profile == null
        ? null
        : (_call<void>('open', {'profile': profile})..ignore());
  }

  static const _native = MethodChannel('liquid/browser');
  static final _engines = <int, WebKitBrowserEngine>{};
  static var _next = 1;

  late final Future<void>? _ready;
  final _requests = StreamController<BrowserRequest>.broadcast(sync: true);
  final _pageMessages = StreamController<String>.broadcast();
  final _pickMessages = StreamController<String>.broadcast();
  final _separateClosed = StreamController<void>.broadcast();
  final _audible = StreamController<bool>.broadcast();
  BrowserFailure? _failure;

  Future<T?> _call<T>(String method, [Map<String, Object?> args = const {}]) =>
      _native.invokeMethod<T>(method, {'id': _id, ...args});

  Future<Object?> _run(String script) =>
      _call<Object>('run', {'script': script});

  @override
  Widget get view => AppKitView(
    key: ObjectKey(this),
    viewType: 'liquid/browser',
    creationParams: _id,
    creationParamsCodec: const StandardMessageCodec(),
  );

  @override
  Future<void> load(
    Uri url, {
    required bool person,
    bool guessed = false,
  }) async {
    if (_ready case final ready?) await ready;
    await _call<void>('load', {
      'url': switch (_opened) {
        final opened? when Uri.parse(opened) == url => opened,
        _ => '$url',
      },
      'person': person,
      if (guessed) 'guessed': true,
    });
  }

  @override
  Future<void> limit(BrowserReach reach) async {
    if (_ready case final ready?) await ready;
    await _call<void>('limit', {'reach': reachToJson(reach)});
  }

  @override
  Stream<BrowserRequest> get requests => _requests.stream;

  @override
  var windows = 0;

  @override
  Future<void> download(Uri url) => _call('download', {'url': '$url'});

  @override
  Future<void> focus() => _call('focus');

  Map<String, Object?>? _placeOf(Map<Object?, Object?> asked) {
    if (asked case {'view': final int view, 'window': final bool window}) {
      final url = asked['url'] as String?;
      final popup = BrowserPopup(
        url: url == null ? null : Uri.parse(url),
        asking: Uri.tryParse('${asked['asking'] ?? ''}'),
        window: window,
        relayPort: asked['relay'] as int?,
        engine: (report) => WebKitBrowserEngine._(report, view, opened: url),
      );
      _requests.add(popup);
      if (popup.place == .window) windows++;
      return switch (popup.place) {
        final place? => {'place': place.name, 'remote': popup.remote},
        null => null,
      };
    }
    return null;
  }

  BrowserDialog? _dialog;

  Future<Map<String, Object?>?> _answerOf(Map<Object?, Object?> asked) async {
    if (asked case {
      'kind': final String kind,
      'host': final String host,
      'text': final String text,
      'filled': final String filled,
      'again': final bool again,
      'silence': final bool silence,
      'focused': final bool focused,
    }) {
      final dialog = _dialog = BrowserDialog(
        kind: .values.byName(kind),
        host: host,
        text: text,
        filled: filled,
        again: again,
        silence: silence,
        focused: focused,
        title: asked['title'] as String?,
        action: asked['action'] as String?,
        url: switch (asked['url']) {
          final String url => Uri.tryParse(url),
          _ => null,
        },
      );
      _requests.add(dialog);
      final answer = await dialog.answered;
      return {
        'accept': answer.accept,
        'text': answer.text,
        'silence': answer.silence,
        'taken': answer.taken,
      };
    }
    return null;
  }

  static Future<void> _asked(Map<Object?, Object?> asked) async {
    if (await _endOf(asked) case final end?) return BrowserDownloads.end(end);
    final request = _requestOf(asked);
    final engine = _engines[asked['id']];
    if (request == null || engine == null || engine._requests.isClosed) return;
    engine._requests.add(request);
  }

  static BrowserRequest? _requestOf(Map<Object?, Object?> asked) {
    switch (asked) {
      case {
        'kind': 'offer',
        'url': final String url,
        'name': final String name,
      }:
        return BrowserOffer(Uri.parse(url), browserDownloadName(name: name));
      case {'kind': 'loopback', 'url': final String url}:
        return BrowserRefused(Uri.parse(url));
      default:
        return null;
    }
  }

  static Future<BrowserDownloadEnd?> _endOf(Map<Object?, Object?> asked) async {
    switch (asked) {
      case {
        'kind': 'failed',
        'name': final String name,
        'message': final String message,
      }:
        return BrowserSaveFailed(browserDownloadName(name: name), message);
      case {
        'kind': 'downloaded',
        'file': final String file,
        'name': final String name,
      }:
        return keepDownload(file, browserDownloadName(name: name));
      default:
        return null;
    }
  }

  @override
  Future<void> reload() => _call('reload');

  @override
  Future<void> reloadFromOrigin() => _call('reloadFromOrigin');

  @override
  Future<void> stop() => _call('stop');

  @override
  Future<void> back() => _call('back');

  @override
  Future<void> forward() => _call('forward');

  @override
  Future<void> zoom(double factor) => _call('zoom', {'factor': factor});

  @override
  Future<void> layout(double? width) => _call('layout', {'width': width});

  @override
  Future<BrowserFind> find(String query, BrowserFindStep step) async =>
      browserFindOf(
        '${await _run('($_findScript)(${jsonEncode(query)}, ${step.delta})')}',
      );

  @override
  Future<void> clearFind() => _run(_clearFindScript);

  @override
  Future<void> clearCache() => _call('clear', {'what': 'cache'});

  @override
  Future<void> clearCookies() => _call('clear', {'what': 'cookies'});

  @override
  Future<bool> inspect() async => await _call<bool>('inspect') ?? false;

  @override
  Stream<String> get pageMessages => _pageMessages.stream;

  @override
  Future<void> startPick(BrowserPickPalette palette) =>
      _run('($pickScript)(${jsonEncode(_css(palette))})');

  @override
  Future<void> stopPick() => _run(stopPickScript);

  @override
  Future<void> pickStyle(String property, String value) =>
      _run(pickStyleScript(property, value));

  @override
  Future<void> pickTool(BrowserPickTool tool) => _run(pickToolScript(tool));

  @override
  Stream<String> get pickMessages => _pickMessages.stream;

  @override
  Future<void> appearance(BrowserAppearance appearance) =>
      _call('appearance', {'scheme': appearance.name});

  @override
  Stream<bool> get audible => _audible.stream;

  @override
  Future<void> mute({required bool on}) => _call('mute', {'on': on});

  @override
  Future<Uint8List> snapshot([Rect? crop]) async {
    final png = await _call<Uint8List>('snapshot', {
      if (crop != null) 'rect': [crop.left, crop.top, crop.width, crop.height],
    });
    if (png == null) throw StateError('WebKit returned no picture.');
    return png;
  }

  @override
  Stream<void> get separateClosed => _separateClosed.stream;

  @override
  Future<void> separate({required bool open, String? title}) =>
      _call('separate', {'open': open, 'title': ?title});

  static Future<Object?> _fromNative(MethodCall call) async {
    if (call.arguments case final Map<Object?, Object?> told) {
      if (call.method == 'request') {
        await _asked(told);
        return null;
      }
      if (call.method == 'allowed') {
        if (told case {
          'profile': final String profile,
          'host': final String host,
        }) {
          BrowserProfileData.allow((profile: profile, host: host));
        }
        return null;
      }
      final engine = _engines[told['id']];
      if (engine == null || engine._requests.isClosed) return null;
      switch (call.method) {
        case 'status':
          engine._told(told);
        case 'message':
          if (told case {
            'channel': final String channel,
            'text': final String text,
          }) {
            (channel == 'pick' ? engine._pickMessages : engine._pageMessages)
                .add(text);
          }
        case 'audible':
          engine._audible.add(told['on'] == true);
        case 'separateClosed':
          engine._separateClosed.add(null);
        case 'popup':
          return engine._placeOf(told);
        case 'dialog':
          return engine._answerOf(told);
        case 'dialogEnded':
          engine._dialog?.answer(accept: false, taken: true);
        case 'windowClosed':
          engine.windows--;
        case 'closed':
          engine._requests.add(const BrowserLeft());
      }
    }
    return null;
  }

  void _told(Map<Object?, Object?> told) {
    final loading = told['loading'] == true;
    final finished = told['finished'] == true;
    final code = told['code'];
    if (loading) _failure = null;
    if (code is int) _failure = browserFailureOf(code, '${told['reason']}');
    if (_failure != null && code == null) return;
    if (finished && _failure == null) {
      _run(shortcutScript).ignore();
    }
    final url = told['url'];
    final (wished, wishedReach) = switch (_failure) {
      null => (told['wished'], told['wishedReach']),
      _ when told['failed'] == null => (url, told['reach']),
      _ => (told['failed'], told['failedReach']),
    };
    final title = told['title'];
    _report(
      BrowserStatus(
        url: url is String ? Uri.tryParse(url) : null,
        wished: wished is String ? Uri.tryParse(wished) : null,
        loading: loading,
        canGoBack: told['back'] == true,
        canGoForward: told['forward'] == true,
        title:
            !loading && _failure == null && title is String && title.isNotEmpty
            ? title
            : null,
        failure: _failure,
        reach: reachFromJson(told['reach']),
        wishedReach: reachFromJson(wishedReach),
      ),
      finished: finished,
    );
  }

  @override
  void dispose() {
    _engines.remove(_id);
    _dialog?.answer(accept: false);
    _call<void>('close').ignore();
    unawaited(_requests.close());
    unawaited(_pageMessages.close());
    unawaited(_pickMessages.close());
    unawaited(_separateClosed.close());
    unawaited(_audible.close());
  }

  static Map<String, String> _css(BrowserPickPalette palette) => {
    'accent': _rgba(palette.accent),
    'onAccent': _rgba(palette.onAccent),
  };

  static String _rgba(Color color) =>
      'rgba(${(color.r * 255).round()}, ${(color.g * 255).round()}, '
      '${(color.b * 255).round()}, ${color.a.toStringAsFixed(3)})';
}
