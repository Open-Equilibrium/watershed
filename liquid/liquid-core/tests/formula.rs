use std::collections::HashMap;

use liquid_core::{
    Failure, Formula, MAX_FORMULA, MAX_NESTING, MAX_TEXT, Operand, Reference, Resolve, Value,
};

const AMOUNT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CATEGORY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.cccccccccccccccccccccccccccccccc";
const LEFT: &str = "dddddddddddddddddddddddddddddddd";
const LINK: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const TITLE: &str = "11111111111111111111111111111111";
const LONG: &str = "ffffffffffffffffffffffffffffffff";
const NUMBER_TEXT: &str = "0123456789abcdef0123456789abcdef";
const LINE: &str = "22222222222222222222222222222222.33333333333333333333333333333333.44444444444444444444444444444444";
const UNKNOWN: &str = "55555555555555555555555555555555";
const TEXT_ROW: &str = "fedcba9876543210fedcba9876543210";

struct Sheet(HashMap<String, Operand>);

impl Sheet {
    fn new() -> Self {
        let n = Value::Number;
        let t = |text: &str| Value::Text(text.into());
        let amounts = vec![n(900.0), n(84.5), Value::Blank, n(300.0), t("n/a")];
        let categories = vec![t("Rent"), t("Food"), t("Food"), t("rent"), t("Fun")];
        let long = Operand::Value(t(&"x".repeat(MAX_TEXT / 2 + 1)));
        Self(HashMap::from([
            (AMOUNT.into(), Operand::Range(amounts.into())),
            (CATEGORY.into(), Operand::Range(categories.into())),
            (LEFT.into(), Operand::Value(n(715.5))),
            (
                format!("{LINK}>{TITLE}"),
                Operand::Range(vec![n(900.0), n(84.5), Value::Blank, n(300.0)].into()),
            ),
            (LONG.into(), long),
            (NUMBER_TEXT.into(), Operand::Value(t("10"))),
            (LINE.into(), Operand::Value(n(4.0))),
            (TEXT_ROW.into(), Operand::Range(vec![t("10")].into())),
        ]))
    }
}

impl Resolve for Sheet {
    fn resolve(&mut self, reference: &Reference) -> Operand {
        let key = reference.ids().join(".");
        let missing = Operand::Value(Value::Error(Failure::Ref));
        self.0.get(&key).cloned().unwrap_or(missing)
    }

    fn linked(&mut self, link: &Reference, field: &Reference) -> Operand {
        let key = format!("{}>{}", link.ids().join("."), field.ids().join("."));
        let missing = Operand::Value(Value::Error(Failure::Ref));
        self.0.get(&key).cloned().unwrap_or(missing)
    }
}

fn expand(source: &str) -> String {
    [
        ("$A", AMOUNT),
        ("$C", CATEGORY),
        ("$L", LEFT),
        ("$X", LONG),
        ("$N", NUMBER_TEXT),
        ("$P", LINE),
        ("$U", UNKNOWN),
        ("$R", TEXT_ROW),
        ("$K", LINK),
        ("$T", TITLE),
    ]
    .iter()
    .fold(source.to_string(), |s, (key, id)| {
        s.replace(key, &format!("{{{id}}}"))
    })
}

fn shown(source: &str) -> String {
    let formula = Formula::parse(&expand(source)).unwrap();
    formula.evaluate(&mut Sheet::new()).to_string()
}

#[test]
fn excel_functions_read_references_and_ranges() {
    for (source, expected) in [
        ("2000 − SUM($A)", "715.5"),
        ("1 + 2 * 3 ^ 2 & 1 = \"191\"", "TRUE"),
        ("8 - 3 - 2 & 8 / 4 / 2 & 2 ^ 3 ^ 2", "3164"),
        ("-2 ^ 2 + 50% * 4", "6"),
        ("$L * 2", "1431"),
        ("AVERAGE($A)", "428.166666666667"),
        (
            "AVERAGE(100000000000000000, 1, -100000000000000000)",
            "0.333333333333333",
        ),
        ("MIN($A, 50)", "50"),
        ("MAX($A)", "900"),
        ("COUNT($A)", "3"),
        ("COUNTA($A)", "4"),
        ("COUNTBLANK($A)", "1"),
        ("SUMIF($C, \"rent\", $A)", "1200"),
        ("SUMIF($A, \">100\")", "1200"),
        ("COUNTIF($C, \"<>Food\")", "3"),
        ("COUNTIF($C, \"F*\")", "3"),
        ("COUNTIF($C, \"?oo*\") & COUNTIF($C, \"*n*t\")", "22"),
        ("AVERAGEIF($C, \"Food\", $A)", "84.5"),
        ("AVERAGEIF($C, \"None\", $A)", "#DIV/0!"),
        ("SUM($A) + $A", "#VALUE!"),
        ("PRODUCT(2, 3, 4)", "24"),
        ("MEDIAN(5, 1, 3, 2)", "2.5"),
        ("IF($L > 0, \"left\", 1 / 0)", "left"),
        ("IF(FALSE, 1)", "FALSE"),
        ("IFERROR(1 / 0, \"none\")", "none"),
        ("AND(TRUE, 1, 2 > 1)", "TRUE"),
        ("OR(FALSE, 0)", "FALSE"),
        ("NOT(0)", "TRUE"),
        (
            "ROUND(2.5, 0) & ROUND(-2.5, 0) & ROUND(1.005, 2)",
            "3-31.01",
        ),
        ("ROUNDUP(1.21, 1) & \"|\" & ROUNDDOWN(-1.29, 1)", "1.3|-1.2"),
        ("ABS(-3) + INT(-2.5) + MOD(-7, 3) + POWER(2, 10)", "1026"),
        ("LEN(\"Liquid\") & UPPER(\"a\") & LOWER(\"B\")", "6Ab"),
        (
            "TRIM(\"  a   b \") & LEFT(\"Rent\", 2) & RIGHT(\"Rent\") & MID(\"Liquid\", 2, 3)",
            "a bRetiqu",
        ),
        ("CONCAT(\"a\", 1, TRUE)", "a1TRUE"),
        ("TEXTJOIN(\", \", TRUE, \"a\", \"\", 1)", "a, 1"),
        ("TEXTJOIN(\", \", FALSE, \"a\", \"\", 1)", "a, , 1"),
        ("TEXTJOIN(\"-\", TRUE, $C)", "Rent-Food-Food-rent-Fun"),
        ("TEXTJOIN(\"-\", FALSE, $A)", "900-84.5--300-n/a"),
        ("TEXTJOIN(\"-\", TRUE, $A)", "900-84.5-300-n/a"),
        ("TEXTJOIN(\",\", TRUE, 1 / 0, 1)", "#DIV/0!"),
        ("TEXTJOIN(\",\", TRUE)", "#VALUE!"),
        ("TEXTJOIN(\"\", FALSE, $X, $X)", "#VALUE!"),
        (
            "ISBLANK(INDEX($A, 3)) & ISNUMBER(1) & ISTEXT(1) & ISERROR(1 / 0)",
            "TRUETRUEFALSETRUE",
        ),
        ("ROUND(1, 0, 0)", "#VALUE!"),
        ("SUM(1e308, 1e308)", "#NUM!"),
        ("PRODUCT(1e200, 1e200)", "#NUM!"),
        ("1e309", "#NUM!"),
        ("AVERAGE(\"1e309\", 0)", "#NUM!"),
        ("IF(SUM(1e308, 1e308) > 0, 1, 2)", "#NUM!"),
        ("MEDIAN(1e308, 1e308)", "1E+308"),
        (
            "ROUND(1.5, 400) & \"|\" & ROUND(123, -400) & \"|\" & ROUND(1E300, 20)",
            "1.5|0|1E+300",
        ),
        ("$X & $X", "#VALUE!"),
        ("CONCAT($X, $X)", "#VALUE!"),
        ("LEN($X & \"x\")", "16385"),
    ] {
        assert_eq!(shown(source), expected, "{source}");
    }
}

#[test]
fn lists_its_references_and_rejects_what_it_cannot_read() {
    let formula = Formula::parse(&expand("SUM($A) - $L")).unwrap();
    let ids: Vec<_> = formula.references().map(|r| r.ids().join(".")).collect();
    assert_eq!(ids, [AMOUNT, LEFT]);

    let nested = |depth: usize| format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
    for source in [
        "",
        "1 +",
        "(1",
        "SUM(1,",
        "\"open",
        "{abc}",
        "1 2",
        &nested(MAX_NESTING + 1),
        &"1".repeat(MAX_FORMULA + 1),
    ] {
        assert!(Formula::parse(source).is_err(), "{source:?}");
    }
    assert_eq!(shown(&nested(MAX_NESTING)), "1");
}

#[test]
fn a_reduction_of_settled_columns_runs_once_for_the_same_values() {
    struct Settled {
        sheet: Sheet,
        reads: usize,
        scalars: usize,
        results: Option<HashMap<String, Result<Value, Failure>>>,
    }
    impl Resolve for Settled {
        fn resolve(&mut self, reference: &Reference) -> Operand {
            let column = reference.ids().len() == 2;
            self.reads += usize::from(column);
            self.scalars += usize::from(!column);
            self.sheet.resolve(reference)
        }

        fn settled(&self, _column: &[String; 2]) -> bool {
            true
        }

        fn results(&mut self) -> Option<&mut HashMap<String, Result<Value, Failure>>> {
            self.results.as_mut()
        }
    }
    let mut settled = Settled {
        sheet: Sheet::new(),
        reads: 0,
        scalars: 0,
        results: Some(HashMap::new()),
    };
    let sources = [
        ("SUM($A)", 1, 0),
        ("$L / SUM($A)", 0, 1),
        ("AVERAGE($A)", 1, 0),
        ("SUM($A, $N)", 1, 1),
        ("SUM($A, $P)", 1, 1),
        ("SUM($A, \"10\")", 1, 0),
        ("SUM($A, 10)", 1, 0),
        ("COUNTIF($C, \"Food\")", 1, 0),
        ("COUNTIF($C, \"Fun\")", 1, 0),
        ("SUMIF($C, \"Food\", $A)", 2, 0),
        ("COUNTIF($C, \"Food\") + SUMIF($C, \"Food\", $A)", 0, 0),
        ("MAX($A) - MIN($A)", 2, 0),
    ];
    for (source, reads, scalars) in sources {
        let formula = Formula::parse(&expand(source)).unwrap();
        for reads in [reads, 0] {
            (settled.reads, settled.scalars) = (0, 0);
            assert_eq!(formula.evaluate(&mut settled).to_string(), shown(source));
            assert_eq!(
                (settled.reads, settled.scalars),
                (reads, scalars),
                "{source}"
            );
        }
    }
    for (source, scalars) in [
        ("SUM($A, $N)", 1),
        ("SUM($N, $L)", 2),
        ("COUNTIF($C, $L, $N)", 0),
        ("SUMIF($C, $U, $L)", 1),
        ("AVERAGEIF($C, $C, $L)", 0),
        ("COUNTIF($L, $C)", 0),
    ] {
        for results in [None, Some(HashMap::new())] {
            (settled.scalars, settled.results) = (0, results);
            let formula = Formula::parse(&expand(source)).unwrap();
            assert_eq!(formula.evaluate(&mut settled).to_string(), shown(source));
            assert_eq!(settled.scalars, scalars, "{source}");
        }
    }
}

#[test]
fn written_dates_in_formulas() {
    assert_eq!(shown("DATE(2024,2,28)+1"), "2024-02-29");
    assert_eq!(shown("DAYS(DATE(2024,3,1),DATE(2024,2,28))"), "2");
    assert_eq!(shown("DAYS(NOW(),TODAY())"), "0");
}
