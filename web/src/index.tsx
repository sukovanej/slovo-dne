import { render } from "@solidjs/web";
import App from "./App";
import "./styles.css";
import "./native";

render(() => <App />, document.getElementById("app")!);
