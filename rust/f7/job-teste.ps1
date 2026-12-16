param([string]$Papel = 'principal', [string]$Marca = '', [int]$ComJob = 0)
# Reproduz a queda de janelas do Claude ao parar o servidor (Projeto Tarefas, 07/12/2026).
# Rodar: pwsh -NoProfile -File rust/f7/job-teste.ps1   (usa so processos proprios, nao toca na 3010)
# Esperado: janela depois = 1 (ComJob=0, sem job), 0 (ComJob=1, como era), 1 (ComJob=2, como ficou).
$eu = $PSCommandPath

if ($Papel -eq 'neto') { Start-Sleep 90; return }

if ($Papel -eq 'meio') {
    # faz o papel do Node: abre uma janela com "cmd /c start", como o abrir-claude
    Start-Sleep 2
    cmd.exe /c start /min "teste job" powershell.exe -NoProfile -File "$eu" -Papel neto -Marca $Marca
    Start-Sleep 90; return
}

if ($Papel -eq 'dono') {
    # faz o papel do server.exe: mesmo Job Object de rust/app/src/original.rs
    Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class J {
  [StructLayout(LayoutKind.Sequential)] public struct Basic { public long a, b; public uint LimitFlags; public UIntPtr c, d; public uint e; public UIntPtr f; public uint g, h; }
  [StructLayout(LayoutKind.Sequential)] public struct Io { public ulong a, b, c, d, e, f; }
  [StructLayout(LayoutKind.Sequential)] public struct Ext { public Basic B; public Io I; public UIntPtr a, b, c, d; }
  [DllImport("kernel32")] public static extern IntPtr CreateJobObjectW(IntPtr a, IntPtr b);
  [DllImport("kernel32")] public static extern bool SetInformationJobObject(IntPtr j, int cls, ref Ext i, int len);
  [DllImport("kernel32")] public static extern bool AssignProcessToJobObject(IntPtr j, IntPtr p);
  public static bool Prender(IntPtr p, uint flags) {
    var j = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero); var x = new Ext(); x.B.LimitFlags = flags;
    return SetInformationJobObject(j, 9, ref x, Marshal.SizeOf(x)) && AssignProcessToJobObject(j, p);
  }
}
'@
    $m = Start-Process node -PassThru -WindowStyle Hidden -ArgumentList "`"$PSScriptRoot\job-teste-meio.cjs`"", $Marca, "`"$eu`""
    if ($ComJob) { if (-not [J]::Prender($m.Handle, $(if ($ComJob -eq 2) { 0x3000 } else { 0x2000 }))) { throw 'job falhou' } }
    Start-Sleep 90; return
}

function Netos($m) { @(Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" | Where-Object { $_.CommandLine -like "*-Papel neto -Marca $m*" }) }
foreach ($j in 0, 1, 2) {
    $m = "m$j$(Get-Random)"
    $d = Start-Process pwsh -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-File', "`"$eu`"", '-Papel', 'dono', '-Marca', $m, '-ComJob', $j
    foreach ($i in 1..40) { if ((Netos $m).Count) { break }; Start-Sleep -Milliseconds 500 }
    $antes = (Netos $m).Count
    Stop-Process -Id $d.Id -Force -Confirm:$false
    Start-Sleep 3
    $meio = @(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*job-teste-meio.cjs*$m*" }).Count
    "ComJob=$j meio vivo depois=$meio (0 com job prova que ele agiu)"
    "ComJob=$j janela antes=$antes depois de matar o dono=$((Netos $m).Count)"
    # limpeza: so os processos com a marca deste teste
    Get-CimInstance Win32_Process -Filter "Name='pwsh.exe' OR Name='powershell.exe'" | Where-Object { $_.CommandLine -like "*$m*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -Confirm:$false -ErrorAction SilentlyContinue }
}
