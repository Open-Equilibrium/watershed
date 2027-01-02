import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'linux_scroll.dart';
import 'linux_wheel.dart';
import 'theme/glass.dart' show reduceMotion;

class LiquidBinding()
    extends WidgetsFlutterBinding
    with
        LinuxTouchpadReach,
        LinuxWheelGlide,
        OverlaySemantics,
        MotionPreference;

mixin MotionPreference on WidgetsBinding {
  @override
  bool get disableAnimations => reduceMotion.value || super.disableAnimations;
}

mixin OverlaySemantics on RendererBinding {
  @override
  SemanticsUpdateBuilder createSemanticsUpdateBuilder() {
    final plain = super.createSemanticsUpdateBuilder();
    final parents = <int, int?>{};
    bool visit(SemanticsNode node) {
      if (node.traversalChildIdentifier != null) {
        parents[node.id] = node.parent?.id;
      }
      if (!node.mergeAllDescendantsIntoThisNode) node.visitChildren(visit);
      return true;
    }

    for (final view in renderViews) {
      view.owner?.semanticsOwner?.rootSemanticsNode?.visitChildren(visit);
    }
    return parents.isEmpty ? plain : _OverlaysWherePainted(plain, parents);
  }
}

class _OverlaysWherePainted(
  final SemanticsUpdateBuilder _plain,
  final Map<int, int?> _parents,
) implements SemanticsUpdateBuilder {
  @override
  SemanticsUpdate build() => _plain.build();

  @override
  void updateNode({
    required int id,
    required SemanticsFlags flags,
    required int actions,
    required int maxValueLength,
    required int currentValueLength,
    required int textSelectionBase,
    required int textSelectionExtent,
    required int platformViewId,
    required int scrollChildren,
    required int scrollIndex,
    required int traversalParent,
    required double scrollPosition,
    required double scrollExtentMax,
    required double scrollExtentMin,
    required Rect rect,
    required String identifier,
    required String label,
    required List<StringAttribute> labelAttributes,
    required String value,
    required List<StringAttribute> valueAttributes,
    required String increasedValue,
    required List<StringAttribute> increasedValueAttributes,
    required String decreasedValue,
    required List<StringAttribute> decreasedValueAttributes,
    required String hint,
    required List<StringAttribute> hintAttributes,
    required String tooltip,
    required TextDirection? textDirection,
    required Float64List transform,
    required Float64List hitTestTransform,
    required Int32List childrenInTraversalOrder,
    required Int32List childrenInHitTestOrder,
    required Int32List additionalActions,
    int headingLevel = 0,
    String linkUrl = '',
    SemanticsRole role = SemanticsRole.none,
    required List<String>? controlsNodes,
    SemanticsValidationResult validationResult = SemanticsValidationResult.none,
    SemanticsHitTestBehavior hitTestBehavior = SemanticsHitTestBehavior.defer,
    required SemanticsInputType inputType,
    required Locale? locale,
    required String minValue,
    required String maxValue,
  }) {
    final own = [
      for (final MapEntry(:key, :value) in _parents.entries)
        if (value == id) key,
    ];
    _plain.updateNode(
      id: id,
      flags: flags,
      actions: actions,
      maxValueLength: maxValueLength,
      currentValueLength: currentValueLength,
      textSelectionBase: textSelectionBase,
      textSelectionExtent: textSelectionExtent,
      platformViewId: platformViewId,
      scrollChildren: scrollChildren,
      scrollIndex: scrollIndex,
      traversalParent: _parents.containsKey(id) ? -1 : traversalParent,
      scrollPosition: scrollPosition,
      scrollExtentMax: scrollExtentMax,
      scrollExtentMin: scrollExtentMin,
      rect: rect,
      identifier: identifier,
      label: label,
      labelAttributes: labelAttributes,
      value: value,
      valueAttributes: valueAttributes,
      increasedValue: increasedValue,
      increasedValueAttributes: increasedValueAttributes,
      decreasedValue: decreasedValue,
      decreasedValueAttributes: decreasedValueAttributes,
      hint: hint,
      hintAttributes: hintAttributes,
      tooltip: tooltip,
      textDirection: textDirection,
      transform: _parents.containsKey(id) ? hitTestTransform : transform,
      hitTestTransform: hitTestTransform,
      childrenInTraversalOrder: Int32List.fromList([
        ...childrenInTraversalOrder.where(
          (child) => !_parents.containsKey(child),
        ),
        ...own,
      ]),
      childrenInHitTestOrder: Int32List.fromList([
        ...own.reversed.where(
          (child) => !childrenInHitTestOrder.contains(child),
        ),
        ...childrenInHitTestOrder,
      ]),
      additionalActions: additionalActions,
      headingLevel: headingLevel,
      linkUrl: linkUrl,
      role: role,
      controlsNodes: controlsNodes,
      validationResult: validationResult,
      hitTestBehavior: hitTestBehavior,
      inputType: inputType,
      locale: locale,
      minValue: minValue,
      maxValue: maxValue,
    );
  }

  @override
  void updateCustomAction({
    required int id,
    String? label,
    String? hint,
    int overrideId = -1,
  }) => _plain.updateCustomAction(
    id: id,
    label: label,
    hint: hint,
    overrideId: overrideId,
  );
}
