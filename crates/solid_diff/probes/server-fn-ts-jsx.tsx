// The same in a component module: every transform keeps the ambient and overload declarations.
declare function translate(key: string): string;
function title(value: string): string;
function title(value: any) {
  return String(value).toUpperCase();
}
const save = async (value: string) => {
  "use server";
  return translate(value);
};
export function Page(props: { name: string }) {
  return <button onClick={() => save(props.name)}>{title(props.name)}</button>;
}
