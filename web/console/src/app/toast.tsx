// Global toast surface (beUI animated-toast-stack). Callers use `toast(...)` from anywhere.
import { create } from "zustand";
import { AnimatedToastStack, type AnimatedToast, type ToastInput } from "@/components/motion/animated-toast-stack";

const useToasts = create<{ toasts: AnimatedToast[] }>(() => ({ toasts: [] }));
let seq = 0;

export function toast(input: ToastInput) {
  const t: AnimatedToast = { duration: 3800, dismissible: true, ...input, id: input.id ?? `t${++seq}`, createdAt: Date.now() };
  useToasts.setState((s) => ({ toasts: [t, ...s.toasts.filter((x) => x.id !== t.id)].slice(0, 4) }));
  if (t.duration && t.status !== "loading") setTimeout(() => dismiss(t.id), t.duration);
  return t.id;
}
export function dismiss(id: string) { useToasts.setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })); }

export function Toasts() {
  const list = useToasts((s) => s.toasts);
  return <AnimatedToastStack toasts={list} onDismiss={dismiss} position={"bottom-center" as never} fixed />;
}
