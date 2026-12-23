import 'package:flutter/foundation.dart';

import '../settings_file.dart';

enum DiffLayout() {
  stacked,
  split,
}

@immutable
class const DiffSettings({
  final DiffLayout layout = .stacked,
  final bool hideWhitespace = false,
  final bool wordWrap = true,
  final bool fileTree = true,
  final bool hideTestFiles = false,
  final bool filesCollapsed = false,
  final double? width,
}) {
  factory DiffSettings.fromJson(Map<String, Object?> json) => DiffSettings(
    layout: .values.asNameMap()[json['layout']] ?? .stacked,
    hideWhitespace: json['hideWhitespace'] == true,
    wordWrap: json['wordWrap'] != false,
    fileTree: json['fileTree'] != false,
    hideTestFiles: json['hideTestFiles'] == true,
    filesCollapsed: json['filesCollapsed'] == true,
    width: switch (json['width']) {
      final num width when width.isFinite => width.toDouble(),
      _ => null,
    },
  );

  DiffSettings copyWith({
    DiffLayout? layout,
    bool? hideWhitespace,
    bool? wordWrap,
    bool? fileTree,
    bool? hideTestFiles,
    bool? filesCollapsed,
    double? width,
  }) => DiffSettings(
    layout: layout ?? this.layout,
    hideWhitespace: hideWhitespace ?? this.hideWhitespace,
    wordWrap: wordWrap ?? this.wordWrap,
    fileTree: fileTree ?? this.fileTree,
    hideTestFiles: hideTestFiles ?? this.hideTestFiles,
    filesCollapsed: filesCollapsed ?? this.filesCollapsed,
    width: width ?? this.width,
  );

  Map<String, Object?> toJson() => {
    'layout': layout.name,
    'hideWhitespace': hideWhitespace,
    'wordWrap': wordWrap,
    'fileTree': fileTree,
    'hideTestFiles': hideTestFiles,
    'filesCollapsed': filesCollapsed,
    'width': ?width,
  };
}

class DiffSettingsController([
  DiffSettings value = const DiffSettings(),
  SettingsFile? file,
]) extends SavedSettings<DiffSettings> {
  this
    : super(
        value,
        file == null ? null : (settings) => file.save(settings.toJson()),
        'the Diff settings',
      );

  static Future<DiffSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return DiffSettingsController(
      json == null ? const DiffSettings() : .fromJson(json),
      file,
    );
  }
}
