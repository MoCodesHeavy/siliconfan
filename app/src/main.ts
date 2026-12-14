import { mount } from "svelte";
import App from "./App.svelte";
import MiniView from "./MiniView.svelte";

// The mini window loads the same page with #mini.
const view = location.hash === "#mini" ? MiniView : App;
export default mount(view, { target: document.getElementById("app")! });
