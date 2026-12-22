/** The logo as a progress display: a crescent that grows to a full moon. */
export function Moon({ lit, size = 112, pulse }: { lit: number; size?: number; pulse?: boolean }) {
  const f = Math.min(1, Math.max(0.08, lit));
  // The border between light and dark is half an ellipse, bulging left before half moon, right after.
  const path = `M0 -50A50 50 0 0 0 0 50A${50 * Math.abs(1 - 2 * f)} 50 0 0 ${f < 0.5 ? 1 : 0} 0 -50Z`;
  return (
    <svg className={pulse ? "moon pulse" : "moon"} width={size} height={size} viewBox="-52 -52 104 104" aria-hidden="true">
      <circle r="50" className="dark" />
      <path d={path} transform="rotate(-45)" />
    </svg>
  );
}
