//! Jobs do app Tarefas (F4). Cada job expõe `rodar(pool, ..., agora)`: o
//! relógio (e a pasta dos transcripts, no backstop) entra por parâmetro, para a
//! conferência contra o TS rodar com hora fixa e fixtures sintéticos. O binário
//! `tarefas-jobs` usa sempre a hora real e as pastas reais.

pub mod arquivar_concluidas;
pub mod aviso_contador;
pub mod backstop;
pub mod caixa_celular;
pub mod calendario_diff;
pub mod checkin_manha_envio;
pub mod checkin_manha_leitura;
pub mod checkin_noite_envio;
pub mod checkin_noite_fechamento;
pub mod comum;
pub mod contexto;
pub mod digest;
pub mod email_limpar;
pub mod icm_varredura;
pub mod migrar;
pub mod ntfy;
pub mod pasta;
pub mod sessoes_varredura;
pub mod snapshot;
pub mod timer_cutoff;
pub mod verificar_digest;
pub mod verificar_schema;
pub mod vigia_coletar;
pub mod vigia_prazo_fatal;
pub mod vigia_waiting;

#[cfg(test)]
mod testes_rotinas;

use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, conectar};

/// Nomes aceitos por `tarefas-jobs job <nome>`.
pub const JOBS: &[&str] = &[
    timer_cutoff::NOME,
    backstop::NOME,
    verificar_digest::NOME,
    sessoes_varredura::NOME,
    vigia_waiting::NOME,
    checkin_manha_envio::NOME,
    checkin_manha_leitura::NOME,
    checkin_noite_envio::NOME,
    checkin_noite_fechamento::NOME,
    digest::NOME,
    arquivar_concluidas::NOME,
    verificar_schema::NOME,
    vigia_prazo_fatal::NOME,
    aviso_contador::NOME,
    caixa_celular::NOME,
    icm_varredura::NOME,
    email_limpar::NOME,
    NOME_CALENDARIO_DIFF,
];

/// Imprime o diff do `sincronizar-calendario` (só leitura, sem JobRun nem ping).
pub const NOME_CALENDARIO_DIFF: &str = "calendario-diff";

/// O que muda entre a rotina real e a conferência.
pub struct Contexto {
    pub agora: Ms,
    /// Pasta `Projects` dos transcripts (backstop). `None` = a do TS.
    pub raiz_projects: Option<String>,
    /// Arquivo de estado e Twilio do vigia de prazo fatal. `None` = o
    /// job se recusa a rodar (conferência que esqueceu de trocar os reais).
    pub vigia: Option<vigia_prazo_fatal::Caminhos>,
}

impl Contexto {
    pub fn real() -> Self {
        Contexto { agora: Ms::agora(), raiz_projects: None, vigia: vigia_prazo_fatal::Caminhos::reais() }
    }
}

/// Roda um job inteiro como a rotina espera: imprime a linha de resultado,
/// pinga o monitor e devolve o código de saída (0 ok, 1 erro, 2 nome errado).
pub async fn executar(nome: &str, ctx: &Contexto) -> i32 {
    match nome {
        timer_cutoff::NOME => {
            let codigo = rodar_e_imprimir(nome, |pool| async move {
                timer_cutoff::rodar(&pool, ctx.agora).await.map(|s| (s.ok, s.linha()))
            })
            .await;
            comum::pingar_monitor(timer_cutoff::VAR_PING, codigo == 0).await;
            codigo
        }
        backstop::NOME => {
            let Some(raiz) = ctx.raiz_projects.clone().or_else(backstop::raiz_projetos) else {
                eprintln!("job-{nome}: desligado, defina TAREFAS_CLAUDE_PROJECTS_DIR ou TAREFAS_WORKSPACE_ROOT");
                return 1;
            };
            let raiz = raiz.as_str();
            let codigo = rodar_e_imprimir(nome, |pool| async move {
                backstop::rodar(&pool, raiz, ctx.agora).await.map(|s| (s.ok, s.linha()))
            })
            .await;
            comum::pingar_monitor(backstop::VAR_PING, codigo == 0).await;
            codigo
        }
        // A rotina deste job nunca teve monitor: sem ping.
        verificar_digest::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                verificar_digest::rodar(&pool, ctx.agora)
                    .await
                    .map(|s| (s != verificar_digest::Status::AlertaFalhou, s.linha()))
            })
            .await
        }
        // Sem monitor na rotina antiga: sem ping.
        verificar_schema::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                verificar_schema::rodar(&pool, ctx.agora)
                    .await
                    .map(|s| (s != verificar_schema::Status::AlertaFalhou, s.linha()))
            })
            .await
        }
        // Também sem monitor na rotina antiga: sem ping.
        vigia_waiting::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                vigia_waiting::rodar(&pool, ctx.agora)
                    .await
                    .map(|s| (s.status != vigia_waiting::Status::AlertaFalhou, s.linha()))
            })
            .await
        }
        // As rotinas dos quatro check-ins não têm monitor.
        checkin_manha_envio::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                checkin_manha_envio::rodar(&pool, ctx.agora)
                    .await
                    .map(|s| (s != checkin_manha_envio::Status::Erro, s.linha()))
            })
            .await
        }
        checkin_manha_leitura::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                checkin_manha_leitura::rodar(&pool, ctx.agora)
                    .await
                    .map(|s| (s != checkin_manha_leitura::Status::Erro, s.linha()))
            })
            .await
        }
        checkin_noite_envio::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                checkin_noite_envio::rodar(&pool, ctx.agora).await.map(|s| linha_noite(checkin_noite_envio::NOME, s))
            })
            .await
        }
        checkin_noite_fechamento::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                checkin_noite_fechamento::rodar(&pool, ctx.agora)
                    .await
                    .map(|s| linha_noite(checkin_noite_fechamento::NOME, s))
            })
            .await
        }
        // Sem monitor na rotina .cmd.
        digest::NOME => rodar_e_imprimir(nome, |pool| async move {
            digest::rodar(&pool, ctx.agora).await.map(|s| linha_noite(digest::NOME, s))
        })
        .await,
        arquivar_concluidas::NOME => {
            let codigo = arquivar(ctx.agora).await;
            comum::pingar_monitor(arquivar_concluidas::VAR_PING, codigo == 0).await;
            codigo
        }
        sessoes_varredura::NOME => {
            let codigo = varrer_sessoes(ctx.agora).await;
            comum::pingar_monitor(sessoes_varredura::VAR_PING, codigo == 0).await;
            codigo
        }
        // Sem monitor: a rotina antiga não tinha ping (o VPS vigia o sinal vivo).
        vigia_prazo_fatal::NOME => vigiar_prazos(ctx).await,
        NOME_CALENDARIO_DIFF => diff_calendario().await,
        aviso_contador::NOME => {
            rodar_e_imprimir(nome, |pool| async move { aviso_contador::executar(&pool, ctx.agora).await }).await
        }
        caixa_celular::NOME => {
            rodar_e_imprimir(nome, |pool| async move { caixa_celular::rodar(&pool, ctx.agora).await }).await
        }
        icm_varredura::NOME => {
            rodar_e_imprimir(nome, |pool| async move {
                icm_varredura::rodar(&pool, &pasta::raiz(), ctx.agora).await
            })
            .await
        }
        email_limpar::NOME => {
            rodar_e_imprimir(nome, |pool| async move { email_limpar::rodar(&pool, ctx.agora).await }).await
        }
        _ => {
            eprintln!("job desconhecido: {nome} (aceitos: {})", JOBS.join(", "));
            2
        }
    }
}

/// Saída e linha dos dois check-ins da noite e do digest.
fn linha_noite(nome: &str, s: checkin_noite_envio::Status) -> (bool, String) {
    (s != checkin_noite_envio::Status::Erro, format!("job-{nome}: {}", s.gravado()))
}

/// Abre o banco, roda o job e imprime a linha. `Err` do job = falhou antes de
/// existir JobRun (ou ao gravar o erro nele).
async fn rodar_e_imprimir<F, Fut>(nome: &str, job: F) -> i32
where
    F: FnOnce(SqlitePool) -> Fut,
    Fut: std::future::Future<Output = tarefas_dados::Resultado<(bool, String)>>,
{
    match abrir().await {
        Ok(pool) => match job(pool).await {
            Ok((ok, linha)) => {
                println!("{linha}");
                if ok { 0 } else { 1 }
            }
            Err(e) => {
                eprintln!("job-{nome}: falhou antes do JobRun: {e}");
                1
            }
        },
        Err(msg) => {
            eprintln!("job-{nome}: {msg}");
            1
        }
    }
}

/// Sem JobRun: a saída são as linhas do próprio job e o erro no stderr. As três
/// variáveis são obrigatórias; sem uma delas nada é copiado nem apagado.
async fn arquivar(agora: Ms) -> i32 {
    use arquivar_concluidas as job;
    let rodada = async {
        let exigir = |var: &str| {
            std::env::var(var).ok().filter(|v| !v.is_empty()).ok_or_else(|| format!("{var} não definido"))
        };
        let arquivo = exigir(job::VAR_ARQUIVO)?;
        let backups = exigir(job::VAR_BACKUP)?;
        let pool = abrir().await?;
        job::rodar(&pool, &arquivo, &backups, agora).await
    };
    match rodada.await {
        Ok(()) => 0,
        Err(msg) => {
            eprintln!("job-{}: {msg}", job::NOME);
            1
        }
    }
}

/// Roda a cada minuto e só abre o banco quando alguém espera, como o TS. O
/// `DATABASE_URL` é exigido sempre: rotina mal configurada não pode passar por
/// "ok" até a hora do alarme.
async fn varrer_sessoes(agora: Ms) -> i32 {
    use sessoes_varredura as job;
    if std::env::var("DATABASE_URL").map_or(true, |u| u.is_empty()) {
        eprintln!("job-{}: DATABASE_URL não definido", job::NOME);
        return 1;
    }
    // A regra das 24 h usa o relógio real, não o do contexto.
    let pendentes = job::listar_pendentes(&tarefas_transcripts::sistema::diretorio_sidecars_aprovacao(), Ms::agora());
    if pendentes.is_empty() {
        println!("{}", job::Saida { status: job::Status::Ok, avisadas: 0 }.linha());
        return 0;
    }
    rodar_e_imprimir(job::NOME, |pool| async move {
        job::rodar(&pool, &pendentes, agora)
            .await
            .map(|s| (s.status != job::Status::AlertaFalhou, s.linha()))
    })
    .await
}

/// Sem JobRun: a saída são as linhas do job; 1 se algum degrau não saiu.
async fn vigiar_prazos(ctx: &Contexto) -> i32 {
    use vigia_prazo_fatal as job;
    let rodada = async {
        let caminhos = ctx.vigia.as_ref().ok_or_else(|| "sem os caminhos do vigia".to_string())?;
        let pool = abrir().await?;
        job::rodar(&pool, caminhos, ctx.agora).await
    };
    match rodada.await {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(msg) => {
            // `eprintln!` derruba o processo com o log sem escrita.
            let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("job-{}: {msg}\n", job::NOME));
            1
        }
    }
}

const TENTATIVAS: usize = 3;

/// `tarefas-jobs tem-caixa`: 0 se há anotação marcada para o Claude organizar, 3 se não há. Cada anotação
/// justifica até 3 chamadas: a que o Claude não entendeu fica na caixa, sem gastar uma chamada por hora.
pub async fn tem_caixa() -> i32 {
    let rodada = async {
        let pool = abrir().await?;
        ha_para_organizar(&pool, Ms::agora()).await.map_err(|e| e.to_string())
    };
    match rodada.await {
        Ok(true) => 0,
        Ok(false) => 3,
        Err(msg) => {
            eprintln!("tem-caixa: {msg}");
            1
        }
    }
}

async fn ha_para_organizar(pool: &SqlitePool, agora: Ms) -> tarefas_dados::Resultado<bool> {
    use tarefas_dados::avisos::{TENTATIVAS_DA_CAIXA, marcar};
    let mut ha = false;
    for c in tarefas_dados::capturas::pendentes(pool).await?.iter().filter(|c| c.estado == "claude") {
        for n in 1..=TENTATIVAS {
            if marcar(pool, &format!("{TENTATIVAS_DA_CAIXA}{}:{n}", c.id), agora).await? {
                ha = true;
                break;
            }
        }
    }
    Ok(ha)
}

/// O pool pelo `DATABASE_URL`, obrigatório: sem ele o job não adivinha banco.
async fn abrir() -> Result<SqlitePool, String> {
    let url = std::env::var("DATABASE_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| "DATABASE_URL não definido".to_string())?;
    conectar(&url).await.map_err(|e| format!("não abriu o banco: {e}"))
}

/// Saída = o JSON do script TS; erro no stderr e saída 1 (o TS cai com a pilha).
async fn diff_calendario() -> i32 {
    let rodada = async {
        let pool = abrir().await?;
        let estado = calendario_diff::carregar_estado(&calendario_diff::caminho_estado());
        calendario_diff::montar(&pool, &estado).await
    };
    match rodada.await {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(msg) => {
            eprintln!("job-{NOME_CALENDARIO_DIFF}: {msg}");
            1
        }
    }
}
