@echo off
setlocal
set PORT=3010
set DIR=%~dp0
set DIR=%DIR:~0,-1%

set CHROME="C:\Program Files\Google\Chrome\Application\chrome.exe"
set EDGE="C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
if exist %CHROME% (set BROWSER=%CHROME%) else (set BROWSER=%EDGE%)

powershell -NoProfile -Command "if (Get-NetTCPConnection -State Listen -LocalPort %PORT% -ErrorAction SilentlyContinue) { exit 1 } else { exit 0 }"
if %ERRORLEVEL%==1 (
    echo Tarefas ja esta rodando. Abrindo a janela do app...
    start "" %BROWSER% --user-data-dir="%LOCALAPPDATA%\ChromeAppTarefas" --app=http://localhost:%PORT% --window-size=1400,900
    goto :fim
)

echo Iniciando o Tarefas...
cd /d "%DIR%"

rem Havendo interface ja exportada, o servidor sobe primeiro e a compilacao vem depois, com
rem o app no ar (ele le a pasta a cada pedido). Sem export, ou com rotas devolvidas ao Node,
rem compila antes de subir.
set COMPILA_DEPOIS=
if exist "%DIR%\.next-estatico-bom\index.html" if not defined RUST_ANYTHING_UNIT_TAREFAS_API set COMPILA_DEPOIS=1
if defined COMPILA_DEPOIS goto :ambiente

rem Compila so quando necessario: compara a data de .next\BUILD_ID com a data
rem do arquivo mais recente em app\, lib\, public\, next.config.js e
rem package.json. node_modules fica de fora de proposito (custo de varrer um
rem diretorio enorme toda vez que o app abre) -- se so uma dependencia mudou
rem (ex.: npm install manual, sem tocar em codigo do projeto), rode
rem "npm run build" a mao uma vez depois.
echo Verificando se e preciso recompilar...
set PRECISA_BUILD=0
if not exist "%DIR%\.next\BUILD_ID" (
    set PRECISA_BUILD=1
) else (
    powershell -NoProfile -Command "$dir = '%DIR%'; $candidatos = @(); foreach ($pasta in @('app','lib','public')) { $p = Join-Path $dir $pasta; if (Test-Path $p) { $candidatos += Get-ChildItem -Path $p -Recurse -File -ErrorAction SilentlyContinue } }; foreach ($arquivo in @('next.config.js','package.json')) { $p = Join-Path $dir $arquivo; if (Test-Path $p) { $candidatos += Get-Item $p } }; if ($candidatos.Count -eq 0) { exit 0 }; $maisRecente = ($candidatos | Sort-Object LastWriteTime -Descending | Select-Object -First 1).LastWriteTime; $buildId = (Get-Item (Join-Path $dir '.next\BUILD_ID')).LastWriteTime; if ($maisRecente -gt $buildId) { exit 1 } else { exit 0 }"
    if errorlevel 1 set PRECISA_BUILD=1
)

if %PRECISA_BUILD%==1 (
    echo Codigo mudou desde o ultimo build ^(ou build nao existe^). Compilando...
    call npm run build
    if errorlevel 1 if not exist ".next-estatico-bom\index.html" (
        echo.
        echo ERRO: a compilacao falhou -- veja a mensagem acima.
        echo O servidor NAO foi iniciado. Corrija o erro e rode iniciar.bat de novo.
        goto :fim
    )
)

:ambiente
rem Projeto Rust (30/11/2026, ok do usuário): a porta 3010 e do servidor Rust
rem (.rust-frente\server.exe). No modo com Node ele sobe o node server.mjs numa porta
rem interna e repassa o que nao foi portado. TAREFAS_PORTA_PUBLICA
rem diz que o navegador fala com a 3010. DATABASE_URL explicito para o
rem Rust e o Node abrirem o mesmo tarefas.db. Voltar ao Node puro: feche a janela
rem do servidor e rode iniciar-so-node.bat. Devolver so as rotas ao Node, sem
rem trocar o servidor: RUST_ANYTHING_UNIT_TAREFAS_API=original antes de iniciar.
set TAREFAS_PORTA_PUBLICA=%PORT%
set DATABASE_URL=file:%DIR:\=/%/tarefas.db
rem F7: as paginas saem de .next-estatico-bom, o ultimo export que deu certo. Havendo
rem export, o server.exe sobe SEM o Node. Sem nenhum, sobe com o Node, como antes.
rem O Node continua so para compilar. Voltar atras: apague a linha do TAREFAS_SEM_NODE.
set TAREFAS_ESTATICO=
set TAREFAS_SEM_NODE=
if defined COMPILA_DEPOIS goto :servidor
node scripts\build-estatico.mjs
if errorlevel 1 echo AVISO: a interface nao foi recompilada. Vale a ultima que deu certo, se houver.
:servidor
if exist "%DIR%\.next-estatico-bom\index.html" set TAREFAS_ESTATICO=%DIR%\.next-estatico-bom
if defined TAREFAS_ESTATICO if not defined RUST_ANYTHING_UNIT_TAREFAS_API set TAREFAS_SEM_NODE=1
start "Tarefas - servidor (feche esta janela para parar)" cmd /k ""%DIR%\.rust-frente\server.exe""

echo Aguardando o servidor ficar pronto...
set TENTATIVAS=0
:espera
set /a TENTATIVAS+=1
timeout /t 1 /nobreak >nul
rem O timeout precisa ser generoso: em modo dev o Next compila a pagina sob
rem demanda e a primeira resposta leva varios segundos. Com timeout curto o
rem teste NUNCA passa e o loop fica preso pra sempre, mesmo com o servidor
rem saudavel -- a janela do app simplesmente nunca abre. Enquanto o servidor
rem ainda nao escuta a conexao e recusada na hora, entao o loop continua
rem girando rapido; o timeout longo so pesa depois que ele sobe.
powershell -NoProfile -Command "try { Invoke-WebRequest -Uri http://localhost:%PORT% -UseBasicParsing -TimeoutSec 120 | Out-Null; exit 0 } catch { exit 1 }"
if not errorlevel 1 goto abrir
if %TENTATIVAS% GEQ 5 (
    echo O servidor demorou demais para responder. Abrindo a janela assim mesmo.
    echo Se aparecer erro de conexao, espere alguns segundos e recarregue com F5.
    goto abrir
)
goto espera

:abrir
rem Perfil proprio (--user-data-dir): a janela do app nao divide o processo do Chrome de navegacao.
start "" %BROWSER% --user-data-dir="%LOCALAPPDATA%\ChromeAppTarefas" --app=http://localhost:%PORT% --window-size=1400,900

if not defined COMPILA_DEPOIS goto :fim
echo Conferindo a interface. O app ja esta no ar.
node scripts\build-estatico.mjs
if errorlevel 1 echo AVISO: a interface nao foi recompilada. Vale a anterior.
if errorlevel 1 pause

:fim
endlocal
