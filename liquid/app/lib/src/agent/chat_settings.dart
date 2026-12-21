import 'package:flutter/foundation.dart';

import '../rust/api/session.dart';
import '../settings_file.dart';

enum ToolCallVisibility { showAll, hideSuccessful, hideAll, zen }

enum FollowUp { steer, queue }

@immutable
class ChatSettings {
  const ChatSettings({
    this.toolCalls = ToolCallVisibility.showAll,
    this.followUp = FollowUp.steer,
    this.autoShowFloatingPreview = true,
    this.newThreadModel,
    this.newThreadPermissions,
  });

  factory ChatSettings.fromJson(Map<String, Object?> json) => ChatSettings(
    toolCalls:
        ToolCallVisibility.values.asNameMap()[json['toolCalls']] ??
        ToolCallVisibility.showAll,
    followUp: FollowUp.values.asNameMap()[json['followUp']] ?? FollowUp.steer,
    autoShowFloatingPreview: json['autoShowFloatingPreview'] != false,
    newThreadModel: _choiceOf(json['newThreadModel']),
    newThreadPermissions: BridgePermissions.values
        .asNameMap()[json['newThreadPermissions']],
  );

  final ToolCallVisibility toolCalls;

  final FollowUp followUp;

  final bool autoShowFloatingPreview;

  final BridgeModelChoice? newThreadModel;

  final BridgePermissions? newThreadPermissions;

  ChatSettings copyWith({
    ToolCallVisibility? toolCalls,
    FollowUp? followUp,
    bool? autoShowFloatingPreview,
    ValueGetter<BridgeModelChoice?>? newThreadModel,
    ValueGetter<BridgePermissions?>? newThreadPermissions,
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
  );

  Map<String, Object?> toJson() => {
    'toolCalls': toolCalls.name,
    'followUp': followUp.name,
    'autoShowFloatingPreview': autoShowFloatingPreview,
    if (newThreadModel case final choice?) 'newThreadModel': _jsonOf(choice),
    if (newThreadPermissions case final mode?)
      'newThreadPermissions': mode.name,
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

class ChatSettingsController extends SavedSettings<ChatSettings> {
  ChatSettingsController([
    ChatSettings value = const ChatSettings(),
    SettingsFile? file,
  ]) : super(
         value,
         file == null ? null : (settings) => file.save(settings.toJson()),
         'the Chat settings',
       );

  static Future<ChatSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return ChatSettingsController(
      json == null ? const ChatSettings() : ChatSettings.fromJson(json),
      file,
    );
  }
}
