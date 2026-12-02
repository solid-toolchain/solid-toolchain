// Overload signatures go with their bubbled implementation; the client drops `parse` with it.
function parse(input: string): number;
function parse(input: number): number;
function parse(input: any) {
  return Number(input);
}
export function format(value: number): string;
export function format(value: any) {
  return String(value);
}
export default function run(value: string): Promise<number>;
export default async function run(value: any) {
  "use server";
  return parse(value);
}
export const read = async (input: string) => {
  "use server";
  return parse(input);
};
