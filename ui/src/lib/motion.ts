// Animation durations that collapse to 0 when macOS "Reduce motion" is on.
const reduced =
  typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

export const dur = (ms: number) => (reduced ? 0 : ms);
