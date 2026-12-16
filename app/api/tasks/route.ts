import { NextRequest, NextResponse } from "next/server";
import { createTask, listTasks, searchTasks, isBlocked } from "@/lib/tasks";
import { belongsInHoje, todayCivilDate, proximoDiaCivil, validarJanelaAgenda } from "@/lib/today";
import { bucketOf } from "@/lib/bucket";
import { capacidadeMin, cargaMin, percentualCarga, corDaCarga } from "@/lib/capacity";
import { getSettings } from "@/lib/settings";
import { regraDeTask, shouldDo } from "@/lib/recurrence";
import { listOcorrenciasNoIntervalo } from "@/lib/ocorrencias";
import { getEventosExternos } from "@/lib/icsCache";

export async function GET(request: NextRequest) {
  const { searchParams } = new URL(request.url);
  try {
    if (searchParams.get("view") === "hoje") {
      const all = await listTasks({});
      const tasks = all.filter((t) => t.status !== "done" && belongsInHoje(t));
      return NextResponse.json({ tasks });
    }
    if (searchParams.get("view") === "agenda") {
      const { from, to } = validarJanelaAgenda(searchParams.get("from"), searchParams.get("to"));
      const settings = await getSettings();
      const todas = (await listTasks({})).filter((t) => t.status !== "done");
      // Tarefas recorrentes ativas (com regra válida e não arquivadas) —
      // isoladas fora do loop de dias porque a lista não muda por dia, só a
      // avaliação de shouldDo() e da ocorrência muda.
      const recorrentesAtivas = todas.filter((t) => t.frequency !== null && t.status !== "done");
      // One query for the whole window, not one per (task, day).
      const concluidas = new Set(
        (await listOcorrenciasNoIntervalo(recorrentesAtivas.map((t) => t.id), from, to))
          .filter((o) => o.completed)
          .map((o) => `${o.taskId}|${o.date}`)
      );

      // Eventos externos (ICS de entrada, cacheado — Task 13) da janela
      // inteira, buscados UMA vez fora do loop de dias (a chamada não
      // depende de `d`, só de from/to). Protegido com try/catch próprio
      // (achado do revisor na Task 15): se a URL do ICS estiver configurada
      // e o TTL tiver vencido, refetchIcsCache propaga qualquer erro
      // (resposta HTTP não-ok, falha de rede) — sem isolar aqui, essa
      // exceção subia até o catch-all da rota e derrubava a resposta
      // INTEIRA de view=agenda com 400, mesmo pra dias sem nada a ver com o
      // calendário externo. Falha transitória de rede não deve derrubar a
      // agenda inteira: trata como "sem eventos externos" e segue.
      let eventosExternosTodos: Awaited<ReturnType<typeof getEventosExternos>> = [];
      try {
        eventosExternosTodos = await getEventosExternos(from, to);
      } catch (err) {
        console.error("Falha ao buscar eventos externos (ICS) — agenda segue sem eles:", err);
      }

      const dias = [];
      for (let d = from; d <= to; d = proximoDiaCivil(d)) {
        // Fallback pra deadline quando plannedFor é nulo — mesma semântica de
        // `referencia` em bucketOf() (lib/bucket.ts). Sem isso, uma tarefa só
        // com deadline (sem plannedFor ainda) não batia aqui (plannedFor !==
        // d) nem em lanes.semData (bucketOf só dá "sem_data" quando os dois
        // campos são nulos) — ficava invisível na agenda inteira.
        const tarefasDoDia = todas.filter((t) => (t.plannedFor ?? t.deadline) === d);
        // Safety net: a recurring task must have plannedFor null (refused on
        // write, see assertRecorrenteSemPlannedFor), but older or manually
        // imported rows may still have it, and a deadline on this day also
        // puts the task in tarefasDoDia. This Set keeps it from being listed
        // twice (which would inflate capacidadeMin/cargaMin).
        const idsJaNoDia = new Set(tarefasDoDia.map((t) => t.id));
        // Mescla ocorrências de tarefas recorrentes devidas neste dia (Task
        // 12) — uma tarefa recorrente não tem plannedFor fixo, então não cai
        // no filtro acima; aparece aqui via regraDeTask/shouldDo, e some
        // assim que a ocorrência daquele dia específico é marcada completed
        // (a Task em si continua ativa pros próximos dias).
        const ocorrenciasDoDia = [];
        for (const t of recorrentesAtivas) {
          if (idsJaNoDia.has(t.id)) continue; // já presente via tarefasDoDia — não duplica
          const regra = regraDeTask(t);
          if (!regra || !shouldDo(d, regra)) continue;
          if (concluidas.has(`${t.id}|${d}`)) continue; // já feita neste dia — não aparece de novo
          ocorrenciasDoDia.push({ ...t, recorrente: true });
        }
        const tarefasDoDiaComRecorrencia = [...tarefasDoDia, ...ocorrenciasDoDia];
        // Mescla eventos externos (ICS de entrada, cacheado — Task 13) do
        // dia — mapeados aqui pra forma que lib/capacity.ts já aceita, sem
        // precisar tocar nesse arquivo (design §3.4).
        const eventosExternos = eventosExternosTodos.filter((e) => e.inicio.startsWith(d));
        const eventosComoTarefa = eventosExternos.map((e) => {
          const duracaoMin = Math.round(
            (new Date(`${e.fim}`).getTime() - new Date(`${e.inicio}`).getTime()) / 60000
          );
          // Evento de dia inteiro (feriado, aniversário) chega do
          // node-ical/icsCache com ~1440min (24h) de duração. Achado do
          // revisor na revisão final da branch F2: sem este tratamento, esse
          // evento é somado como "compromisso com hora" em capacidadeMin
          // (lib/capacity.ts), deixando a capacidade do dia negativa e o dia
          // sempre vermelho/100%, mesmo sem nenhum compromisso real. Com
          // plannedTime:null, capacity.ts não conta o evento como "tem
          // hora" — ele só aparece como card informativo do dia.
          const diaInteiro = duracaoMin >= 1440;
          return {
            id: `externo:${e.inicio}`,
            title: e.titulo,
            workspace: "pessoal",
            status: "todo",
            plannedFor: d,
            plannedTime: diaInteiro ? null : e.inicio.slice(11, 16),
            deadline: null,
            deadlineTime: null,
            estimateMin: diaInteiro ? null : duracaoMin,
            priority: null,
            parentId: null,
            dependsOnId: null,
            sourcePath: null,
            sourceSessionId: null,
            externo: true,
          };
        });
        const tarefasDoDiaFinal = [...tarefasDoDiaComRecorrencia, ...eventosComoTarefa];
        // §6.2: capacidade é por dia (deduz compromissos com hora daquele
        // dia), não um valor único pra todo o intervalo.
        const capacidade = capacidadeMin(settings, tarefasDoDiaFinal);
        const carga = cargaMin(tarefasDoDiaFinal);
        const percentual = percentualCarga(carga, capacidade);
        dias.push({
          data: d,
          capacidadeMin: capacidade,
          cargaMin: carga,
          percentual,
          cor: corDaCarga(percentual),
          tarefas: tarefasDoDiaFinal,
        });
      }

      // "waiting" (marcado à mão) e isBlocked (derivado de dependsOnId
      // apontando pra algo não-done) ocupam a MESMA lane (Aguardando) — são
      // duas causas de "não dá pra tocar agora" com o mesmo tratamento de
      // lane, conforme o design (§11.4 do doc de fase 2). Exclui as duas de
      // atrasado/semData para uma tarefa nunca aparecer em duas lanes ao
      // mesmo tempo.
      const aguardaTerceiroOuBloqueada = (t: (typeof todas)[number]) => t.status === "waiting" || isBlocked(t, todas);
      // Achado da task ad-hoc "liga UI ao PATCH de ocorrência": bucketOf()
      // (lib/bucket.ts) não sabe nada de `frequency` — só olha
      // plannedFor/deadline/status. Pelo design (§3.1/§7.1/§7.2), tarefa
      // recorrente sempre tem `plannedFor: null`, e sua ÚNICA forma de
      // aparecer na agenda é via shouldDo() no merge por dia acima
      // (`ocorrenciasDoDia`) — nunca via bucket/lane estrutural. Sem este
      // filtro, uma recorrente sem `deadline` (o caso comum) caía em
      // bucketOf() === "sem_data" e aparecia PERMANENTEMENTE na lane "Sem
      // data", mesmo em dias em que não está devida — e, pior, sem a data do
      // dia que a lane lateral não tem, a UI não teria como completar só a
      // ocorrência daquele card. `naoRecorrente` exclui `frequency !== null`
      // das 4 lanes (a MESMA condição usada para montar `recorrentesAtivas`
      // acima).
      const naoRecorrente = (t: (typeof todas)[number]) => t.frequency === null;
      // estaSemana: tarefa só-com-deadline (sem plannedFor ainda, nunca
      // triada) cujo bucket é "esta_semana" — sem isso ela só aparece quando
      // o dia do deadline cai dentro do `from..to` pedido (ex.: modo
      // "Semana" com âncora em hoje cobre por coincidência; modo "Dia", ou
      // navegar pra outra semana, não). Igual atrasado/semData, calculada
      // independente do range pedido, sobre TODAS as tarefas. Restrita a
      // `plannedFor == null` porque uma tarefa já planejada (`plannedFor`
      // definido pelo usuário) tem lugar garantido no dia certo quando se
      // navega até lá — não é o caso "invisível" que este achado cobre.
      const lanes = {
        atrasado: todas.filter(
          (t) => naoRecorrente(t) && !aguardaTerceiroOuBloqueada(t) && bucketOf(t, todayCivilDate()) === "atrasado"
        ),
        semData: todas.filter(
          (t) => naoRecorrente(t) && !aguardaTerceiroOuBloqueada(t) && bucketOf(t, todayCivilDate()) === "sem_data"
        ),
        estaSemana: todas.filter(
          (t) =>
            naoRecorrente(t) &&
            !aguardaTerceiroOuBloqueada(t) &&
            t.plannedFor === null &&
            bucketOf(t, todayCivilDate()) === "esta_semana"
        ),
        aguardando: todas.filter((t) => naoRecorrente(t) && aguardaTerceiroOuBloqueada(t)),
      };

      return NextResponse.json({ dias, lanes });
    }
    if (searchParams.get("view") === "concluidas") {
      const todas = await listTasks({ status: "done" });
      todas.sort((a, b) => {
        const da = a.completedAt ? new Date(a.completedAt).getTime() : 0;
        const db = b.completedAt ? new Date(b.completedAt).getTime() : 0;
        return db - da;
      });
      return NextResponse.json({ tasks: todas });
    }
    if (searchParams.get("view") === "busca") {
      const q = searchParams.get("q") ?? "";
      const tasks = await searchTasks(q);
      return NextResponse.json({ tasks });
    }
    const tasks = await listTasks({
      workspace: searchParams.get("workspace") ?? undefined,
      status: searchParams.get("status") ?? undefined,
      dueBefore: searchParams.get("dueBefore") ?? undefined,
    });
    return NextResponse.json({ tasks });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}

export async function POST(request: NextRequest) {
  try {
    const body = await request.json();
    const task = await createTask(body);
    return NextResponse.json({ task }, { status: 201 });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
