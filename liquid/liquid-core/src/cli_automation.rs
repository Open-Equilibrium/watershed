use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, missing, usage};
use crate::store::Store;
use crate::template_file::unknown_key;
use crate::{Assign, Automation, AutomationSetup, Error, Mutation, Permission, Workspace};

fn tasks(setup: &mut Value) -> impl Iterator<Item = &mut Value> {
    let steps = setup.get_mut("steps").and_then(Value::as_array_mut);
    let steps = steps.into_iter().flatten();
    steps.filter_map(|step| step.get_mut("Assign"))
}

impl<S: Store> Workspace<S> {
    fn automations_shown(&mut self, call: &Call) -> Result<Vec<Automation>, Failure> {
        let mut shown = self.automations()?;
        shown.retain(|known| known.template.is_none());
        let mut readable = Vec::new();
        for known in shown {
            if self.reads_automation(call.permission, &known.setup)? {
                readable.push(known);
            }
        }
        Ok(readable)
    }

    pub(crate) fn automations_listed(&mut self, call: &Call) -> Answer {
        let listed = self.automations_shown(call)?.into_iter().map(|known| {
            let mut setup = json!(known.setup);
            tasks(&mut setup).for_each(|assign| *assign = assign["task"].take());
            json!({
                "id": known.id.to_string(),
                "on": known.on,
                "needs_attention": known.attention.is_some(),
                "setup": setup,
            })
        });
        Ok(listed.collect())
    }

    pub(crate) fn automation_set(&mut self, call: &mut Call) -> Answer {
        let known = match call.text("id")? {
            None => None,
            Some(id) => {
                let mut shown = self.automations_shown(call)?.into_iter();
                let found = shown.find(|known| known.id.as_str() == id);
                Some(found.ok_or_else(|| missing("Automation"))?)
            }
        };
        let kept = known.as_ref().map(|known| &known.setup);
        let wrong = |error: serde_json::Error| usage(format!("The setup is wrong: {error}"));
        let mut given: Value = serde_json::from_str(call.required("text")?).map_err(wrong)?;
        for assign in tasks(&mut given) {
            let Some(task) = assign.as_str() else {
                continue;
            };
            let chosen = kept.and_then(AutomationSetup::assigns).cloned();
            let mut chosen = chosen.unwrap_or_else(|| Assign::open(task));
            chosen.task = task.into();
            *assign = json!(chosen);
        }
        let setup: AutomationSetup = serde_json::from_value(given.clone()).map_err(wrong)?;
        if let Some(key) = unknown_key(&given, &json!(setup)) {
            return Err(usage(format!("“{key}” means nothing in a setup.")));
        }
        if !self.reads_automation(call.permission, &setup)? {
            return Err(Error::NotFound.into());
        }
        let role = match &known {
            Some(known) => known.role.clone(),
            None => crate::Template::CanEdit.id(),
        };
        let setup = Box::new(self.settled(&Permission::Role(role), &setup, &[])?);
        let stops = known
            .as_ref()
            .is_some_and(|it| it.on && setup.drops_conditions(&it.setup));
        let mutation = match known {
            None => Mutation::CreateAutomation { setup },
            Some(Automation { id, .. }) => Mutation::SetAutomation {
                automation: id,
                setup,
            },
        };
        let mut reply = answer(&self.write_as(call, mutation)?);
        if stops {
            reply["warning"] = json!(
                "Approving this Table change will switch off the Automation because it has fewer conditions."
            );
        }
        Ok(reply)
    }
}
