import 'package:flutter/foundation.dart';

import '../settings_file.dart';

/// T3 Code's diff layouts: every file stacked, or the old and new sides beside each other.
enum DiffLayout { stacked, split }

@immutable
class DiffSettings {
  const DiffSettings({
    this.layout = DiffLayout.stacked,
    this.hideWhitespace = false,
    this.wordWrap = true,
    this.fileTree = true,
    this.hideTestFiles = false,
    this.filesCollapsed = false,
    this.width,
  });

  factory DiffSettings.fromJson(Map<String, Object?> json) => DiffSettings(
    layout: DiffLayout.values.asNameMap()[json['layout']] ?? DiffLayout.stacked,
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

  final DiffLayout layout;

  final bool hideWhitespace;

  final bool wordWrap;

  final bool fileTree;

  final bool hideTestFiles;

  /// T3 Code's default diff file state: every file starts collapsed when the diff opens.
  final bool filesCollapsed;

  final double? width;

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

class DiffSettingsController extends SavedSettings<DiffSettings> {
  DiffSettingsController([
    DiffSettings value = const DiffSettings(),
    SettingsFile? file,
  ]) : super(
         value,
         file == null ? null : (settings) => file.save(settings.toJson()),
         'the Diff settings',
       );

  static Future<DiffSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return DiffSettingsController(
      json == null ? const DiffSettings() : DiffSettings.fromJson(json),
      file,
    );
  }
}
