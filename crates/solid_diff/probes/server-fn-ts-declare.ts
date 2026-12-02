// Ambient declarations in a file with a function-level directive: no body to hoist, they stay.
declare function lookup(id: string): Promise<number>;
declare const limit: number;
declare let label: string;
declare class Store {
  get(id: string): number;
}
declare enum Level {
  Low,
}
export declare function exported(id: string): number;

export const save = async (id: string) => {
  "use server";
  return (await lookup(id)) + limit + Level.Low + exported(id) + new Store().get(label);
};
