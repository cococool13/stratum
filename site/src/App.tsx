import { useEffect, useState } from "react";
import { Toaster } from "sonner";
import { Benchmarks } from "./components/Benchmarks";
import { Closing } from "./components/Closing";
import { CommandPalette } from "./components/CommandPalette";
import { Docs } from "./components/Docs";
import { Hero } from "./components/Hero";
import { Myths } from "./components/Myths";
import { Nav } from "./components/Nav";
import { Paths } from "./components/Paths";
import { RuleDrawer } from "./components/RuleDrawer";
import { RuleMatrix } from "./components/RuleMatrix";
import { Showcase } from "./components/Showcase";
import { useDirection } from "./lib/direction";

export function App() {
  const [kOpen, setKOpen] = useState(false);
  const [rule, setRule] = useState<string | null>(null);
  const { direction } = useDirection();

  // Each section moves once when reached: its heading settles from 18 px below, already visible.
  useEffect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) {
            e.target.classList.add("is-in");
            io.unobserve(e.target);
          }
        }
      },
      { rootMargin: "0px 0px -12% 0px" },
    );
    document.querySelectorAll(".sec").forEach((el) => io.observe(el));
    return () => io.disconnect();
  }, []);

  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setKOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, []);

  return (
    <>
      <a className="skip" href="#paths">
        Skip to content
      </a>
      <Nav onSearch={() => setKOpen(true)} />
      <main>
        <Hero />
        <Paths />
        <Benchmarks />
        <Showcase />
        <RuleMatrix onOpen={setRule} />
        <Myths />
        <Docs />
        <Closing />
      </main>
      <RuleDrawer ruleId={rule} onClose={() => setRule(null)} onOpenRule={setRule} />
      <CommandPalette open={kOpen} onOpenChange={setKOpen} onOpenRule={setRule} />
      <Toaster position="bottom-center" theme={direction.scheme as "light" | "dark"} toastOptions={{ unstyled: true, classNames: { toast: "toast", title: "toast-title", description: "toast-desc" } }} />
    </>
  );
}
