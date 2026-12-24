import { createRoot } from "react-dom/client";
import "@fontsource-variable/gabarito";
import "@fontsource-variable/jetbrains-mono";
import "./base.css";
import "./site.css";
import { demo } from "./app/demo";
import { connect } from "./app/link";
import { Site } from "./Site";

createRoot(document.getElementById("root")!).render(<Site />);
connect(demo);
