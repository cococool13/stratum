import { toast } from "sonner";

export async function copyText(text: string, what = "Command") {
  try {
    await navigator.clipboard.writeText(text);
    toast(`${what} copied`, { description: text.length > 64 ? `${text.slice(0, 61)}...` : text });
  } catch {
    toast.error("Clipboard is blocked here", { description: "Select the text and copy it by hand." });
  }
}
