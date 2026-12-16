import ObjetivoCliente from "./ObjetivoCliente";

// So o export estatico (F6) usa isto: gera um HTML com o id "_", que o servidor
// entrega para qualquer id. No build normal os outros ids seguem sob demanda.
export function generateStaticParams() {
  return [{ raizId: "_" }];
}

export default function ObjetivoPage() {
  return <ObjetivoCliente />;
}
