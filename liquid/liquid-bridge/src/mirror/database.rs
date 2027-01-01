use liquid_core::{
    AiMark, Cell, Chance, Choice, ConditionSaid, Database, EmptyGroups, Field, FieldId, FieldTotal,
    Filter, Group, GroupLimit, GroupUnit, HiddenGroup, JoinedRow, Layout, LinkedRow, MarkState,
    Match, MovingDate, NumberFormat, NumberStyle, ReadNumber, Row, RowId, Said, SelectOption, Sort,
    SubCell, SubGroup, SubGrouping, Tab, TabSetup, Total, Value, condition_said,
};

use super::{Mirror, mirrors, same_kinds};
use crate::api::calculation::BridgeValueKind;
use crate::api::database::{
    BridgeAiMark, BridgeCell, BridgeCellKind, BridgeChance, BridgeComputed, BridgeConditionSaid,
    BridgeDatabase, BridgeEmptyGroups, BridgeField, BridgeFieldCell, BridgeFieldTotal,
    BridgeFilter, BridgeGroup, BridgeGroupLimit, BridgeGroupUnit, BridgeHiddenGroup, BridgeLayout,
    BridgeLinkedRow, BridgeMarkState, BridgeMatch, BridgeMovingDate, BridgeNewValue,
    BridgeNumberFormat, BridgeNumberStyle, BridgeOption, BridgeRow, BridgeSaid, BridgeSaidKind,
    BridgeSort, BridgeSubCell, BridgeSubGroup, BridgeSubGrouping, BridgeTab, BridgeTotal,
    BridgeTypedNumber,
};
use crate::api::media::BridgeMedia;
use crate::given::{each, each_given, given, needed, units};

same_kinds! {
    BridgeGroupUnit = GroupUnit { Day, Week, Month }
    BridgeLayout = Layout { Table, Board, Calendar, List }
    BridgeMovingDate = MovingDate {
        Today, Tomorrow, ThisWeek, NextSevenDays, ThisMonth, PastSevenDays,
    }
}

mirrors! {
    (database: Database) -> BridgeDatabase { name, fields, page_template }
    (field: Field) -> BridgeField {
        address: field.format.address(),
        id, name, kind, options, formula, format, link, prefix, several, found, former,
        brought,
    }
    (option: SelectOption) -> BridgeOption { id, name, color }
    (said: ConditionSaid) -> BridgeConditionSaid { test: said.test.into(), value, in_force }
    (sort: Sort) -> BridgeSort { field, descending }
    (computed: (FieldId, Value)) -> BridgeComputed {
        field: computed.0.to_string(),
        value: computed.1.to_string(),
        number: match computed.1 {
            Value::Number(number) => number,
            _ => 0.0,
        },
        kind: BridgeValueKind::of(&computed.1),
    }
    (row: Row) -> BridgeRow {
        created_via:row.authors[0].map(str::to_owned),
        edited_via:row.authors[1].map(str::to_owned),
        cells: row
            .cells
            .into_iter()
            .map(|(field, cell)| BridgeFieldCell {
                value: linked(cell, names(&row.links, &field)),
                field: field.to_string(),
            })
            .collect(),
        table: None,
        id, computed, page, comments, marks, outside,
    }
    (chance: Chance) -> BridgeChance {
        option: match &chance.choice {
            Choice::Option(option) => Some(option.to_string()),
            Choice::Checked(_) => None,
        },
        checked: chance.choice == Choice::Checked(true),
        percent,
    }
    (mark: (FieldId, AiMark)) -> BridgeAiMark {
        field: mark.0.to_string(),
        id: mark.1.id,
        at: mark.1.at,
        automation: mark.1.automation.to_string(),
        state: match &mark.1.state {
            MarkState::Filled(_) => BridgeMarkState::Filled,
            MarkState::Unsure => BridgeMarkState::Unsure,
            MarkState::Waits { .. } => BridgeMarkState::Waits,
        },
        here: matches!(mark.1.state, MarkState::Waits { here: true, .. }),
        computer: match mark.1.state {
            MarkState::Waits { computer, .. } => Some(computer),
            _ => None,
        },
        chances: mark.1.chances.mirror(),
        unsure: mark.1.unsure,
    }
    (limit: GroupLimit) -> BridgeGroupLimit { field, value, rows }
    (group: HiddenGroup) -> BridgeHiddenGroup { field, value }
    (chosen: EmptyGroups) -> BridgeEmptyGroups { field, shown }
    (tab: Tab) -> BridgeTab {
        id,
        name: tab.setup.name,
        layout: tab.setup.layout.mirror(),
        group: tab.setup.group.mirror(),
        group_unit: Some(tab.setup.group_unit.mirror()),
        cards: tab.setup.cards.mirror(),
        date: tab.setup.date.mirror(),
        week: tab.setup.week,
        sorts: tab.setup.sorts.mirror(),
        filters: tab.setup.filters.mirror(),
        folded: tab.setup.folded.mirror(),
        totals: tab.setup.totals.mirror(),
        sub_group: tab.setup.sub_group.mirror(),
        sub_folded: tab.setup.sub_folded.mirror(),
        limits: tab.setup.limits.mirror(),
        empty_groups: tab.setup.empty_groups.mirror(),
        hidden: tab.setup.hidden.mirror(),
    }
    (format: BridgeNumberFormat) -> NumberFormat {
        style: match format.style {
            BridgeNumberStyle::Plain => NumberStyle::Plain,
            BridgeNumberStyle::Percent => NumberStyle::Percent,
            BridgeNumberStyle::Currency => NumberStyle::Currency(format.currency),
        },
        decimals, thousands,
    }
}

impl Mirror<Option<BridgeNumberFormat>> for NumberFormat {
    fn mirror(self) -> Option<BridgeNumberFormat> {
        let (style, currency) = match self.style {
            NumberStyle::Plain | NumberStyle::Address(_) => {
                (BridgeNumberStyle::Plain, String::new())
            }
            NumberStyle::Percent => (BridgeNumberStyle::Percent, String::new()),
            NumberStyle::Currency(code) => (BridgeNumberStyle::Currency, code),
        };
        Some(BridgeNumberFormat {
            style,
            currency,
            decimals: self.decimals,
            thousands: self.thousands,
        })
    }
}

impl Mirror<BridgeSaid> for Said {
    fn mirror(self) -> BridgeSaid {
        let said = |kind, text| BridgeSaid {
            kind,
            text,
            number: 0.0,
            format: None,
        };
        match self {
            Self::Words(text) => said(BridgeSaidKind::Words, text),
            Self::Name(text) => said(BridgeSaidKind::Name, text),
            Self::Text(text) => said(BridgeSaidKind::Text, text),
            Self::Day(day) => said(BridgeSaidKind::Day, day),
            Self::Number(number, format) => BridgeSaid {
                number,
                format: format.mirror(),
                ..said(BridgeSaidKind::Number, String::new())
            },
        }
    }
}

impl Mirror<BridgeRow> for JoinedRow {
    fn mirror(self) -> BridgeRow {
        BridgeRow {
            table: Some(self.table.mirror()),
            ..self.row.mirror()
        }
    }
}

impl<R: Mirror<BridgeRow>> Mirror<BridgeGroup> for Group<R> {
    fn mirror(self) -> BridgeGroup {
        let mut value = linked(self.value, self.linked.as_slice());
        if let (Some(shown), Some(linked)) = (value.links.first_mut(), self.linked) {
            shown.table = Some(linked.table.mirror());
        }
        BridgeGroup {
            value,
            count: self.count.mirror(),
            again: self.again.mirror(),
            spread: self.spread.mirror(),
            rows: self.rows.mirror(),
            totals: self.totals.mirror(),
        }
    }
}

impl<R: Mirror<BridgeRow>> Mirror<BridgeSubGroup> for SubGroup<R> {
    fn mirror(self) -> BridgeSubGroup {
        BridgeSubGroup {
            group: self.group.mirror(),
            cells: self.cells.mirror(),
        }
    }
}

impl<R: Mirror<BridgeRow>> Mirror<BridgeSubCell> for SubCell<R> {
    fn mirror(self) -> BridgeSubCell {
        BridgeSubCell {
            at: self.at.mirror(),
            count: self.count.mirror(),
            rows: self.rows.mirror(),
        }
    }
}

impl Mirror<BridgeLinkedRow> for LinkedRow {
    fn mirror(self) -> BridgeLinkedRow {
        BridgeLinkedRow {
            id: self.id.mirror(),
            name: self.name,
            page: self.page,
            shown_id: self.shown_id,
            table: None,
            moved: self.moved.mirror(),
        }
    }
}

fn names<'a>(links: &'a [(FieldId, Vec<LinkedRow>)], field: &FieldId) -> &'a [LinkedRow] {
    let named = links.iter().find(|(known, _)| known == field);
    named.map_or(&[], |(_, names)| names)
}

pub(super) fn linked(cell: Cell, names: &[LinkedRow]) -> BridgeCell {
    let Cell::Links(rows) = cell else {
        return cell.mirror();
    };
    let known = |id: &RowId| names.iter().find(|known| known.id == *id).cloned();
    BridgeCell {
        links: rows.iter().filter_map(known).map(Mirror::mirror).collect(),
        ..BridgeCell::empty(BridgeCellKind::Links)
    }
}

impl Mirror<BridgeCell> for Cell {
    fn mirror(self) -> BridgeCell {
        let empty = BridgeCell::empty;
        let text = |kind, text| BridgeCell {
            text: Some(text),
            ..empty(kind)
        };
        match self {
            Self::Empty => empty(BridgeCellKind::Empty),
            Self::Text(value) => text(BridgeCellKind::Text, value),
            Self::Select(option) => text(BridgeCellKind::Select, option.to_string()),
            Self::Date(day) => text(BridgeCellKind::Date, day),
            Self::Number(number) => BridgeCell {
                number,
                ..empty(BridgeCellKind::Number)
            },
            Self::Checkbox(checked) => BridgeCell {
                checked,
                ..empty(BridgeCellKind::Checkbox)
            },
            Self::Id(id) => BridgeCell {
                number: id.number.unwrap_or_default() as f64,
                shared: id.shared,
                ..text(BridgeCellKind::Id, id.to_string())
            },
            Self::Options(options) => BridgeCell {
                options: options.mirror(),
                ..empty(BridgeCellKind::Options)
            },
            Self::Files(files) => BridgeCell {
                files: files.mirror(),
                ..empty(BridgeCellKind::Files)
            },
            Self::Links(rows) => BridgeCell {
                links: rows
                    .into_iter()
                    .map(|row| BridgeLinkedRow {
                        id: row.to_string(),
                        name: String::new(),
                        page: false,
                        shown_id: None,
                        table: None,
                        moved: None,
                    })
                    .collect(),
                ..empty(BridgeCellKind::Links)
            },
            Self::Agent(worker) => BridgeCell {
                worker: Some(worker.mirror()),
                ..empty(BridgeCellKind::Agent)
            },
        }
    }
}

impl BridgeCell {
    fn empty(kind: BridgeCellKind) -> Self {
        Self {
            kind,
            text: None,
            number: 0.0,
            checked: false,
            files: Vec::new(),
            links: Vec::new(),
            options: Vec::new(),
            worker: None,
            shared: false,
        }
    }

    pub(crate) fn to_core(&self) -> Result<Cell, String> {
        let text = || given(&self.text, "the cell's text");
        Ok(match self.kind {
            BridgeCellKind::Empty => Cell::Empty,
            BridgeCellKind::Text => Cell::Text(text()?),
            BridgeCellKind::Number => Cell::Number(self.number),
            BridgeCellKind::Select => Cell::Select(given(&self.text, "option")?),
            BridgeCellKind::Options => Cell::Options(each_given(&self.options, "option")?),
            BridgeCellKind::Date => Cell::Date(text()?),
            BridgeCellKind::Checkbox => Cell::Checkbox(self.checked),
            BridgeCellKind::Agent => return Err("only a start fills an Agent field".into()),
            BridgeCellKind::Files => Cell::Files(each(&self.files, BridgeMedia::to_core)?),
            BridgeCellKind::Id => return Err("an ID cannot be written".into()),
            BridgeCellKind::Links => {
                Cell::Links(each(&self.links, |linked| given(&linked.id, "row"))?)
            }
        })
    }
}

impl BridgeTotal {
    pub(crate) fn to_core(self, formula: Option<&str>) -> Total {
        match self {
            Self::Sum => Total::Sum,
            Self::Average => Total::Average,
            Self::Count => Total::Count,
            Self::Min => Total::Min,
            Self::Max => Total::Max,
            Self::Empty => Total::Empty,
            Self::Filled => Total::Filled,
            Self::Formula => Total::Formula(formula.unwrap_or_default().to_string()),
        }
    }
}

impl Mirror<BridgeFieldTotal> for FieldTotal {
    fn mirror(self) -> BridgeFieldTotal {
        let (total, formula) = match self.total {
            Total::Sum => (BridgeTotal::Sum, None),
            Total::Average => (BridgeTotal::Average, None),
            Total::Count => (BridgeTotal::Count, None),
            Total::Min => (BridgeTotal::Min, None),
            Total::Max => (BridgeTotal::Max, None),
            Total::Empty => (BridgeTotal::Empty, None),
            Total::Filled => (BridgeTotal::Filled, None),
            Total::Formula(formula) => (BridgeTotal::Formula, Some(formula)),
        };
        BridgeFieldTotal {
            field: self.field.mirror(),
            total,
            formula,
        }
    }
}

impl Mirror<BridgeFilter> for Filter {
    fn mirror(self) -> BridgeFilter {
        let text = |text| Some(Cell::Text(text));
        let moving = match self.matches {
            Match::Moving(moving) => Some(moving.mirror()),
            _ => None,
        };
        let (matches, value, until) = match self.matches {
            Match::Empty => (BridgeMatch::Empty, None, None),
            Match::NotEmpty => (BridgeMatch::NotEmpty, None, None),
            Match::Is(cell) => (BridgeMatch::Is, Some(cell), None),
            Match::IsNot(cell) => (BridgeMatch::IsNot, Some(cell), None),
            Match::Above(cell) => (BridgeMatch::Above, Some(cell), None),
            Match::Below(cell) => (BridgeMatch::Below, Some(cell), None),
            Match::Contains(part) => (BridgeMatch::Contains, text(part), None),
            Match::Between(from, until) => {
                (BridgeMatch::Between, Some(Cell::Date(from)), Some(until))
            }
            Match::ThisRow => (BridgeMatch::ThisRow, None, None),
            Match::AnyOf(cell) => (BridgeMatch::AnyOf, Some(cell), None),
            Match::AllOf(cell) => (BridgeMatch::AllOf, Some(cell), None),
            Match::NoneOf(cell) => (BridgeMatch::NoneOf, Some(cell), None),
            Match::Moving(_) => (BridgeMatch::Moving, None, None),
        };
        BridgeFilter {
            field: self.field.mirror(),
            matches,
            value: value.mirror(),
            until,
            moving,
        }
    }
}

impl BridgeTab {
    pub(crate) fn to_core(&self) -> Result<TabSetup, String> {
        Ok(TabSetup {
            name: self.name.clone(),
            layout: self.layout.mirror(),
            group: given(&self.group, "group")?,
            group_unit: self.group_unit.mirror().unwrap_or_default(),
            date: given(&self.date, "date")?,
            week: self.week,
            cards: optional_fields(&self.cards)?,
            sorts: sorts(&self.sorts)?,
            filters: filters(&self.filters)?,
            folded: each(&self.folded, BridgeCell::to_core)?,
            totals: totals(&self.totals)?,
            sub_group: given(&self.sub_group, "sub-group")?,
            sub_folded: each(&self.sub_folded, BridgeCell::to_core)?,
            limits: each(&self.limits, BridgeGroupLimit::to_core)?,
            empty_groups: each(&self.empty_groups, BridgeEmptyGroups::to_core)?,
            hidden: each(&self.hidden, BridgeHiddenGroup::to_core)?,
        })
    }
}

impl BridgeGroupLimit {
    fn to_core(&self) -> Result<GroupLimit, String> {
        Ok(GroupLimit {
            field: given(&self.field, "field")?,
            value: self.value.to_core()?,
            rows: limited(self.rows)?,
        })
    }
}

impl BridgeEmptyGroups {
    fn to_core(&self) -> Result<EmptyGroups, String> {
        Ok(EmptyGroups {
            field: given(&self.field, "field")?,
            shown: self.shown,
        })
    }
}

impl BridgeHiddenGroup {
    fn to_core(&self) -> Result<HiddenGroup, String> {
        Ok(HiddenGroup {
            field: given(&self.field, "field")?,
            value: self.value.to_core()?,
        })
    }
}

impl BridgeSubGrouping {
    pub(crate) fn to_core(&self) -> Result<SubGrouping, String> {
        Ok(SubGrouping {
            field: given(&self.field, "sub-group")?,
            folded: each(&self.folded, BridgeCell::to_core)?,
            hidden: each(&self.hidden, BridgeCell::to_core)?,
            most: units(self.most, "most")?,
        })
    }
}

pub(crate) fn limited(rows: i64) -> Result<u32, String> {
    u32::try_from(rows).map_err(|_| "the limit is out of range".into())
}

pub(crate) fn totals(totals: &[BridgeFieldTotal]) -> Result<Vec<FieldTotal>, String> {
    each(totals, |total| {
        Ok(FieldTotal {
            field: given(&total.field, "total field")?,
            total: total.total.to_core(total.formula.as_deref()),
        })
    })
}

pub(crate) fn optional_fields(cards: &Option<Vec<String>>) -> Result<Option<Vec<FieldId>>, String> {
    cards
        .as_ref()
        .map(|cards| each_given(cards, "card field"))
        .transpose()
}

pub(crate) fn sorts(sorts: &[BridgeSort]) -> Result<Vec<Sort>, String> {
    each(sorts, |sort| {
        Ok(Sort {
            field: given(&sort.field, "field")?,
            descending: sort.descending,
        })
    })
}

pub(crate) fn filters(filters: &[BridgeFilter]) -> Result<Vec<Filter>, String> {
    each(filters, filter)
}

pub(crate) fn values_that_stay(asked: &[BridgeFilter], week_begins: i64) -> Vec<BridgeNewValue> {
    let named = asked.iter().filter_map(|filter| filter.value.as_ref());
    let named: Vec<&BridgeLinkedRow> = named.flat_map(|value| &value.links).collect();
    let filters: Vec<Filter> = asked.iter().flat_map(filter).collect();
    let found = liquid_core::values_that_stay(&filters, week_begins);
    let found = found.into_iter().map(|(field, values)| {
        let mut values: Vec<BridgeCell> = values.mirror();
        for link in values.iter_mut().flat_map(|value| &mut value.links) {
            if let Some(known) = named.iter().find(|known| known.id == link.id) {
                *link = (*known).clone();
            }
        }
        BridgeNewValue {
            field: field.mirror(),
            values,
        }
    });
    found.collect()
}

pub(crate) fn typed_number(
    text: &str,
    signs: &[String],
    symbols: [&str; 2],
    percent: bool,
) -> BridgeTypedNumber {
    let signs: Vec<&str> = signs.iter().map(String::as_str).collect();
    let symbols = symbols.map(|symbol| symbol.chars().next().unwrap_or('.'));
    let read = liquid_core::typed_number(text, &signs, symbols, percent);
    BridgeTypedNumber {
        number: match read {
            ReadNumber::Number(number) => Some(number),
            _ => None,
        },
        too_precise: read == ReadNumber::TooPrecise,
    }
}

pub(crate) fn conditions_said(
    field: Option<BridgeField>,
    conditions: &[BridgeFilter],
    rule: bool,
) -> Vec<BridgeConditionSaid> {
    let field = field.and_then(|field| {
        let options = field.options.into_iter().filter_map(|option| {
            Some(SelectOption {
                id: given(&option.id, "option").ok()?,
                name: option.name,
                color: 0,
            })
        });
        Some(Field {
            id: given(&field.id, "field").ok()?,
            name: field.name,
            kind: field.kind.mirror(),
            options: options.collect(),
            formula: field.formula,
            format: field.format.mirror().unwrap_or_default(),
            link: None,
            prefix: field.prefix,
            former: field.former,
            brought: field.brought,
            several: field.several,
            found: field.found,
        })
    });
    let said = conditions.iter().filter_map(|condition| {
        let said = |asked: &Filter| condition_said(field.as_ref(), asked, rule).mirror();
        if let Ok(asked) = filter(condition) {
            return Some(said(&asked));
        }
        let open = BridgeFilter {
            value: Some(Cell::Text(String::new()).mirror()),
            until: Some(String::new()),
            moving: Some(BridgeMovingDate::ThisWeek),
            ..condition.clone()
        };
        Some(BridgeConditionSaid {
            value: Vec::new(),
            in_force: false,
            ..said(&filter(&open).ok()?)
        })
    });
    said.collect()
}

pub(crate) fn filter(filter: &BridgeFilter) -> Result<Filter, String> {
    let what = "the filter's value";
    let value = || needed(&filter.value, what);
    let cell = || value()?.to_core();
    let text = || given(&value()?.text, what);
    Ok(Filter {
        field: given(&filter.field, "field")?,
        matches: match filter.matches {
            BridgeMatch::Empty => Match::Empty,
            BridgeMatch::NotEmpty => Match::NotEmpty,
            BridgeMatch::Is => Match::Is(cell()?),
            BridgeMatch::IsNot => Match::IsNot(cell()?),
            BridgeMatch::Above => Match::Above(cell()?),
            BridgeMatch::Below => Match::Below(cell()?),
            BridgeMatch::Contains => Match::Contains(text()?),
            BridgeMatch::Between => Match::Between(text()?, given(&filter.until, what)?),
            BridgeMatch::ThisRow => Match::ThisRow,
            BridgeMatch::AnyOf => Match::AnyOf(cell()?),
            BridgeMatch::AllOf => Match::AllOf(cell()?),
            BridgeMatch::NoneOf => Match::NoneOf(cell()?),
            BridgeMatch::Moving => Match::Moving((*needed(&filter.moving, what)?).mirror()),
        },
    })
}
