//! Critically damped springs for the island's shape and content fades.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {

    pub fn with(v: f32, stiffness: f32, damping: f32) -> Self {
        Self { value: v, velocity: 0.0, target: v, stiffness, damping }
    }

    pub fn set(&mut self, t: f32) {
        self.target = t;
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    /// Advances by `dt` seconds in fixed sub-steps; returns true while moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut left = dt.min(0.05);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let force = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += force * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if (self.value - self.target).abs() < 0.02 && self.velocity.abs() < 0.05 {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }

    pub fn settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spring_settles_without_overshooting_much() {
        let mut s = Spring::with(0.0, 340.0, 30.0);
        s.set(100.0);
        let mut max = 0.0f32;
        let mut frames = 0;
        while s.step(1.0 / 120.0) {
            max = max.max(s.value);
            frames += 1;
            assert!(frames < 400);
        }
        assert_eq!(s.value, 100.0);
        assert!(max < 106.0, "{max}");
    }
}
