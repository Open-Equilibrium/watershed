import { action, app, number, query, table, text } from "liquid:app";

const scores = table("Scores", { player: text(), points: number() });

export default app({
  tables: { scores },
  queries: { best: query((db) => db.table(scores).list({ sort: { field: "points", desc: true }, limit: 5 }).map((row) => row.fields)) },
  actions: {
    seed: action({ description: "Add three rival scores" }, (db) => {
      if (db.table(scores).list({ limit: 1 }).length === 0) for (const [player, points] of [["Moss", 24], ["Reed", 15], ["Fern", 8]] as const) db.table(scores).insert({ player, points });
    }),
    score: action({ description: "Save a score", args: { player: text(), points: number() } }, (db, { player, points }: { player: string; points: number }) => db.table(scores).insert({ player, points })),
  },
});
