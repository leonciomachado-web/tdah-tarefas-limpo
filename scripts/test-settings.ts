import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.settings-test.db");

const { getSettings, updateSettings } = await import("../lib/settings.ts");

const defaults = await getSettings();
ok(defaults.workStart === "09:00", "default workStart é 09:00");
ok(defaults.workEnd === "18:00", "default workEnd é 18:00");
ok(defaults.lunchMin === 60, "default lunchMin é 60");
ok(defaults.dayStartOffsetH === 0, "default dayStartOffsetH é 0 (vira à meia-noite)");

const updated = await updateSettings({ workStart: "08:00", dayStartOffsetH: 3 });
ok(updated.workStart === "08:00", "updateSettings atualiza workStart");
ok(updated.dayStartOffsetH === 3, "updateSettings atualiza dayStartOffsetH");

const reread = await getSettings();
ok(reread.workStart === "08:00", "getSettings lê o valor persistido, não recria default");

report();
