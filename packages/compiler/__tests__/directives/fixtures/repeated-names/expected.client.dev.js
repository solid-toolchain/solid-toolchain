import { createServerReference as createServerReference_1 } from "@solidjs/web/server-functions";
export function makePublishSaver() {
  const submit = createServerReference_1("makePublishSaver.submit-f3b916ee", "makePublishSaver.submit");
  return submit;
}
export function makeDraftSaver() {
  const submit = createServerReference_1("makeDraftSaver.submit-f3b916ee", "makeDraftSaver.submit");
  return submit;
}
