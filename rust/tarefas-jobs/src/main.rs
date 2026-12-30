//! `tarefas-jobs job <nome>`: o que as rotinas `.cmd` chamavam com `npx tsx
//! scripts\job-<nome>.ts`. Relógio e pastas sempre reais; o código de saída é o do job.

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let codigo = match args.as_slice() {
        [cmd, nome] if cmd == "job" => tarefas_jobs::executar(nome, &tarefas_jobs::Contexto::real()).await,
        // Só o vigia de prazo fatal tem ensaio: imprime sem enviar nem gravar.
        [cmd, nome, flag] if cmd == "job" && nome == tarefas_jobs::vigia_prazo_fatal::NOME && flag == "--simular" => {
            let mut ctx = tarefas_jobs::Contexto::real();
            if let Some(v) = ctx.vigia.as_mut() {
                v.simular = true;
            }
            tarefas_jobs::executar(nome, &ctx).await
        }
        [cmd, origem, destino] if cmd == "snapshot" => tarefas_jobs::snapshot::executar(origem, destino).await,
        [cmd] if cmd == "migrar" => tarefas_jobs::migrar::executar(None).await,
        [cmd, pasta] if cmd == "migrar" => tarefas_jobs::migrar::executar(Some(pasta)).await,
        [cmd] if cmd == "tem-caixa" => tarefas_jobs::tem_caixa().await,
        // Gancho SessionStart do Claude Code: nunca falha.
        [cmd, resto @ ..] if cmd == "contexto" => tarefas_jobs::contexto::executar(resto),
        // Coletor do `vigia-prazos`: só lê os bancos e grava os dois JSON.
        [cmd] if cmd == tarefas_jobs::vigia_coletar::NOME => tarefas_jobs::vigia_coletar::executar(None).await,
        [cmd, saida] if cmd == tarefas_jobs::vigia_coletar::NOME => {
            tarefas_jobs::vigia_coletar::executar(Some(saida)).await
        }
        _ => {
            eprintln!("uso: tarefas-jobs job <nome>   (nomes: {})\n     tarefas-jobs migrar [pasta]", tarefas_jobs::JOBS.join(", "));
            2
        }
    };
    std::process::exit(codigo);
}
