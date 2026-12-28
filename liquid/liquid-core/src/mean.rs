const DIGIT: usize = 32;

pub(crate) fn mean(numbers: impl Iterator<Item = f64>) -> f64 {
    let mut digits = [0_i128; 67];
    let mut count = 0;
    for number in numbers {
        if !number.is_finite() {
            return number;
        }
        let bits = number.to_bits();
        let exponent = (bits >> 52 & 0x7ff) as usize;
        let hidden = i64::from(exponent != 0) << 52;
        let fraction = (bits & ((1 << 52) - 1)) as i64 | hidden;
        let signed = if number < 0.0 { -fraction } else { fraction };
        let place = exponent.max(1) + 1;
        digits[place / DIGIT] += i128::from(signed) << (place % DIGIT);
        count += 1;
    }
    let negative = carry(&mut digits) < 0;
    if negative {
        digits = digits.map(|digit| -digit);
        carry(&mut digits);
    }
    let mut rest = 0;
    for digit in digits.iter_mut().rev() {
        let whole = rest << DIGIT | *digit;
        *digit = whole / count;
        rest = whole % count;
    }
    let size = rounded(&digits, rest != 0);
    if negative { -size } else { size }
}

fn carry(digits: &mut [i128]) -> i128 {
    digits.iter_mut().fold(0, |carried, digit| {
        let whole = *digit + carried;
        *digit = whole & ((1 << DIGIT) - 1);
        whole >> DIGIT
    })
}

fn rounded(digits: &[i128], rest: bool) -> f64 {
    let Some(high) = digits.iter().rposition(|digit| *digit != 0) else {
        return 0.0;
    };
    let low = high.saturating_sub(2);
    let (below, top) = digits[..=high].split_at(low);
    let more = rest || below.iter().any(|digit| *digit != 0);
    let top = top.iter().rfold(0, |top, digit| top << DIGIT | digit) | i128::from(more);
    let drop = (i128::BITS - top.leading_zeros()).saturating_sub(53).max(2);
    let odd = top >> drop & 1;
    let kept = (top + (1 << (drop - 1)) - 1 + odd) >> drop;
    let exponent = (low * DIGIT) as u64 + u64::from(drop) - 2;
    f64::from_bits((exponent << 52) + kept as u64)
}

#[cfg(test)]
mod tests {
    use super::mean;

    #[test]
    fn a_mean_is_the_number_nearest_to_the_exact_one() {
        let tiny = f64::from_bits(1);
        let above_one = 1.0_f64.next_up();
        for (numbers, nearest) in [
            (&[1.0; 7][..], 1.0),
            (&[0.1, 0.1, 10.0], 3.4),
            (&[-0.1, -0.1, -10.0], -3.4),
            (&[-0.0; 3], 0.0),
            (&[f64::MAX; 3], f64::MAX),
            (&[1e308, -1e308, 3e-20], 3e-20 / 3.0),
            (&[tiny, 5.0 * tiny], 3.0 * tiny),
            (&[-tiny, -2.0 * tiny], -2.0 * tiny),
            (&[1.0, above_one], 1.0),
            (&[4.0, 2.0 * f64::EPSILON, tiny, 0.0], above_one),
        ] {
            let found = mean(numbers.iter().copied());
            assert_eq!(found.to_bits(), nearest.to_bits(), "{numbers:?}: {found:e}");
        }
    }
}
