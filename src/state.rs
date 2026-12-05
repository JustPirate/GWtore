use std::fmt;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeState {
    Ambient,
    Ready,
    Playing,
    Paused,
    GameOver,
}

/// Compositor implementations translate runtime state into platform input behavior.
pub trait CompositorAdapter {
    fn apply_runtime_state(&self, state: RuntimeState);
}

impl fmt::Display for RuntimeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ambient => write!(f, "ambient"),
            Self::Ready => write!(f, "ready"),
            Self::Playing => write!(f, "playing"),
            Self::Paused => write!(f, "paused"),
            Self::GameOver => write!(f, "game_over"),
        }
    }
}

#[derive(Debug, Default)]
pub struct StateMachine {
    state: RuntimeState,
    game_over_at: Option<Instant>,
    paused_at: Option<Instant>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self::Ambient
    }
}

impl StateMachine {
    pub fn state(&self) -> RuntimeState {
        self.state
    }

    pub fn play(&mut self) -> RuntimeState {
        self.state = RuntimeState::Playing;
        self.game_over_at = None;
        self.paused_at = None;
        self.state
    }

    pub fn ready(&mut self) -> RuntimeState {
        if self.state == RuntimeState::Ambient {
            self.state = RuntimeState::Ready;
        }
        self.state
    }

    pub fn ambient(&mut self) -> RuntimeState {
        self.state = RuntimeState::Ambient;
        self.game_over_at = None;
        self.paused_at = None;
        self.state
    }

    pub fn toggle(&mut self) -> RuntimeState {
        self.state = match self.state {
            RuntimeState::Ambient | RuntimeState::Ready | RuntimeState::Paused => {
                RuntimeState::Playing
            }
            RuntimeState::Playing | RuntimeState::GameOver => RuntimeState::Ambient,
        };
        self.game_over_at = None;
        self.paused_at = None;
        self.state
    }

    pub fn pause(&mut self) -> RuntimeState {
        if self.state == RuntimeState::Playing {
            self.state = RuntimeState::Paused;
            self.paused_at = Some(Instant::now());
        }
        self.state
    }

    pub fn game_over(&mut self) -> RuntimeState {
        self.state = RuntimeState::GameOver;
        self.game_over_at = Some(Instant::now());
        self.paused_at = None;
        self.state
    }

    pub fn tick(&mut self) -> RuntimeState {
        if self
            .game_over_at
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(6))
        {
            self.ambient();
        }
        if self
            .paused_at
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(250))
        {
            self.ambient();
        }
        self.state
    }
}
