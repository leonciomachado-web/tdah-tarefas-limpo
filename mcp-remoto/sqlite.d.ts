// Declaração mínima de node:sqlite (o @types/node 20 do projeto não a traz; o Node 24 em uso tem o módulo).
// Cobre só o que o armazém de OAuth usa.
declare module "node:sqlite" {
  export interface StatementResultingChanges {
    changes: number | bigint;
    lastInsertRowid: number | bigint;
  }
  export class StatementSync {
    run(...params: Array<string | number | bigint | null>): StatementResultingChanges;
    get(...params: Array<string | number | bigint | null>): Record<string, unknown> | undefined;
    all(...params: Array<string | number | bigint | null>): Array<Record<string, unknown>>;
  }
  export class DatabaseSync {
    constructor(path: string);
    exec(sql: string): void;
    prepare(sql: string): StatementSync;
    close(): void;
  }
}
