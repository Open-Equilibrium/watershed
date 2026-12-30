import 'dart:convert';

import '../rust/api/agents.dart';
import '../rust/api/session.dart';

enum RoutineAccess() {
  full,
  limited,
  unknown,
  loading;

  static RoutineAccess of(BridgePermissions? permissions) =>
      switch (permissions) {
        null => .unknown,
        .fullAccess => .full,
        _ => .limited,
      };

  static RoutineAccess recorded(String? routine) {
    try {
      return switch (jsonDecode(routine ?? '')) {
        {'runtimeMode': 'full-access'} => .full,
        {'runtimeMode': 'approval-required' || 'auto-accept-edits' || 'auto'} =>
          .limited,
        _ => .unknown,
      };
    } on FormatException {
      return .unknown;
    }
  }
}

extension ChangedRoutineAccess on BridgeAgentChange {
  RoutineAccess get routineAccess => .recorded(switch (kind) {
    .routineChanged when held => before,
    _ => after,
  });
}
