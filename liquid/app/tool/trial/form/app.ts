import { action, app, checkbox, date, number, query, select, table, text } from "liquid:app";

const trips = ["Conference", "Customer", "Training"];
const requests = table("Travel requests", { person: text(), email: text(), trip: select(trips), leaves: date(), nights: number(), rail: checkbox(), reason: text() });

export default app({
  tables: { requests },
  queries: { requests: query((db) => db.table(requests).list({ sort: { field: "leaves" }, limit: 20 }).map((row) => ({ id: row.id, ...row.fields }))) },
  actions: {
    seed: action({ description: "Add a sample request" }, (db) => {
      if (db.table(requests).list({ limit: 1 }).length === 0) db.table(requests).insert({ person: "Tove Lind", email: "tove@example.org", trip: "Training", leaves: "2027-02-03", nights: 2, rail: true, reason: "Rope course" });
    }),
    add: action(
      { description: "Ask for a trip", args: { person: text(), email: text(), trip: select(trips), leaves: date(), nights: number(), rail: checkbox(), reason: text() } },
      (db, row: { person: string; email: string; trip: string; leaves: string; nights: number; rail: boolean; reason: string }) => db.table(requests).insert(row),
    ),
  },
});
