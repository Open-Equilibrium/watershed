use meta_harness_core::{ModelAlias, ModelPrice, UsagePriceChange, remote};

use crate::args::given;
use crate::{USAGE, pretty};

pub(crate) async fn price(host: &remote::Host, args: &[&str]) -> Result<String, String> {
    if let ["list"] = args {
        return pretty(&host.usage_prices().await?);
    }
    let (changes, told) = asked(args)?;
    if let [UsagePriceChange::Alias(alias), ..] = &changes[..] {
        no_circle(alias, &host.usage_prices().await?.aliases)?;
    }
    host.set_usage_prices(&changes).await?;
    Ok(format!(
        "{told} This also applies to past usage and to every provider with a model of this name."
    ))
}

fn asked(args: &[&str]) -> Result<(Vec<UsagePriceChange>, String), String> {
    use UsagePriceChange::{Alias, Price, RemoveAlias, RemovePrice};
    match args {
        ["set", rest @ ..] => {
            let rates = ["--input", "--output", "--cache-read", "--cache-write"];
            let given = given("meta price set", rest, &rates, &[])?;
            let [name] = given.words("takes one MODEL")?;
            let model = named(name)?;
            let [input, output, cache_read, cache_write] =
                rates.map(|flag| given.one(flag)?.map(rate).transpose());
            let price = ModelPrice {
                model: model.clone(),
                input: input?.ok_or("meta price set needs --input USD")?,
                output: output?.ok_or("meta price set needs --output USD")?,
                cache_read: cache_read?,
                cache_write: cache_write?,
            };
            let told = format!(
                "A million tokens of {model} now cost ${} input, ${} output, ${} cache read and ${} cache write on this host.",
                price.input,
                price.output,
                price.cache_read.unwrap_or(price.input),
                price.cache_write.unwrap_or(price.input)
            );
            Ok((vec![Price(price), RemoveAlias(model)], told))
        }
        ["map", rest @ ..] => {
            let given = given("meta price map", rest, &[], &[])?;
            let [name, other] = given.words("takes MODEL and OTHER")?;
            let (model, counted_as) = (named(name)?, named(other)?);
            let told = format!("{model} is now counted as {counted_as} on this host.");
            let alias = ModelAlias {
                model: model.clone(),
                counted_as,
            };
            Ok((vec![Alias(alias), RemovePrice(model)], told))
        }
        ["reset", rest @ ..] => {
            let given = given("meta price reset", rest, &[], &[])?;
            let [name] = given.words("takes one MODEL")?;
            let model = named(name)?;
            let told = format!("{model} has its automatic price on this host.");
            Ok((vec![RemovePrice(model.clone()), RemoveAlias(model)], told))
        }
        _ => Err(format!("unknown price command\n{USAGE}")),
    }
}

fn named(model: &str) -> Result<String, String> {
    match model.trim() {
        "" => Err("A model name is empty.".to_owned()),
        model => Ok(model.to_owned()),
    }
}

fn rate(text: &str) -> Result<f64, String> {
    let number = text.trim().replacen(',', ".", 1);
    let digits = number.split(['e', 'E']).next().unwrap_or_default();
    let zero = !digits.contains(|c: char| ('1'..='9').contains(&c));
    number
        .parse()
        .ok()
        .filter(|rate: &f64| rate.is_finite() && (*rate == 0.0) == zero)
        .filter(|_| number.starts_with(|c: char| c == '.' || c.is_ascii_digit()))
        .ok_or_else(|| format!("{text:?} is no price: use a number from 0 up, such as 1.25."))
}

fn no_circle(new: &ModelAlias, known: &[ModelAlias]) -> Result<(), String> {
    let mut at = &new.counted_as;
    for _ in 0..=known.len() {
        if *at == new.model {
            return Err(format!(
                "{} would be counted as itself: mappings cannot form a circle.",
                new.model
            ));
        }
        match known.iter().find(|alias| alias.model == *at) {
            Some(next) => at = &next.counted_as,
            None => break,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_a_number_from_zero_up_with_a_point_or_a_comma() {
        for (text, price) in [("0", 0.0), ("1,5", 1.5), (" .25 ", 0.25), ("2e-1", 0.2)] {
            assert_eq!(rate(text), Ok(price), "{text}");
        }
        for wrong in [
            "", "USD", "-1", "+1", "inf", "nan", "1e999", "1e-999", "1.2.3",
        ] {
            assert!(rate(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_command_changes_one_model_and_takes_nothing_it_does_not_know() {
        let (changes, told) = asked(&[
            "set",
            " a ",
            "--input",
            "2",
            "--output",
            "8",
            "--cache-read",
            "0",
        ])
        .unwrap();
        let price = ModelPrice {
            model: "a".into(),
            input: 2.0,
            output: 8.0,
            cache_read: Some(0.0),
            cache_write: None,
        };
        let expected = [
            UsagePriceChange::Price(price),
            UsagePriceChange::RemoveAlias("a".into()),
        ];
        assert_eq!(changes, expected);
        assert!(
            told.contains("$2 input, $8 output, $0 cache read and $2 cache write"),
            "{told}"
        );
        for wrong in [
            &["set", "a", "--input", "1"][..],
            &["set", "a", "b", "--input", "1", "--output", "1"],
            &["set", "a", "--input", "USD", "--output", "USD"],
            &["set", " ", "--input", "1", "--output", "1"],
            &["map", "a"],
            &["reset"],
            &["list", "a"],
            &[],
        ] {
            assert!(asked(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_model_is_never_counted_as_itself() {
        let alias = |model: &str, other: &str| ModelAlias {
            model: model.into(),
            counted_as: other.into(),
        };
        let known = [
            alias("b", "c"),
            alias("c", "d"),
            alias("x", "y"),
            alias("y", "x"),
        ];
        assert!(no_circle(&alias("a", "b"), &known).is_ok());
        assert!(no_circle(&alias("a", "x"), &known).is_ok());
        assert!(no_circle(&alias("a", "a"), &known).is_err());
        assert!(no_circle(&alias("d", "b"), &known).is_err());
    }
}
