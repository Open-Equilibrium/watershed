use liquid_channel::Failure;
use serde::Deserialize;
use serde_json::json;

use crate::cli::{Answer, Call, answer, missing, pick, usage};
use crate::cli_table::field_named;
use crate::database::{self, Database, Field, SelectOption};
use crate::store::Store;
use crate::{BlockId, Created, FieldKind, FieldSetup, Formula, Mutation, Workspace};

const COLORS: usize = 8;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Given {
    name: String,
    kind: Option<String>,
    several: bool,
    options: Vec<String>,
    table: Option<String>,
    formula: Option<String>,
    prefix: Option<String>,
}

fn kind_given(name: &str) -> Result<FieldKind, Failure> {
    let made = |kind: &FieldKind| {
        let more = matches!(kind, FieldKind::Link | FieldKind::Formula | FieldKind::Id);
        more || database::convertible(*kind)
    };
    let known = database::kind(Some(name)).filter(made);
    known.ok_or_else(|| {
        Failure::new(
            "unsupported",
            "liq makes fields of the kinds text, number, select, date, checkbox, link, formula and id.",
        )
    })
}

fn between_braces(text: &str) -> Option<(&str, &str, &str)> {
    let (before, rest) = text.split_once('{')?;
    let (name, after) = rest.split_once('}')?;
    Some((before, name, after))
}

fn option_named<'a>(field: &'a Field, name: &str) -> Result<&'a SelectOption, Failure> {
    let known = field.options.iter();
    let known = known.map(|option| (&option.id, option.name.as_str()));
    let id = pick(name, "option", known.collect())?;
    let option = field.options.iter().find(|option| option.id == *id);
    option.ok_or_else(|| missing("option"))
}

fn free_name<'a>(name: &str, mut taken: impl Iterator<Item = &'a str>) -> Result<String, Failure> {
    let name = name.trim();
    if name.is_empty() {
        return Err(usage("The name is empty."));
    }
    if taken.any(|known| known == name) {
        return Err(Failure::new("refused", format!("{name} exists already.")));
    }
    Ok(name.to_owned())
}

impl<S: Store> Workspace<S> {
    fn change_field(&mut self, call: &mut Call, mutation: Mutation) -> Answer {
        let applied = self.write_as(call, mutation)?;
        let mut done = answer(&applied);
        match &applied.created {
            Some(Created::Field(field)) => done["field"] = json!(field.to_string()),
            Some(Created::Option(option)) => done["option"] = json!(option.to_string()),
            _ => {}
        }
        Ok(done)
    }

    fn field_given(&mut self, call: &Call) -> Result<(BlockId, Database, Field), Failure> {
        let (block, database) = self.table_named(call)?;
        let field = field_named(&database, call.required("field")?)?.clone();
        Ok((block, database, field))
    }

    fn formula_named(
        &mut self,
        call: &Call,
        database: &Database,
        text: &str,
    ) -> Result<String, Failure> {
        let mut told = String::new();
        let mut rest = text;
        let mut linked: Option<BlockId> = None;
        while let Some((before, name, after)) = between_braces(rest) {
            let through = linked.take().filter(|_| before == ".");
            let field = match through {
                Some(table) => {
                    let asked = json!({ "table": table.to_string() });
                    let (_, database) = self.table_named(&Call {
                        actor: call.actor,
                        permission: call.permission,
                        args: &asked,
                        changed: &mut Vec::new(),
                    })?;
                    field_named(&database, name)?.clone()
                }
                None => field_named(database, name)?.clone(),
            };
            told.push_str(&format!("{before}{{{}}}", field.id));
            linked = field.link;
            rest = after;
        }
        told.push_str(rest);
        Formula::parse(&told).map_err(|_| {
            let wrong = "This formula cannot be read. Name fields as {Price} and those of linked rows as {Customer}.{Rate}.";
            Failure::new("bad_value", wrong)
        })?;
        Ok(told)
    }

    fn new_fields<'a>(
        &mut self,
        call: &Call,
        given: Vec<Given>,
        taken: impl Iterator<Item = &'a str>,
        database: Option<&Database>,
    ) -> Result<Vec<FieldSetup>, Failure> {
        let mut names: Vec<String> = taken.map(str::to_owned).collect();
        let mut fields = Vec::new();
        for field in given {
            let name = free_name(&field.name, names.iter().map(String::as_str))?;
            names.push(name.clone());
            let kind = kind_given(field.kind.as_deref().unwrap_or("text"))?;
            let needs = |what: &str| usage(format!("The field {name} needs {what}."));
            let table = match (kind, &field.table) {
                (FieldKind::Link, None) => return Err(needs("the table it links to")),
                (_, Some(table)) => Some(self.readable_table(call, table)?),
                _ => None,
            };
            let formula = match (kind, &field.formula, database) {
                (FieldKind::Formula, None, _) => return Err(needs("a formula")),
                (_, Some(_), None) => {
                    let told = "Add a formula with field add once the Table exists.";
                    return Err(Failure::new("unsupported", told));
                }
                (_, Some(text), Some(database)) => Some(self.formula_named(call, database, text)?),
                _ => None,
            };
            if kind == FieldKind::Id && field.prefix.is_none() {
                return Err(needs("a prefix such as APP"));
            }
            fields.push(FieldSetup {
                name,
                kind,
                several: field.several,
                options: field.options,
                table,
                formula,
                prefix: field.prefix,
            });
        }
        Ok(fields)
    }

    fn readable_table(&mut self, call: &Call, name: &str) -> Result<BlockId, Failure> {
        let asked = json!({ "table": name });
        self.table_id(&Call {
            actor: call.actor,
            permission: call.permission,
            args: &asked,
            changed: &mut Vec::new(),
        })
    }

    pub(crate) fn table_new(&mut self, call: &mut Call) -> Answer {
        let page = self.any_page_id(call, call.required("page")?)?;
        let given: Vec<Given> = serde_json::from_str(call.required("text")?).map_err(|_| {
            usage("table new takes its fields on stdin, as [{\"name\": \"Task\"}, {\"name\": \"State\", \"kind\": \"select\", \"options\": [\"Open\"]}].")
        })?;
        let fields = self.new_fields(call, given, std::iter::empty(), None)?;
        let add = Mutation::AddTableBlock {
            page,
            name: call.required("name")?.to_owned(),
            fields,
        };
        let applied = self.write_as(call, add)?;
        let mut done = answer(&applied);
        if let Some(Created::Block { block, view }) = &applied.created {
            done["table"] = json!(block.to_string());
            done["view"] = json!(view.to_string());
        }
        Ok(done)
    }

    pub(crate) fn field_add(&mut self, call: &mut Call) -> Answer {
        let (block, database) = self.table_named(call)?;
        let text = |key: &str| Ok::<_, Failure>(call.text(key)?.map(str::to_owned));
        let options = call.strings("option")?.into_iter().map(str::to_owned);
        let given = Given {
            name: call.required("name")?.to_owned(),
            kind: text("kind")?,
            several: call.is_set("several")?,
            options: options.collect(),
            table: text("to")?,
            formula: text("formula")?,
            prefix: text("prefix")?,
        };
        let taken = database.fields.iter().map(|field| field.name.as_str());
        let fields = self.new_fields(call, vec![given], taken, Some(&database))?;
        self.change_field(call, Mutation::AddFields { block, fields })
    }

    pub(crate) fn field_set(&mut self, call: &mut Call) -> Answer {
        let (block, database, field) = self.field_given(call)?;
        let given = [
            call.text("name")?,
            call.text("kind")?,
            call.text("holds")?,
            call.text("formula")?,
        ];
        let field_id = field.id.clone();
        let change = match given {
            [Some(name), None, None, None] => {
                let names = database.fields.iter().filter(|known| known.id != field.id);
                Mutation::RenameField {
                    block,
                    field: field_id,
                    name: free_name(name, names.map(|known| known.name.as_str()))?,
                }
            }
            [None, Some(kind), None, None] => Mutation::SetFieldKind {
                block,
                field: field_id,
                kind: kind_given(kind)?,
                several: false,
            },
            [None, None, Some(holds @ ("one" | "several")), None] => Mutation::SetFieldSeveral {
                block,
                field: field_id,
                several: holds == "several",
                rest: None,
            },
            [None, None, None, Some(formula)] => Mutation::SetFieldFormula {
                block,
                field: field_id,
                formula: self.formula_named(call, &database, formula)?,
            },
            _ => {
                return Err(usage(
                    "field set takes one of --name, --kind, --holds one|several and --formula.",
                ));
            }
        };
        self.change_field(call, change)
    }

    pub(crate) fn field_rm(&mut self, call: &mut Call) -> Answer {
        let (block, _, field) = self.field_given(call)?;
        let field = field.id;
        self.change_field(call, Mutation::RemoveField { block, field })
    }

    pub(crate) fn option_add(&mut self, call: &mut Call) -> Answer {
        let (block, _, field) = self.field_given(call)?;
        let names = field.options.iter().map(|option| option.name.as_str());
        let add = Mutation::AddOption {
            block,
            name: free_name(call.required("name")?, names)?,
            color: (field.options.len() % COLORS) as u8,
            field: field.id,
        };
        self.change_field(call, add)
    }

    pub(crate) fn option_set(&mut self, call: &mut Call) -> Answer {
        let (block, _, field) = self.field_given(call)?;
        let option = option_named(&field, call.required("option")?)?;
        let others = field.options.iter().filter(|known| known.id != option.id);
        let set = Mutation::SetOption {
            block,
            name: free_name(
                call.required("name")?,
                others.map(|known| known.name.as_str()),
            )?,
            option: option.id.clone(),
            color: option.color,
            field: field.id.clone(),
        };
        self.change_field(call, set)
    }

    pub(crate) fn option_rm(&mut self, call: &mut Call) -> Answer {
        let (block, _, field) = self.field_given(call)?;
        let option = option_named(&field, call.required("option")?)?.id.clone();
        let field = field.id;
        self.change_field(
            call,
            Mutation::RemoveOption {
                block,
                field,
                option,
            },
        )
    }
}
