import { createServerReference as createServerReference_1 } from "@solidjs/web/server-functions";
export function makePublishSaver() {
	const submit = createServerReference_1("makePublishSaver.submit-f3b916ee");
	return submit;
}
// Two same-named bindings in sibling scopes: identity keying deduplicates by
// file + NAME, so the second `submit` takes the ordinal suffix. The ordinal
// is document order among same-name functions only — reordering unrelated
// functions must not re-point either id (solidjs/solid#3109, #3120).
export function makeDraftSaver() {
	const submit = createServerReference_1("makeDraftSaver.submit-f3b916ee");
	return submit;
}
