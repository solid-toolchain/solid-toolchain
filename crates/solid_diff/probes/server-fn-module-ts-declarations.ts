"use server";
// Ambient and type-only declarations in a server module are erased, so they are allowed;
// overloads go with their implementation.
declare function lookup(id: string): Promise<number>;
declare const limit: number;
declare class Store {}
declare namespace Api {
  function call(): void;
}
declare enum Level {
  Low,
}
declare global {
  function reportError(error: unknown): void;
}
function helper(id: string): string;
function helper(id: any) {
  return String(id);
}
export declare function exported(id: string): number;
export declare const version: number;
export declare enum Mode {
  Fast,
}
export declare namespace Ambient {
  const value: number;
}
export declare class Client {}
export namespace Types {
  export type Id = string;
  export interface Row {
    id: Id;
  }
  export namespace Deep {
    export type Key = number;
  }
}
export type Name = string;
export interface Shape {
  name: Name;
}
export type { Store as StoreType };
export async function save(id: string): Promise<number>;
export async function save(id: string, extra: number): Promise<number>;
export async function save(id: any, extra?: any) {
  return (await lookup(helper(id))) + limit + (extra ?? 0);
}
export default async function remove(id: string): Promise<void>;
export default async function remove(id: any) {
  await lookup(id);
}
