@echo off
rem Rollback do projeto Rust (30/11/2026): o iniciar.bat ate essa data, com o Node puro na 3010.
setlocal
set PORT=3010
set DIR=%~dp0
set DIR=%DIR:~0,-1%

set CHROME="C:\Program Files\Google\Chrome\Application\chrome.exe"
set EDGE="C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
if exist %CHROME% (set BROWSER=%CHROME%) else (set BROWSER=%EDGE%)

powershell -NoProfile -Command "if (Get-NetTCPConnection -State Listen -LocalPort %PORT% -ErrorAction SilentlyContinue) { exit 1 } else { exit 0 }"
if %ERRORLEVEL%==1 (
    echo Tarefas is already running. Opening the app window...
    start "" %BROWSER% --user-data-dir="%LOCALAPPDATA%\ChromeAppTarefas" --app=http://localhost:%PORT% --window-size=1400,900
    goto :fim
)

echo Starting Tarefas...
cd /d "%DIR%"

rem Compila so quando necessario: compara a data de .next\BUILD_ID com a data
rem do arquivo mais recente em app\, lib\, public\, next.config.js e
rem package.json. node_modules fica de fora de proposito (custo de varrer um
rem diretorio enorme toda vez que o app abre) -- se so uma dependencia mudou
rem (ex.: npm install manual, sem tocar em codigo do projeto), rode
rem "npm run build" a mao uma vez depois.
echo Checking if a new build is needed...
set PRECISA_BUILD=0
if not exist "%DIR%\.next\BUILD_ID" (
    set PRECISA_BUILD=1
) else (
    powershell -NoProfile -Command "$dir = '%DIR%'; $candidatos = @(); foreach ($pasta in @('app','lib','public')) { $p = Join-Path $dir $pasta; if (Test-Path $p) { $candidatos += Get-ChildItem -Path $p -Recurse -File -ErrorAction SilentlyContinue } }; foreach ($arquivo in @('next.config.js','package.json')) { $p = Join-Path $dir $arquivo; if (Test-Path $p) { $candidatos += Get-Item $p } }; if ($candidatos.Count -eq 0) { exit 0 }; $maisRecente = ($candidatos | Sort-Object LastWriteTime -Descending | Select-Object -First 1).LastWriteTime; $buildId = (Get-Item (Join-Path $dir '.next\BUILD_ID')).LastWriteTime; if ($maisRecente -gt $buildId) { exit 1 } else { exit 0 }"
    if errorlevel 1 set PRECISA_BUILD=1
)

if %PRECISA_BUILD%==1 (
    echo The code changed since the last build ^(or there is no build^). Building...
    call npm run build
    if errorlevel 1 (
        echo.
        echo ERROR: the build failed -- see the message above.
        echo The server was NOT started. Fix the error and run this file again.
        goto :fim
    )
)

start "Tarefas - server (close this window to stop)" cmd /k "npm run start -- -p %PORT%"

echo Waiting for the server...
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
    echo The server took too long to answer. Opening the window anyway.
    echo If you see a connection error, wait a few seconds and press F5.
    goto abrir
)
goto espera

:abrir
rem 17/12/2026: perfil proprio (--user-data-dir), ver iniciar.bat.
start "" %BROWSER% --user-data-dir="%LOCALAPPDATA%\ChromeAppTarefas" --app=http://localhost:%PORT% --window-size=1400,900

:fim
endlocal
