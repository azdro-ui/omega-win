// Damped spring in closed form, with Apple's parameters: `response` (seconds per oscillation) and `damping` (1 = no bounce).
// Each step restarts the exact solution from the current position AND velocity, so retargeting mid-flight bends the
// motion instead of restarting it (a CSS transition drops the velocity to zero: the visible jolt when the island changes
// its mind), and a long or dropped frame lands exactly where the curve says, never overshooting wildly.
export function spring(response = 0.5, damping = 0.86) {
  const w0 = (2 * Math.PI) / response, z = Math.min(damping, 0.999), a = z * w0, wd = w0 * Math.sqrt(1 - z * z);
  return {
    x: null, v: 0, to: 0,
    set(to, snap = false) { this.to = to; if (snap || this.x === null) { this.x = to; this.v = 0; } },
    step(dt) {
      const x0 = this.x - this.to, b = (this.v + a * x0) / wd, e = Math.exp(-a * dt), c = Math.cos(wd * dt), s = Math.sin(wd * dt);
      this.x = this.to + e * (x0 * c + b * s);
      this.v = e * ((b * wd - a * x0) * c - (x0 * wd + a * b) * s);
      if (Math.abs(this.x - this.to) < 0.2 && Math.abs(this.v) < 2) { this.x = this.to; this.v = 0; return false; }
      return true; // still moving
    },
  };
}

// Runs a set of springs on requestAnimationFrame and hands their values to `apply` every frame until they all rest.
// Watchdog: if frames stop (window hidden/backgrounded mid-motion) the shape must not freeze half-way — it snaps to the target.
export function animator(springs, apply) {
  let raf = 0, last = 0, dog = 0;
  const snap = () => {
    clearTimeout(dog); if (raf) { cancelAnimationFrame(raf); raf = 0; }
    for (const s of Object.values(springs)) s.set(s.to, true); apply(springs);
  };
  const frame = (t) => {
    const dt = Math.min(0.1, (t - last) / 1000); last = t;
    let moving = false; for (const s of Object.values(springs)) moving = s.step(dt) || moving;
    apply(springs); raf = moving ? requestAnimationFrame(frame) : 0;
    if (!raf) clearTimeout(dog);
  };
  return {
    kick() {
      clearTimeout(dog); dog = setTimeout(snap, 1500);
      if (!raf) { last = performance.now(); raf = requestAnimationFrame(frame); }
    },
    snap,
  };
}

// Reduced motion / performance mode: jump straight to the target.
export const stillness = () => document.body.classList.contains('perf') || matchMedia('(prefers-reduced-motion: reduce)').matches;
