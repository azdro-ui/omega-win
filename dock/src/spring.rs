//! spring.js ported: a damped spring solved in closed form with Apple's parameters (response, damping).

/// Each step restarts the exact solution from the current position AND velocity, so retargeting mid-flight bends the
/// motion instead of restarting it, and a long frame lands where the curve says. `eps` is the rest threshold in the
/// value's own unit (pixels for positions, 0..1 for amounts).
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub to: f32,
    a: f32,
    wd: f32,
    eps: f32,
}

impl Spring {
    pub fn new(params: (f32, f32), eps: f32) -> Self {
        let mut s = Spring { x: 0.0, v: 0.0, to: 0.0, a: 0.0, wd: 0.0, eps };
        s.tune(params);
        s
    }

    /// Another feel (response, damping) from here on, keeping position and velocity: a reveal can bounce while the
    /// conceal it turns into mid-flight stays crisp, without a jump.
    pub fn tune(&mut self, (response, damping): (f32, f32)) {
        let w0 = std::f32::consts::TAU / response;
        let z = damping.min(0.999);
        self.a = z * w0;
        self.wd = w0 * (1.0 - z * z).sqrt();
    }

    /// New target; `snap` jumps there at once (reduced motion, first placement).
    pub fn set(&mut self, to: f32, snap: bool) {
        self.to = to;
        if snap {
            self.x = to;
            self.v = 0.0;
        }
    }

    pub fn resting(&self) -> bool { self.x == self.to && self.v == 0.0 }

    /// Advances by `dt` seconds; false once at rest on the target.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.resting() { return false; }
        let (a, wd) = (self.a, self.wd);
        let x0 = self.x - self.to;
        let b = (self.v + a * x0) / wd;
        let (e, c, s) = ((-a * dt).exp(), (wd * dt).cos(), (wd * dt).sin());
        self.x = self.to + e * (x0 * c + b * s);
        self.v = e * ((b * wd - a * x0) * c - (x0 * wd + a * b) * s);
        if (self.x - self.to).abs() < self.eps && self.v.abs() < self.eps * 10.0 {
            self.x = self.to;
            self.v = 0.0;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_and_keeps_velocity_when_retargeted() {
        let mut sp = Spring::new((0.3, 0.92), 0.2);
        sp.set(100.0, false);
        for _ in 0..12 { sp.step(1.0 / 240.0); }
        let v = sp.v;
        assert!(v > 0.0 && sp.x > 0.0 && sp.x < 100.0);
        sp.set(50.0, false); // retarget mid-flight: the motion bends, velocity is not reset
        assert_eq!(sp.v, v);
        let mut frames = 0;
        while sp.step(1.0 / 240.0) {
            frames += 1;
            assert!(frames < 2400, "settles within 10 s");
        }
        assert_eq!(sp.x, 50.0);
        assert!(!sp.step(1.0 / 240.0), "a resting spring stays at rest");
    }

    #[test]
    fn bouncy_amount_rests_only_when_really_there() {
        // spring.js used a 0.2 threshold for 0..1 values too: the swell popped from ~0.8 to 1
        let mut a = Spring::new((0.36, 0.78), 0.002);
        a.set(1.0, false);
        let mut max: f32 = 0.0;
        while a.step(1.0 / 240.0) { max = max.max(a.x); }
        assert_eq!(a.x, 1.0);
        assert!(max > 1.0, "damping 0.78 overshoots once, like iOS");
    }

    #[test]
    fn frame_rate_independent() {
        let run = |dt: f32| {
            let mut s = Spring::new((0.3, 0.92), 0.0001);
            s.set(100.0, false);
            let mut t = 0.0;
            while t < 0.1 - 1e-6 { s.step(dt); t += dt; }
            s.x
        };
        assert!((run(1.0 / 60.0) - run(1.0 / 240.0)).abs() < 0.01, "closed form: same place at 60 and 240 Hz");
    }
}
