import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';
import 'lookup.dart';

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
  final bool tested = true,
  final bool set = false,
  final bool copied = false,
  final List<BridgeMatch> filters = const [.is_, .empty, .notEmpty],
  final List<BridgeMatch> tests = const [.empty, .notEmpty],
});

const _textTests = <BridgeMatch>[.is_, .isNot, .contains, .empty, .notEmpty];
const _dateFilters = <BridgeMatch>[
  .moving,
  .is_,
  .below,
  .above,
  .between,
  .empty,
  .notEmpty,
];
const _dateTests = <BridgeMatch>[
  .is_,
  .moving,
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
      filters: [.contains, .is_, .empty, .notEmpty],
      tests: _textTests,
    ),
    .number => const FieldRules(
      entry: .typed,
      width: 104,
      side: .centerRight,
      set: true,
      copied: true,
      tests: [.is_, .isNot, .above, .below, .empty, .notEmpty],
    ),
    .select => const FieldRules(
      entry: .picked,
      width: 128,
      set: true,
      filters: [.is_, .isNot, .empty, .notEmpty],
      tests: [.is_, .isNot, .empty, .notEmpty],
    ),
    .date => const FieldRules(
      entry: .picked,
      width: 120,
      set: true,
      copied: true,
      filters: _dateFilters,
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
      filters: [.notEmpty, .empty],
    ),
    .formula => const FieldRules(entry: .shown, width: 120, side: .centerRight),
    .button => const FieldRules(
      entry: .shown,
      width: 120,
      sorted: false,
      grouped: false,
      totalled: false,
      tested: false,
      filters: [],
    ),
    .link => const FieldRules(entry: .picked, width: 180),
    .agent => const FieldRules(
      entry: .shown,
      width: 240,
      sorted: false,
      grouped: false,
      tested: false,
      filters: [],
    ),
    .id => const FieldRules(
      entry: .shown,
      width: 104,
      grouped: false,
      totalled: false,
      tested: false,
      filters: [.is_, .contains],
    ),
    .createdTime || .editedTime => const FieldRules(
      entry: .shown,
      width: 152,
      tested: false,
      filters: _dateFilters,
      tests: _dateTests,
    ),
    .createdBy || .editedBy => const FieldRules(
      entry: .shown,
      width: 152,
      tested: false,
      filters: [.contains, .is_, .empty, .notEmpty],
      tests: _textTests,
    ),
  };

  bool get typed => rules.entry == .typed;
  bool get picked => rules.entry == .picked;
}

String matchName(FieldKind kind, BridgeMatch match) => switch (match) {
  .moving => 'is in',
  .above when kind.valueKind == .date => 'is after',
  .below when kind.valueKind == .date => 'is before',
  .contains => 'contains',
  .is_ => 'is',
  .empty => 'is empty',
  .notEmpty => 'is not empty',
  .between => 'is between',
  .isNot => 'is not',
  .above => 'is more than',
  .below => 'is less than',
  .thisRow => 'is this row',
  .anyOf => 'contains any of',
  .allOf => 'contains all of',
  .noneOf => 'contains none of',
};

bool needsValue(BridgeMatch match) => switch (match) {
  .empty || .notEmpty || .moving || .thisRow => false,
  _ => true,
};
