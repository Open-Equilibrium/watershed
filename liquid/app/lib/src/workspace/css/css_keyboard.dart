import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_events.dart';
import 'css_input.dart';
import 'css_keys.dart';
import 'css_kinds.dart';
import 'css_layers.dart';
import 'css_paste.dart';

const _turns = {
  'ArrowUp': -1,
  'ArrowLeft': -1,
  'ArrowDown': 1,
  'ArrowRight': 1,
};

KeyEventResult keyed(CssInput input, Box box, KeyEvent event) {
  final events = input.events;
  final up = event is KeyUpEvent;
  final on = up ? 'onKeyUp' : 'onKeyDown';
  final name = keyName(event);
  final step = CssStep(
    on,
    box,
    value: {
      ...heldKeys(),
      'key': name,
      'code': keyCode(event),
      'repeat': event is KeyRepeatEvent,
      ...input.marks(box),
    },
  );
  if (pastes(input, box, event)) {
    events.send([step]);
    return .handled;
  }
  final offering = input.texts[box.token]?.offering ?? false;
  final layer = up || name != 'Escape' || offering ? null : box.layer;
  if (event is KeyDownEvent && input.menus.wants(box, name)) {
    events.send([
      step,
    ], then: ({required refused}) => refused ? null : input.menus.key(box));
    return .handled;
  }
  if (input.texts[box.token] case final text? when layer == null) {
    return _typed(input, box, text, step, name);
  }
  KeyEventResult after(void Function() act) {
    events.send(
      [step],
      then: ({required refused}) {
        if (!refused) act();
      },
    );
    return .handled;
  }

  if (layer != null) {
    return after(() => events.send([CssStep('onEscape', layer)]));
  }
  final heard = events.hears(box, on);
  final first = event is KeyDownEvent;
  if (first && box.ticks && name == 'Enter') {
    return after(() => input.submitted(box));
  }
  if (first &&
      (box.links && name == 'Enter' ||
          box.isFile && (name == 'Enter' || name == ' '))) {
    final middle = box.global + box.size.center(.zero);
    return after(() => input.click(box, middle, heldKeys()));
  }
  final clicks = box.presses || !box.isField && events.hears(box, 'onClick');
  if (first &&
      (name == ' ' && (clicks || box.ticks) || name == 'Enter' && clicks)) {
    final middle = box.global + box.size.center(.zero);
    events.send([step, CssStep('onClick', box, at: middle, value: heldKeys())]);
    return .handled;
  }
  if (!up && box.kind == 'radio' && _turns.containsKey(name)) {
    return after(() => _turn(input, box, _turns[name]!));
  }
  if (name == 'Tab' && (heard || box.layer != null) && !up) {
    final back = HardwareKeyboard.instance.isShiftPressed;
    return after(() => input.leave(box, back: back));
  }
  if (box.isMoment && !up) {
    final arrow = const {'ArrowUp', 'ArrowDown'}.contains(name);
    if (name == 'Tab') {
      final back = HardwareKeyboard.instance.isShiftPressed;
      return after(() {
        if (!input.moments.move(box, back ? -1 : 1)) {
          input.leave(box, back: back);
        }
      });
    }
    if (name == ' ' || arrow && HardwareKeyboard.instance.isAltPressed) {
      return after(() => input.openers[box.token]?.call());
    }
    if (name == 'Enter') return after(() => input.submitted(box));
    return after(() => input.moments.key(box, name));
  }
  if (box.kind == 'color' && first && (name == ' ' || name == 'Enter')) {
    return after(() => input.openers[box.token]?.call());
  }
  if (box.kind == 'list' && !up && input.inner.walk(box, name)) {
    events.send([step]);
    return .handled;
  }
  final opens =
      first && (name == ' ' || name == 'Enter' || name == 'ArrowDown');
  if (box.kind == 'select' && opens) {
    return after(() => input.openers[box.token]?.call());
  }
  events.send([step]);
  if (box.isField) return .ignored;
  final keyboard = HardwareKeyboard.instance;
  final typed =
      !keyboard.isMetaPressed &&
      !keyboard.isControlPressed &&
      (name.length == 1 || name.startsWith('Arrow'));
  return heard && typed ? .handled : .ignored;
}

void _turn(CssInput input, Box given, int by) {
  final box = input.now(given);
  Box? form(Box box) => box.chain.where((up) => up.tag == 'form').firstOrNull;
  final group = [
    for (final other in input.scene.root!.all)
      if (other.kind == 'radio' &&
          other.props['name'] == box.props['name'] &&
          identical(form(other), form(box)) &&
          input.focusable(other))
        other,
  ];
  if (box.props['name'] == null || group.length < 2) return;
  final next = group[(group.indexOf(box) + by) % group.length];
  input
    ..focusOf(next).requestFocus()
    ..press(next);
}

KeyEventResult _typed(
  CssInput input,
  Box box,
  CssTextControl text,
  CssStep step,
  String name,
) {
  final up = step.on == 'onKeyUp';
  final takes = !up && !text.composing && text.takes(name);
  final heard = input.events.hears(box, step.on);
  if (!heard && !takes || text.composing) return .ignored;
  final waits = const {'Enter', 'Tab', 'Escape', 'ArrowUp', 'ArrowDown'};
  final long = box.tag == 'textarea' && name.startsWith('Arrow');
  if (up || !takes && (long || !waits.contains(name))) {
    input.events.send([
      CssStep(step.on, box, value: {...step.value, 'fixed': !up}),
    ]);
    return .ignored;
  }
  final shift = HardwareKeyboard.instance.isShiftPressed;
  input.events.send(
    [step],
    then: ({required refused}) {
      if (!refused) text.act(name, shift: shift);
    },
  );
  return .handled;
}
