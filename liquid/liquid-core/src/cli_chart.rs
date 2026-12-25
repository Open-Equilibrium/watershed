use std::collections::HashSet;

use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::chart;
use crate::cli::{Answer, Call, pick};
use crate::cli_table::tell_days;
use crate::role::Scope;
use crate::store::Store;
use crate::{
    Actor, BlockId, BlockKind, Capability, Chart, ChartAxis, ChartKind, ChartPoint, ChartRead,
    Error, GroupUnit, PageId, Workspace,
};

pub struct ChartName {
    page: PageId,
    chart: BlockId,
    title: String,
    may_change: bool,
}

impl ChartName {
    fn json(&self) -> Value {
        json!({"id": self.chart.to_string(), "title": self.title})
    }

    pub fn answer(&self, chart: &Chart) -> Value {
        let mut answer = self.json();
        answer["page"] = json!(self.page.to_string());
        answer["kind"] = json!(match chart.setup.kind {
            ChartKind::Bar => "bar",
            ChartKind::Line => "line",
            ChartKind::Pie => "pie",
        });
        answer["source"] = json!(chart.source_name);
        answer["points"] = points(&chart.points);
        if let Some(problem) = chart.problem {
            answer["problem"] = json!(problem.says(self.may_change));
        }
        if let Some(axis) = &chart.axis {
            describe(axis, &mut answer);
        }
        if chart.setup.over_time {
            answer["over_time"] = json!(true);
        }
        tell_days(&mut answer, &chart.dates);
        let even = chart.even_line();
        if !even.is_empty() {
            answer["even"] = points(&even);
        }
        answer
    }
}

fn points(points: &[ChartPoint]) -> Value {
    let points = points.iter();
    points
        .map(|point| json!({"label": point.label, "value": point.value}))
        .collect()
}

fn describe(axis: &ChartAxis, answer: &mut Value) {
    answer["unit"] = json!(match axis.unit {
        GroupUnit::Day => "day",
        GroupUnit::Week => "week",
        GroupUnit::Month => "month",
    });
    answer["from"] = json!(axis.steps.first());
    answer["to"] = json!(axis.steps.last());
    if axis.undated > 0 {
        answer["undated"] = json!(axis.undated);
    }
    if axis.cut {
        answer["cut"] = json!(true);
    }
}

impl<S: Store> Workspace<S> {
    fn charts_of(&mut self, page: &PageId) -> Result<Vec<ChartName>, Failure> {
        let mut known = HashSet::new();
        let mut views = self.views(page, 0, usize::MAX)?;
        views.retain(|view| view.kind == BlockKind::Chart && known.insert(view.block.clone()));
        let named = views.into_iter().map(|view| ChartName {
            page: page.clone(),
            chart: view.block,
            title: view.title,
            may_change: false,
        });
        Ok(named.collect())
    }

    pub(crate) fn charts_listed(&mut self, page: &PageId) -> Answer {
        Ok(self.charts_of(page)?.iter().map(ChartName::json).collect())
    }

    pub fn asked_chart(
        &mut self,
        actor: &Actor,
        args: &Value,
    ) -> Result<(ChartName, ChartRead), Failure> {
        let call = &Call {
            permission: &self.authority(actor)?,
            actor,
            args,
            changed: &mut Vec::new(),
        };
        let page = self.any_page_id(call, call.required("page")?)?;
        let given = call.required("chart")?;
        let charts = match self.hidden_template(call.permission, &page)? {
            Some(_) => Vec::new(),
            None => self.charts_of(&page)?,
        };
        let titles = charts.iter().map(|named| named.title.clone());
        let ids = charts.iter().map(|named| named.chart.clone());
        let chart = pick(given, "Chart", ids.zip(titles).collect())?;
        let named = charts.into_iter().find(|named| named.chart == chart);
        let mut named = named.ok_or(Error::NotFound)?;
        let allows = self.permission_allows(call.permission, &Scope::Page(page.clone()))?;
        named.may_change = allows.apply || allows.propose;
        let setup = chart::stored(self.page_doc(&page)?, &chart).ok_or(Error::NotFound)?;
        if let Some(source) = &setup.source
            && !self.reads_scope(call.permission, &source.scope())?
        {
            return Ok((named, ChartRead::Drawn(Box::new(Chart::unseen(setup)))));
        }
        for scope in self.chart_scopes(&page, &chart)? {
            if !self.may_read(call, &scope)? {
                let denied = Error::Denied {
                    capability: Capability::Read,
                    table: String::new(),
                };
                return Err(denied.into());
            }
        }
        let read = self.read_chart(&page, &chart)?.ok_or(Error::NotFound)?;
        Ok((named, read))
    }

    pub(crate) fn chart_read(&mut self, call: &Call) -> Answer {
        let (named, read) = self.asked_chart(call.actor, call.args)?;
        let chart = self.finish(&named.page, &named.chart, read)?;
        Ok(named.answer(&chart))
    }
}
