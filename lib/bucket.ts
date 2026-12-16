export type Bucket = "atrasado" | "hoje" | "esta_semana" | "depois" | "sem_data";

interface BucketInput {
  plannedFor: string | null;
  deadline: string | null;
  status: string;
}

function endOfWeek(today: string): string {
  // week ends on Sunday (civil date, lexicographically comparable since it's YYYY-MM-DD)
  const d = new Date(`${today}T00:00:00`);
  const diasAteDomingo = 7 - d.getDay() === 7 ? 0 : 7 - d.getDay();
  d.setDate(d.getDate() + diasAteDomingo);
  // Use local getters, not toISOString() which converts to UTC
  const ano = d.getFullYear();
  const mes = String(d.getMonth() + 1).padStart(2, "0");
  const dia = String(d.getDate()).padStart(2, "0");
  return `${ano}-${mes}-${dia}`;
}

export function bucketOf(task: BucketInput, today: string): Bucket {
  const referencia = task.plannedFor ?? task.deadline;
  if (!referencia) return "sem_data";
  if (referencia < today) return "atrasado";
  if (referencia === today) return "hoje";
  if (referencia <= endOfWeek(today)) return "esta_semana";
  return "depois";
}
