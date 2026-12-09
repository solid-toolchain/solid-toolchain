import { render } from "@solidjs/web";
import App from "./App";
import { Plain } from "./Plain";

Plain();

render(() => <App />, document.getElementById("root")!);
