import { action, app, checkbox, number, query, table, text } from "liquid:app";

const berths = table("Berths", { berth: text(), vessel: text(), cargo: text(), moves: number(), planned: number(), eta: text(), held: checkbox() });
const flow = table("Flow", { hour: number(), inbound: number(), outbound: number() });

const SHIPS: [string, string, string, number, number, string, boolean][] = [
  ["N1", "Marit Halvorsen", "Reefer", 412, 480, "14:20", false], ["N2", "Ocean Lark", "Dry", 288, 610, "18:45", false],
  ["N3", "Tern Island", "Mixed", 96, 340, "22:10", true], ["N4", "Kestrel", "Dry", 530, 540, "13:05", false],
  ["S1", "Port of Vigo", "Bulk", 140, 420, "20:30", false], ["S2", "Ingrid Dahl", "Reefer", 222, 260, "15:15", false],
  ["S3", "Calloway", "Mixed", 18, 390, "03:40", true], ["S4", "Blue Marten", "Dry", 366, 505, "17:00", false],
  ["E1", "Sirocco", "Tanker", 74, 120, "16:25", false], ["E2", "Hanne K", "Dry", 201, 450, "21:50", false],
  ["E3", "Aldebaran", "Reefer", 318, 330, "13:40", false], ["E4", "Vesper", "Mixed", 45, 280, "01:10", false],
];

export default app({
  tables: { berths, flow },
  queries: {
    berths: query((db) => db.table(berths).list({ sort: { field: "berth" } }).map((row) => ({ id: row.id, ...row.fields }))),
    flow: query((db) => db.table(flow).list({ sort: { field: "hour" } }).map((row) => row.fields)),
  },
  actions: {
    seed: action({ description: "Fill in a sample shift" }, (db) => {
      if (db.table(berths).list({ limit: 1 }).length) return;
      for (const [berth, vessel, cargo, moves, planned, eta, held] of SHIPS) db.table(berths).insert({ berth, vessel, cargo, moves, planned, eta, held });
      for (let hour = 0; hour < 24; hour++) {
        const inbound = Math.round(90 + 60 * Math.sin((hour - 6) / 3.8) + 22 * Math.sin(hour * 2.1));
        const outbound = Math.round(80 + 48 * Math.sin((hour - 10) / 3.4) + 18 * Math.cos(hour * 1.7));
        db.table(flow).insert({ hour, inbound, outbound });
      }
    }),
    hold: action({ description: "Hold or release a berth", args: { id: text(), held: checkbox() } }, (db, { id, held }: { id: string; held: boolean }) => db.table(berths).update(id, { held })),
  },
});
