import { createServerReference as createServerReference_1 } from "@solidjs/web/server-functions";
import { registerServerReference as registerServerReference_1 } from "@solidjs/web/server-functions";
const serverFunction_1 = registerServerReference_1("makePublishSaver.submit-f3b916ee", async (data) => {
	return ["publish", data];
});
export function makePublishSaver() {
	const submit = createServerReference_1(serverFunction_1);
	return submit;
}
const serverFunction_2 = registerServerReference_1("makeDraftSaver.submit-f3b916ee", async (data) => {
	return ["draft", data];
});
// Two same-named bindings in sibling scopes: identity keying deduplicates by
// file + NAME, so the second `submit` takes the ordinal suffix. The ordinal
// is document order among same-name functions only — reordering unrelated
// functions must not re-point either id (solidjs/solid#3109, #3120).
export function makeDraftSaver() {
	const submit = createServerReference_1(serverFunction_2);
	return submit;
}
