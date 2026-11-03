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

    pub fn add(self, other: Vec3) -> Self {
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
                .add(self.gravity.scale(dt * dt * 0.5));
            particle.velocity = particle.velocity.add(accel).scale(self.damping);
            let displacement = particle.velocity.scale(dt);
            particle.position = particle.position.add(displacement);
        }
    }
}
