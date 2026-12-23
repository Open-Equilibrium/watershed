use serde::{Deserialize, Serialize};

use crate::ai_mark::{AiMark, Chance, Choice, MarkState};
use crate::automation::{MAX_AUTOMATION_TEXT, field_text};
use crate::local_model::{Answer, Ask, Example, Question};
use crate::proposal::now_ms;
use crate::skipped_step::field_names;
use crate::step_condition::known;
use crate::store::Store;
use crate::{
    ActionId, Automation, AutomationSetup, BlockId, Cell, Error, Field, FieldId, FieldKind,
    OutsideState, Row, RowId, Step, Workspace, database,
};

pub const MAX_LIKE: u8 = 10;
const MAX_READ_VALUE: usize = 4_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unsure {
    FillAll,
    #[default]
    Below60,
    Below90,
}

impl Unsure {
    pub const ALL: [Self; 3] = [Self::FillAll, Self::Below60, Self::Below90];

    pub(crate) fn fills(self, percent: u8, unsure: Option<u8>) -> bool {
        let least = match self {
            Self::FillAll => return true,
            Self::Below60 => 60,
            Self::Below90 => 90,
        };
        percent >= least && unsure.is_none_or(|unsure| percent > unsure)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fill {
    pub read: Vec<FieldId>,
    pub fill: Vec<FieldId>,
    pub instruction: String,
    #[serde(default)]
    pub like: u8,
    #[serde(default)]
    pub unsure: Unsure,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
    pub table: BlockId,
    pub row: RowId,
    pub fields: Vec<FieldId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<FieldId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) ask: Ask,
    pub(crate) fields: Vec<(FieldId, Vec<Choice>)>,
}

impl Asked {
    pub(crate) fn same_question(&self, other: &Self) -> bool {
        self.fields == other.fields
            && self.ask.row == other.ask.row
            && self.ask.instruction == other.ask.instruction
            && self.ask.questions == other.ask.questions
    }

    pub(crate) fn fits(&self, answers: &[Answer]) -> bool {
        answers.len() == self.fields.len()
            && answers.iter().zip(&self.fields).all(|(answer, field)| {
                answer.percents.len() == field.1.len()
                    && answer.percents.iter().all(|percent| *percent <= 100)
                    && answer.unsure.is_none_or(|percent| percent <= 100)
            })
    }
}

pub(crate) fn choices(field: &Field) -> Vec<(Choice, String)> {
    match field.kind {
        FieldKind::Select => field
            .options
            .iter()
            .map(|option| (Choice::Option(option.id.clone()), option.name.clone()))
            .collect(),
        FieldKind::Checkbox => vec![
            (Choice::Checked(true), "yes".into()),
            (Choice::Checked(false), "no".into()),
        ],
        _ => Vec::new(),
    }
}

pub(crate) fn best(percents: &[u8]) -> Option<(usize, u8)> {
    let most = *percents.iter().max()?;
    let at = percents.iter().position(|percent| *percent == most)?;
    Some((at, most))
}

pub(crate) fn fillable(kind: FieldKind) -> bool {
    matches!(kind, FieldKind::Select | FieldKind::Checkbox)
}

pub(crate) fn readable(kind: FieldKind) -> bool {
    !matches!(kind, FieldKind::Button | FieldKind::Agent | FieldKind::File)
}

impl Fill {
    pub(crate) fn drop_field(&mut self, field: &FieldId) -> bool {
        let before = self.read.len() + self.fill.len();
        self.read.retain(|kept| kept != field);
        self.fill.retain(|kept| kept != field);
        self.read.len() + self.fill.len() != before
    }

    fn chosen(&self, choices: &[Choice], answer: &Answer) -> (MarkState, Vec<Chance>) {
        let chances: Vec<Chance> = choices
            .iter()
            .zip(&answer.percents)
            .map(|(choice, percent)| Chance {
                choice: choice.clone(),
                percent: *percent,
            })
            .collect();
        let sure = best(&answer.percents)
            .filter(|(_, percent)| self.unsure.fills(*percent, answer.unsure))
            .and_then(|(at, _)| choices.get(at));
        let state = match sure {
            Some(choice) => MarkState::Filled(choice.clone()),
            None => MarkState::Unsure,
        };
        (state, chances)
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn fill_summary(
        &mut self,
        setup: &AutomationSetup,
    ) -> Result<Option<String>, Error> {
        let Some(trigger) = &setup.trigger else {
            return Ok(None);
        };
        let fields = self.fields_of(trigger.table())?;
        let filled: Vec<String> = (setup.steps.iter())
            .filter_map(|step| match &step.act {
                Step::Fill(fill) => Some(format!(
                    "lets AI read {} and fill in {}",
                    field_names(&fields, &fill.read),
                    field_names(&fields, &fill.fill)
                )),
                _ => None,
            })
            .collect();
        Ok((!filled.is_empty()).then(|| filled.join(" and ")))
    }

    pub(crate) fn check_fill(&mut self, table: &BlockId, fill: &Fill) -> Result<(), Error> {
        if fill.instruction.chars().count() > MAX_AUTOMATION_TEXT {
            return Err(Error::TooLong);
        }
        if fill.like > MAX_LIKE || fill.read.len() + fill.fill.len() > crate::MAX_FIELDS {
            return Err(Error::TooMany);
        }
        if fill.read.is_empty() || fill.fill.is_empty() {
            return Err(Error::NotFound);
        }
        let mut seen = Vec::new();
        for (fields, usable) in [
            (&fill.read, readable as fn(FieldKind) -> bool),
            (&fill.fill, fillable),
        ] {
            for field in fields {
                let kind = database::field_kind(self.table_doc(table)?, table, field)?;
                if !usable(kind) || seen.contains(&field) {
                    return Err(Error::WrongKind);
                }
                seen.push(field);
            }
        }
        Ok(())
    }

    fn read_texts(
        &mut self,
        table: &BlockId,
        fields: &[Field],
        read: &[FieldId],
        rows: &mut [Row],
    ) -> Result<Vec<Vec<(String, String)>>, Error> {
        self.link_names(table, rows)?;
        let shown = |row: &Row| {
            let fields = read.iter().filter_map(|field| known(fields, field));
            fields
                .map(|field| {
                    let text: String = field_text(field, row)
                        .chars()
                        .take(MAX_READ_VALUE)
                        .collect();
                    (field.name.clone(), text)
                })
                .collect()
        };
        Ok(rows.iter().map(shown).collect())
    }

    pub(crate) fn empty_fields(
        &mut self,
        table: &BlockId,
        row: &RowId,
        fill: &Fill,
    ) -> Result<Vec<FieldId>, Error> {
        let fields = self.fields_of(table)?;
        let (_, index) = self.database_index(table)?;
        let cells = index.cells(row).ok_or(Error::NotFound)?;
        Ok(fill
            .fill
            .iter()
            .filter(|field| !cells.contains_key(field.as_str()))
            .filter(|field| known(&fields, field).is_some_and(|field| !choices(field).is_empty()))
            .cloned()
            .collect())
    }

    pub(crate) fn asked(
        &mut self,
        table: &BlockId,
        row: &RowId,
        fill: &Fill,
    ) -> Result<Option<Asked>, Error> {
        let open = self.empty_fields(table, row, fill)?;
        match open.is_empty() {
            true => Ok(None),
            false => self.asked_about(table, row, fill, &open).map(Some),
        }
    }

    pub(crate) fn asked_about(
        &mut self,
        table: &BlockId,
        row: &RowId,
        fill: &Fill,
        about: &[FieldId],
    ) -> Result<Asked, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let mut fields = Vec::new();
        let mut questions = Vec::new();
        for field in about.iter().filter_map(|id| known(&database.fields, id)) {
            let (choices, options) = choices(field).into_iter().unzip();
            fields.push((field.id.clone(), choices));
            questions.push(Question {
                field: field.name.clone(),
                options,
            });
        }
        let sorted = self.sorted_by_person(table, &fields, usize::from(fill.like), Some(row))?;
        let mut shown = [self.calculated_row(table, row)?];
        let mut texts = self.read_texts(table, &database.fields, &fill.read, &mut shown)?;
        let ask = Ask {
            instruction: fill.instruction.clone(),
            row: texts.pop().unwrap_or_default(),
            examples: self.examples(table, &database.fields, fill, &sorted)?,
            questions,
        };
        Ok(Asked { ask, fields })
    }

    pub(crate) fn sorted_by_person(
        &mut self,
        table: &BlockId,
        fields: &[(FieldId, Vec<Choice>)],
        most: usize,
        except: Option<&RowId>,
    ) -> Result<Vec<(RowId, Vec<usize>)>, Error> {
        let (_, index) = self.database_index(table)?;
        let answers = |row: &database::Indexed| {
            if row.outside.is_some_and(OutsideState::withheld) {
                return None;
            }
            let of = |(field, choices): &(FieldId, Vec<Choice>)| {
                if row.marks.contains_key(field.as_str()) {
                    return None;
                }
                let cell = row.cells.get(field.as_str())?;
                choices.iter().position(|choice| choice.cell() == *cell)
            };
            fields.iter().map(of).collect::<Option<Vec<usize>>>()
        };
        let mut found: Vec<_> = index
            .rows
            .iter()
            .rev()
            .filter(|row| Some(&row.id) != except)
            .filter_map(|row| Some((row.id.clone(), answers(row)?)))
            .take(most)
            .collect();
        found.reverse();
        Ok(found)
    }

    pub(crate) fn examples(
        &mut self,
        table: &BlockId,
        fields: &[Field],
        fill: &Fill,
        sorted: &[(RowId, Vec<usize>)],
    ) -> Result<Vec<Example>, Error> {
        let mut rows = Vec::new();
        for (row, _) in sorted {
            rows.push(self.calculated_row(table, row)?);
        }
        let texts = self.read_texts(table, fields, &fill.read, &mut rows)?;
        Ok(texts
            .into_iter()
            .zip(sorted)
            .map(|(row, (_, answers))| Example {
                row,
                answers: answers.clone(),
            })
            .collect())
    }

    pub(crate) fn mark(
        &mut self,
        table: &BlockId,
        row: &RowId,
        field: &FieldId,
        mark: &AiMark,
    ) -> Result<(), Error> {
        let (doc, index) = self.database_index(table)?;
        database::set_mark(doc, index, table, row, field, mark)
    }

    pub(crate) fn mark_waiting(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        row: &RowId,
        fields: &[FieldId],
    ) -> Result<(), Error> {
        let mark = AiMark {
            id: ActionId::new()?.to_string(),
            at: now_ms(),
            automation: automation.id.clone(),
            state: MarkState::Waits {
                computer: self.computer.clone(),
            },
            chances: Vec::new(),
            unsure: None,
        };
        for field in fields {
            self.mark(table, row, field, &mark)?;
        }
        Ok(())
    }

    pub(crate) fn write_answers(
        &mut self,
        automation: &Automation,
        (table, row): (&BlockId, &RowId),
        fill: &Fill,
        asked: &Asked,
        answers: &[Answer],
    ) -> Result<Filled, Error> {
        let (id, at) = (ActionId::new()?.to_string(), now_ms());
        let mut filled = Filled {
            table: table.clone(),
            row: row.clone(),
            fields: Vec::new(),
            open: Vec::new(),
        };
        for ((field, choices), answer) in asked.fields.iter().zip(answers) {
            let (state, chances) = fill.chosen(choices, answer);
            match &state {
                MarkState::Filled(choice) => {
                    let value: Cell = choice.cell();
                    self.write_set_cell(table, row, field, &value)?;
                    filled.fields.push(field.clone());
                }
                _ => filled.open.push(field.clone()),
            }
            let mark = AiMark {
                id: id.clone(),
                at,
                automation: automation.id.clone(),
                state,
                chances,
                unsure: answer.unsure,
            };
            self.mark(table, row, field, &mark)?;
        }
        Ok(filled)
    }
}
