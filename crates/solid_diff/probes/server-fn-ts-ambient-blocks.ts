// Function declarations inside ambient blocks have no body: nothing to hoist.
declare namespace Api {
  function call(name: string): Promise<unknown>;
  function call(name: string, body: unknown): Promise<unknown>;
}
declare module "virtual:server" {
  export function handler(request: Request): Response;
  export default function main(): void;
}
declare global {
  function reportError(error: unknown): void;
}
export const ping = async () => {
  "use server";
  reportError(await Api.call("ping"));
};
