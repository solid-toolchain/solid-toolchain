// Abstract members, method overloads and ambient fields are not function declarations.
abstract class Base {
  declare kind: string;
  abstract load(id: string): Promise<number>;
  read(id: string): number;
  read(id: number): number;
  read(id: any) {
    return Number(id);
  }
}
class Impl extends Base {
  async load(id: string) {
    return this.read(id);
  }
}
export const load = async (id: string) => {
  "use server";
  return new Impl().load(id);
};
