/** Stands in for the program on the website. Everything it knows comes from the app itself: see
 * `the_websites_example_matches_the_app` in crates/stratum-gui. */
import data from "./demo.json";
import { hear, type Answers, type Job, type Look } from "./link";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const example = data as unknown as { look: Look } & Pick<Answers, "gpu_find" | "bios" | "listen">;
let look = structuredClone(example.look);
let bios = structuredClone(example.bios);
let gpu = { ...example.gpu_find };
let stopped = false;

const fresh = () => hear({ news: "look", look: (look = { ...look, bios_changed: bios.changed }) });
function flip(id: string, on: boolean) {
  const rows = look.rows.map((r) =>
    r.id === id && (r.state === "on" || r.state === "off")
      ? { ...r, state: on ? ("on" as const) : ("off" as const), at: on ? new Date().toISOString() : undefined }
      : r,
  );
  look = { ...look, rows };
}
async function steps(job: "gpu" | "bios" | "image", texts: string[], ms = 900) {
  for (const text of texts) {
    hear({ news: "step", job, text, at: null });
    await wait(ms);
  }
}
function write(edits: { key: string; code: string }[]) {
  const label = (key: string, code: string) =>
    bios.questions.find((q) => q.key === key)?.options.find((o) => o.code === code)?.label ?? code;
  for (const e of edits) {
    const q = bios.questions.find((q) => q.key === e.key);
    if (!q || q.now === e.code) continue;
    const first = bios.changed.find((c) => c.back.key === e.key);
    const back = first?.back ?? { key: e.key, code: q.now };
    bios.changed = bios.changed.filter((c) => c !== first);
    if (back.code !== e.code)
      bios.changed.push({ at: new Date().toISOString(), name: q.name, before: label(q.key, back.code), after: label(q.key, e.code), back });
    bios.questions = bios.questions.map((o) => (o === q ? { ...q, now: e.code } : o));
  }
  bios.advice = example.bios.advice.map((a) => ({
    ...a,
    edits: a.edits.filter((e) => bios.questions.find((q) => q.key === e.key)?.now !== e.code),
  }));
  bios = { ...bios };
}

export async function demo(job: Job) {
  switch (job.do) {
    case "hello":
      await wait(500);
      return fresh();
    case "stop":
      stopped = true;
      return;
    case "change":
      for (const [ids, on] of [[job.off, false], [job.on, true]] as const)
        for (const rule of ids) {
          flip(rule, on);
          hear({ news: "switched", rule, on, why: null });
        }
      fresh();
      return hear({ news: "done", job: "change", answer: { failed: 0 } });
    case "test": {
      stopped = false;
      for (let n = 0; n < 16 && !stopped; n++) {
        hear({ news: "step", job: "test", text: `Measuring Windows, run ${n + 1} of 16`, at: n / 16 });
        await wait(260);
      }
      if (stopped) return hear({ news: "failed", job: "test", why: "Stopped. The change is off again" });
      const answer = { rule: job.rule, says: "No clear difference, so it's off again.", off: 14.2, on: 13.9, unit: "µs to respond, slowest 1%", luck: 0.41 };
      return hear({ news: "done", job: "test", answer });
    }
    case "listen":
      for (let left = job.seconds - 2; left >= 0; left -= 2) {
        await wait(700);
        const share = 1 - (left / job.seconds) * 0.4;
        const drivers = example.listen.drivers.map((d) => ({ ...d, worst: d.worst * share, slow: d.worst * share >= 1000 }));
        hear({ news: "done", job: "listen", answer: { drivers, left } });
      }
      return;
    case "gpu_find":
      await wait(300);
      return hear({ news: "done", job: "gpu_find", answer: gpu });
    case "gpu_install":
      await steps("gpu", ["Checking NVIDIA's signature", "Unpacking only the driver", "Installing the driver. The screen goes black for a moment", "Installing sound over HDMI", ...(job.extras ? gpu.extras.map((e) => `Removing ${e}`) : []), "Clearing old shader caches"]);
      hear({ news: "done", job: "gpu", answer: { old: "32.0.16.1062", new: "32.0.16.2147", restart: false, removed: job.extras ? gpu.extras : [] } });
      gpu = { ...gpu, extras: job.extras ? [] : gpu.extras, undo: true };
      return hear({ news: "done", job: "gpu_find", answer: gpu });
    case "gpu_undo":
      await steps("gpu", ["Going back to 32.0.16.1062. The screen goes black for a moment"], 1800);
      gpu = { ...gpu, undo: false };
      hear({ news: "done", job: "gpu", answer: { old: "32.0.16.2147", new: "32.0.16.1062", restart: false, removed: [] } });
      return hear({ news: "done", job: "gpu_find", answer: gpu });
    case "bios_read":
      await steps("bios", ["Reading the BIOS"]);
      return hear({ news: "done", job: "bios", answer: bios });
    case "bios_change":
    case "bios_undo":
      await steps("bios", ["Reading the BIOS", "Saving a full copy of the settings", "Writing to the BIOS", "Reading it back"]);
      write("edits" in job ? job.edits : bios.changed.map((c) => c.back));
      fresh();
      return hear({ news: "done", job: "bios", answer: bios });
    case "pick":
      return hear({ news: "done", job: "pick", answer: { kind: job.kind, path: job.kind === "iso" ? look.iso! : gpu.package } });
    case "image": {
      const common = ["Unpacking Windows 11 Pro", "Removing Clipchamp", "Turning off suggested apps for new accounts", "Adding this PC's drivers", "Adding Stratum"];
      const { out } = job.image;
      await steps("image", out ? ["Copying Windows files", ...common, "Saving the Windows image", "Writing the ISO"] : ["Making a virtual disk on D:", ...common, "Keeping a clean copy to go back to", "Adding it to the start menu for choosing a Windows"]);
      if (!out) look = { ...look, second: { folder: "D:\\Stratum Windows", gb: 80 } };
      fresh();
      return hear({ news: "done", job: "image", answer: { out } });
    }
    case "second_reset":
    case "second_remove":
      await steps("image", [job.do === "second_reset" ? "Going back to the clean copy" : "Deleting its files"]);
      if (job.do === "second_remove") look = { ...look, second: undefined };
      fresh();
      return hear({ news: "done", job: "image", answer: null });
    case "focus":
      return hear({ news: "done", job: "focus", answer: { on: job.on, moved: job.on ? ["Chrome", "Discord", "Spotify", "Steam's window"] : [] } });
    case "restart":
    case "second_start":
      await wait(300);
      return hear({ news: "failed", job: "restart", why: "This is an example, so nothing restarts" });
    case "open":
      window.open(job.url, "_blank", "noopener");
  }
}
