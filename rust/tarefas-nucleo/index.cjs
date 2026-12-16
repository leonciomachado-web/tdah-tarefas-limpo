// Loads the native module built by `rust-anything build`.
const native = require('./tarefas_nucleo.node')

// Structured values cross as JSON text. JSON has no `undefined`, NaN, -0, bigint, Date, Map, Set
// or bytes, and Rust strings no lone surrogates: those travel as one-key marker objects
// (`{"$undefined": true}`, `{"$num": "NaN"}`, `{"$map": [[k, v]]}`, `{"$bytes": [...]}`, ...),
// the same markers recordings use. Plain marker-shaped objects are escaped under `$object`.
const MARKERS = ['$undefined', '$utf16', '$num', '$bigint', '$date', '$bytes', '$buffer', '$map', '$set', '$object']
const single = (v, key) => Object.keys(v).length === 1 && key in v
const looksLikeMarker = v => {
  const keys = Object.keys(v)
  return keys.length === 1 && MARKERS.includes(keys[0])
}
const enc = (v, key = '', skipToJson = false) => {
  if (v === undefined) return { $undefined: true }
  if (typeof v === 'bigint') return { $bigint: String(v) }
  if (typeof v === 'number') return Number.isFinite(v) && !Object.is(v, -0) ? v : { $num: Object.is(v, -0) ? '-0' : String(v) }
  if (typeof v === 'string' && !v.isWellFormed()) return { $utf16: Array.from({ length: v.length }, (_, i) => v.charCodeAt(i)) }
  if (v === null || typeof v !== 'object') return v
  if (Array.isArray(v)) return v.map((x, i) => enc(x, String(i)))
  if (v instanceof Date) return { $date: Number.isNaN(v.getTime()) ? 'Invalid' : v.toISOString() }
  if (typeof Buffer !== 'undefined' && Buffer.isBuffer(v)) return { $buffer: Array.from(v) }
  if (v instanceof Uint8Array) return { $bytes: Array.from(v) }
  if (v instanceof Map) return { $map: [...v].map(([k, x]) => [enc(k), enc(x)]) }
  if (v instanceof Set) return { $set: [...v].map(x => enc(x)) }
  if (!skipToJson && typeof v.toJSON === 'function') return enc(v.toJSON(key), key, true)
  const plain = Object.fromEntries(
    Object.entries(v)
      .filter(([, x]) => typeof x !== 'function')
      .map(([k, x]) => [k, enc(x, k)])
  )
  return looksLikeMarker(plain) ? { $object: plain } : plain
}
const encode = v => JSON.stringify(enc(v))
const revive = v => Array.isArray(v) ? v.map(revive)
  : v !== null && typeof v === 'object'
    ? (single(v, '$object') && v.$object !== null && typeof v.$object === 'object' && !Array.isArray(v.$object)
        ? Object.fromEntries(Object.entries(v.$object).map(([k, x]) => [k, revive(x)]))
      : single(v, '$undefined') ? undefined
      : single(v, '$utf16') ? fromUnits(v.$utf16)
      : single(v, '$num') ? Number(v.$num)
      : single(v, '$bigint') ? BigInt(v.$bigint)
      : single(v, '$date') ? new Date(v.$date)
      : single(v, '$bytes') ? Uint8Array.from(v.$bytes)
      : single(v, '$buffer') ? Buffer.from(v.$buffer)
      : single(v, '$map') ? new Map(v.$map.map(([k, x]) => [revive(k), revive(x)]))
      : single(v, '$set') ? new Set(v.$set.map(revive))
      : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, revive(x)])))
    : v
// Most results carry no marker: skip the walk unless the text has one.
const decode = text => {
  const value = JSON.parse(text)
  return text.includes('"$') ? revive(value) : value
}
const fromUnits = (units) => {
  let out = ''
  for (let i = 0; i < units.length; i += 8192)
    out += String.fromCharCode.apply(null, Array.prototype.slice.call(units, i, i + 8192))
  return out
}

module.exports = { ...native }
const specs = {
  bucketOf: [[1, 0], 'raw', false],
  cargaMin: [[1], 'raw', false],
  matizAureo: [[0, 1], 'raw', false],
  rgbParaHex: [[1], 'raw', false],
  hexParaRgb: [[0], 'json', false],
  luminancia: [[1], 'raw', false],
  montarDigest: [[1], 'raw', false],
  gerarFeedIcs: [[1], 'raw', false],
  comparar: [[1, 1], 'raw', false],
  ordenar: [[1], 'json', false],
  codificarCursor: [[1], 'raw', false],
  decodificarCursor: [[0], 'json', false],
  momentoPrazo: [[1], 'json', false],
  chaveEstado: [[1], 'raw', false],
  horariosDegraus: [[1], 'json', false],
  degrauDevido: [[1, 1, 0, 0], 'json', false],
  textoAlerta: [[0, 0, 0], 'json', false],
  shouldDo: [[0, 1], 'json', false],
  proximasOcorrencias: [[1, 0, 0], 'raw', false],
  regraDeTask: [[1], 'json', false],
  todayCivilDate: [[1], 'raw', false],
  validarJanelaAgenda: [[1, 1], 'json', false],
  belongsInHoje: [[1, 0], 'raw', false],
  tarefasAlteradas: [[1, 1], 'json', false],
  ultimaDaCadeia: [[1], 'json', false],
  montarMensagemCheckinNoiteEnvio: [[1], 'raw', false],
  horaLocalHHMM: [[1], 'raw', false],
  resolverPastas: [[0], 'json', false],
  logicalDateForJob: [[0, 1], 'raw', false],
  origemPermitida: [[1, 1], 'raw', false],
  montarConteudoFocoPs1: [[1], 'raw', false],
  calcularBootAtArredondado: [[0, 0], 'json', false],
  avaliarIdentidadeProcesso: [[1, 1, 0], 'raw', false],
  isBlocked: [[1, 1], 'raw', false],
  wouldCreateCycle: [[0, 0, 1, 1], 'raw', false],
}
const classes = {

}
const convert = result => result === 'json' ? decode : result === 'units' ? fromUnits : x => x
// An omitted structured argument is `undefined`, not a missing value.
const prepare = (a, structured) => Array.from({ length: Math.max(a.length, structured.length) }, (_, i) => structured[i] ? encode(a[i]) : a[i])
// Functions: [structured arguments, result kind, async].
for (const [name, [structured, result, isAsync]] of Object.entries(specs)) {
  const call = native[name]
  const out = convert(result)
  module.exports[name] = isAsync
    ? async (...a) => out(await call(...prepare(a, structured)))
    : (...a) => out(call(...prepare(a, structured)))
}
// Classes: a JS class around the native one, converting arguments and results.
const INNER = Symbol('native')
for (const [name, [ctor, methods]] of Object.entries(classes)) {
  const Native = native[name]
  const Wrapped = { [name]: class { constructor(...a) { this[INNER] = new Native(...prepare(a, ctor)) } } }[name]
  for (const [method, [structured, result]] of Object.entries(methods)) {
    const out = convert(result)
    Wrapped.prototype[method] = function (...a) { return out(this[INNER][method](...prepare(a, structured))) }
  }
  module.exports[name] = Wrapped
}
const effects = {

}
const kindOf = v => Array.isArray(v) ? 'array' : v instanceof Map ? 'map' : v instanceof Set ? 'set'
  : v instanceof Date ? 'date' : ArrayBuffer.isView(v) ? 'typed'
  : v !== null && typeof v === 'object' ? 'object' : 'value'
const merge = (old, fresh) => kindOf(old) !== 'value' && kindOf(old) === kindOf(fresh) && copyBack(old, fresh) ? old : fresh
const copyBack = (target, source) => {
  switch (kindOf(target)) {
    case 'array':
      target.length = source.length
      for (let i = 0; i < source.length; i++) target[i] = merge(target[i], source[i])
      return true
    case 'object': {
      const keys = Object.keys(source)
      const same = Object.keys(target).length === keys.length && Object.keys(target).every((k, i) => k === keys[i])
      const old = { ...target }
      if (!same) for (const k of Object.keys(target)) delete target[k]
      for (const k of keys) target[k] = merge(old[k], source[k])
      return true
    }
    case 'map': {
      const old = new Map(target)
      target.clear()
      for (const [k, v] of source) target.set(k, merge(old.get(k), v))
      return true
    }
    case 'set':
      target.clear()
      for (const v of source) target.add(v)
      return true
    case 'date':
      target.setTime(source.getTime())
      return true
    case 'typed':
      if (target.length !== source.length) return false
      for (let i = 0; i < source.length; i++) target[i] = source[i]
      return true
  }
  return false
}
for (const [name, [structured, changed, isAsync]] of Object.entries(effects)) {
  const call = native[name]
  const finish = (a, text) => {
    const r = decode(text)
    for (const i of changed) if (r.after[i] !== undefined || String(i) in r.after) copyBack(a[i], r.after[i])
    if (r.stdout) process.stdout.write(r.stdout)
    if (r.error !== null) throw new Error(r.error)
    return r.ret
  }
  module.exports[name] = isAsync
    ? async (...a) => finish(a, await call(...prepare(a, structured)))
    : (...a) => finish(a, call(...prepare(a, structured)))
}

// The binary wire (see rust-anything's `wire.rs`): arguments are written into `wIn`, results read
// from `wOut`; both are registered with the native module once.
let wIn = new Uint8Array(1 << 16), wOut = new Uint8Array(1 << 16)
// Its own ArrayBuffer: Bun (JavaScriptCore) may relocate a small typed array whose `.buffer`
// nobody read, and Rust then reads a length of 0 and reports `wire data ended early`.
const wLen = new Uint32Array(new ArrayBuffer(4))
let iv = new DataView(wIn.buffer), ov = new DataView(wOut.buffer), at = 0, p = 0
native.rustAnythingWireInit(wIn, wOut, wLen)
const regrow = () => native.rustAnythingWireInit(wIn, wOut, wLen)
// Runs a wire function; a result larger than `wOut` is fetched once `wOut` has grown.
const wireCall = fn => {
  wLen[0] = at
  const n = fn()
  if (Number.isNaN(n)) return false
  if (n === Infinity) {
    p = 0
    throw new Error(rStr())
  }
  if (n < 0) {
    wOut = new Uint8Array(Math.max(wOut.length * 2, -n))
    ov = new DataView(wOut.buffer)
    native.rustAnythingWireInit(wIn, wOut, wLen)
    native.rustAnythingWireFlush()
  }
  p = 0
  return true
}

const need = n => {
  if (at + n <= wIn.length) return
  const grown = new Uint8Array(Math.max(wIn.length * 2, at + n))
  grown.set(wIn)
  wIn = grown
  iv = new DataView(wIn.buffer)
  regrow()
}
const wU8 = v => { need(1); iv.setUint8(at++, v) }
const wU32 = v => { need(4); iv.setUint32(at, v, true); at += 4 }
const wF64 = v => { need(8); iv.setFloat64(at, v, true); at += 8 }
const wUnits = s => {
  need(4 + 2 * s.length)
  iv.setUint32(at, s.length, true)
  at += 4
  for (let i = 0; i < s.length; i++) { iv.setUint16(at, s.charCodeAt(i), true); at += 2 }
}
const wStr = s => { wU8(4); wUnits(s) }
const wDyn = v => {
  switch (typeof v) {
    case 'undefined': wU8(0); return true
    case 'boolean': wU8(v ? 3 : 2); return true
    case 'number': wU8(4); wF64(v); return true
    case 'string': wU8(5); wUnits(v); return true
    case 'object':
      if (v === null) { wU8(1); return true }
      if (Array.isArray(v)) {
        wU8(6); wU32(v.length)
        for (let i = 0; i < v.length; i++) if (!wDyn(v[i])) return false
        return true
      }
      if (Object.getPrototypeOf(v) !== Object.prototype && Object.getPrototypeOf(v) !== null) return false
      {
        const keys = Object.keys(v)
        wU8(7); wU32(keys.length)
        for (const k of keys) { wUnits(k); if (!wDyn(v[k])) return false }
        return true
      }
  }
  return false
}
const rU8 = () => ov.getUint8(p++)
const rU32 = () => { const v = ov.getUint32(p, true); p += 4; return v }
const rF64 = () => { const v = ov.getFloat64(p, true); p += 8; return v }
// ignoreBOM: a leading U+FEFF is part of the string, not a byte-order mark.
const utf16 = new TextDecoder('utf-16le', { ignoreBOM: true })
const rUnits = (wellFormed) => {
  const n = rU32()
  let s
  if (n > 24 && wellFormed) s = utf16.decode(wOut.subarray(p, p + 2 * n))
  else {
    s = ''
    for (let i = 0; i < n; i++) s += String.fromCharCode(ov.getUint16(p + 2 * i, true))
  }
  p += 2 * n
  return s
}
// Tag 1: a string from Rust (well-formed); 4: raw code units, lone surrogates included.
const rStr = () => rUnits(rU8() === 1)
const rDyn = () => {
  switch (rU8()) {
    case 0: return undefined
    case 1: return null
    case 2: return false
    case 3: return true
    case 4: return rF64()
    case 5: return rUnits(false)
    case 6: { const n = rU32(); const a = new Array(n); for (let i = 0; i < n; i++) a[i] = rDyn(); return a }
    case 7: { const n = rU32(); const o = {}; for (let i = 0; i < n; i++) { const k = rUnits(false); o[k] = rDyn() } return o }
  }
}

// `bucketOf`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.bucketOf
const call = native.bucketOfWire
const encode = (a0, a1) => {
at = 0
if (!wDyn(a0)) return false
if (typeof a1 !== 'string') return false
wStr(a1)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.bucketOf = function bucketOf (a0, a1) {
  if (illFormed(a1)) throw new TypeError('argument 2 of bucketOf has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `cargaMin`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.cargaMin
const call = native.cargaMinWire
const encode = (a0) => {
at = 0
if (!Array.isArray(a0)) return false
wU8(1)
wU32(a0.length)
for (let i0 = 0; i0 < a0.length; i0++) {
const v0 = a0[i0]
if (v0 === null || typeof v0 !== 'object' || Array.isArray(v0)) return false
{
const at1 = at
wU8(0)
let n1 = 0, r1 = 0
for (const k1 in v0) {
switch (k1) {
case "estimateMin": {
wU8(0)
r1++
const f1 = v0[k1]
if (f1 === undefined) {
return false
wU8(0)
} else if (f1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'number') return false
wF64(f1)
}
break
}
case "plannedTime": {
wU8(1)
const f1 = v0[k1]
if (f1 === undefined) {
wU8(0)
} else if (f1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'string') return false
wStr(f1)
}
break
}
case "status": {
wU8(2)
const f1 = v0[k1]
if (f1 === undefined) {
wU8(0)
} else if (f1 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'string') return false
wStr(f1)
}
break
}
default: return false
}
if (++n1 > 255) return false
}
if (r1 !== 1) return false
iv.setUint8(at1, n1)
}
}
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.cargaMin = function cargaMin (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `percentualCarga`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.percentualCarga
const call = native.percentualCargaWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.percentualCarga = function percentualCarga (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `corDaCarga`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.corDaCarga
const call = native.corDaCargaWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.corDaCarga = function corDaCarga (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `interpretarRespostaCheckinManha`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.interpretarRespostaCheckinManha
const call = native.interpretarRespostaCheckinManhaWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
t = rStr()
}
}
return t
}
module.exports.interpretarRespostaCheckinManha = function interpretarRespostaCheckinManha (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of interpretarRespostaCheckinManha has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `matizAureo`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.matizAureo
const call = native.matizAureoWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.matizAureo = function matizAureo (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `rgbParaHex`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.rgbParaHex
const call = native.rgbParaHexWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.rgbParaHex = function rgbParaHex (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `hexParaRgb`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.hexParaRgb
const call = native.hexParaRgbWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.hexParaRgb = function hexParaRgb (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of hexParaRgb has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `luminancia`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.luminancia
const call = native.luminanciaWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.luminancia = function luminancia (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `contraste`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.contraste
const call = native.contrasteWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (typeof a1 !== 'string') return false
wStr(a1)
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.contraste = function contraste (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of contraste has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of contraste has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `melhorTexto`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.melhorTexto
const call = native.melhorTextoWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.melhorTexto = function melhorTexto (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of melhorTexto has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `menorSeparacaoDeMatiz`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.menorSeparacaoDeMatiz
const call = native.menorSeparacaoDeMatizWire
const encode = (a0) => {
at = 0
if (!Array.isArray(a0)) return false
wU8(1)
wU32(a0.length)
for (let i0 = 0; i0 < a0.length; i0++) {
const v0 = a0[i0]
if (typeof v0 !== 'number') return false
wF64(v0)
}
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.menorSeparacaoDeMatiz = function menorSeparacaoDeMatiz (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `montarDigest`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.montarDigest
const call = native.montarDigestWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
t = rStr()
}
}
return t
}
module.exports.montarDigest = function montarDigest (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `gerarFeedIcs`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.gerarFeedIcs
const call = native.gerarFeedIcsWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.gerarFeedIcs = function gerarFeedIcs (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `comparar`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.comparar
const call = native.compararWire
const encode = (a0, a1) => {
at = 0
if (!wDyn(a0)) return false
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.comparar = function comparar (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ordenar`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ordenar
const call = native.ordenarWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
if (rU8() === 0) t = null
else {
const n0 = rU32()
const a0 = new Array(n0)
for (let i0 = 0; i0 < n0; i0++) {
let v0
{
const o1 = {}
const n1 = rU8()
for (let j1 = 0; j1 < n1; j1++) {
switch (rU8()) {
case 0: {
let v1
v1 = rStr()
o1["id"] = v1
break
}
case 1: {
let v1
v1 = rStr()
o1["status"] = v1
break
}
case 2: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
v1 = rStr()
}
}
o1["plannedFor"] = v1
break
}
case 3: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
v1 = rStr()
}
}
o1["deadline"] = v1
break
}
case 4: {
let v1
v1 = rF64()
o1["order"] = v1
break
}
case 5: {
let v1
v1 = rDyn()
o1["createdAt"] = v1
break
}
default: {
const k1 = rStr()
o1[k1] = rDyn()
}
}
}
v0 = o1
}
a0[i0] = v0
}
t = a0
}
return t
}
module.exports.ordenar = function ordenar (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `codificarCursor`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.codificarCursor
const call = native.codificarCursorWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.codificarCursor = function codificarCursor (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `limiteEfetivo`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.limiteEfetivo
const call = native.limiteEfetivoWire
const encode = (a0) => {
at = 0
if (a0 === undefined) {
wU8(0)
} else if (a0 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a0 !== 'number') return false
wF64(a0)
}
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.limiteEfetivo = function limiteEfetivo (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ehFatal`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ehFatal
const call = native.ehFatalWire
const encode = (a0) => {
at = 0
if (a0 === undefined) {
wU8(0)
} else if (a0 === null) {
wU8(2)
} else {
wU8(1)
if (typeof a0 !== 'string') return false
wStr(a0)
}
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.ehFatal = function ehFatal (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of ehFatal has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `chaveEstado`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.chaveEstado
const call = native.chaveEstadoWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.chaveEstado = function chaveEstado (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `degrauDevido`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.degrauDevido
const call = native.degrauDevidoWire
const encode = (a0, a1, a2, a3) => {
at = 0
if (!wDyn(a0)) return false
if (!wDyn(a1)) return false
if (!Array.isArray(a2)) return false
wU8(1)
wU32(a2.length)
for (let i0 = 0; i0 < a2.length; i0++) {
const v0 = a2[i0]
if (typeof v0 !== 'string') return false
wStr(v0)
}
if (a3 === undefined) {
wU8(0)
} else if (a3 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a3 !== 'number') return false
wF64(a3)
}
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
{
const g1 = rU8()
if (g1 === 0) v0 = undefined
else if (g1 === 2) v0 = null
else {
v0 = rStr()
}
}
o0["disparar"] = v0
break
}
case 1: {
let v0
if (rU8() === 0) v0 = null
else {
const n1 = rU32()
const a1 = new Array(n1)
for (let i1 = 0; i1 < n1; i1++) {
let v1
v1 = rStr()
a1[i1] = v1
}
v0 = a1
}
o0["marcar"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.degrauDevido = function degrauDevido (a0, a1, a2, a3) {
  if (illFormed(a2)) throw new TypeError('argument 3 of degrauDevido has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 4 && encode(a0, a1, a2, a3) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ligaNoDegrau`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ligaNoDegrau
const call = native.ligaNoDegrauWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.ligaNoDegrau = function ligaNoDegrau (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of ligaNoDegrau has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `textoAlerta`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.textoAlerta
const call = native.textoAlertaWire
const encode = (a0, a1, a2) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (typeof a1 !== 'string') return false
wStr(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rStr()
o0["titulo"] = v0
break
}
case 1: {
let v0
v0 = rStr()
o0["mensagem"] = v0
break
}
case 2: {
let v0
v0 = rStr()
o0["fala"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.textoAlerta = function textoAlerta (a0, a1, a2) {
  if (illFormed(a0)) throw new TypeError('argument 1 of textoAlerta has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of textoAlerta has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 3 && encode(a0, a1, a2) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `shouldDo`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.shouldDo
const call = native.shouldDoWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.shouldDo = function shouldDo (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of shouldDo has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `proximasOcorrencias`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.proximasOcorrencias
const call = native.proximasOcorrenciasWire
const encode = (a0, a1, a2) => {
at = 0
if (!wDyn(a0)) return false
if (typeof a1 !== 'string') return false
wStr(a1)
if (a2 === undefined) {
wU8(0)
} else if (a2 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a2 !== 'number') return false
wF64(a2)
}
return true
}
const decode = () => {
let t
if (rU8() === 0) t = null
else {
const n0 = rU32()
const a0 = new Array(n0)
for (let i0 = 0; i0 < n0; i0++) {
let v0
v0 = rStr()
a0[i0] = v0
}
t = a0
}
return t
}
module.exports.proximasOcorrencias = function proximasOcorrencias (a0, a1, a2) {
  if (illFormed(a1)) throw new TypeError('argument 2 of proximasOcorrencias has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 3 && encode(a0, a1, a2) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `regraDeTask`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.regraDeTask
const call = native.regraDeTaskWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
{
const o1 = {}
const n1 = rU8()
for (let j1 = 0; j1 < n1; j1++) {
switch (rU8()) {
case 0: {
let v1
v1 = rStr()
o1["frequency"] = v1
break
}
case 1: {
let v1
v1 = rF64()
o1["everyX"] = v1
break
}
case 2: {
let v1
v1 = rStr()
o1["startDate"] = v1
break
}
case 3: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
if (rU8() === 0) v1 = null
else {
const n3 = rU32()
const a3 = new Array(n3)
for (let i3 = 0; i3 < n3; i3++) {
let v3
v3 = rStr()
a3[i3] = v3
}
v1 = a3
}
}
}
o1["repeatDays"] = v1
break
}
default: {
const k1 = rStr()
o1[k1] = rDyn()
}
}
}
t = o1
}
}
}
return t
}
module.exports.regraDeTask = function regraDeTask (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `limparLinha`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.limparLinha
const call = native.limparLinhaWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.limparLinha = function limparLinha (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of limparLinha has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `limparTexto`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.limparTexto
const call = native.limparTextoWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.limparTexto = function limparTexto (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of limparTexto has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `validarSourcePath`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.validarSourcePath
const call = native.validarSourcePathWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.validarSourcePath = function validarSourcePath (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of validarSourcePath has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `todayCivilDate`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.todayCivilDate
const call = native.todayCivilDateWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.todayCivilDate = function todayCivilDate (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `isOverdue`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.isOverdue
const call = native.isOverdueWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (a1 === undefined) {
wU8(0)
} else if (a1 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a1 !== 'string') return false
wStr(a1)
}
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.isOverdue = function isOverdue (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of isOverdue has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of isOverdue has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `isDueToday`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.isDueToday
const call = native.isDueTodayWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (a1 === undefined) {
wU8(0)
} else if (a1 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a1 !== 'string') return false
wStr(a1)
}
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.isDueToday = function isDueToday (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of isDueToday has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of isDueToday has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `validarJanelaAgenda`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.validarJanelaAgenda
const call = native.validarJanelaAgendaWire
const encode = (a0, a1) => {
at = 0
if (!wDyn(a0)) return false
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rStr()
o0["from"] = v0
break
}
case 1: {
let v0
v0 = rStr()
o0["to"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.validarJanelaAgenda = function validarJanelaAgenda (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `proximoDiaCivil`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.proximoDiaCivil
const call = native.proximoDiaCivilWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.proximoDiaCivil = function proximoDiaCivil (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of proximoDiaCivil has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `belongsInHoje`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.belongsInHoje
const call = native.belongsInHojeWire
const encode = (a0, a1) => {
at = 0
if (!wDyn(a0)) return false
if (a1 === undefined) {
wU8(0)
} else if (a1 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a1 !== 'string') return false
wStr(a1)
}
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.belongsInHoje = function belongsInHoje (a0, a1) {
  if (illFormed(a1)) throw new TypeError('argument 2 of belongsInHoje has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `tarefasAlteradas`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.tarefasAlteradas
const call = native.tarefasAlteradasWire
const encode = (a0, a1) => {
at = 0
if (!Array.isArray(a0)) return false
wU8(1)
wU32(a0.length)
for (let i0 = 0; i0 < a0.length; i0++) {
const v0 = a0[i0]
if (v0 === null || typeof v0 !== 'object' || Array.isArray(v0)) return false
{
const at1 = at
wU8(0)
let n1 = 0, r1 = 0
for (const k1 in v0) {
switch (k1) {
case "title": {
wU8(0)
r1++
const f1 = v0[k1]
if (typeof f1 !== 'string') return false
wStr(f1)
break
}
case "workspace": {
wU8(1)
r1++
const f1 = v0[k1]
if (f1 === undefined) {
return false
wU8(0)
} else if (f1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'string') return false
wStr(f1)
}
break
}
case "deadline": {
wU8(2)
const f1 = v0[k1]
if (!wDyn(f1)) return false
break
}
case "deadlineTime": {
wU8(3)
r1++
const f1 = v0[k1]
if (f1 === undefined) {
return false
wU8(0)
} else if (f1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'string') return false
wStr(f1)
}
break
}
default: return false
}
if (++n1 > 255) return false
}
if (r1 !== 3) return false
iv.setUint8(at1, n1)
}
}
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
if (rU8() === 0) t = null
else {
const n0 = rU32()
const a0 = new Array(n0)
for (let i0 = 0; i0 < n0; i0++) {
let v0
{
const o1 = {}
const n1 = rU8()
for (let j1 = 0; j1 < n1; j1++) {
switch (rU8()) {
case 0: {
let v1
v1 = rStr()
o1["title"] = v1
break
}
case 1: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
v1 = rStr()
}
}
o1["workspace"] = v1
break
}
case 2: {
let v1
v1 = rDyn()
o1["deadline"] = v1
break
}
case 3: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
v1 = rStr()
}
}
o1["deadlineTime"] = v1
break
}
default: {
const k1 = rStr()
o1[k1] = rDyn()
}
}
}
v0 = o1
}
a0[i0] = v0
}
t = a0
}
return t
}
module.exports.tarefasAlteradas = function tarefasAlteradas (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ultimaDaCadeia`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ultimaDaCadeia
const call = native.ultimaDaCadeiaWire
const encode = (a0) => {
at = 0
if (!Array.isArray(a0)) return false
wU8(1)
wU32(a0.length)
for (let i0 = 0; i0 < a0.length; i0++) {
const v0 = a0[i0]
if (v0 === null || typeof v0 !== 'object' || Array.isArray(v0)) return false
{
const at1 = at
wU8(0)
let n1 = 0, r1 = 0
for (const k1 in v0) {
switch (k1) {
case "id": {
wU8(0)
r1++
const f1 = v0[k1]
if (typeof f1 !== 'string') return false
wStr(f1)
break
}
case "title": {
wU8(1)
r1++
const f1 = v0[k1]
if (typeof f1 !== 'string') return false
wStr(f1)
break
}
case "workspace": {
wU8(2)
r1++
const f1 = v0[k1]
if (typeof f1 !== 'string') return false
wStr(f1)
break
}
case "status": {
wU8(3)
r1++
const f1 = v0[k1]
if (typeof f1 !== 'string') return false
wStr(f1)
break
}
case "createdAt": {
wU8(4)
const f1 = v0[k1]
if (!wDyn(f1)) return false
break
}
case "completedAt": {
wU8(5)
const f1 = v0[k1]
if (!wDyn(f1)) return false
break
}
case "parentId": {
wU8(6)
r1++
const f1 = v0[k1]
if (f1 === undefined) {
return false
wU8(0)
} else if (f1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'string') return false
wStr(f1)
}
break
}
case "dependsOnId": {
wU8(7)
r1++
const f1 = v0[k1]
if (f1 === undefined) {
return false
wU8(0)
} else if (f1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof f1 !== 'string') return false
wStr(f1)
}
break
}
default: return false
}
if (++n1 > 255) return false
}
if (r1 !== 6) return false
iv.setUint8(at1, n1)
}
}
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
{
const o1 = {}
const n1 = rU8()
for (let j1 = 0; j1 < n1; j1++) {
switch (rU8()) {
case 0: {
let v1
v1 = rStr()
o1["id"] = v1
break
}
case 1: {
let v1
v1 = rStr()
o1["title"] = v1
break
}
case 2: {
let v1
v1 = rStr()
o1["workspace"] = v1
break
}
case 3: {
let v1
v1 = rStr()
o1["status"] = v1
break
}
case 4: {
let v1
v1 = rDyn()
o1["createdAt"] = v1
break
}
case 5: {
let v1
v1 = rDyn()
o1["completedAt"] = v1
break
}
case 6: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
v1 = rStr()
}
}
o1["parentId"] = v1
break
}
case 7: {
let v1
{
const g2 = rU8()
if (g2 === 0) v1 = undefined
else if (g2 === 2) v1 = null
else {
v1 = rStr()
}
}
o1["dependsOnId"] = v1
break
}
default: {
const k1 = rStr()
o1[k1] = rDyn()
}
}
}
t = o1
}
}
}
return t
}
module.exports.ultimaDaCadeia = function ultimaDaCadeia (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `montarMensagemCheckinNoiteEnvio`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.montarMensagemCheckinNoiteEnvio
const call = native.montarMensagemCheckinNoiteEnvioWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
t = rStr()
}
}
return t
}
module.exports.montarMensagemCheckinNoiteEnvio = function montarMensagemCheckinNoiteEnvio (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `horaLocalHHMM`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.horaLocalHHMM
const call = native.horaLocalHHMMWire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.horaLocalHHMM = function horaLocalHHMM (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `resolverPastas`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.resolverPastas
const call = native.resolverPastasWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rStr()
o0["entrada"] = v0
break
}
case 1: {
let v0
v0 = rStr()
o0["pendentes"] = v0
break
}
case 2: {
let v0
v0 = rStr()
o0["processadosAudio"] = v0
break
}
case 3: {
let v0
v0 = rStr()
o0["processadosTexto"] = v0
break
}
case 4: {
let v0
v0 = rStr()
o0["falhou"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.resolverPastas = function resolverPastas (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of resolverPastas has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `logicalDateForJob`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.logicalDateForJob
const call = native.logicalDateForJobWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.logicalDateForJob = function logicalDateForJob (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of logicalDateForJob has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `origemPermitida`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.origemPermitida
const call = native.origemPermitidaWire
const encode = (a0, a1) => {
at = 0
if (!wDyn(a0)) return false
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.origemPermitida = function origemPermitida (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `origemAutorizadaNaRota`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.origemAutorizadaNaRota
const call = native.origemAutorizadaNaRotaWire
const encode = (a0, a1) => {
at = 0
if (a0 === undefined) {
return false
wU8(0)
} else if (a0 === null) {
wU8(2)
} else {
wU8(1)
if (typeof a0 !== 'string') return false
wStr(a0)
}
if (a1 === undefined) {
return false
wU8(0)
} else if (a1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof a1 !== 'string') return false
wStr(a1)
}
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.origemAutorizadaNaRota = function origemAutorizadaNaRota (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of origemAutorizadaNaRota has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of origemAutorizadaNaRota has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `escaparAspaSimples`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.escaparAspaSimples
const call = native.escaparAspaSimplesWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.escaparAspaSimples = function escaparAspaSimples (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of escaparAspaSimples has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `escaparParaArgumentoNativo`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.escaparParaArgumentoNativo
const call = native.escaparParaArgumentoNativoWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.escaparParaArgumentoNativo = function escaparParaArgumentoNativo (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of escaparParaArgumentoNativo has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `caminhoSidecarPid`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.caminhoSidecarPid
const call = native.caminhoSidecarPidWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.caminhoSidecarPid = function caminhoSidecarPid (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of caminhoSidecarPid has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `montarConteudoFocoPs1`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.montarConteudoFocoPs1
const call = native.montarConteudoFocoPs1Wire
const encode = (a0) => {
at = 0
if (!wDyn(a0)) return false
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.montarConteudoFocoPs1 = function montarConteudoFocoPs1 (a0) {
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `focoTarefa`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.focoTarefa
const call = native.focoTarefaWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (a1 === undefined) {
return false
wU8(0)
} else if (a1 === null) {
wU8(2)
} else {
wU8(1)
if (typeof a1 !== 'string') return false
wStr(a1)
}
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.focoTarefa = function focoTarefa (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of focoTarefa has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of focoTarefa has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `parsearPidDoSidecar`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.parsearPidDoSidecar
const call = native.parsearPidDoSidecarWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
t = rF64()
}
}
return t
}
module.exports.parsearPidDoSidecar = function parsearPidDoSidecar (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of parsearPidDoSidecar has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `avaliarIdentidadeProcesso`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.avaliarIdentidadeProcesso
const call = native.avaliarIdentidadeProcessoWire
const encode = (a0, a1, a2) => {
at = 0
if (!wDyn(a0)) return false
if (!wDyn(a1)) return false
if (a2 === undefined) {
wU8(0)
} else if (a2 === null) {
return false
wU8(2)
} else {
wU8(1)
if (typeof a2 !== 'number') return false
wF64(a2)
}
return true
}
const decode = () => {
let t
t = rStr()
return t
}
module.exports.avaliarIdentidadeProcesso = function avaliarIdentidadeProcesso (a0, a1, a2) {
  try {
    if (arguments.length <= 3 && encode(a0, a1, a2) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `isBlocked`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.isBlocked
const call = native.isBlockedWire
const encode = (a0, a1) => {
at = 0
if (!wDyn(a0)) return false
if (!wDyn(a1)) return false
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.isBlocked = function isBlocked (a0, a1) {
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `wouldCreateCycle`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.wouldCreateCycle
const call = native.wouldCreateCycleWire
const encode = (a0, a1, a2, a3) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (typeof a1 !== 'string') return false
wStr(a1)
if (!wDyn(a2)) return false
if (!wDyn(a3)) return false
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.wouldCreateCycle = function wouldCreateCycle (a0, a1, a2, a3) {
  if (illFormed(a0)) throw new TypeError('argument 1 of wouldCreateCycle has a lone surrogate, which a Rust String cannot hold')
  if (illFormed(a1)) throw new TypeError('argument 2 of wouldCreateCycle has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 4 && encode(a0, a1, a2, a3) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `bucketHoraUTC`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.bucketHoraUTC
const call = native.bucketHoraUTCWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
t = rStr()
}
}
return t
}
module.exports.bucketHoraUTC = function bucketHoraUTC (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of bucketHoraUTC has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `sessionIdValido`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.sessionIdValido
const call = native.sessionIdValidoWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.sessionIdValido = function sessionIdValido (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of sessionIdValido has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ehIpPrivadaOuReservadaV4`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ehIpPrivadaOuReservadaV4
const call = native.ehIpPrivadaOuReservadaV4Wire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.ehIpPrivadaOuReservadaV4 = function ehIpPrivadaOuReservadaV4 (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of ehIpPrivadaOuReservadaV4 has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ehIpPrivadaOuReservadaV6`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ehIpPrivadaOuReservadaV6
const call = native.ehIpPrivadaOuReservadaV6Wire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.ehIpPrivadaOuReservadaV6 = function ehIpPrivadaOuReservadaV6 (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of ehIpPrivadaOuReservadaV6 has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `ehIpPrivadaOuReservada`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.ehIpPrivadaOuReservada
const call = native.ehIpPrivadaOuReservadaWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
t = rU8() === 1
return t
}
module.exports.ehIpPrivadaOuReservada = function ehIpPrivadaOuReservada (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of ehIpPrivadaOuReservada has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `resolveWorkspaceFromCwd`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.resolveWorkspaceFromCwd
const call = native.resolveWorkspaceFromCwdWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
{
const g0 = rU8()
if (g0 === 0) t = undefined
else if (g0 === 2) t = null
else {
t = rStr()
}
}
return t
}
module.exports.resolveWorkspaceFromCwd = function resolveWorkspaceFromCwd (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of resolveWorkspaceFromCwd has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}
const guards = {
  decodificarCursor: [false, [0]],
  momentoPrazo: [false, []],
  horariosDegraus: [false, []],
  calcularBootAtArredondado: [false, []],
}
const JS_ERRORS = /^(TypeError|RangeError|SyntaxError|ReferenceError|URIError|EvalError): ([\s\S]*)$/
const jsError = e => {
  const message = typeof e?.message === 'string' ? e.message : ''
  const typed = JS_ERRORS.exec(message)
  if (typed) return new globalThis[typed[1]](typed[2])
  if (/Expected$/.test(e?.code)) return Object.assign(new TypeError(message), { code: e.code })
  if (message.startsWith('Rust panic:')) e.code = 'RUST_PANIC'
  return e
}
const illFormed = v => typeof v === 'string' ? !v.isWellFormed() : Array.isArray(v) && v.some(illFormed)
for (const [name, [isAsync, strings]] of Object.entries(guards)) {
  const f = module.exports[name]
  if (typeof f !== 'function') continue
  const check = a => {
    for (const i of strings) {
      if (illFormed(a[i])) throw new TypeError(`argument ${i + 1} of ${name} has a lone surrogate, which a Rust String cannot hold`)
    }
  }
  module.exports[name] = isAsync
    ? { [name]: async function (...a) { check(a); try { return await f(...a) } catch (e) { throw jsError(e) } } }[name]
    : { [name]: function (...a) { check(a); try { return f(...a) } catch (e) { throw jsError(e) } } }[name]
}
