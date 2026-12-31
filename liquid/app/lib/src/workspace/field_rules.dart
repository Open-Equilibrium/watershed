import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';

enum CellEntry() {
  typed,
  picked,
  ticked,
  shown,
}

class const FieldRules({
  required final CellEntry entry,
  required final double width,
  final AlignmentGeometry side = .centerLeft,
  final bool sorted = true,
  final bool grouped = true,
  final bool totalled = true,
  final bool set = false,
  final bool copied = false,
  final List<BridgeMatch> tests = const [.empty, .notEmpty],
});

const _textTests = <BridgeMatch>[.contains, .is_, .isNot, .empty, .notEmpty];
const _dateTests = <BridgeMatch>[
  .moving,
  .is_,
  .below,
  .above,
  .between,
  .empty,
  .notEmpty,
];

const severalMatches = <BridgeMatch>[
  .anyOf,
  .allOf,
  .noneOf,
  .empty,
  .notEmpty,
];

extension RulesOfKind on FieldKind {
  FieldRules get rules => switch (this) {
    .text => const FieldRules(
      entry: .typed,
      width: 180,
      set: true,
      copied: true,
      tests: _textTests,
    ),
    .number => const FieldRules(
      entry: .typed,
      width: 104,
      side: .centerRight,
      set: true,
      copied: true,
      tests: [.above, .below, .is_, .isNot, .empty, .notEmpty],
    ),
    .select => const FieldRules(
      entry: .picked,
      width: 128,
      set: true,
      tests: [.is_, .isNot, .anyOf, .empty, .notEmpty],
    ),
    .date => const FieldRules(
      entry: .picked,
      width: 120,
      set: true,
      copied: true,
      tests: _dateTests,
    ),
    .checkbox => const FieldRules(
      entry: .ticked,
      width: 72,
      side: .center,
      set: true,
      copied: true,
      tests: [.is_],
    ),
    .file => const FieldRules(
      entry: .picked,
      width: 180,
      sorted: false,
      grouped: false,
    ),
    .formula => const FieldRules(entry: .shown, width: 120, side: .centerRight),
    .button => const FieldRules(
      entry: .shown,
      width: 120,
      sorted: false,
      grouped: false,
      totalled: false,
      tests: [],
    ),
    .link => const FieldRules(
      entry: .picked,
      width: 180,
      tests: [.is_, .empty, .notEmpty],
    ),
    .agent => const FieldRules(
      entry: .shown,
      width: 240,
      sorted: false,
      grouped: false,
      tests: [],
    ),
    .id => const FieldRules(
      entry: .shown,
      width: 104,
      grouped: false,
      totalled: false,
      tests: [.is_, .contains],
    ),
    .createdTime || .editedTime => const FieldRules(
      entry: .shown,
      width: 152,
      tests: _dateTests,
    ),
    .createdBy ||
    .editedBy => const FieldRules(entry: .shown, width: 152, tests: _textTests),
  };

  bool get typed => rules.entry == .typed;
  bool get picked => rules.entry == .picked;
}

bool needsValue(BridgeMatch match) => switch (match) {
  .empty || .notEmpty || .moving || .thisRow => false,
  _ => true,
};
