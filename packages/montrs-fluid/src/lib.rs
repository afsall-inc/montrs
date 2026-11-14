//! montrs-fluid: small particle dynamics for fluids and general simulations.

use std::fmt;

/// A 3-dimensional vector used by particle simulation.
#[derive(Clone, Copy, Debug, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }

    pub fn plus(self, other: Vec3) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }

    pub fn scale(self, factor: f32) -> Self {
        Self {
            x: self.x * factor,
            y: self.y * factor,
            z: self.z * factor,
        }
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

impl fmt::Display for Vec3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({:.3}, {:.3}, {:.3})", self.x, self.y, self.z)
    }
}

/// A single fluid particle with position and velocity.
#[derive(Clone, Copy, Debug, Default)]
pub struct Particle {
    pub position: Vec3,
    pub velocity: Vec3,
}

impl Particle {
    pub fn new(position: Vec3, velocity: Vec3) -> Self {
        Self { position, velocity }
    }
}

/// Simple particle system with Euler integration and a gravity term.
#[derive(Clone, Debug, Default)]
pub struct ParticleSystem {
    pub particles: Vec<Particle>,
    pub gravity: Vec3,
    pub damping: f32,
}

impl ParticleSystem {
    pub fn new() -> Self {
        Self {
            particles: Vec::new(),
            gravity: Vec3::new(0.0, -9.81, 0.0),
            damping: 0.98,
        }
    }

    pub fn spawn(&mut self, position: Vec3, velocity: Vec3) {
        self.particles.push(Particle::new(position, velocity));
    }

    /// Advance the simulation by `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        let dt = dt.max(0.0);
        for particle in &mut self.particles {
            let accel = particle
                .velocity
                .scale(dt)
                .plus(self.gravity.scale(dt * dt * 0.5));
            particle.velocity =
                particle.velocity.plus(accel).scale(self.damping);
            let displacement = particle.velocity.scale(dt);
            particle.position = particle.position.plus(displacement);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_zero_has_zero_length() {
        assert_eq!(Vec3::zero().length(), 0.0);
    }

    #[test]
    fn vec3_plus_adds_components() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(4.0, 5.0, 6.0);
        let c = a.plus(b);
        assert_eq!(c.x, 5.0);
        assert_eq!(c.y, 7.0);
        assert_eq!(c.z, 9.0);
    }

    #[test]
    fn vec3_scale_scales_components() {
        let v = Vec3::new(1.0, 2.0, 3.0).scale(2.0);
        assert_eq!(v.x, 2.0);
        assert_eq!(v.y, 4.0);
        assert_eq!(v.z, 6.0);
    }

    #[test]
    fn vec3_dot_product() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let b = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(a.dot(b), 0.0);
        let c = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(c.dot(c), 14.0);
    }

    #[test]
    fn particle_update_moves_down() {
        let mut sys = ParticleSystem::new();
        sys.spawn(Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 0.0, 0.0));
        let before = sys.particles[0].position.y;
        sys.update(0.1);
        assert!(sys.particles[0].position.y < before);
    }

    #[test]
    fn particle_update_no_particles_is_noop() {
        let mut sys = ParticleSystem::new();
        sys.update(0.1);
        assert!(sys.particles.is_empty());
    }

    #[test]
    fn particle_update_negative_dt_is_clamped() {
        let mut sys = ParticleSystem::new();
        sys.spawn(Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 0.0, 0.0));
        sys.update(-1.0);
        assert_eq!(sys.particles[0].position.y, 10.0);
    }
}
