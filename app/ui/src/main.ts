import { mount } from "svelte";

import App from "./App.svelte";
import "./app.css";

const target = document.getElementById("app");
if (target === null) {
    throw new Error("enable-touchpad: the application mount point is missing");
}

mount(App, { target });
