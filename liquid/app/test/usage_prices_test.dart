import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/usage_prices.dart';
import 'package:liquid/src/rust/api/usage.dart';

PriceTarget target(
  String label, {
  Map<String, BridgeModelPrice>? prices = const {},
  Map<String, String>? aliases = const {},
  String? unavailable,
}) => PriceTarget(
  host: label,
  label: label,
  prices: prices,
  aliases: aliases,
  unavailable: unavailable,
);

BridgeModelPrice price(
  String model, {
  double input = 1,
  double output = 10,
  double? cacheRead,
}) => BridgeModelPrice(
  model: model,
  input: input,
  output: output,
  cacheRead: cacheRead,
);

PriceDraft row(
  String model, {
  bool isNew = true,
  Map<PriceField, String> values = const {},
  String? alias,
  bool removed = false,
}) => PriceDraft(
  id: model,
  model: model,
  isNew: isNew,
  values: values,
  alias: alias,
  removed: removed,
);

void main() {
  test('a rate takes a comma or an exponent, and nothing else', () {
    expect(parseRate(' 1,5 '), 1.5);
    expect(parseRate('.5e1'), 5);
    expect(parseRate('0'), 0);
    expect(parseRate('-1'), isNull);
    expect(parseRate('1e-999'), isNull);
    expect(parseRate('abc'), isNull);
  });

  test('typing keeps a rate field numeric and always lets text be deleted', () {
    expect(isRateEdit('1', '1,'), isTrue);
    expect(isRateEdit('1e', '1e-'), isTrue);
    expect(isRateEdit('1', '1a'), isFalse);
    expect(isRateEdit('1x2', '12'), isTrue);
    expect(isRateEdit('abc', 'ac'), isTrue);
  });

  test('a new price needs input and output, keeps blank cache rates on the '
      'input price and takes zero as free', () {
    final plan = priceChanges(target('mac'), [
      row(
        'gpt',
        values: {
          PriceField.input: '2',
          PriceField.output: '8',
          PriceField.cacheRead: '0',
        },
      ),
    ]);
    expect(plan.errors, isEmpty);
    expect(plan.changes.prices.single.model, 'gpt');
    expect(plan.changes.prices.single.cacheRead, 0);
    expect(plan.changes.prices.single.cacheWrite, isNull);
    expect(
      priceChanges(target('mac'), [
        row('gpt', values: {PriceField.input: '2'}),
      ]).errors.values.single,
      'Output is required on mac.',
    );
    expect(
      priceChanges(target('mac'), [
        row('gpt', values: {PriceField.input: 'x', PriceField.output: '1'}),
      ]).errors.values.single,
      'Use non-negative numbers for prices.',
    );
  });

  test('an edit changes only what differs, and removing a row removes its '
      'price and mapping', () {
    final mac = target(
      'mac',
      prices: {'gpt': price('gpt')},
      aliases: {'fable': 'gpt'},
    );
    final same = priceChanges(mac, [
      row('gpt', isNew: false, values: {PriceField.input: '1'}),
    ]);
    expect(same.changes.prices, isEmpty);
    final removed = priceChanges(mac, [
      row('gpt', isNew: false, removed: true),
      row('fable', isNew: false, removed: true),
    ]);
    expect(removed.changes.removedPrices, ['gpt']);
    expect(removed.changes.removedAliases, ['fable']);
  });

  test('a mapping drops the price, cannot point at itself or form a cycle, '
      'and blocks a price typed over it', () {
    final mac = target('mac', prices: {'fable': price('fable')});
    final mapped = priceChanges(mac, [
      row('fable', isNew: false, alias: 'gpt'),
    ]);
    expect(mapped.changes.aliases.single.countedAs, 'gpt');
    expect(mapped.changes.removedPrices, ['fable']);
    expect(
      priceChanges(mac, [row('a', alias: 'a')]).errors.values.single,
      'Map to a different model.',
    );
    expect(
      priceChanges(target('mac', aliases: {'b': 'a'}), [
        row('a', alias: 'b'),
      ]).errors.values.single,
      'Model mappings cannot form a cycle on mac.',
    );
    expect(
      priceChanges(target('mac', aliases: {'b': 'a'}), [
        row('b', isNew: false, values: {PriceField.input: '1'}),
      ]).errors.values.single,
      'mac maps this model. Remove it from "Apply to" or clear its mapping '
      'first.',
    );
  });

  test('a cell shows Mixed where the hosts differ and says what a blank '
      'means', () {
    final one = target('one', prices: {'gpt': price('gpt', input: 1.5)});
    final two = target('two', prices: {'gpt': price('gpt', input: 2)});
    expect(priceCell([one, two], 'gpt', PriceField.input), (
      value: '',
      placeholder: 'Mixed',
    ));
    expect(priceCell([one], 'gpt', PriceField.input).value, '1.5');
    expect(priceCell([one], 'gpt', PriceField.output).value, '10');
    expect(
      priceCell([one], 'gpt', PriceField.cacheRead).placeholder,
      'Input rate',
    );
    expect(priceCell([one], 'new', PriceField.input).placeholder, 'Automatic');
    expect(aliasCell([one], 'gpt').placeholder, 'None');
    expect(
      priceCell(
        [target('off', prices: null)],
        'gpt',
        PriceField.input,
      ).placeholder,
      'Unavailable',
    );
  });
}
