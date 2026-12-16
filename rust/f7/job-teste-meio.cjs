// o meio e o node.exe, como no app de 02/12
const { execFile } = require("node:child_process");
const [marca, script] = process.argv.slice(2);
setTimeout(() => execFile("cmd.exe", ["/c", "start", "teste job", "powershell.exe", "-NoLogo", "-NoProfile",
  "-ExecutionPolicy", "Bypass", "-File", script, "-Papel", "neto", "-Marca", marca]), 2000);
setTimeout(() => {}, 90000);
