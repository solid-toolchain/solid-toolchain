// Function-level: an anonymous default implementation is not bubbled, nor are its signatures.
export default function (value: string): Promise<string>;
export default function (value: any) {
  return Promise.resolve(value);
}
export const echo = async (value: string) => {
  "use server";
  return value;
};
