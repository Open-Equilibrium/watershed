import 'package:flutter/foundation.dart';

import '../settings_file.dart';

/// T3 Code's tool call visibility: which commands, edits and searches the Chat shows. Approvals,
/// questions and errors always show.
enum ToolCallVisibility { showAll, hideSuccessful, hideAll, zen }

/// T3 Code's follow-up behavior: what Enter does while the agent runs, the other key does the
/// opposite for one message.
enum FollowUp { steer, queue }

/// The Chat settings T3 Code keeps on each client, which Liquid keeps in `chat.json`.
@immutable
class ChatSettings {
  const ChatSettings({
    this.toolCalls = ToolCallVisibility.showAll,
    this.followUp = FollowUp.steer,
  });

  factory ChatSettings.fromJson(Map<String, Object?> json) => ChatSettings(
    toolCalls:
        ToolCallVisibility.values.asNameMap()[json['toolCalls']] ??
        ToolCallVisibility.showAll,
    followUp: FollowUp.values.asNameMap()[json['followUp']] ?? FollowUp.steer,
  );

  final ToolCallVisibility toolCalls;

  final FollowUp followUp;

  ChatSettings copyWith({ToolCallVisibility? toolCalls, FollowUp? followUp}) =>
      ChatSettings(
        toolCalls: toolCalls ?? this.toolCalls,
        followUp: followUp ?? this.followUp,
      );

  Map<String, Object?> toJson() => {
    'toolCalls': toolCalls.name,
    'followUp': followUp.name,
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
