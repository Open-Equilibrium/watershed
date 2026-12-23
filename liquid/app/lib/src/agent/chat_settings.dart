import 'dart:async';

import 'package:flutter/foundation.dart';

import '../browser/browser_defaults.dart';
import '../browser/browser_profiles.dart';
import '../rust/api/session.dart';
import '../settings_file.dart';

enum ToolCallVisibility() {
  showAll,
  hideSuccessful,
  hideAll,
  zen,
}

enum FollowUp() {
  steer,
  queue,
}

enum SideThreadPlace() {
  panel,
  main,
}

enum SideThreadIntent() {
  primary,
  alternate,
  panel,
  main,
}

@immutable
class const ChatSettings({
  final ToolCallVisibility toolCalls = .showAll,
  final FollowUp followUp = .steer,
  final bool autoShowFloatingPreview = true,
  final BridgeModelChoice? newThreadModel,
  final BridgePermissions? newThreadPermissions,
  final String? lastMergeMethod,
  final bool openAtLastMessage = false,
  final bool richTextComposer = true,
  final SideThreadPlace sideThreads = .panel,
  final bool resizeImages = true,
  final bool confirmArchive = false,
  final bool confirmDelete = true,
  final bool confirmTerminalClose = true,
  final BrowserDefaults browser = const BrowserDefaults(),
}) {
  factory ChatSettings.fromJson(Map<String, Object?> json) => ChatSettings(
    toolCalls: .values.asNameMap()[json['toolCalls']] ?? .showAll,
    followUp: .values.asNameMap()[json['followUp']] ?? .steer,
    autoShowFloatingPreview: json['autoShowFloatingPreview'] != false,
    newThreadModel: _choiceOf(json['newThreadModel']),
    newThreadPermissions: .values.asNameMap()[json['newThreadPermissions']],
    lastMergeMethod: switch (json['lastMergeMethod']) {
      final String method => method,
      _ => null,
    },
    openAtLastMessage: json['openAtLastMessage'] == true,
    richTextComposer: json['richTextComposer'] != false,
    sideThreads: .values.asNameMap()[json['sideThreads']] ?? .panel,
    resizeImages: json['resizeImages'] != false,
    confirmArchive: json['confirmArchive'] == true,
    confirmDelete: json['confirmDelete'] != false,
    confirmTerminalClose: json['confirmTerminalClose'] != false,
    browser: .fromJson(json['browser']),
  );

  ChatSettings copyWith({
    ToolCallVisibility? toolCalls,
    FollowUp? followUp,
    bool? autoShowFloatingPreview,
    ValueGetter<BridgeModelChoice?>? newThreadModel,
    ValueGetter<BridgePermissions?>? newThreadPermissions,
    String? lastMergeMethod,
    bool? openAtLastMessage,
    bool? richTextComposer,
    SideThreadPlace? sideThreads,
    bool? resizeImages,
    bool? confirmArchive,
    bool? confirmDelete,
    bool? confirmTerminalClose,
    BrowserDefaults? browser,
  }) => ChatSettings(
    toolCalls: toolCalls ?? this.toolCalls,
    followUp: followUp ?? this.followUp,
    autoShowFloatingPreview:
        autoShowFloatingPreview ?? this.autoShowFloatingPreview,
    newThreadModel: newThreadModel == null
        ? this.newThreadModel
        : newThreadModel(),
    newThreadPermissions: newThreadPermissions == null
        ? this.newThreadPermissions
        : newThreadPermissions(),
    lastMergeMethod: lastMergeMethod ?? this.lastMergeMethod,
    openAtLastMessage: openAtLastMessage ?? this.openAtLastMessage,
    richTextComposer: richTextComposer ?? this.richTextComposer,
    sideThreads: sideThreads ?? this.sideThreads,
    resizeImages: resizeImages ?? this.resizeImages,
    confirmArchive: confirmArchive ?? this.confirmArchive,
    confirmDelete: confirmDelete ?? this.confirmDelete,
    confirmTerminalClose: confirmTerminalClose ?? this.confirmTerminalClose,
    browser: browser ?? this.browser,
  );

  SideThreadPlace sideThreadPlace(SideThreadIntent intent) => switch (intent) {
    .primary => sideThreads,
    .alternate => .values.firstWhere((place) => place != sideThreads),
    .panel => .panel,
    .main => .main,
  };

  Map<String, Object?> toJson() => {
    'toolCalls': toolCalls.name,
    'followUp': followUp.name,
    'autoShowFloatingPreview': autoShowFloatingPreview,
    if (newThreadModel case final choice?) 'newThreadModel': _jsonOf(choice),
    if (newThreadPermissions case final mode?)
      'newThreadPermissions': mode.name,
    'lastMergeMethod': ?lastMergeMethod,
    'openAtLastMessage': openAtLastMessage,
    'richTextComposer': richTextComposer,
    'sideThreads': sideThreads.name,
    'resizeImages': resizeImages,
    'confirmArchive': confirmArchive,
    'confirmDelete': confirmDelete,
    'confirmTerminalClose': confirmTerminalClose,
    'browser': browser.toJson(),
  };
}

Map<String, Object?> _jsonOf(BridgeModelChoice choice) => {
  'instance': choice.instance,
  'model': choice.model,
  'optionIds': choice.optionIds,
  'values': choice.values,
  'toggleIds': choice.toggleIds,
};

BridgeModelChoice? _choiceOf(Object? json) {
  if (json is! Map<String, Object?>) return null;
  final instance = json['instance'];
  final model = json['model'];
  final optionIds = json['optionIds'];
  final values = json['values'];
  final toggleIds = json['toggleIds'] ?? const <Object?>[];
  if (instance is! String ||
      model is! String ||
      optionIds is! List<Object?> ||
      values is! List<Object?> ||
      toggleIds is! List<Object?>) {
    return null;
  }
  if (optionIds.length != values.length ||
      !optionIds.every((id) => id is String) ||
      !toggleIds.every((id) => id is String) ||
      !values.every((value) => value is String)) {
    return null;
  }
  return BridgeModelChoice(
    instance: instance,
    model: model,
    optionIds: optionIds.cast<String>(),
    values: values.cast<String>(),
    toggleIds: toggleIds.cast<String>(),
  );
}

class ChatSettingsController([
  ChatSettings value = const ChatSettings(),
  SettingsFile? file,
]) extends SavedSettings<ChatSettings> {
  this
    : super(
        value,
        file == null ? null : (settings) => file.save(settings.toJson()),
        'the Chat settings',
      );

  StreamSubscription<BrowserAllowed> keepBrowserPermissions() =>
      BrowserProfileData.allowed.listen(
        (told) => changeBrowserProfiles(
          (profiles) => profiles.withPlain(told.profile, told.host),
        ),
      );

  void changeBrowserProfiles(
    BrowserProfiles Function(BrowserProfiles profiles) edit,
  ) {
    final browser = value.browser;
    final profiles = edit(browser.profiles);
    change(value.copyWith(browser: browser.copyWith(profiles: profiles)));
    BrowserProfileData.tell(profiles);
  }

  static Future<ChatSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return ChatSettingsController(
      json == null ? const ChatSettings() : .fromJson(json),
      file,
    );
  }
}
