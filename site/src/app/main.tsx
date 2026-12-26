import { render } from "preact";
import "../base.css";
import { connect, hear } from "./link";
import { Stratum } from "./Stratum";

type Window_ = { ipc?: { postMessage: (text: string) => void }; stratum: typeof hear };
const w = window as unknown as Window_;
w.stratum = hear;
render(<Stratum />, document.getElementById("root")!);
if (w.ipc) connect((job) => w.ipc!.postMessage(JSON.stringify(job)));
// Only while working on the interface in a browser.
else if (import.meta.env.DEV) void import("./demo").then((m) => connect(m.demo));
