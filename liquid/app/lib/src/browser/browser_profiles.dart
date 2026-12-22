import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../random_hex.dart';

const browserProfileNameMax = 48;
const browserProfilesMax = 24;
const browserProfilesNeed =
    'Browser profiles and Incognito need macOS 14 or later.';

@immutable
class BrowserProfile {
  const BrowserProfile(this.id, this.name);

  static const standard = BrowserProfile('default', 'Default');
  static const incognito = BrowserProfile('incognito', 'Incognito');

  final String id;
  final String name;
}

final _ownId = RegExp(
  r'^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$',
);

@immutable
class BrowserProfiles {
  const BrowserProfiles({
    this.own = const [],
    this._start = 'default',
    this.leaving = const [],
  });

  factory BrowserProfiles.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const BrowserProfiles();
    final own = <String, BrowserProfile>{};
    for (final profile in _list(json['own'])) {
      if (profile case {'id': final String id, 'name': final String name}
          when _ownId.hasMatch(id) && _nameOf(name).isNotEmpty) {
        own[id] ??= BrowserProfile(id, _nameOf(name));
      }
    }
    return BrowserProfiles(
      own: [...own.values.take(browserProfilesMax)],
      start: switch (json['start']) {
        final String start => start,
        _ => BrowserProfile.standard.id,
      },
      leaving: [
        for (final id in _list(json['leaving']).whereType<String>())
          if (_ownId.hasMatch(id) && !own.containsKey(id)) id,
      ],
    );
  }

  static final supported = ValueNotifier(true);

  static List<Object?> _list(Object? json) => json is List ? json : const [];

  static String _nameOf(String text) {
    final name = text.trim();
    return name.length <= browserProfileNameMax
        ? name
        : name.substring(0, browserProfileNameMax).trim();
  }

  final List<BrowserProfile> own;
  final String _start;
  final List<String> leaving;

  List<BrowserProfile> get kept => [
    BrowserProfile.standard,
    if (supported.value) ...own,
  ];

  List<BrowserProfile> get all => [
    BrowserProfile.standard,
    if (supported.value) ...[BrowserProfile.incognito, ...own],
  ];

  String get start => kept.any((profile) => profile.id == _start)
      ? _start
      : BrowserProfile.standard.id;

  bool get full => own.length >= browserProfilesMax;

  bool has(String id) => all.any((profile) => profile.id == id);

  String nameOf(String id) =>
      all.where((profile) => profile.id == id).firstOrNull?.name ??
      'Removed profile';

  BrowserProfiles withNew() {
    if (full) return this;
    final taken = {for (final profile in all) profile.name};
    var name = 'New profile';
    for (var number = 2; taken.contains(name); number++) {
      name = 'New profile $number';
    }
    return _with(own: [...own, BrowserProfile(randomUuid(), name)]);
  }

  BrowserProfiles renamed(String id, String text) {
    final name = _nameOf(text);
    if (name.isEmpty) return this;
    return _with(
      own: [
        for (final profile in own)
          profile.id == id ? BrowserProfile(id, name) : profile,
      ],
    );
  }

  BrowserProfiles startingWith(String id) => _with(start: id);

  BrowserProfiles without(String id) => _with(
    own: [
      for (final profile in own)
        if (profile.id != id) profile,
    ],
    leaving: [...leaving, id],
  );

  BrowserProfiles gone(String id) => _with(
    leaving: [
      for (final other in leaving)
        if (other != id) other,
    ],
  );

  BrowserProfiles _with({
    List<BrowserProfile>? own,
    String? start,
    List<String>? leaving,
  }) => BrowserProfiles(
    own: own ?? this.own,
    start: start ?? _start,
    leaving: leaving ?? this.leaving,
  );

  Map<String, Object?> toJson() => {
    'own': [
      for (final BrowserProfile(:id, :name) in own) {'id': id, 'name': name},
    ],
    'start': _start,
    'leaving': leaving,
  };
}

abstract final class BrowserProfileData {
  static const _native = MethodChannel('liquid/browser');

  static Future<void> clearSites(String profile) => _clear(profile, 'sites');

  static Future<void> clearAll(String profile) => _clear(profile, 'all');

  static Future<void> _clear(String profile, String what) =>
      _native.invokeMethod('clearProfile', {'profile': profile, 'what': what});

  static Future<bool> delete(String profile) async {
    try {
      await _native.invokeMethod<void>('deleteProfile', {'profile': profile});
      return true;
    } on PlatformException {
      return false;
    }
  }

  static Future<void> start(
    BrowserProfiles saved,
    ValueChanged<String> gone,
  ) async {
    try {
      BrowserProfiles.supported.value =
          await _native.invokeMethod<bool>('hasProfiles') ?? false;
    } on MissingPluginException {
      BrowserProfiles.supported.value = false;
    }
    for (final id in saved.leaving) {
      if (await delete(id)) gone(id);
    }
  }
}
