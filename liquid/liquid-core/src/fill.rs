use serde::{Deserialize, Serialize};

use crate::ai_mark::{AiMark, Chance, Choice, MarkState};
use crate::assign::digest;
use crate::automation::{MAX_AUTOMATION_TEXT, encode, field_text};
use crate::clock::now_ms;
use crate::local_model::{Answer, Ask, Example, Question};
use crate::step_condition::known;
use crate::store::Store;
use crate::told_name::fields_later;
use crate::workspace::Written;
use crate::{
    ActionId, Automation, AutomationSetup, BlockId, Cell, Error, Field, FieldId, FieldKind,
    OutsideState, Permission, Row, RowId, Step, Workspace, database,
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

    pub(crate) fn fills(self, percent: u8) -> bool {
        percent
            >= match self {
                Self::FillAll => 0,
                Self::Below60 => 60,
                Self::Below90 => 90,
            }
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

impl Ask {
    pub(crate) fn print(&self) -> Result<String, Error> {
        Ok(digest(&encode(self)?))
    }
}

impl Asked {
    pub(crate) fn print(&self) -> Result<String, Error> {
        Ok(digest(&encode(&(&self.ask, &self.fields))?))
    }
}

pub(crate) fn choices(field: &Field) -> Vec<(Choice, String)> {
    match field.kind {
        FieldKind::Select if !field.several => field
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

pub(crate) fn fillable(field: &Field) -> bool {
    matches!(field.kind, FieldKind::Select | FieldKind::Checkbox) && !field.several
}

pub(crate) fn readable(field: &Field) -> bool {
    !matches!(
        field.kind,
        FieldKind::Button | FieldKind::Agent | FieldKind::File
    )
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
            .filter(|(_, percent)| self.unsure.fills(*percent))
            .and_then(|(at, _)| choices.get(at));
        let state = match sure {
            Some(choice) => MarkState::Filled(choice.clone()),
            None => MarkState::Unsure,
        };
        (state, chances)
    }
}

pub(crate) fn own_answers(
    row: &database::Indexed,
    fields: &[(FieldId, Vec<Choice>)],
) -> Option<Vec<usize>> {
    if row.outside.is_some_and(OutsideState::withheld) {
        return None;
    }
    let of = |(field, choices): &(FieldId, Vec<Choice>)| {
        let cell = row.chosen_by_person(field)?;
        choices.iter().position(|choice| choice.cell() == *cell)
    };
    fields.iter().map(of).collect()
}

pub(crate) fn filling(setup: &AutomationSetup) -> String {
    let Some(trigger) = &setup.trigger else {
        return String::new();
    };
    let named = |fields: &[FieldId]| fields_later(trigger.table(), fields);
    let filled: Vec<String> = (setup.steps.iter())
        .filter_map(|step| match &step.act {
            Step::Fill(fill) => Some(format!(
                "lets AI read {} and fill in {}",
                named(&fill.read),
                named(&fill.fill)
            )),
            _ => None,
        })
        .collect();
    match filled.is_empty() {
        true => String::new(),
        false => format!("; it {}", filled.join(" and ")),
    }
}

impl<S: Store> Workspace<S> {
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
        let known_fields = self.fields_of(table)?;
        let mut seen = Vec::new();
        for (fields, usable) in [
            (&fill.read, readable as fn(&Field) -> bool),
            (&fill.fill, fillable),
        ] {
            for field in fields {
                let known = known(&known_fields, field).ok_or(Error::NotFound)?;
                if !usable(known) || seen.contains(&field) {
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
        self.finish_rows(&Permission::Owner, table, rows)?;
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
        let mut found: Vec<_> = index
            .rows
            .iter()
            .rev()
            .filter(|row| Some(&row.id) != except)
            .filter_map(|row| Some((row.id.clone(), own_answers(row, fields)?)))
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
                replica: self.replica()?,
                here: false,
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
        (asked, answers): (&Asked, &[Answer]),
        written: &mut Written,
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
                    written.absorb_cells(self.write_set_cell(table, row, field, &value, false)?);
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
