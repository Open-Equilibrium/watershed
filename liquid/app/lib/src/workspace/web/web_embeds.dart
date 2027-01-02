import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../random_hex.dart';
import '../../text.dart';
import '../../rust/third_party/liquid_core.dart';
import '../../rust/api/workspace.dart';
import '../follow.dart';
import '../section/section_links.dart';
import '../windowed_list.dart';
import '../workspace_state.dart';
import 'web_engine.dart';
import 'web_questions.dart';
import 'web_reach.dart';

const _most = 3;
const _storePrefix = '6C697175-6964-7765';

class WebEmbed(
  final String page,
  var String _block,
  final String? _paragraph,
  var String name,
  var Uri address,
) extends ChangeNotifier {
  FollowedSources? _place;
  bool _mine = false;
  Uri? asks;
  int? id;
  Uri? at;
  bool open = false;
  bool back = false;
  bool refused = false;
  Uri? _asked;
  Uri? _upgraded;
  final _public = <String>{};
  String? note;
  String? elsewhere;
  final _questions = WebQuestions();
  final focus = FocusNode(debugLabel: 'Web embed');

  bool get kept => _paragraph == null;

  Uri get shown => asks ?? at ?? _asked ?? address;

  Future<bool> _inside(Uri? page) async =>
      page != null &&
      !_public.contains(page.host) &&
      await reachOf(page.host) == .own;

  void _tell(void Function() change) {
    change();
    notifyListeners();
  }
}

class WebEmbeds(final WorkspaceState _state) extends ChangeNotifier {
  static final _running = <int, (WebEmbeds, WebEmbed)>{};
  static var _last = 0;
  static final _offline = <WebEmbed, WebEmbeds>{};

  static void networkChanged() {
    for (final entry in _offline.entries.toList()) {
      unawaited(entry.value._retry(entry.key));
    }
  }

  Future<void> _retry(WebEmbed embed) async {
    final block = await _standsIn(embed).onError((_, _) => null);
    if (!_offline.containsKey(embed) || _running.length >= _most) return;
    if (block == null) return close(embed);
    await load(embed);
  }

  void _offlineAt(WebEmbed embed, String note) {
    unawaited(end(embed, note));
    _offline[embed] = this;
  }

  final _places = <(String, String), WebEmbed>{};
  final full = ValueNotifier<WebEmbed?>(null);
  var _open = const <String>{};
  Future<String>? _store;

  WebEmbed? under(String page, String paragraph) => _places[(page, paragraph)];

  Future<void> openHere(
    String page,
    String section,
    String paragraph,
    LinkChoice link,
  ) async {
    final address = Uri.tryParse(link.url);
    if (address == null) return Links.browse(link.url);
    final place = (page, paragraph);
    if (_places[place] case final before?) await close(before);
    final embed = _places[place] = WebEmbed(
      page,
      section,
      paragraph,
      link.title,
      address,
    );
    notifyListeners();
    await load(embed);
  }

  WebEmbed onPage(String page, BridgeView view, Embed read, bool mine) {
    final address = Uri.parse(read.address);
    final embed = _places[(page, view.id)] ??= WebEmbed(
      page,
      view.block,
      null,
      read.name,
      address,
    );
    final moved = embed.address != address;
    if (moved) unawaited(end(embed));
    embed._tell(() {
      if (moved || mine && !embed._mine) {
        embed
          .._asked = embed.asks = embed.note = null
          ..refused = false;
      }
      embed
        ..name = read.name
        ..address = address
        .._mine = mine;
    });
    return embed;
  }

  Future<String> _newStore() async {
    final hex = randomHex(8);
    final store =
        await _state.workspace.remembered(key: 'web store') ??
        '$_storePrefix-${hex.substring(0, 4)}-${hex.substring(4)}';
    await _state.workspace.remember(key: 'web store', value: store);
    return store;
  }

  Future<void> load(WebEmbed embed) async {
    if (embed.id != null) return;
    _offline.remove(embed);
    final asked = embed.asks;
    final over = math.max(0, _running.length - _most + 1);
    for (final (embeds, first) in [..._running.values.take(over)]) {
      unawaited(
        embeds.end(first, 'Closed, because three web pages run at a time.'),
      );
    }
    final id = ++_last;
    _running[id] = (this, embed);
    embed._public.clear();
    WebEngine.listen(_told);
    embed._tell(() {
      embed
        ..id = id
        ..note = embed.elsewhere = embed._upgraded = embed.asks = null
        ..open = embed.back = embed.refused = false;
    });
    _follow(embed);
    try {
      if (asked != null) {
        await _state.workspace.remember(key: _loads(asked), value: 'yes');
      }
      final store = await (_store ??= _newStore());
      await WebEngine.call('open', {'id': id, 'store': store});
      if (embed.id == id) embed._tell(() => embed.open = true);
      await WebEngine.call(embed.id == id ? 'load' : 'close', {
        'id': id,
        'url': '${asked ?? embed.address}',
      });
    } on Object catch (error) {
      if (embed.id != id) return;
      if (error case PlatformException(code: 'unavailable', :final message)) {
        embed.refused = true;
        await end(embed, message ?? 'The web engine is unavailable.');
      } else {
        await end(embed, 'Liquid could not open this web page: $error');
      }
    }
  }

  void _follow(WebEmbed embed) {
    final (page, block) = (embed.page, embed._block);
    final place = embed._place ??= FollowedSources(
      _state,
      changed: () => unawaited(_check(embed)),
      failed: (_) => unawaited(close(embed)),
    );
    place.sync([
      BridgeResource(kind: .views, page: page),
      BridgeResource(kind: .block, page: page, block: block),
    ]);
    unawaited(_check(embed));
  }

  Future<void> _check(WebEmbed embed) async {
    final id = embed.id;
    if (id == null) return;
    final section = await _standsIn(embed).onError((_, _) => null);
    if (embed.id != id) return;
    if (section == null) return close(embed);
    if (section == embed._block) return;
    embed._block = section;
    _follow(embed);
  }

  Future<String?> _standsIn(WebEmbed embed) async {
    final (page, block) = (embed.page, embed._block);
    if (embed.kept) {
      final asked = query(.embed, page: page, block: block);
      final read = (await _state.workspace.query(query: asked)).embed;
      final same = read != null && Uri.parse(read.address) == embed.address;
      return same ? block : null;
    }
    Future<bool> holds(String block) async {
      final asked = query(.section, page: page, block: block);
      final answer = await _state.workspace.query(query: asked);
      return answer.section.any((known) => known.id == embed._paragraph);
    }

    if (await holds(block)) return block;
    for (var start = 0; ; start += windowItems) {
      final views = (await _state.workspace.query(
        query: query(.views, page: page, start: start, limit: windowItems),
      )).views;
      for (final view in views) {
        if (view.kind == .section && await holds(view.block)) return view.block;
      }
      if (views.length < windowItems) return null;
    }
  }

  Future<void> end(WebEmbed embed, [String? note]) async {
    _offline.remove(embed);
    embed._questions.cancel(reset: true);
    embed._place?.dispose();
    embed._place = null;
    final id = embed.id;
    if (full.value == embed) full.value = null;
    embed._tell(() {
      embed
        ..id = embed.at = embed.elsewhere = embed.asks = null
        ..note = note;
    });
    if (_running.remove(id) == null) return;
    await WebEngine.call('close', {'id': id});
  }

  Future<void> close(WebEmbed embed) {
    if (!embed.kept) {
      _places.removeWhere((_, held) => held == embed);
      notifyListeners();
    }
    return end(embed);
  }

  Future<void> clearCookies(WebEmbed from) async {
    final ended = {
      from,
      for (final embed in _places.values)
        if (embed.id != null || _offline.containsKey(embed)) embed,
    };
    var note = 'Cookies and all other website data are cleared.';
    try {
      await Future.wait(ended.map(end));
      await WebEngine.call('clear', {'store': await (_store ??= _newStore())});
    } on Object catch (error) {
      note = 'Liquid could not clear the cookies: $error';
    }
    for (final embed in ended) {
      if (embed.id == null) embed._tell(() => embed.note = note);
    }
  }

  void fill(WebEmbed embed, {required bool full}) {
    this.full.value = full ? embed : null;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => embed.focus.requestFocus(),
    );
    WidgetsBinding.instance.scheduleFrame();
  }

  void keep(Set<String> pages) {
    final closed = _open.difference(pages);
    _open = pages;
    _leave(closed);
  }

  void leave(String page) => scheduleMicrotask(() {
    for (final embed in _places.values) {
      if (embed.page == page) embed._questions.cancel();
    }
    if (!_open.contains(page)) _leave({page});
  });

  void _leave(Set<String> pages) {
    for (final embed in [..._places.values]) {
      if (pages.contains(embed.page)) unawaited(close(embed));
    }
  }

  @override
  void dispose() {
    [..._places.values].forEach(close);
    full.dispose();
    super.dispose();
  }

  static Future<Object?> _told(String what, Map<Object?, Object?> said) async {
    final id = said['id'];
    final (embeds, embed) = _running[id] ?? (null, null);
    if (embeds == null || embed == null) return what == 'dialog' ? null : false;
    final url = Uri.tryParse(said['url'] as String? ?? '') ?? Uri();
    switch (what) {
      case 'may':
        final may = await embeds._may(
          embed,
          url,
          main: said['main'] == true,
          pressed: said['pressed'] == true || said['reload'] == true,
        );
        return may && embed.id == id;
      case 'dialog':
        return embed._questions.ask(
          embed.focus.context,
          embed.at?.host ?? '',
          said,
        );
      case 'at':
        if (said['committed'] == true) embed._questions.cancel(reset: true);
        embed._tell(() {
          if (embed.at != url || said['committed'] == true) {
            embed.note = embed.elsewhere = null;
          }
          embed
            ..at = url
            ..back = said['back'] == true;
        });
      case 'upload':
        embed._tell(() {
          embed
            ..note = 'Open the website in your browser to choose a file.'
            ..elsewhere = url.hasAuthority ? '$url' : '${embed.shown}';
        });
      case 'out' when said['file'] == null:
        await Links.browse('$url');
      case 'out':
        embed._tell(() {
          embed
            ..note = '“${said['file']}” is not saved here.'
            ..elsewhere = url.isScheme('http') || url.isScheme('https')
                ? '$url'
                : '${embed.shown}';
        });
      case 'offline' when embed.at == null:
        embeds._offlineAt(embed, said['why'] as String);
      case 'gone' || 'offline':
        final why = said['why'];
        final stopped = webStopped(why);
        stopped != null || embed.at == null
            ? await embeds.end(embed, stopped ?? '$why')
            : embed._tell(() {
                embed
                  ..note = '$why'
                  ..elsewhere = null;
              });
      case 'left':
        embeds.fill(embed, full: false);
      case 'entered':
        FocusManager.instance.primaryFocus?.unfocus();
    }
    return null;
  }

  String _loads(Uri own) => 'web own ${own.origin}';

  Future<bool> _may(
    WebEmbed embed,
    Uri url, {
    required bool main,
    required bool pressed,
  }) async {
    final id = embed.id;
    if (main && embed._asked == null) embed._tell(() => embed._asked = url);
    final reach = await reachOf(url.host);
    if (embed.id != id) return false;
    if (reach == .internet) embed._public.add(url.host);
    if (reach == .internet && url.isScheme('https')) return true;
    final entered =
        reach == .own && embed._mine && await embed._inside(embed.address);
    final loads =
        entered &&
        await _state.workspace.remembered(key: _loads(url)) != null &&
        (main || await embed._inside(embed.at));
    if (embed.id != id) return false;
    if (loads) return true;
    if (!main && (!pressed || embed.at == null)) return false;
    if (main && entered) {
      unawaited(end(embed));
      embed._tell(() => embed.asks = url);
      return false;
    }
    final secure = url.replace(scheme: 'https');
    if (main && reach == .internet && (pressed || embed._upgraded != secure)) {
      embed._upgraded = secure;
      unawaited(WebEngine.call('load', {'id': id, 'url': '$secure'}));
      return false;
    }
    final note = switch (reach) {
      .own when embed.kept && !embed._mine =>
        'An address in the network of the person who entered it. '
            'Only they can load it here.',
      .own || .never =>
        '“${url.host}” is on this device or in the network you are in. '
            'Only your browser opens it.',
      .internet => 'This website offers no encrypted connection.',
      null => '“${url.host}” was not found.',
    };
    if (embed.at != null) {
      embed._tell(() {
        embed
          ..note = note
          ..elsewhere = '$url';
      });
    } else {
      if (reach == null) {
        _offlineAt(embed, note);
      } else {
        embed.refused = true;
        unawaited(end(embed, note));
      }
    }
    return false;
  }
}
