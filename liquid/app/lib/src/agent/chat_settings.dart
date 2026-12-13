import 'package:flutter/foundation.dart';

import '../settings_file.dart';

enum ToolCallVisibility { showAll, hideSuccessful, hideAll, zen }

enum FollowUp { steer, queue }

@immutable
class ChatSettings {
  const ChatSettings({
    this.toolCalls = ToolCallVisibility.showAll,
    this.followUp = FollowUp.steer,
    this.autoShowFloatingPreview = true,
  });

  factory ChatSettings.fromJson(Map<String, Object?> json) => ChatSettings(
    toolCalls:
        ToolCallVisibility.values.asNameMap()[json['toolCalls']] ??
        ToolCallVisibility.showAll,
    followUp: FollowUp.values.asNameMap()[json['followUp']] ?? FollowUp.steer,
    autoShowFloatingPreview: json['autoShowFloatingPreview'] != false,
  );

  final ToolCallVisibility toolCalls;

  final FollowUp followUp;

  final bool autoShowFloatingPreview;

  ChatSettings copyWith({
    ToolCallVisibility? toolCalls,
    FollowUp? followUp,
    bool? autoShowFloatingPreview,
  }) => ChatSettings(
    toolCalls: toolCalls ?? this.toolCalls,
    followUp: followUp ?? this.followUp,
    autoShowFloatingPreview:
        autoShowFloatingPreview ?? this.autoShowFloatingPreview,
  );

  Map<String, Object?> toJson() => {
    'toolCalls': toolCalls.name,
    'followUp': followUp.name,
    'autoShowFloatingPreview': autoShowFloatingPreview,
  };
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
