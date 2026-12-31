use std::collections::HashMap;

use liquid_core::{
    BlockId, Found, IndexEntry, IndexMatch, IndexWrite, PageId, Store, search_words,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{keyed, store};

const KINDS: [Found; 8] = [
    Found::Row,
    Found::Page,
    Found::Text,
    Found::Comment,
    Found::Table,
    Found::Source,
    Found::Media,
    Found::View,
];

const WORDS: [&str; 24] = [
    "saf",
    "safari",
    "Safe",
    "sand",
    "s",
    "S.",
    "café",
    "CAFE\u{301}",
    "cafe",
    "straße",
    "naïve",
    "mañana",
    "日本語",
    "日本",
    "😀",
    "a-b",
    "12",
    "1.5",
    "İstanbul",
    "ﬁn",
    "end.\nNew",
    "e\u{308}s",
    "x",
    "the",
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % most
    }

    fn text(&mut self) -> String {
        let length = [1, 3, 12, 40, 160][self.below(5)];
        let words = (0..length).map(|_| WORDS[self.below(WORDS.len())]);
        words
            .collect::<Vec<_>>()
            .join([" ", ", ", "\n"][self.below(3)])
    }
}

type Hits = Vec<(Found, IndexMatch, Option<String>)>;

fn prefix(word: &str) -> String {
    format!("\"{word}\"*")
}

fn ranks(db: &Connection, word: &str, found: Found) -> HashMap<String, (f64, IndexMatch)> {
    let sql = "SELECT block, MIN(rank), page, held_by FROM (SELECT CASE WHEN instr(id, '#') > 0
               THEN substr(id, 1, instr(id, '#') - 1) ELSE id END AS block, rank, page, held_by
               FROM search WHERE search MATCH ?1 AND found = ?2) GROUP BY block";
    let mut asked = db.prepare(sql).unwrap();
    let ranks = asked.query_map([prefix(word).as_str(), found.word()], |row| {
        let id: String = row.get(0)?;
        let (page, table): (Option<String>, Option<String>) = (row.get(2)?, row.get(3)?);
        let hit = IndexMatch {
            id: id.clone(),
            page: page.and_then(|page| PageId::parse(&page)),
            table: table.and_then(|table| BlockId::parse(&table)),
        };
        Ok((id, (row.get(1)?, hit)))
    });
    ranks.unwrap().collect::<Result<_, _>>().unwrap()
}

fn best_text(db: &Connection, words: &[String], found: Found, id: &str) -> Option<String> {
    let any = words.iter().map(|word| prefix(word)).collect::<Vec<_>>();
    let sql = "SELECT CASE WHEN found IN ('text', 'row', 'comment')
                 THEN snippet(search, 3, '', '', '…', 12) ELSE text END FROM search
                 WHERE search MATCH ?1 AND found = ?2 AND rowid IN (
                   SELECT row FROM search_rows WHERE found = ?2 AND id >= ?3 AND id < ?4)
                 ORDER BY length(highlight(search, 3, char(1), '')) - length(text) DESC,
                   length(id), id LIMIT 1";
    let asked = params![any.join(" OR "), found.word(), id, format!("{id}$")];
    db.query_row(sql, asked, |row| row.get(0))
        .optional()
        .unwrap()
}

fn one_by_one(db: &Connection, words: &[String], limit: usize) -> Hits {
    let mut hits = Hits::new();
    for found in KINDS {
        let mut here = ranks(db, &words[0], found);
        for word in &words[1..] {
            let more = ranks(db, word, found);
            here.retain(|id, (rank, _)| {
                let more = more.get(id).map(|(more, _)| *rank += more);
                more.is_some()
            });
        }
        let mut here: Vec<_> = here.into_values().collect();
        here.sort_by(|(a, one), (b, other)| a.total_cmp(b).then_with(|| one.id.cmp(&other.id)));
        hits.extend(here.into_iter().take(limit).map(|(_, hit)| {
            let text = best_text(db, words, found, &hit.id);
            (found, hit, text)
        }));
    }
    hits
}

#[test]
fn one_search_finds_ranks_and_quotes_like_one_for_each_kind() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut replica = store();
    let mut writes = Vec::new();
    for at in 0..900 {
        let found = KINDS[dice.below(KINDS.len())];
        let id = PageId::new().unwrap().to_string();
        let page = (at % 5 > 0).then(|| PageId::new().unwrap());
        let table = (at % 3 > 0).then(|| BlockId::new().unwrap());
        let chunks = if found == Found::Text {
            dice.below(6)
        } else {
            0
        };
        for chunk in 0..=chunks {
            let id = match found {
                Found::Text => format!("{id}#{chunk}"),
                _ => id.clone(),
            };
            let entry = Some(IndexEntry {
                page: page.clone(),
                table: table.clone(),
                text: dice.text(),
            });
            writes.push(IndexWrite { found, id, entry });
        }
    }
    replica.index(&writes, None).unwrap();
    for write in writes.iter_mut().step_by(7) {
        write.entry = write.entry.take().filter(|_| dice.below(2) == 0);
        if let Some(entry) = &mut write.entry {
            entry.text = dice.text();
        }
    }
    let again: Vec<IndexWrite> = writes.iter().step_by(7).cloned().collect();
    replica.index(&again, None).unwrap();

    let mut asked = Vec::new();
    for _ in 0..80 {
        let words = (0..1 + dice.below(3)).map(|_| WORDS[dice.below(WORDS.len())]);
        let words = search_words(&words.collect::<Vec<_>>().join(" "));
        if words.is_empty() {
            continue;
        }
        let limit = [1, 5, 20][dice.below(3)];
        let hits = replica.matched(&words, &KINDS, limit).unwrap();
        let quoted = hits.into_iter().map(|(found, hit)| {
            let text = replica.matched_text(&words, found, &hit.id).unwrap();
            (found, hit, text)
        });
        let quoted: Hits = quoted.collect();
        asked.push((words, limit, quoted));
    }
    drop(replica);
    let db = keyed();
    let found: usize = asked.iter().map(|(.., hits)| hits.len()).sum();
    assert!(found > 500, "{found}");
    for (words, limit, hits) in asked {
        assert_eq!(hits, one_by_one(&db, &words, limit), "{words:?}");
    }
}
