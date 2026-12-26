import { render } from "preact";
import "./base.css";
import "./site.css";
import { connect, hear } from "./app/link";
import { Site } from "./Site";

render(<Site />, document.getElementById("root")!);
void import("./app/demo")
  .then((m) => connect(m.demo))
  .catch(() => hear({ news: "failed", job: "look", why: "Couldn't load the example" }));
