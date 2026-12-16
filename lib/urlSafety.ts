import { lookup } from "node:dns/promises";

// Used by any fetch of a URL supplied by someone with access to the local
// network (see assertUrlEhSeguraParaFetch); never released without a check
// before hitting the real network.
export class UrlInseguraError extends Error {}

const PROTOCOLOS_PERMITIDOS = new Set(["http:", "https:"]);

function ipv4ParaInt(ip: string): number {
  const partes = ip.split(".").map(Number);
  return ((partes[0] << 24) | (partes[1] << 16) | (partes[2] << 8) | partes[3]) >>> 0;
}

// Ranges relevant to this app's real risk (home LAN, loopback, cloud
// metadata 169.254.169.254); not the complete RFC 6890 list.
const FAIXAS_V4: Array<[string, number]> = [
  ["0.0.0.0", 8],
  ["10.0.0.0", 8],
  ["100.64.0.0", 10],
  ["127.0.0.0", 8],
  ["169.254.0.0", 16],
  ["172.16.0.0", 12],
  ["192.168.0.0", 16],
  ["224.0.0.0", 3], // multicast (224-239) + reservado (240-255)
];

function dentroDaFaixaV4(ip: string, base: string, bits: number): boolean {
  const mascara = bits === 0 ? 0 : (0xffffffff << (32 - bits)) >>> 0;
  return (ipv4ParaInt(ip) & mascara) === (ipv4ParaInt(base) & mascara);
}

export function ehIpPrivadaOuReservadaV4(ip: string): boolean {
  return FAIXAS_V4.some(([base, bits]) => dentroDaFaixaV4(ip, base, bits));
}

// Pragmatic IPv6 coverage (loopback, link-local, unique-local, and the
// common mapped-IPv4 case like ::ffff:127.0.0.1); not the full RFC 6890,
// but covers the real home-LAN risk.
export function ehIpPrivadaOuReservadaV6(ip: string): boolean {
  const normalizado = ip.toLowerCase().split("%")[0];
  const v4Embutido = normalizado.match(/(\d+\.\d+\.\d+\.\d+)$/);
  if (v4Embutido && ehIpPrivadaOuReservadaV4(v4Embutido[1])) return true;
  if (normalizado === "::1" || normalizado === "::") return true;
  if (/^fe[89ab]/.test(normalizado)) return true; // fe80::/10
  if (/^f[cd]/.test(normalizado)) return true; // fc00::/7
  return false;
}

export function ehIpPrivadaOuReservada(ip: string): boolean {
  return ip.includes(":") ? ehIpPrivadaOuReservadaV6(ip) : ehIpPrivadaOuReservadaV4(ip);
}

// Blocks SSRF: the external ICS URL (settings/ics, no auth; same
// "single-user local" reasoning as app/api/abrir-pasta/route.ts) is fetched
// again on every TTL, forever. Without this check, it becomes a proxy that
// makes the server hit internal services (router, cloud metadata, another
// service on localhost:port) repeatedly and automatically.
export async function assertUrlEhSeguraParaFetch(urlTexto: string): Promise<void> {
  let url: URL;
  try {
    url = new URL(urlTexto);
  } catch {
    throw new UrlInseguraError("URL inválida");
  }
  if (!PROTOCOLOS_PERMITIDOS.has(url.protocol)) {
    throw new UrlInseguraError(`protocolo não permitido: ${url.protocol}`);
  }
  let enderecos: Array<{ address: string }>;
  try {
    enderecos = await lookup(url.hostname, { all: true, family: 0 });
  } catch {
    throw new UrlInseguraError(`não foi possível resolver o host: ${url.hostname}`);
  }
  if (enderecos.length === 0) {
    throw new UrlInseguraError(`host sem endereço resolvido: ${url.hostname}`);
  }
  for (const { address } of enderecos) {
    if (ehIpPrivadaOuReservada(address)) {
      throw new UrlInseguraError(`host resolve para endereço privado/reservado (${address}) — não permitido`);
    }
  }
}
