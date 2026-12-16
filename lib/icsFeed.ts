interface TaskParaFeed {
  id: string;
  title: string;
  workspace: string;
  deadline: string | null;
  deadlineTime: string | null;
}

function formatarDataICS(data: string, hhmm: string | null): string {
  const dataSemTraco = data.replace(/-/g, "");
  if (!hhmm) return dataSemTraco;
  const [h, m] = hhmm.split(":");
  return `${dataSemTraco}T${h}${m}00`;
}

// Escaping per RFC 5545 §3.3.11; order matters: backslash first, otherwise
// the backslashes inserted by the following escapes would get escaped again.
function escaparTextoICS(texto: string): string {
  return texto.replace(/\\/g, "\\\\").replace(/;/g, "\\;").replace(/,/g, "\\,").replace(/\n/g, "\\n");
}

// Generates the VCALENDAR from tasks with a deadline; Task.id becomes the
// UID, idempotent by construction (never needs googleEventId/diff/mark,
// design §3.6/§5: it's a read, not a write). Filters by deadline != null
// in here too (defensive; Task 17's caller already filters, but this
// function shouldn't blindly trust that).
export function gerarFeedIcs(tasks: TaskParaFeed[]): string {
  const linhas: string[] = [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//tarefas//feed-saida//PT",
    "CALSCALE:GREGORIAN",
  ];

  for (const t of tasks) {
    if (!t.deadline) continue;
    linhas.push("BEGIN:VEVENT");
    linhas.push(`UID:${t.id}@tarefas.local`);
    linhas.push(`SUMMARY:${escaparTextoICS(`[${t.workspace}] ${t.title}`)}`);
    if (t.deadlineTime) {
      linhas.push(`DTSTART:${formatarDataICS(t.deadline, t.deadlineTime)}`);
    } else {
      linhas.push(`DTSTART;VALUE=DATE:${formatarDataICS(t.deadline, null)}`);
    }
    linhas.push("END:VEVENT");
  }

  linhas.push("END:VCALENDAR");
  return linhas.join("\r\n") + "\r\n";
}
