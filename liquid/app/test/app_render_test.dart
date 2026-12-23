import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/render/render_acts.dart';
import 'package:liquid/src/workspace/render/render_app.dart';
import 'package:liquid/src/workspace/render/render_link.dart';
import 'package:liquid/src/workspace/render/render_stage.dart';

import 'css_kit.dart';

const _block = {'display': 'block', 'font-size': 10, 'line-height': 1};

Map<String, Object?> _on(String name, int id) => {
  name: {'handler': id},
};

final class _Rendered(final WidgetTester tester) {
  final asks = <String>[];
  final lines = StreamController<String>();
  final refused = <String>[];
  late final app = AppView(
    RenderLink(lines.stream, asks.add),
    page: '',
    block: '',
    refused: refused.add,
  )..open();
  late final stage = RenderStage(app: app, width: 300);

  RenderActs get acts => RenderActs(
    viewIn(WidgetsBinding.instance.rootElement!)!,
    stage.scroll,
    pause: tester.pump,
  );

  var _turn = 0;

  RenderActs choosing(
    List<String> texts, {
    bool many = false,
    String accept = '',
  }) => RenderActs(
    viewIn(WidgetsBinding.instance.rootElement!)!,
    stage.scroll,
    given: .of(texts.map(utf8.encode)),
    pause: (time) async {
      tell(++_turn, many, accept);
      await tester.pump(time);
    },
  );

  void tell(int ask, bool many, String accept) {
    final css = {
      'asks': [
        [ask, 7, 'choose', many, accept],
      ],
    };
    final frame = {'type': 'frame', 'canvas': null, 'draw': <Object?>[]};
    final text = jsonEncode({...frame, 'tree': null, 'css': css});
    lines.add(jsonEncode({'kind': 'tree', 'text': text}));
  }

  Iterable<Map<String, Object?>> events(String on) sync* {
    for (final ask in asks) {
      final [handler, value] = jsonDecode(ask) as List;
      if (value case {'sent': {'on': final name}} when name == on) {
        yield {...value as Map<String, Object?>, 'handler': handler};
      }
    }
  }

  Future<void> show({String cut = 'auto'}) async {
    await tester.pumpWidget(stage.widget);
    await tester.pump();
    final tree = el('html', 0, 0, [
      el('button', 1, 1, ['Save'], _on('onClick', 1)),
      el('div', 2, 1, [], {
        'aria-label': 'Board',
        'tabIndex': 0,
        ..._on('onKeyDown', 2),
        ..._on('onKeyUp', 7),
        ..._on('onPointerMove', 3),
      }),
      el('input', 3, 1, [], {
        'aria-label': 'Name',
        'value': '',
        ..._on('onChange', 4),
      }),
      el('div', 4, 2, []),
      el('button', 5, 1, ['Far down'], _on('onClick', 5)),
      el('p', 6, 1, [
        'see ',
        el('a', 7, 3, [
          'the ',
          el('b', 8, 3, ['site']),
        ], _on('onClick', 6)),
      ]),
      el('div', 9, 4, [el('div', 10, 5, [])]),
      el('div', 12, 6, [el('div', 13, 5, [])]),
      el('input', 11, 7, [], {
        'type': 'file',
        'aria-label': 'Statement',
        'ref': 7,
      }),
      el('label', 19, 1, [
        'Day',
        el('input', 14, 1, [], {'type': 'date', ..._on('onChange', 8)}),
      ]),
      el('label', 20, 1, ['City'], {'htmlFor': 'city'}),
      el('input', 21, 1, [], {
        'id': 'city',
        'value': '',
        ..._on('onChange', 11),
      }),
      el('input', 15, 1, [], {
        'type': 'range',
        'aria-label': 'Size',
        'value': '5',
        'max': '10',
        ..._on('onChange', 9),
      }),
      el(
        'select',
        16,
        1,
        [
          el('option', 17, 1, ['October'], {'value': '10'}),
          el('option', 18, 1, ['November'], {'value': '11'}),
        ],
        {'aria-label': 'Month', ..._on('onChange', 10)},
      ),
    ]);
    Object? turn = 0;
    for (var i = 0; i < 2; i++) {
      final css = {
        'styles': [
          _block,
          {..._block, 'height': 30},
          {..._block, 'height': 3000},
          {..._block, 'display': 'inline'},
          {..._block, 'overflow-x': cut, 'overflow-y': cut},
          {..._block, 'width': 900, 'height': 5},
          {
            ..._block,
            'width': 1,
            'height': 1,
            'overflow-x': 'hidden',
            'overflow-y': 'hidden',
          },
          {..._block, 'width': 100, 'height': 30},
        ],
        'fonts': <Object?>[],
        'version': 1,
        'turn': turn,
        'timers': null,
      };
      final text = jsonEncode({...tree, 'css': css});
      lines.add(jsonEncode({'kind': 'tree', 'text': text}));
      await tester.pump();
      await tester.pump();
      await tester.pump();
      final [_, style] = jsonDecode(asks.last) as List;
      turn = (style as Map)['turn'];
    }
  }
}

void main() {
  test('a render names the limit a drawing ends at', () {
    expect(
      [noted(boxesCut), noted(canvasCut), noted('Other.')],
      [
        'This App draws more than Liquid can show. Some of its boxes are '
            'missing. The limit is 200000 drawing steps at once.',
        'A canvas in this App draws more than Liquid can show. Part of it is '
            'missing. The limit is 200000 drawing steps at once.',
        'Other.',
      ],
    );
  });

  testWidgets('steps click, type, press keys, drag and scroll by name', (
    tester,
  ) async {
    final shown = _Rendered(tester);
    await shown.show();
    final acts = shown.acts;
    await acts.act('click:save');
    expect(shown.events('onClick'), hasLength(1));

    await acts.act('scroll:500');
    expect(shown.stage.scroll.offset, 500);
    await acts.act('click:Far down');
    expect(shown.events('onClick'), hasLength(2));

    await acts.act('click:Board');
    await acts.act('key:ArrowLeft*3');
    final keys = shown.events('onKeyDown');
    expect([for (final key in keys) key['key']], List.filled(3, 'ArrowLeft'));

    await acts.act('drag:Board>40,10');
    final moves = shown.events('onPointerMove').toList();
    final (first, last) = (moves.first, moves.last);
    expect((last['clientX']! as num) - (first['clientX']! as num), 40);

    await acts.act('type:Name>Ada');
    await acts.act('key:!');
    await acts.act('key:Backspace*2');
    final field = tester.widget<TextField>(find.byType(TextField).first);
    expect(field.controller!.text, 'Ad');

    expect(shown.refused, isEmpty);
  });

  testWidgets('a step finds a link inside a sentence by its words', (
    tester,
  ) async {
    final shown = _Rendered(tester);
    await shown.show();
    await shown.acts.act('click:The site');
    expect(shown.events('onClick').single['handler'], 6);
  });

  testWidgets('a step fills in a date, a slider and a choice', (tester) async {
    final shown = _Rendered(tester);
    await shown.show();
    for (final (step, sent) in [
      ('type:Day>2027-01-03', '2027-01-03'),
      ('type:Size>7', '7'),
      ('type:Month>november', '11'),
      ('type:City>Graz', 'Graz'),
    ]) {
      await shown.acts.act(step);
      expect(shown.events('onInput').last['value'], sent, reason: step);
    }
  });

  testWidgets('a step chooses the files it was given, by their name', (
    tester,
  ) async {
    final shown = _Rendered(tester);
    await shown.show();
    final acts = shown.choosing(['a,b', 'c'], many: true, accept: '.csv');
    await acts.act('file:Statement>march.csv>april.CSV');
    final files = shown.events('onFiles').single['files']! as List;
    expect(
      [for (final file in files.cast<Map>()) (file['name'], file['size'])],
      [('march.csv', 3), ('april.CSV', 1)],
    );
    expect(shown.refused, isEmpty);
  });

  testWidgets('a file step that cannot choose says why', (tester) async {
    final shown = _Rendered(tester);
    await shown.show();
    for (final (acts, step, hint) in [
      (shown.choosing([]), 'file:Statement>a.csv', 'file:Label>path'),
      (shown.choosing(['a']), 'file:Board>a.csv', 'asks for no file'),
      (shown.choosing(['a', 'b']), 'file:Statement>a>b', 'takes one file'),
      (
        shown.choosing(['a'], accept: 'image/*,.csv'),
        'file:Statement>a.pdf',
        'does not take “a.pdf”',
      ),
    ]) {
      Object? said;
      try {
        await acts.act(step);
      } on Object catch (error) {
        said = error;
      }
      expect(said, isA<String>().having((it) => it, step, contains(hint)));
    }
    expect(
      shown.events('onFiles').expand((it) => it['files']! as List),
      isEmpty,
    );
  });

  testWidgets('a step after a crash names what the App failed at', (
    tester,
  ) async {
    final shown = _Rendered(tester);
    await shown.show();
    final acts = shown.acts;
    shown.lines.add(jsonEncode({'kind': 'crashed', 'text': 'no Table'}));
    await tester.pump();
    await tester.pump();
    await expectLater(
      acts.act('click:Save'),
      throwsA('The App failed: no Table'),
    );
  });

  testWidgets('steps press keys together and hold one down', (tester) async {
    final shown = _Rendered(tester);
    await shown.show();
    final acts = shown.acts;
    await acts.act('click:Board');
    await acts.act('key:Shift+ArrowRight');
    await acts.act('key:ArrowRight');
    final [_, together, alone] = shown.events('onKeyDown').toList();
    expect((together['key'], together['shiftKey']), ('ArrowRight', true));
    expect((alone['key'], alone['shiftKey']), ('ArrowRight', false));

    await acts.act('hold:ArrowLeft>0.3');
    final held = shown.events('onKeyDown').skip(3).toList();
    expect(held.length, greaterThan(3));
    expect(held.first['repeat'], isFalse);
    expect([for (final key in held.skip(1)) key['repeat']], everyElement(true));
    expect(shown.events('onKeyUp').last['key'], 'ArrowLeft');
  });

  testWidgets('a step that cannot be done says what would work', (
    tester,
  ) async {
    final shown = _Rendered(tester);
    await shown.show();
    for (final (step, hint) in [
      (
        'click:Go',
        '“Save”, “Board”, “Name”, “Far down”, “the site”, “Statement”, “Size”, “Month”',
      ),
      ('key:ArrowLeft', 'Click an element first'),
      ('key:Hyper', 'Unknown key'),
      ('key:Hyper+a', 'Unknown key'),
      ('hold:a', 'Label>value'),
      ('type:Day>3 January', '2026-12-31'),
      ('type:Size>big', 'no number'),
      ('type:Month>May', '“October”, “November”'),
      ('type:Save>x', 'No text field'),
      ('jump:Save', 'click:Label'),
      ('click', 'click:Label'),
      ('drag:Save>4', 'dx,dy'),
      ('wait:900', 'up to 10'),
      ('key:a*x', 'up to 100'),
    ]) {
      Object? said;
      try {
        await shown.acts.act(step);
      } on Object catch (error) {
        said = error;
      }
      expect(said, isA<String>().having((it) => it, step, contains(hint)));
    }
  });

  testWidgets('a step ends once the App has answered all it was sent', (
    tester,
  ) async {
    final (asks, lines) = (<String>[], StreamController<String>());
    final link = RenderLink(lines.stream, asks.add);
    var done = false;
    Future<void> send() => link.sendAppEvent(view: 1, handlerId: 1, value: '0');
    void answer() => lines.add(
      jsonEncode({
        'kind': 'fonts',
        'text': jsonEncode({'key': '', 'fonts': <String>[]}),
      }),
    );
    await send();
    unawaited(link.answered().then((_) => done = true));
    await tester.pump(const Duration(seconds: 5));
    expect((asks.length, done), (2, false));
    await send();
    answer();
    await tester.pump();
    await tester.pump();
    expect((asks.length, done), (4, false));
    answer();
    await tester.pump();
    await tester.pump();
    expect((asks.length, done), (4, true));
  });

  testWidgets('a picture of the App comes by its name once it is asked for', (
    tester,
  ) async {
    final (asks, lines) = (<String>[], StreamController<String>());
    final link = RenderLink(lines.stream, asks.add);
    Future<Object?> ask(String path) => link
        .appPicture(page: '', block: '', path: path)
        .then<Object?>((held) => held, onError: (Object error) => '$error');
    final asked = [ask('a.png'), ask('none.png'), ask('late.png')];
    expect(jsonDecode(asks.first), [
      0,
      {'op': 'picture', 'file': 'a.png'},
    ]);
    final first = {'bytes': 'AQI=', 'width': 4, 'height': 3};
    for (final text in [jsonEncode(first), 'null']) {
      lines.add(jsonEncode({'kind': 'picture', 'text': text}));
    }
    await lines.close();
    final [held, none, late] = await Future.wait(asked);
    final picture = held! as BridgeAppPicture;
    expect((picture.width, picture.height), (4, 3));
    expect(picture.bytes, [1, 2]);
    expect((none, late), (null, 'Liquid closed the App.'));
  });

  testWidgets('the picture holds the whole App and names what overflows', (
    tester,
  ) async {
    final shown = _Rendered(tester);
    await shown.show();
    await tester.runAsync(() async {
      final (png, image) = await shown.stage.picture();
      expect(png.take(4), [0x89, 0x50, 0x4e, 0x47]);
      expect(image.width, 664);
      expect(image.height, greaterThan(6000));
    });
    expect(widerThanApp(shown.acts.view), isEmpty);
  });

  testWidgets('what a clipping box cuts off is named', (tester) async {
    final shown = _Rendered(tester);
    await shown.show(cut: 'hidden');
    expect(widerThanApp(shown.acts.view), hasLength(1));
  });
}
