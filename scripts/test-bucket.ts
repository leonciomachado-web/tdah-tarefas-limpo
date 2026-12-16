import { ok, report } from "./test-helpers.ts";
import { bucketOf } from "../lib/bucket.ts";

const HOJE = "2026-07-30"; // Thursday

ok(bucketOf({ plannedFor: "2026-07-28", deadline: null, status: "todo" }, HOJE) === "atrasado", "plannedFor passado = atrasado");
ok(bucketOf({ plannedFor: "2026-07-30", deadline: null, status: "todo" }, HOJE) === "hoje", "plannedFor hoje = hoje");
ok(bucketOf({ plannedFor: "2026-08-01", deadline: null, status: "todo" }, HOJE) === "esta_semana", "plannedFor sábado desta semana = esta_semana");
ok(bucketOf({ plannedFor: "2026-08-10", deadline: null, status: "todo" }, HOJE) === "depois", "plannedFor 11 dias à frente = depois");
ok(bucketOf({ plannedFor: null, deadline: null, status: "todo" }, HOJE) === "sem_data", "sem plannedFor nem deadline = sem_data");

// a completed task never appears in an active bucket; the caller filters
// status='done' beforehand; bucketOf still returns a deterministic value
// (doesn't throw) so it doesn't force a redundant external filter:
ok(bucketOf({ plannedFor: "2026-07-20", deadline: null, status: "done" }, HOJE) === "atrasado", "bucketOf não julga status=done — quem lista filtra antes");

// a deadline without plannedFor counts by the deadline (otherwise the task would "vanish" from the time view):
ok(bucketOf({ plannedFor: null, deadline: "2026-07-29", status: "todo" }, HOJE) === "atrasado", "sem plannedFor, deadline passado = atrasado");
ok(bucketOf({ plannedFor: null, deadline: "2026-08-15", status: "todo" }, HOJE) === "depois", "sem plannedFor, deadline distante = depois (não sem_data)");

report();
