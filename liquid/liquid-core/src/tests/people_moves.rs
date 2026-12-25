use std::collections::BTreeMap;

use super::wander::{Dice, joined_by};
use super::*;
use crate::{Passage, SectionEdit, TextMark, WorkTaken, WorkedOn};

const WORDS: [&str; 5] = ["todo", "Milk", "Milk and eggs", "Call Anna tomorrow", "1"];

#[derive(Clone, Debug)]
struct Line {
    text: String,
    by_person: bool,
    link: Option<(usize, bool)>,
}

type Placed = (Line, (usize, usize));

#[derive(Clone, Debug)]
struct Part {
    block: BlockId,
    lines: Vec<Line>,
}

struct Shared {
    here: Workspace<Flaky>,
    dice: Dice,
    page: PageId,
    agent: Actor,
    parts: Vec<Part>,
    pages: Vec<PageId>,
    count: usize,
    told: Vec<String>,
}

fn person() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn start_of(lines: &[Line], line: usize) -> usize {
    let above = lines[..line].iter();
    1 + above
        .map(|line| line.text.chars().count() + 1)
        .sum::<usize>()
}

fn counted<'a>(lines: impl Iterator<Item = &'a str>) -> BTreeMap<&'a str, usize> {
    let mut found = BTreeMap::new();
    for line in lines {
        *found.entry(line).or_default() += 1;
    }
    found
}

impl Shared {
    fn new(seed: u64) -> Self {
        let mut here = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut here);
        let agent = commands::agent(&mut here, Template::CanManage.id());
        let mut shared = Self {
            here,
            dice: Dice(seed),
            page,
            agent,
            parts: Vec::new(),
            pages: Vec::new(),
            count: 0,
            told: Vec::new(),
        };
        for by_person in [true, false, true] {
            shared.add(by_person);
        }
        shared.add_page();
        shared
    }

    fn act(&mut self, by_person: bool, mutation: Mutation) -> Option<Applied> {
        self.told.push(format!("{by_person} {mutation:?}"));
        let request = Request {
            actor: [self.agent.clone(), person()][usize::from(by_person)].clone(),
            origin: Origin::Ui,
            mutation,
        };
        match self.here.apply(request) {
            Ok(applied) => Some(applied),
            Err(Error::NoChange | Error::Passage(_)) => None,
            Err(error) => panic!("{error:?}\n{}", self.told.join("\n")),
        }
    }

    fn line(&mut self, by_person: bool) -> Line {
        Line {
            text: (*self.dice.one_of(&WORDS).unwrap()).to_owned(),
            by_person,
            link: None,
        }
    }

    fn add(&mut self, by_person: bool) {
        self.count += 1;
        let mut lines = vec![Line {
            text: format!("Part {} of {}", self.count, self.dice.below(90)),
            by_person,
            link: None,
        }];
        for _ in 0..1 + self.dice.below(3) {
            let line = self.line(by_person);
            lines.push(line);
        }
        let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        let add = Mutation::AddSection {
            page: self.page.clone(),
            after: None,
            text: text.join("\n"),
            id: None,
        };
        if let Some(Created::Block { block, .. }) = self.act(by_person, add).unwrap().created {
            self.parts.push(Part { block, lines });
        }
    }

    fn add_page(&mut self) {
        let area = self.here.areas().unwrap()[0].id.clone();
        let create = Mutation::CreatePage {
            area,
            parent: None,
            title: format!("Page {}", self.pages.len()),
            id: None,
            table: None,
        };
        if let Some(Created::Page(page)) = self.act(false, create).unwrap().created {
            self.pages.push(page);
        }
    }

    fn typed(&mut self, on: usize, by_person: bool) {
        let line = self.line(by_person);
        let last = self.parts[on].lines.len() - 1;
        let at = 1 + self.dice.below(last + 1);
        let edits = vec![
            SectionEdit::Split {
                at: start_of(&self.parts[on].lines, at) - 1,
                style: crate::TextStyle::Paragraph,
            },
            SectionEdit::Splice {
                at: start_of(&self.parts[on].lines, at),
                delete: 0,
                insert: line.text.clone(),
            },
        ];
        if self.edit(on, by_person, edits) {
            self.parts[on].lines.insert(at, line);
        }
    }

    fn edit(&mut self, on: usize, by_person: bool, edits: Vec<SectionEdit>) -> bool {
        let edit = Mutation::EditSection {
            page: self.page.clone(),
            block: self.parts[on].block.clone(),
            edits,
        };
        self.act(by_person, edit).is_some()
    }

    fn some_line(&mut self, on: usize) -> Option<usize> {
        let count = self.parts[on].lines.len() - 1;
        (count > 0).then(|| 1 + self.dice.below(count))
    }

    fn linked(&mut self, on: usize, by_person: bool) {
        let Some(line) = self.some_line(on) else {
            return;
        };
        let to = self.dice.below(self.pages.len());
        let part = &self.parts[on];
        let start = start_of(&part.lines, line);
        let mark = SectionEdit::Mark {
            start,
            end: start + part.lines[line].text.chars().count(),
            mark: TextMark::Link(format!("{}{}", crate::PAGE_LINK, self.pages[to])),
        };
        if self.edit(on, by_person, vec![mark]) {
            self.parts[on].lines[line].link = Some((to, by_person));
        }
    }

    fn rewritten(&mut self, new: Vec<(usize, Vec<Placed>)>) {
        let page = self.page.clone();
        let (sheets, _) = self.here.sheets(&page, &[]).unwrap();
        let read: Vec<Vec<String>> = self
            .parts
            .iter()
            .map(|part| {
                let of = |view: &crate::View| view.block == part.block;
                let sheet = sheets
                    .iter()
                    .find(|sheet| sheet.view.as_ref().is_some_and(of));
                let text = sheet.map_or("", |sheet| sheet.text.trim_end());
                text.split("\n\n").map(str::to_owned).collect()
            })
            .collect();
        let passages = new.iter().map(|(on, lines)| {
            let lines = lines
                .iter()
                .map(|(_, (part, line))| read[*part][*line].as_str());
            Passage {
                old: read[*on].join("\n\n"),
                new: lines.collect::<Vec<_>>().join("\n\n"),
            }
        });
        let edit = Mutation::EditPage {
            page,
            read: self.here.history(None, 1).unwrap().remove(0).id,
            passages: passages.collect(),
            hidden: Vec::new(),
        };
        if self.act(false, edit).is_some() {
            for (on, lines) in new {
                self.parts[on].lines = lines.into_iter().map(|(line, _)| line).collect();
            }
        }
    }

    fn placed(&self, on: usize) -> Vec<Placed> {
        let lines = self.parts[on].lines.iter().cloned().enumerate();
        lines.map(|(at, line)| (line, (on, at))).collect()
    }

    fn moved(&mut self, from: usize, into: usize) {
        let Some(line) = self.some_line(from) else {
            return;
        };
        let mut left = self.placed(from);
        let moved = left.remove(line);
        if from == into {
            left.insert(1 + self.dice.below(left.len()), moved);
            return self.rewritten(vec![(from, left)]);
        }
        let mut more = self.placed(into);
        more.insert(1 + self.dice.below(more.len()), moved);
        self.rewritten(vec![(from, left), (into, more)]);
    }

    fn doubled(&mut self, from: usize, into: usize) {
        let Some(line) = self.some_line(from) else {
            return;
        };
        let mut copy = self.placed(from).remove(line);
        copy.0.by_person = false;
        copy.0.link = copy.0.link.map(|(to, _)| (to, false));
        let mut more = self.placed(into);
        more.insert(1 + self.dice.below(more.len()), copy);
        self.rewritten(vec![(into, more)]);
    }

    fn joined(&mut self, on: usize, by_person: bool, allowed: &[usize]) {
        let views = self.here.views(&self.page, 0, 99).unwrap();
        let at = views
            .iter()
            .position(|view| view.block == self.parts[on].block);
        let Some(above) = at.unwrap().checked_sub(1) else {
            return;
        };
        let of = |part: &Part| part.block == views[above].block;
        let Some(into) = self.parts.iter().position(of) else {
            return;
        };
        if !allowed.contains(&into) {
            return;
        }
        let join = Mutation::JoinSection {
            page: self.page.clone(),
            view: views[above + 1].id.clone(),
        };
        self.act(by_person, join).unwrap();
        let lines = std::mem::take(&mut self.parts[on].lines);
        self.parts[into].lines.extend(lines);
    }

    fn broken(&mut self, on: usize) {
        let last = self.parts[on].lines.len() - 1;
        let Some(line) = self.some_line(on).filter(|line| *line < last) else {
            return;
        };
        let views = self.here.views(&self.page, 0, 99).unwrap();
        let view = views
            .into_iter()
            .find(|view| view.block == self.parts[on].block);
        let split = Mutation::BreakSection {
            page: self.page.clone(),
            view: view.unwrap().id,
            at: start_of(&self.parts[on].lines, line) - 1,
            id: None,
        };
        if let Some(Created::Block { block, .. }) = self.act(false, split).unwrap().created {
            let mut lines = self.parts[on].lines.split_off(line);
            lines.remove(0);
            self.parts.push(Part { block, lines });
        }
    }

    fn step(&mut self, allowed: &mut Vec<usize>) {
        let known = self.parts.len();
        allowed.retain(|on| !self.parts[*on].lines.is_empty());
        let (Some(&on), Some(&into)) = (self.dice.one_of(allowed), self.dice.one_of(allowed))
        else {
            return self.add(true);
        };
        let by_person = self.dice.below(2) == 0;
        match self.dice.below(14) {
            0 => self.add(by_person),
            1 | 2 => self.typed(on, by_person),
            3 => self.linked(on, true),
            4 => self.linked(on, by_person),
            5..=7 => self.moved(on, into),
            8 => self.moved(on, on),
            9 => self.doubled(on, into),
            10 | 11 => self.joined(on, false, allowed),
            12 => self.broken(on),
            _ => self.joined(on, by_person, allowed),
        }
        allowed.extend(known..self.parts.len());
        self.agrees();
    }

    fn agrees(&mut self) {
        for part in self
            .parts
            .clone()
            .iter()
            .filter(|part| !part.lines.is_empty())
        {
            let text = text_of(&mut self.here, &self.page, &part.block).unwrap();
            let lines: Vec<&str> = part.lines.iter().map(|line| line.text.as_str()).collect();
            assert_eq!(text, lines.join("\n"), "{}", self.told.join("\n"));
        }
    }

    fn meet(&mut self) {
        let base = self.here.store.inner.clone();
        let there = opened(&base);
        let every: Vec<usize> = (0..self.parts.len()).collect();
        let (some, others) = every.split_at(every.len() / 2);
        let (mut some, mut others) = (some.to_vec(), others.to_vec());
        for _ in 0..3 {
            self.step(&mut some);
        }
        let mine = self.parts.clone();
        let here = std::mem::replace(&mut self.here, there);
        let before = every.len();
        for (at, part) in self.parts.iter_mut().enumerate() {
            if !others.contains(&at) {
                part.lines.clear();
            }
        }
        self.parts.truncate(before);
        for _ in 0..3 {
            self.step(&mut others);
        }
        let theirs = std::mem::replace(&mut self.parts, mine);
        for (at, part) in theirs.into_iter().enumerate() {
            if at >= before {
                self.parts.push(part);
            } else if at >= every.len() / 2 {
                self.parts[at] = part;
            }
        }
        let mut there = std::mem::replace(&mut self.here, here);
        joined_by(&mut self.here, &mut there, base);
        self.told.push("met".into());
        self.agrees();
    }

    fn judged(&self, chosen: &[ActionId]) -> (bool, Option<WorkTaken>) {
        let mut w = opened(&self.here.store.inner);
        let told = w.work_reverted_with(chosen).unwrap();
        if w.revert(&person(), chosen).is_err() {
            return (false, told);
        }
        let views = w.views(&self.page, 0, 99).unwrap();
        let texts = views
            .iter()
            .map(|view| text_of(&mut w, &self.page, &view.block));
        let texts: Vec<String> = texts.map(Option::unwrap_or_default).collect();
        let stand = counted(texts.iter().flat_map(|text| text.split('\n')));
        let lines = || self.parts.iter().flat_map(|part| &part.lines);
        let ours = lines().filter(|line| line.by_person);
        let ours = counted(ours.map(|line| line.text.as_str()));
        let lost: Vec<_> = ours
            .iter()
            .filter(|(text, count)| stand.get(*text).unwrap_or(&0) < *count)
            .collect();
        let works = told.iter().flat_map(|told| &told.work);
        let mut in_text = works.clone().filter(|work| work.on == WorkedOn::Block);
        let context = || {
            format!(
                "{chosen:?}\n{told:?}\n{:#?}\n{}",
                self.parts,
                self.told.join("\n")
            )
        };
        assert!(
            lost.is_empty() || in_text.any(|work| work.shaped),
            "{lost:?} is lost untold\n{}",
            context()
        );
        let area = w.areas().unwrap()[0].id.clone();
        let mut used = 0;
        for (at, page) in self.pages.iter().enumerate() {
            let is_used = lines().any(|line| line.link == Some((at, true)));
            if is_used && w.page_entry(&area, page).unwrap().is_none() {
                used += 1;
            }
        }
        let uses = works.filter(|work| work.on == WorkedOn::Page && work.uses > 0);
        assert!(
            uses.count() >= used,
            "{used} linked Pages are lost untold\n{}",
            context()
        );
        (!lost.is_empty() || used > 0, told)
    }
}

fn opened(base: &MemoryStore) -> Workspace<Flaky> {
    let store = Flaky {
        inner: base.clone(),
        ..Flaky::default()
    };
    Workspace::open(store).unwrap()
}

#[derive(Debug, Default)]
struct Judged {
    needed: usize,
    told: usize,
    asked: usize,
    met: usize,
}

fn owners_are_told(seed: u64, judged: &mut Judged) {
    let mut shared = Shared::new(seed);
    for _ in 0..4 + shared.dice.below(14) {
        if shared.dice.below(6) == 0 {
            shared.meet();
            judged.met += 1;
        } else {
            let mut every = (0..shared.parts.len()).collect();
            shared.step(&mut every);
        }
    }
    let pending = shared.here.store.review_ids().unwrap();
    let mut asked: Vec<Vec<ActionId>> = pending.iter().map(|id| vec![id.clone()]).collect();
    for _ in 0..3 {
        let some = pending.iter().filter(|_| shared.dice.below(3) > 0);
        asked.push(some.cloned().collect());
    }
    asked.push(pending);
    for chosen in asked.iter().filter(|chosen| !chosen.is_empty()) {
        let (is_needed, told) = shared.judged(chosen);
        judged.needed += usize::from(is_needed);
        judged.told += usize::from(told.is_some());
        judged.asked += 1;
    }
}

#[test]
fn what_a_person_typed_or_linked_stays_theirs_wherever_an_agent_moves_it() {
    let mut judged = Judged::default();
    for seed in 0..24 {
        owners_are_told(seed, &mut judged);
    }
    assert!(judged.needed > 50 && judged.met > 20, "{judged:?}");
    assert!(judged.told < 2 * judged.needed, "{judged:?}");
}
